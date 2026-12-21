"""A small signed client for the core contract over developer mode's TLS channel (`/v1/dev/core/...`), standard library plus `cryptography`.

It signs every request exactly as crates/iyakki-agent/src/devmode/auth.rs `sign_headers` does (IYAKKI-DEV-REQ v2) with the key of a dev home that
`iyakki dev pair` made. It reads ONLY a scratch guest's home (never a real device's) and never prints a key.
  c = CoreClient(HOME, "qemu-guest-name"); c.hello({"contract": {"major": 0, "minor": 3}, "wants": ["settings"]}); c.call("settings", "get", {"key": "sound.volume"})
"""
import hashlib, json, os, secrets, socket, ssl, time

from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
from cryptography.hazmat.primitives import serialization

REQ_TAG = "IYAKKI-DEV-REQ v2"


def norm_fp(fp):
    return "".join(c for c in fp if c in "0123456789abcdefABCDEF").upper()


def canonical(method, path, query, t, nonce, body, fp):
    q = ",".join("%d:%s%d:%s" % (len(k), k, len(v), v) for k, v in sorted(query.items()))
    return "%s\n%s\n%s\n%s\n%d\n%s\n%s\n%s" % (REQ_TAG, method.upper(), path, q, t, nonce, hashlib.sha256(body).hexdigest(), norm_fp(fp))


class CoreClient:
    def __init__(self, home, name=None):
        self.home = home
        devs = json.load(open(os.path.join(home, "devices.json")))
        lst = devs["devices"] if isinstance(devs, dict) and "devices" in devs else devs
        d = next(x for x in lst if name is None or x["name"] == name)
        self.host, self.port, self.fp = d.get("addr") or d["host"], d["port"], d["fingerprint"]
        seed = bytes.fromhex(open(os.path.join(home, "id.key")).read().strip())
        self._key = Ed25519PrivateKey.from_private_bytes(seed)
        self.pub = self._key.public_key().public_bytes(serialization.Encoding.Raw, serialization.PublicFormat.Raw).hex()
        self.calls = 0

    def _conn(self, timeout=30):
        ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT); ctx.check_hostname = False; ctx.verify_mode = ssl.CERT_NONE
        raw = socket.create_connection((self.host, self.port), timeout=timeout)
        tls = ctx.wrap_socket(raw, server_hostname="iyakki-device")
        der = tls.getpeercert(binary_form=True)
        if norm_fp(hashlib.sha256(der).hexdigest()) != norm_fp(self.fp):
            tls.close(); raise RuntimeError("the device's certificate is not the pinned one")
        return tls

    def _head(self, method, path, body, ctype="application/json", tamper=None):
        t = int(time.time()); nonce = secrets.token_hex(16)
        sig = self._key.sign(canonical(method, path, {}, t, nonce, body, self.fp).encode()).hex()
        h = {"x-iyakki-dev-key": self.pub, "x-iyakki-dev-time": str(t), "x-iyakki-dev-nonce": nonce, "x-iyakki-dev-sig": sig, "Content-Type": ctype}
        if tamper:
            h.update(tamper)
        req = "%s %s HTTP/1.1\r\nHost: %s:%d\r\nConnection: close\r\nContent-Length: %d\r\n" % (method, path, self.host, self.port, len(body))
        return (req + "".join("%s: %s\r\n" % kv for kv in h.items()) + "\r\n").encode() + body

    def raw(self, method, path, body=b"", timeout=60):
        tls = self._conn(timeout)
        try:
            tls.sendall(self._head(method, path, body)); self.calls += 1
            buf = b""
            while True:
                d = tls.recv(65536)
                if not d:
                    break
                buf += d
        finally:
            tls.close()
        head, _, rest = buf.partition(b"\r\n\r\n")
        status = int(head.split(b" ", 2)[1])
        if b"transfer-encoding: chunked" in head.lower():
            out = b""
            while rest:
                n, _, rest = rest.partition(b"\r\n")
                n = int(n.split(b";")[0] or b"0", 16)
                if n == 0:
                    break
                out += rest[:n]; rest = rest[n + 2:]
            rest = out
        return status, rest

    def post(self, route, obj, timeout=60):
        st, body = self.raw("POST", "/v1/dev/core/" + route, json.dumps(obj).encode(), timeout)
        try:
            return st, json.loads(body)
        except ValueError:
            return st, body.decode("utf-8", "replace")

    def hello(self, client_hello):
        return self.post("hello", client_hello)

    def call(self, domain, call, args=None, **extra):
        body = {"domain": domain, "call": call, "args": args or {}}; body.update(extra)
        return self.post("call", body)

    def stream_read(self, sid, offset=0, max_len=16384, encoding=None):
        b = {"id": sid, "offset": offset, "max_len": max_len}
        if encoding:
            b["encoding"] = encoding
        return self.post("stream/read", b)

    def push(self, domain, call, args=None, max_ms=5000, on_line=None):
        """The pushed-events stream: lines of JSON until max_ms is over or on_line returns False; returns the lines."""
        tls = self._conn(max_ms / 1000 + 20)
        lines = []
        try:
            tls.sendall(self._head("POST", "/v1/dev/core/events/stream", json.dumps({"domain": domain, "call": call, "args": args or {}, "max_ms": max_ms}).encode()))
            buf = b""
            while True:
                d = tls.recv(65536)
                if not d:
                    break
                buf += d
                _, sep, body = buf.partition(b"\r\n\r\n")
                if not sep:
                    continue
                # chunked body: size line, data, CRLF
                out, rest = [], body
                while True:
                    n, s2, r2 = rest.partition(b"\r\n")
                    if not s2:
                        break
                    try:
                        sz = int(n or b"0", 16)
                    except ValueError:
                        break
                    if sz == 0 or len(r2) < sz + 2:
                        break
                    out.append(r2[:sz]); rest = r2[sz + 2:]
                new = [json.loads(x) for x in b"".join(out).split(b"\n") if x.strip()]
                if len(new) > len(lines):
                    fresh = new[len(lines):]; lines = new
                    if on_line and not all(on_line(x) is not False for x in fresh):
                        break
        finally:
            tls.close()
        return lines


def client_ws_hello(host, port, hello=None, timeout=10.0):
    """The client session endpoint (`/client/ws` on the web port, F-CORE-14): open a TLS WebSocket, send `hello`, return (http status line, the first server message).
    A switched-off endpoint answers a plain 404 (no upgrade): the first element says so and the message is None."""
    import base64, sys
    sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "browsertest"))
    import ws as W
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT); ctx.check_hostname = False; ctx.verify_mode = ssl.CERT_NONE
    sock = ctx.wrap_socket(socket.create_connection((host, port), timeout=timeout), server_hostname="iyakki")
    key = base64.b64encode(os.urandom(16)).decode()
    sock.sendall(("GET /client/ws HTTP/1.1\r\nHost: %s:%d\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: %s\r\nSec-WebSocket-Version: 13\r\n\r\n" % (host, port, key)).encode())
    data = b""
    while b"\r\n\r\n" not in data:
        d = sock.recv(4096)
        if not d:
            break
        data += d
    head, _, rest = data.partition(b"\r\n\r\n")
    status = head.split(b"\r\n")[0].decode("latin-1")
    if " 101 " not in status:
        sock.close(); return status, None
    w = W.WebSocket(sock); w.buf = rest
    w.send(json.dumps(hello or {"t": "hello", "v": 1, "min_v": 1, "offered": [], "needed": [], "client": "core85-test"}))
    sock.settimeout(timeout)
    msg = w.recv(timeout)
    w.close()
    return status, json.loads(msg if isinstance(msg, str) else msg.decode())
