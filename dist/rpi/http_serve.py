#!/usr/bin/env python3
"""A small read-only HTTP file server for the Raspberry Pi 5 HTTP boot (BOOT_ORDER digit 7, F-SDK-2425). python3 standard library only.

Serves ONE folder over plain HTTP, bound to ONE interface address, GET and HEAD only, with Range answers (206/416). LAB NETWORK ONLY:
plain HTTP has no authentication and no encryption (the Pi's HTTP boot with HTTP_HOST set is plain HTTP; a signed `boot.sig` is the
only integrity check, see `make_sig`).

  http_serve.py --root DIR --bind IPV4 [--port 80] [--allow-client IP[,IP...]] [--check-only]

`--check-only` checks that the folder holds the HTTP boot file set and prints what is wrong, without serving. The file set is
`<HTTP_PATH>/boot.img` and `<HTTP_PATH>/boot.sig` (UNVERIFIED against a Pi: the names come from the Raspberry Pi documentation of HTTP
boot as the plan read it; the first run logs every name the firmware really asks for, and the set is changed to match). boot.sig here is the
SHA-256 of boot.img plus a timestamp line, the unsigned form; a signed one is made with the vendor's `rpi-eeprom-digest -k`.

Name rules are those of the TFTP server (`tftp_serve.resolve`: no `..`, no backslash, no NUL, no symlink out of the root, no folders).
Every request is logged: client, method, path, status. UDP/TCP 80 needs root; use --port 8080 plus HTTP_HOST=ip:8080 to avoid it.
To remove: delete this file and `test_http_serve.py`.
"""
import argparse
import hashlib
import http.server
import os
import re
import sys
import time
import urllib.parse

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import tftp_serve  # noqa: E402  (the name rules live in one place)

FORBIDDEN = ("bootcode.bin", "start.elf", "start4.elf", "fixup.dat", "fixup4.dat", "recovery.bin", "pieeprom.bin", "pieeprom.upd")
RANGE_RE = re.compile(r"^bytes=(\d*)-(\d*)$")


def make_sig(img_bytes, ts=None):
    """The unsigned boot.sig text: the SHA-256 of boot.img as hex, a line `ts: <unix time>`."""
    return (hashlib.sha256(img_bytes).hexdigest() + "\nts: %d\n" % (int(time.time()) if ts is None else ts)).encode()


def forbidden_files(folder):
    """Names in the folder (any depth) that must never be served: Raspberry Pi firmware blobs and EEPROM images (the `iyakki-usb rpi check` rule)."""
    found = []
    for _, _, files in os.walk(folder):
        found += [f for f in files if f in FORBIDDEN]
    return found


def check_fileset(folder):
    """What is missing or wrong in the HTTP boot folder (empty list = ready)."""
    problems = []
    img, sig = os.path.join(folder, "boot.img"), os.path.join(folder, "boot.sig")
    if not os.path.isfile(img):
        problems.append("boot.img")
    if not os.path.isfile(sig):
        problems.append("boot.sig")
    if not problems:
        with open(img, "rb") as f:
            want = hashlib.sha256(f.read()).hexdigest()
        with open(sig, "rb") as f:
            first = f.read().decode("ascii", "replace").split("\n", 1)[0].strip()
        if first != want:
            problems.append("boot.sig does not match boot.img")
    return problems


