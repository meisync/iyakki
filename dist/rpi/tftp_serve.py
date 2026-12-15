#!/usr/bin/env python3
"""A small read-only TFTP server for netbooting a Raspberry Pi 5 (python3 standard library only).

Serves the files of ONE folder over UDP, bound to ONE interface address. For a lab network only: TFTP has no
authentication and no encryption, so the served folder must hold no secret.

  tftp_serve.py --root DIR --bind IPV4 [--port 69] [--allow-serial HEX[,HEX...]] [--allow-client IP[,IP...]]
                [--strip-serial] [--max-transfers N]

 * RFC 1350 read requests (octet) with the RFC 2347/2348/2349 options blksize, tsize and timeout (the Pi firmware asks for
   them). Write requests are refused (error 2). Block numbers wrap after 65535, so a large initrd works.
 * A name is refused (error 2) if it is empty, absolute, has a NUL or a backslash, has a ".." part, or resolves (symlinks
   included) outside --root. A missing file or a folder is error 1 (the Pi probes for files and moves on).
 * --allow-serial: only requests whose first path part is one of these serial numbers (the Pi asks for
   <serial>/config.txt) are served, and the part is stripped; every other request is refused. --strip-serial strips a
   leading 8-hex-digit part without an allow-list. --allow-client: only these client addresses are answered.
 * Every request is logged on stderr with the client, the file name asked for and the result.
Exit code 0 on SIGINT/SIGTERM.
"""
import argparse
import errno
import logging
import os
import re
import signal
import socket
import struct
import sys
import threading

RRQ, WRQ, DATA, ACK, ERR, OACK = 1, 2, 3, 4, 5, 6
E_NOTFOUND, E_ACCESS, E_ILLEGAL, E_OPTION = 1, 2, 4, 8
SERIAL_RE = re.compile(r"^[0-9a-fA-F]{8}$")
log = logging.getLogger("tftp")


class Refused(Exception):
    """A request that must be answered with a TFTP error: (code, text)."""

    def __init__(self, code, text):
        super().__init__(text)
        self.code, self.text = code, text


def parse_request(pkt):
    """Returns (opcode, filename, mode, options dict) of a RRQ/WRQ packet; raises Refused on a malformed one."""
    if len(pkt) < 4:
        raise Refused(E_ILLEGAL, "short packet")
    op = struct.unpack("!H", pkt[:2])[0]
    if op not in (RRQ, WRQ):
        raise Refused(E_ILLEGAL, "not a request")
    parts = pkt[2:].split(b"\0")
    if len(parts) < 3 or parts[-1] != b"":
        raise Refused(E_ILLEGAL, "malformed request")
    parts = parts[:-1]
    try:
        name, mode = parts[0].decode("utf-8"), parts[1].decode("ascii").lower()
        rest = [p.decode("ascii").lower() for p in parts[2:]]
    except UnicodeDecodeError:
        raise Refused(E_ILLEGAL, "bad encoding")
    if len(rest) % 2:
        raise Refused(E_OPTION, "odd option list")
    return op, name, mode, dict(zip(rest[0::2], rest[1::2]))


def resolve(root, name, allow_serial=None, strip_serial=False):
    """Maps a requested name to a real file under root, or raises Refused. root must be an absolute real path."""
    if not name or "\0" in name or "\\" in name or name.startswith("/"):
        raise Refused(E_ACCESS, "access violation")
    parts = [p for p in name.split("/") if p not in ("", ".")]
    if not parts or ".." in parts:
        raise Refused(E_ACCESS, "access violation")
    if allow_serial is not None:
        if len(parts) < 2 or parts[0].lower() not in allow_serial:
            raise Refused(E_ACCESS, "access violation")
        parts = parts[1:]
    elif strip_serial and len(parts) > 1 and SERIAL_RE.match(parts[0]):
        parts = parts[1:]
    path = os.path.realpath(os.path.join(root, *parts))
    if path != root and not path.startswith(root + os.sep):
        raise Refused(E_ACCESS, "access violation")
    if not os.path.isfile(path):
        raise Refused(E_NOTFOUND, "file not found")
    return path


def _err(code, text):
    return struct.pack("!HH", ERR, code) + text.encode("ascii", "replace") + b"\0"


