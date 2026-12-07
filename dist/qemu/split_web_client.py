"""A small browser stand-in for the QEMU checks of the remote client (pixel-stream mode, docs/development/REMOTE-CLIENT-MODES-PLAN.md): plain HTTP and a
masked WebSocket client written with the standard library only, and a canvas that puts the server's picture pieces together the way the page's script does
(`crates/iyakki-remote/src/screen.rs` `Frame::to_message`: four little-endian u16 x, y, width, height, then a PNG). It talks to the core's web port of the
guest through a forwarded loopback port; nothing here touches another machine. Never run by the unit layers: only by dist/qemu/session_checks_split_defs.py."""
import base64, http.client as _hc, io, json, os, socket, ssl, struct, time

# "http" (the QEMU checks: iyakki.web=http:8080) or "https" (the release image's own port 8443, self-signed: nothing is verified, the guest is a loopback forward).
SCHEME = "http"


def _tls():
    c = ssl.create_default_context()
    c.check_hostname = False
    c.verify_mode = ssl.CERT_NONE
    return c


class WebError(Exception):
    pass


def http(port, method, path, body=None, headers=None, timeout=15):
    """One HTTP request to 127.0.0.1:port as a browser would send it from that origin. Returns (status, headers dict (lower case), body bytes)."""
    h = {"Origin": "%s://127.0.0.1:%d" % (SCHEME, port)}
    h.update(headers or {})
    if body is not None and not isinstance(body, (bytes, bytearray)):
        body = json.dumps(body).encode()
        h.setdefault("Content-Type", "application/json")
    c = (_hc.HTTPSConnection("127.0.0.1", port, timeout=timeout, context=_tls()) if SCHEME == "https" else _hc.HTTPConnection("127.0.0.1", port, timeout=timeout))
    try:
        c.request(method, path, body=body, headers=h)
        r = c.getresponse()
        data = r.read()
        hd = {k.lower(): v for k, v in r.getheaders()}
        return r.status, hd, data
    finally:
        c.close()


def login(port, user, password):
    """Sign in like the page does. Returns (status, cookie header value or '', csrf or '', message)."""
    st, hd, data = http(port, "POST", "/api/login", {"user": user, "password": password})
    cookie = (hd.get("set-cookie") or "").split(";")[0]
    csrf, msg = "", data[:160].decode("utf-8", "replace")
    if st == 200:
        csrf = json.loads(data).get("csrf", "")
    return st, cookie, csrf, msg