class Handler(http.server.BaseHTTPRequestHandler):
    server_version = "iyakki-http-boot"
    sys_version = ""
    protocol_version = "HTTP/1.1"

    def log_message(self, fmt, *args):  # replaced by _done (one line with the status)
        pass

    def _done(self, status):
        line = f"{self.client_address[0]} {self.command} {self.path} -> {status}"
        self.server.access_log.append(line)
        sys.stderr.write("http: " + line + "\n")

    def _refuse(self, code, text):
        body = text.encode()
        self.send_response(code)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Connection", "close")
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(body)
        self._done(code)

    def do_GET(self):
        self._serve()

    do_HEAD = do_GET

    def _bad_method(self):
        self.send_response(405)
        self.send_header("Allow", "GET, HEAD")
        self.send_header("Content-Length", "0")
        self.send_header("Connection", "close")
        self.end_headers()
        self._done(405)

    do_POST = do_PUT = do_DELETE = do_PATCH = do_OPTIONS = _bad_method

    def _serve(self):
        if self.server.allow_clients is not None and self.client_address[0] not in self.server.allow_clients:
            return self._refuse(403, "not served")
        raw = self.path.split("?", 1)[0].split("#", 1)[0]
        if not raw.startswith("/"):
            return self._refuse(400, "bad request")
        name = urllib.parse.unquote(raw[1:], errors="strict") if raw.isascii() else ""
        try:
            path = tftp_serve.resolve(self.server.root, name)
        except tftp_serve.Refused as e:
            return self._refuse(404 if e.code == tftp_serve.E_NOTFOUND else 403, e.text)
        size = os.path.getsize(path)
        start, end, status = 0, size - 1, 200
        rng = self.headers.get("Range")
        if rng:
            m = RANGE_RE.match(rng.strip())
            if not m or (m.group(1) == "" and m.group(2) == ""):
                return self._refuse(416, "bad range")
            if m.group(1) == "":  # the last N bytes
                n = int(m.group(2))
                start = max(0, size - n)
            else:
                start = int(m.group(1))
                end = min(size - 1, int(m.group(2))) if m.group(2) else size - 1
            if start >= size or start > end:
                self.send_response(416)
                self.send_header("Content-Range", f"bytes */{size}")
                self.send_header("Content-Length", "0")
                self.end_headers()
                return self._done(416)
            status = 206
        length = end - start + 1 if size else 0
        self.send_response(status)
        self.send_header("Content-Type", "application/octet-stream")
        self.send_header("Content-Length", str(length))
        self.send_header("Accept-Ranges", "bytes")
        if status == 206:
            self.send_header("Content-Range", f"bytes {start}-{end}/{size}")
        self.end_headers()
        if self.command != "HEAD" and length:
            with open(path, "rb") as f:
                f.seek(start)
                left = length
                while left > 0:
                    chunk = f.read(min(65536, left))
                    if not chunk:
                        break
                    self.wfile.write(chunk)
                    left -= len(chunk)
        self._done(status)


class Server(http.server.ThreadingHTTPServer):
    daemon_threads = True


def make_server(root, bind, port, allow_clients=None):
    """A server bound to ONE address. Raises ValueError for 0.0.0.0 or a missing folder."""
    if bind in ("0.0.0.0", ""):
        raise ValueError("--bind must be one interface address, never 0.0.0.0")
    if not os.path.isdir(root):
        raise ValueError(f"{root} is not a folder")
    srv = Server((bind, port), Handler)
    srv.root, srv.allow_clients, srv.access_log = os.path.realpath(root), allow_clients, []
    return srv


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--root", required=True)
    ap.add_argument("--bind", required=True)
    ap.add_argument("--port", type=int, default=80)
    ap.add_argument("--allow-client")
    ap.add_argument("--check-only", action="store_true")
    a = ap.parse_args(argv)
    sets = os.path.join(a.root, os.environ.get("HTTP_PATH_CHECK", ""))
    bad = forbidden_files(a.root)
    if bad:
        print("http_serve: must not be served:", ", ".join(sorted(bad)), file=sys.stderr)
        return 1
    if a.check_only:
        problems = check_fileset(sets)
        for p in problems:
            print("http_serve: missing or wrong:", p, file=sys.stderr)
        return 1 if problems else 0
    try:
        srv = make_server(a.root, a.bind, a.port, set(a.allow_client.split(",")) if a.allow_client else None)
    except (ValueError, OSError) as e:
        print("http_serve:", e, file=sys.stderr)
        return 1
    try:
        srv.serve_forever()
    except KeyboardInterrupt:
        pass
    return 0


if __name__ == "__main__":
    sys.exit(main())