class Server:
    def __init__(self, root, bind, port=69, allow_serial=None, allow_client=None, strip_serial=False, max_transfers=8):
        self.root = os.path.realpath(root)
        if not os.path.isdir(self.root):
            raise ValueError("not a folder: %s" % root)
        self.bind_ip = bind
        self.allow_serial = {s.lower() for s in allow_serial} if allow_serial else None
        self.allow_client = set(allow_client) if allow_client else None
        self.strip_serial = strip_serial
        self.slots = threading.BoundedSemaphore(max_transfers)
        self.sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        self.sock.bind((bind, port))
        self.sock.settimeout(0.25)
        self.port = self.sock.getsockname()[1]
        self.stop = threading.Event()
        self.threads = []

    def serve_forever(self):
        while not self.stop.is_set():
            try:
                pkt, addr = self.sock.recvfrom(2048)
            except socket.timeout:
                continue
            except OSError:
                break
            if self.allow_client is not None and addr[0] not in self.allow_client:
                log.warning("%s: ignored (client not in the allow-list)", addr[0])
                continue
            t = threading.Thread(target=self._handle, args=(pkt, addr), daemon=True)
            t.start()
            self.threads = [x for x in self.threads if x.is_alive()] + [t]

    def shutdown(self):
        self.stop.set()
        for t in list(self.threads):
            t.join(2)
        self.sock.close()

    def _reply_error(self, addr, code, text):
        s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        try:
            s.bind((self.bind_ip, 0))
            s.sendto(_err(code, text), addr)
        finally:
            s.close()

    def _handle(self, pkt, addr):
        name = "?"
        try:
            op, name, mode, opts = parse_request(pkt)
            if op == WRQ:
                raise Refused(E_ACCESS, "read only")
            if mode != "octet":
                raise Refused(E_ILLEGAL, "octet mode only")
            path = resolve(self.root, name, self.allow_serial, self.strip_serial)
        except Refused as r:
            log.warning("%s RRQ %r refused: %s", addr[0], name, r.text)
            self._reply_error(addr, r.code, r.text)
            return
        if not self.slots.acquire(blocking=False):
            log.warning("%s RRQ %r refused: too many transfers", addr[0], name)
            self._reply_error(addr, E_ACCESS, "busy")
            return
        try:
            n = self._send_file(path, addr, opts)
            log.info("%s RRQ %r -> %d bytes sent", addr[0], name, n)
        except Refused as r:
            log.warning("%s RRQ %r refused: %s", addr[0], name, r.text)
        except (OSError, TimeoutError) as e:
            log.warning("%s RRQ %r failed: %s", addr[0], name, e)
        finally:
            self.slots.release()

    def _send_file(self, path, addr, opts):
        size = os.path.getsize(path)
        blk, timeout = 512, 1.0
        oack = b""
        if "blksize" in opts:
            try:
                blk = max(8, min(int(opts["blksize"]), 1428))
            except ValueError:
                raise Refused(E_OPTION, "bad blksize")
            oack += b"blksize\0" + str(blk).encode() + b"\0"
        if "timeout" in opts:
            try:
                timeout = float(max(1, min(int(opts["timeout"]), 10)))
            except ValueError:
                raise Refused(E_OPTION, "bad timeout")
            oack += b"timeout\0" + str(int(timeout)).encode() + b"\0"
        if "tsize" in opts:
            oack += b"tsize\0" + str(size).encode() + b"\0"
        s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        s.bind((self.bind_ip, 0))
        s.settimeout(timeout)
        sent = 0
        try:
            with open(path, "rb") as f:
                if oack:
                    self._xfer(s, addr, struct.pack("!H", OACK) + oack, 0)
                n = 1
                while True:
                    data = f.read(blk)
                    self._xfer(s, addr, struct.pack("!HH", DATA, n & 0xFFFF) + data, n & 0xFFFF)
                    sent += len(data)
                    if len(data) < blk:
                        return sent
                    n += 1
        finally:
            s.close()

    def _xfer(self, s, addr, packet, want_ack):
        """Sends one packet and waits for the matching ACK (5 tries). Raises Refused when the client aborts."""
        for _ in range(5):
            s.sendto(packet, addr)
            while True:
                try:
                    pkt, src = s.recvfrom(1024)
                except socket.timeout:
                    break
                if src != addr:
                    continue
                if len(pkt) >= 4:
                    op, num = struct.unpack("!HH", pkt[:4])
                    if op == ERR:
                        raise Refused(num, "client error")
                    if op == ACK and num == want_ack:
                        return
        raise TimeoutError("client stopped answering")


def main(argv=None):
    ap = argparse.ArgumentParser(description="read-only TFTP server for a Raspberry Pi 5 netboot (lab network only)")
    ap.add_argument("--root", required=True)
    ap.add_argument("--bind", required=True, help="the one IPv4 address of the interface to listen on (0.0.0.0 is refused)")
    ap.add_argument("--port", type=int, default=69)
    ap.add_argument("--allow-serial", default="", help="comma list of Pi serial numbers (8 hex digits)")
    ap.add_argument("--allow-client", default="", help="comma list of client IPv4 addresses")
    ap.add_argument("--strip-serial", action="store_true")
    ap.add_argument("--max-transfers", type=int, default=8)
    a = ap.parse_args(argv)
    if a.bind in ("0.0.0.0", ""):
        ap.error("--bind must name one interface address, not 0.0.0.0")
    serials = [x.strip().lower() for x in a.allow_serial.split(",") if x.strip()]
    for x in serials:
        if not SERIAL_RE.match(x):
            ap.error("serial number %r is not 8 hex digits" % x)
    clients = [x.strip() for x in a.allow_client.split(",") if x.strip()]
    logging.basicConfig(level=logging.INFO, format="%(asctime)s %(levelname)s %(message)s", stream=sys.stderr)
    try:
        srv = Server(a.root, a.bind, a.port, serials or None, clients or None, a.strip_serial, a.max_transfers)
    except (OSError, ValueError) as e:
        hint = " (port below 1024 needs root: run with sudo)" if getattr(e, "errno", None) == errno.EACCES else ""
        print("tftp_serve: %s%s" % (e, hint), file=sys.stderr)
        return 1
    log.info("serving %s on %s:%d read-only (serials: %s, clients: %s)", srv.root, a.bind, srv.port,
             ",".join(serials) or "any", ",".join(clients) or "any")
    signal.signal(signal.SIGTERM, lambda *_: srv.stop.set())
    try:
        srv.serve_forever()
    except KeyboardInterrupt:
        pass
    srv.shutdown()
    return 0


if __name__ == "__main__":
    sys.exit(main())