class WS:
    """One WebSocket to the core's page endpoint. `status` is the first line's code (101 when it opened)."""

    def __init__(self, port, path, cookie="", timeout=10):
        self.sock = socket.create_connection(("127.0.0.1", port), timeout=timeout)
        if SCHEME == "https":
            self.sock = _tls().wrap_socket(self.sock, server_hostname="127.0.0.1")
        key = base64.b64encode(os.urandom(16)).decode()
        req = ("GET %s HTTP/1.1\r\nHost: 127.0.0.1:%d\r\nOrigin: %s://127.0.0.1:%d\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n"
               "Sec-WebSocket-Key: %s\r\nSec-WebSocket-Version: 13\r\n" % (path, port, SCHEME, port, key))
        if cookie:
            req += "Cookie: %s\r\n" % cookie
        self.sock.sendall((req + "\r\n").encode())
        head = b""
        while b"\r\n\r\n" not in head:
            d = self.sock.recv(4096)
            if not d:
                break
            head += d
        first, _, rest = head.partition(b"\r\n\r\n")
        line = first.split(b"\r\n")[0].decode("latin1")
        self.status = int(line.split()[1]) if line.startswith("HTTP/") and len(line.split()) > 1 else 0
        self.reply = (line + " " + rest[:120].decode("utf-8", "replace")).strip()
        self.buf = rest if self.status == 101 else b""
        self.closed = self.status != 101

    def _need(self, n, deadline):
        while len(self.buf) < n:
            left = deadline - time.time()
            if left <= 0:
                raise TimeoutError
            self.sock.settimeout(left)
            try:
                d = self.sock.recv(65536)
            except socket.timeout:
                raise TimeoutError
            if not d:
                self.closed = True
                raise EOFError
            self.buf += d

    def recv(self, timeout=5.0):
        """The next data message as (opcode, payload); (None, b'') when nothing came in time; (8, b'') when the server closed."""
        deadline = time.time() + timeout
        try:
            while True:
                self._need(2, deadline)
                b0, b1 = self.buf[0], self.buf[1]
                n, off = b1 & 0x7F, 2
                if n == 126:
                    self._need(4, deadline); n, off = struct.unpack(">H", self.buf[2:4])[0], 4
                elif n == 127:
                    self._need(10, deadline); n, off = struct.unpack(">Q", self.buf[2:10])[0], 10
                self._need(off + n, deadline)
                payload, self.buf = self.buf[off:off + n], self.buf[off + n:]
                op = b0 & 0x0F
                if op == 9:
                    self.send(payload, 10)
                    continue
                if op == 8:
                    self.closed = True
                    return 8, payload
                return op, payload
        except TimeoutError:
            return None, b""
        except (EOFError, OSError):
            self.closed = True
            return 8, b""

    def send(self, payload, op=1):
        if isinstance(payload, str):
            payload = payload.encode()
        mask = os.urandom(4)
        n = len(payload)
        head = bytes([0x80 | op]) + (bytes([0x80 | n]) if n < 126 else bytes([0x80 | 126]) + struct.pack(">H", n))
        self.sock.sendall(head + mask + bytes(b ^ mask[i % 4] for i, b in enumerate(payload)))

    def send_json(self, obj):
        self.send(json.dumps(obj))

    def close(self):
        try:
            self.sock.close()
        except OSError:
            pass


class Canvas:
    """The picture the page would show: pieces pasted at their place. `texts` keeps the JSON messages seen (hello, cursor, stats, bye)."""

    def __init__(self):
        self.im = None
        self.pieces = 0
        self.texts = []

    def take(self, op, payload):
        from PIL import Image
        if op == 1:
            self.texts.append(payload.decode("utf-8", "replace")[:200])
            return
        if op != 2 or len(payload) < 9:
            return
        x, y, w, h = struct.unpack("<HHHH", payload[:8])
        piece = Image.open(io.BytesIO(payload[8:])).convert("RGB")
        if self.im is None:
            self.im = Image.new("RGB", (max(x + piece.width, 1), max(y + piece.height, 1)))
        if x + piece.width > self.im.width or y + piece.height > self.im.height:
            bigger = Image.new("RGB", (max(self.im.width, x + piece.width), max(self.im.height, y + piece.height)))
            bigger.paste(self.im, (0, 0))
            self.im = bigger
        self.im.paste(piece, (x, y))
        self.pieces += 1

    def pump(self, ws, secs):
        """Read messages for `secs` seconds (stops early when the server closes)."""
        end = time.time() + secs
        while time.time() < end and not ws.closed:
            op, data = ws.recv(min(1.0, max(0.05, end - time.time())))
            if op is not None:
                self.take(op, data)
        return self

    def snapshot(self):
        return self.im.copy() if self.im is not None else None


def distinct_colours(im, cap=4096):
    c = im.getcolors(maxcolors=cap)
    return len(c) if c is not None else cap


def changed_fraction(a, b):
    """The share of pixels (0..1) that differ between two pictures of the same size (pictures of different size count as fully changed)."""
    from PIL import ImageChops
    if a is None or b is None or a.size != b.size:
        return 1.0
    diff = ImageChops.difference(a, b).convert("L").point(lambda v: 255 if v > 24 else 0)
    hist = diff.histogram()
    return hist[255] / float(a.width * a.height)
