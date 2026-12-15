#!/usr/bin/env python3
"""F-QA-19: the autotest `net` profile. Small fake servers (Python standard library only) that run on the host's loopback, are shown to the QEMU guest at one fixed
address each, and record every request they see so a scenario can assert on it.

  ModelServer   an OpenAI-style server: /v1/models, /v1/chat/completions (plain and streamed), /v1/embeddings, and Ollama's /api/tags
  GitHost       Git smart HTTP (a real `git http-backend` over a fixture repository `demo.git`, read only)
  RegistryServer  an OCI/Docker registry /v2/ answer with one image `library/hello:latest` (manifest, config and layer blobs with real digests)
  WebHost       pages, /healthz and a Prometheus /metrics page that counts its own scrapes
  MatrixHome    a Matrix client-server homeserver answer: versions, well-known, login, whoami, createRoom, send, sync

A fake never leaves the machine (it binds 127.0.0.1) and never keeps a secret: an Authorization or Cookie header is recorded as "<present>" only.
The guest reaches a fake at 10.0.2.2:<fixed host port> (slirp's alias of the host loopback; NetProfile base_port makes the port the same every run). QEMU `guestfwd`
(10.0.2.10N:PORT, NetProfile.netdev_option()) is built too, but only for one connection at a time, so scenarios do not use it.
Scenario verbs that use the fakes (dist/autotest/verbs.py): `expect-fake-saw NAME METHOD PATH-REGEX [MIN]`, `expect-fake-none NAME`.
"""
import gzip
import hashlib
import http.server
import io
import json
import os
import re
import shutil
import socketserver
import subprocess
import tarfile
import tempfile
import threading
import time

BODY_KEEP = 8192          # bytes of a request body a fake keeps
EMBED_DIM = 8
SECRET_HEADERS = ("authorization", "cookie", "proxy-authorization", "x-api-key")
GUEST_ADDR = {"model": "10.0.2.101", "web": "10.0.2.102", "git": "10.0.2.103", "registry": "10.0.2.104", "matrix": "10.0.2.105", "kubeapi": "10.0.2.106"}
# one guest port per fake: QEMU names the forwarding device after the guest port ("guestfwd.tcp.PORT"), so two fakes cannot share one (found in the first boot)
GUEST_PORT = {"model": 8001, "web": 8002, "git": 8003, "registry": 5000, "matrix": 8008, "kubeapi": 8009}


class _Server(socketserver.ThreadingMixIn, http.server.HTTPServer):
    daemon_threads = True
    allow_reuse_address = True


class _Handler(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *a):
        pass

    def _go(self):
        n = int(self.headers.get("Content-Length") or 0)
        body = self.rfile.read(n) if n else b""
        path, _, query = self.path.partition("?")
        fake = self.server.fake
        fake._record(self.command, path, query, {k.lower(): v for k, v in self.headers.items()}, body)
        stall = fake._take_stall()
        if stall:
            time.sleep(stall)
        forced = fake._take_failure()
        if forced:
            return self._send(forced[0], {"Content-Type": "text/plain"}, forced[1].encode())
        try:
            out = fake.respond(self.command, path, query, {k.lower(): v for k, v in self.headers.items()}, body)
        except Exception as e:  # noqa: BLE001  a fake never crashes the run: it answers 500 and the scenario sees it
            out = (500, {"Content-Type": "text/plain"}, ("fake error: %s" % e).encode())
        if hasattr(out, "__next__"):
            return self._stream(out)
        self._send(*out)

    def _send(self, status, headers, body):
        self.send_response(status)
        h = dict(headers)
        h.setdefault("Content-Length", str(len(body)))
        h.setdefault("Connection", "close")
        for k, v in h.items():
            self.send_header(k, v)
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(body)
        self.close_connection = True

    def _stream(self, gen):
        status, headers = next(gen)
        self.send_response(status)
        for k, v in headers.items():
            self.send_header(k, v)
        self.send_header("Connection", "close")
        self.end_headers()
        for chunk in gen:
            self.wfile.write(chunk)
            self.wfile.flush()
        self.close_connection = True

    do_GET = do_POST = do_PUT = do_HEAD = do_DELETE = do_PATCH = do_OPTIONS = _go


class Fake:
    """Base of every fake: a loopback server on a free port, a request log, a scripted one-shot failure."""
    kind = "fake"

    def __init__(self, port=0):
        self._log, self._lock, self._fail, self._stall = [], threading.Lock(), [], []
        self._srv = _Server(("127.0.0.1", port), _Handler)
        self._srv.fake = self
        self.port = self._srv.server_address[1]
        self._thread = None

    # lifecycle
    def start(self):
        if self._thread is None:
            self._thread = threading.Thread(target=self._srv.serve_forever, kwargs={"poll_interval": 0.1}, daemon=True)
            self._thread.start()
        return self

    def stop(self):
        if self._thread is not None:
            self._srv.shutdown()
            self._thread.join(5)
            self._thread = None
        self._srv.server_close()
        self.cleanup()

    def cleanup(self):
        pass

    def __enter__(self):
        return self.start()

    def __exit__(self, *a):
        self.stop()

    def url(self, path=""):
        return "http://127.0.0.1:%d%s" % (self.port, path)

    def base(self):
        return self.url()

    # the log
    def _record(self, method, path, query, headers, body):
        h = {k: ("<present>" if k in SECRET_HEADERS else v) for k, v in headers.items()}
        text = body[:BODY_KEEP].decode("utf-8", "replace")
        with self._lock:
            self._log.append({"t": round(time.time(), 3), "method": method, "path": path, "query": query, "headers": h, "body": text})

    def requests(self):
        with self._lock:
            return [dict(r) for r in self._log]

    def clear(self):
        with self._lock:
            self._log.clear()

    def count(self, method, path_regex):
        rx = re.compile(path_regex)
        return sum(1 for r in self.requests() if (method in ("*", r["method"])) and rx.search(r["path"]))

    def saw(self, method, path_regex):
        return self.count(method, path_regex) > 0

    def dump(self, path):
        with open(path, "w") as f:
            json.dump({"fake": self.kind, "port": self.port, "requests": self.requests()}, f, indent=1)

    # scripted failure
    def fail_next(self, status, text="fake failure"):
        with self._lock:
            self._fail.append((status, text))

    def stall_next(self, seconds):
        """The next request is recorded, then answered only after `seconds` (a server that accepts the call and does not answer)."""
        with self._lock:
            self._stall.append(float(seconds))

    def _take_stall(self):
        with self._lock:
            return self._stall.pop(0) if self._stall else 0

    def _take_failure(self):
        with self._lock:
            return self._fail.pop(0) if self._fail else None

    def respond(self, method, path, query, headers, body):
        raise NotImplementedError


def _json(status, obj, extra=None):
    h = {"Content-Type": "application/json"}
    h.update(extra or {})
    return status, h, json.dumps(obj).encode()


# ------------------------------------------------------------------------------------------------------------------ model

class ModelServer(Fake):
    kind = "model"

    def __init__(self, models=("fake-small", "fake-large"), answers=("The fake model says hello.",), port=0):
        super().__init__(port)
        self.models, self.answers, self._n, self._prompts = list(models), list(answers), 0, []

    def prompts(self):
        with self._lock:
            return list(self._prompts)

    def _next_answer(self):
        with self._lock:
            a = self.answers[self._n % len(self.answers)]
            self._n += 1
        return a

    def respond(self, method, path, query, headers, body):
        p = path.rstrip("/")
        if method == "GET" and p in ("/v1/models", "/models"):
            return _json(200, {"object": "list", "data": [{"id": m, "object": "model", "created": 1700000000, "owned_by": "fake"} for m in self.models]})
        if method == "GET" and p == "/api/tags":
            return _json(200, {"models": [{"name": m, "model": m, "size": 1000, "digest": hashlib.sha256(m.encode()).hexdigest()} for m in self.models]})
        if method == "GET" and p == "/api/version":
            return _json(200, {"version": "0.0.0-fake"})
        if method != "POST" or p not in ("/v1/chat/completions", "/chat/completions", "/v1/embeddings", "/v1/completions"):
            return _json(404, {"error": {"message": "no such route in the fake model server: %s %s" % (method, path), "type": "not_found"}})
        try:
            req = json.loads(body.decode() or "{}")
        except ValueError:
            return _json(400, {"error": {"message": "request body is not JSON", "type": "invalid_request_error"}})
        with self._lock:
            self._prompts.append(req)
        if p.endswith("/embeddings"):
            inputs = req.get("input", [])
            inputs = [inputs] if isinstance(inputs, str) else inputs
            return _json(200, {"object": "list", "model": req.get("model", "fake-embed"),
                               "data": [{"object": "embedding", "index": i, "embedding": _embed(str(t))} for i, t in enumerate(inputs)],
                               "usage": {"prompt_tokens": len(inputs), "total_tokens": len(inputs)}})
        answer = self._next_answer()
        model = req.get("model") or self.models[0]
        if req.get("stream"):
            return self._sse(model, answer)
        usage = {"prompt_tokens": 3, "completion_tokens": len(answer.split()), "total_tokens": 3 + len(answer.split())}
        if p.endswith("/v1/completions"):
            return _json(200, {"id": "cmpl-fake", "object": "text_completion", "created": 1700000000, "model": model, "choices": [{"index": 0, "text": answer, "finish_reason": "stop"}], "usage": usage})
        return _json(200, {"id": "chatcmpl-fake", "object": "chat.completion", "created": 1700000000, "model": model,
                           "choices": [{"index": 0, "message": {"role": "assistant", "content": answer}, "finish_reason": "stop"}], "usage": usage})

    @staticmethod
    def _sse(model, answer):
        def gen():
            yield 200, {"Content-Type": "text/event-stream", "Cache-Control": "no-cache"}
            words = answer.split(" ")
            for i, w in enumerate(words):
                piece = w + (" " if i < len(words) - 1 else "")
                yield ("data: " + json.dumps({"id": "chatcmpl-fake", "object": "chat.completion.chunk", "model": model, "choices": [{"index": 0, "delta": {"content": piece}, "finish_reason": None}]}) + "\n\n").encode()
            yield ("data: " + json.dumps({"id": "chatcmpl-fake", "object": "chat.completion.chunk", "model": model, "choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}]}) + "\n\n").encode()
            yield b"data: [DONE]\n\n"
        return gen()


def _embed(text):
    h = hashlib.sha256(text.encode()).digest()
    return [round((h[i] - 128) / 128.0, 4) for i in range(EMBED_DIM)]


# ------------------------------------------------------------------------------------------------------------------ web

class WebHost(Fake):
    kind = "web"

    def __init__(self, pages=None, port=0):
        super().__init__(port)
        self.pages = {"/": "<html><head><title>Fake host</title></head><body><h1>Fake host</h1><a href=\"/about\">About</a></body></html>"}
        self.pages.update(pages or {})
        self._scrapes = 0

    def respond(self, method, path, query, headers, body):
        if path == "/healthz":
            return 200, {"Content-Type": "text/plain"}, b"ok\n"
        if path == "/metrics":
            with self._lock:
                self._scrapes += 1
                n = self._scrapes
            text = ("# HELP fake_up The fake host is up.\n# TYPE fake_up gauge\nfake_up 1\n"
                    "# HELP fake_requests_total Scrapes of this page.\n# TYPE fake_requests_total counter\nfake_requests_total %d\n"
                    "# HELP fake_queue_depth A gauge that moves with the scrape count.\n# TYPE fake_queue_depth gauge\nfake_queue_depth{queue=\"main\"} %d\n") % (n, n % 7)
            return 200, {"Content-Type": "text/plain; version=0.0.4; charset=utf-8"}, text.encode()
        if path in self.pages:
            return 200, {"Content-Type": "text/html; charset=utf-8"}, self.pages[path].encode()
        return 404, {"Content-Type": "text/plain"}, b"not found\n"


# ------------------------------------------------------------------------------------------------------------------ registry

def _sha(b):
    return "sha256:" + hashlib.sha256(b).hexdigest()


def make_image(name="hello"):
    """A tiny but valid OCI image: one gzip layer with hello.txt, a config, a manifest. Returns (manifest bytes, {digest: blob})."""
    raw = io.BytesIO()
    with tarfile.open(fileobj=raw, mode="w") as t:
        data = ("hello from the fake registry image %s\n" % name).encode()
        ti = tarfile.TarInfo("hello.txt")
        ti.size = len(data)
        ti.mtime = 1700000000
        t.addfile(ti, io.BytesIO(data))
    layer = gzip.compress(raw.getvalue(), mtime=0)
    diff = _sha(raw.getvalue())
    config = json.dumps({"architecture": "amd64", "os": "linux", "config": {"Cmd": ["/hello.txt"]}, "rootfs": {"type": "layers", "diff_ids": [diff]}}).encode()
    manifest = json.dumps({"schemaVersion": 2, "mediaType": "application/vnd.oci.image.manifest.v1+json",
                           "config": {"mediaType": "application/vnd.oci.image.config.v1+json", "digest": _sha(config), "size": len(config)},
                           "layers": [{"mediaType": "application/vnd.oci.image.layer.v1.tar+gzip", "digest": _sha(layer), "size": len(layer)}]}, sort_keys=True).encode()
    return manifest, {_sha(config): config, _sha(layer): layer}


class RegistryServer(Fake):
    kind = "registry"

    def __init__(self, require_auth=False, images=("library/hello",), port=0):
        super().__init__(port)
        self.require_auth = require_auth
        self.images = {}
        for n in images:
            man, blobs = make_image(n.split("/")[-1])
            self.images[n] = {"latest": man}
        self.blobs = {}
        for n in images:
            self.blobs.update(make_image(n.split("/")[-1])[1])

    def _err(self, status, code, msg):
        return _json(status, {"errors": [{"code": code, "message": msg}]})

    def respond(self, method, path, query, headers, body):
        ver = {"Docker-Distribution-Api-Version": "registry/2.0"}
        if self.require_auth and not headers.get("authorization"):
            return 401, dict(ver, **{"Www-Authenticate": 'Bearer realm="http://127.0.0.1:%d/token",service="fake-registry"' % self.port, "Content-Type": "application/json"}), \
                json.dumps({"errors": [{"code": "UNAUTHORIZED", "message": "authentication required"}]}).encode()
        p = path.rstrip("/")
        if p == "/v2":
            return 200, dict(ver, **{"Content-Type": "application/json"}), b"{}"
        if p == "/v2/_catalog":
            return _json(200, {"repositories": sorted(self.images)}, ver)
        m = re.match(r"^/v2/(.+)/(tags/list|manifests/[^/]+|blobs/[^/]+)$", p)
        if not m:
            return self._err(404, "NAME_UNKNOWN", "no such route")
        name, what = m.group(1), m.group(2)
        if what == "tags/list":
            if name not in self.images:
                return self._err(404, "NAME_UNKNOWN", "repository name not known to registry")
            return _json(200, {"name": name, "tags": sorted(self.images[name])}, ver)
        kind, _, ref = what.partition("/")
        if kind == "manifests":
            man = self.images.get(name, {}).get(ref)
            if man is None and ref.startswith("sha256:"):
                man = next((m2 for m2 in self.images.get(name, {}).values() if _sha(m2) == ref), None)
            if man is None:
                return self._err(404, "MANIFEST_UNKNOWN", "manifest unknown")
            return 200, dict(ver, **{"Content-Type": "application/vnd.oci.image.manifest.v1+json", "Docker-Content-Digest": _sha(man)}), man
        blob = self.blobs.get(ref) if name in self.images else None
        if blob is None:
            return self._err(404, "BLOB_UNKNOWN", "blob unknown to registry")
        return 200, dict(ver, **{"Content-Type": "application/octet-stream", "Docker-Content-Digest": ref}), blob


# ------------------------------------------------------------------------------------------------------------------ matrix

class MatrixHome(Fake):
    kind = "matrix"
    SERVER = "fake.test"

    def __init__(self, port=0):
        super().__init__(port)
        self._rooms, self._events, self._tokens = {}, [], {}

    def messages(self):
        with self._lock:
            return [dict(e) for e in self._events]

    def respond(self, method, path, query, headers, body):
        base = "/_matrix/client"
        if path == "/.well-known/matrix/client":
            return _json(200, {"m.homeserver": {"base_url": self.base()}})
        if path == base + "/versions":
            return _json(200, {"versions": ["r0.6.1", "v1.1", "v1.2", "v1.3", "v1.4", "v1.5", "v1.6"]})
        p = re.sub(r"^%s/(r0|v3|v1)" % re.escape(base), "", path)
        if p == "/login":
            if method == "GET":
                return _json(200, {"flows": [{"type": "m.login.password"}]})
            req = json.loads(body.decode() or "{}")
            user = (req.get("identifier") or {}).get("user") or req.get("user") or "user"
            tok = "tok_" + hashlib.sha256(user.encode()).hexdigest()[:16]
            uid = "@%s:%s" % (user, self.SERVER)
            with self._lock:
                self._tokens[tok] = uid
            return _json(200, {"user_id": uid, "access_token": tok, "device_id": "FAKEDEVICE", "home_server": self.SERVER})
        auth = headers.get("authorization", "")
        tok = auth[7:] if auth.startswith("Bearer ") else ""
        if not tok:
            return _json(401, {"errcode": "M_MISSING_TOKEN", "error": "Missing access token"})
        with self._lock:
            uid = self._tokens.get(tok)
        if uid is None:
            return _json(401, {"errcode": "M_UNKNOWN_TOKEN", "error": "Unrecognised access token"})
        if p == "/account/whoami":
            return _json(200, {"user_id": uid, "device_id": "FAKEDEVICE"})
        if p == "/createRoom":
            req = json.loads(body.decode() or "{}")
            rid = "!%s:%s" % (hashlib.sha256((req.get("name", "") + str(len(self._rooms))).encode()).hexdigest()[:10], self.SERVER)
            with self._lock:
                self._rooms[rid] = req.get("name", "")
            return _json(200, {"room_id": rid})
        if p == "/joined_rooms":
            with self._lock:
                return _json(200, {"joined_rooms": sorted(self._rooms)})
        m = re.match(r"^/rooms/([^/]+)/send/([^/]+)/([^/]+)$", p)
        if m and method == "PUT":
            from urllib.parse import unquote
            room = unquote(m.group(1))
            content = json.loads(body.decode() or "{}")
            eid = "$" + hashlib.sha256((room + m.group(3) + body.decode()).encode()).hexdigest()[:20]
            with self._lock:
                self._events.append({"room_id": room, "type": unquote(m.group(2)), "sender": uid, "event_id": eid, "body": content.get("body", ""), "content": content})
            return _json(200, {"event_id": eid})
        if p == "/sync":
            with self._lock:
                join = {rid: {"timeline": {"events": [{"type": e["type"], "sender": e["sender"], "event_id": e["event_id"], "content": e["content"]} for e in self._events if e["room_id"] == rid]}} for rid in self._rooms}
            return _json(200, {"next_batch": "s%d" % len(self._events), "rooms": {"join": join}})
        return _json(404, {"errcode": "M_UNRECOGNIZED", "error": "Unrecognized request"})


# ------------------------------------------------------------------------------------------------------------------ git

class GitHost(Fake):
    """Git smart HTTP, read only, through the host's own `git http-backend` (a real clone and fetch work). One fixture repository `demo.git` with two commits on `main`."""
    kind = "git"

    def __init__(self, port=0):
        super().__init__(port)
        self.root = tempfile.mkdtemp(prefix="iyakki-fakegit-")
        self.demo_head = ""
        self._make_demo()

    def cleanup(self):
        shutil.rmtree(self.root, ignore_errors=True)

    def _git(self, *a, cwd=None):
        env = dict(os.environ, GIT_AUTHOR_NAME="Fake", GIT_AUTHOR_EMAIL="fake@fake.test", GIT_COMMITTER_NAME="Fake", GIT_COMMITTER_EMAIL="fake@fake.test",
                   GIT_AUTHOR_DATE="2026-01-01T00:00:00Z", GIT_COMMITTER_DATE="2026-01-01T00:00:00Z", GIT_CONFIG_GLOBAL="/dev/null", GIT_CONFIG_SYSTEM="/dev/null")
        return subprocess.run(["git"] + list(a), cwd=cwd, env=env, capture_output=True, text=True, check=True).stdout

    def _make_demo(self):
        work = os.path.join(self.root, "work")
        os.makedirs(work)
        self._git("init", "-q", "-b", "main", cwd=work)
        with open(os.path.join(work, "README.md"), "w") as f:
            f.write("# demo\nA fixture repository served by the autotest fake Git host.\n")
        self._git("add", ".", cwd=work)
        self._git("commit", "-q", "-m", "first commit", cwd=work)
        with open(os.path.join(work, "notes.txt"), "w") as f:
            f.write("second commit\n")
        self._git("add", ".", cwd=work)
        self._git("commit", "-q", "-m", "second commit", cwd=work)
        self.demo_head = self._git("rev-parse", "HEAD", cwd=work).strip()
        self._git("clone", "-q", "--bare", work, os.path.join(self.root, "demo.git"))
        open(os.path.join(self.root, "demo.git", "git-daemon-export-ok"), "w").close()
        shutil.rmtree(work)

    def add_commit(self, message="a later commit"):
        """A new commit on `main` of demo.git, so a scenario can show a fetch brings only the new one. Returns the new head."""
        work = os.path.join(self.root, "work2")
        self._git("clone", "-q", os.path.join(self.root, "demo.git"), work)
        with open(os.path.join(work, "later-%d.txt" % int(time.time() * 1000)), "w") as f:
            f.write(message + "\n")
        self._git("add", ".", cwd=work)
        self._git("commit", "-q", "-m", message, cwd=work)
        self._git("push", "-q", "origin", "main", cwd=work)
        head = self._git("rev-parse", "HEAD", cwd=work).strip()
        shutil.rmtree(work)
        self.demo_head = head
        return head

    def respond(self, method, path, query, headers, body):
        if "service=git-receive-pack" in query or path.endswith("/git-receive-pack"):
            return 403, {"Content-Type": "text/plain"}, b"push is not allowed on the fake Git host\n"
        m = re.match(r"^/([A-Za-z0-9._-]+\.git)/", path)
        if not m or not os.path.isdir(os.path.join(self.root, m.group(1))):
            return 404, {"Content-Type": "text/plain"}, b"repository not found\n"
        env = {"PATH": os.environ.get("PATH", "/usr/bin:/bin"), "GIT_PROJECT_ROOT": self.root, "GIT_HTTP_EXPORT_ALL": "1", "PATH_INFO": path, "QUERY_STRING": query,
               "REQUEST_METHOD": method, "CONTENT_TYPE": headers.get("content-type", ""), "CONTENT_LENGTH": str(len(body)), "REMOTE_ADDR": "127.0.0.1",
               "GIT_CONFIG_GLOBAL": "/dev/null", "GIT_CONFIG_SYSTEM": "/dev/null"}
        if headers.get("content-encoding"):
            env["HTTP_CONTENT_ENCODING"] = headers["content-encoding"]
        if headers.get("git-protocol"):
            env["GIT_PROTOCOL"] = headers["git-protocol"]
        p = subprocess.run(["git", "http-backend"], input=body, env=env, capture_output=True, timeout=60)
        head, _, payload = p.stdout.partition(b"\r\n\r\n")
        status, hdrs = 200, {}
        for line in head.decode("latin1").split("\r\n"):
            k, _, v = line.partition(":")
            if k.lower() == "status":
                status = int(v.strip().split()[0])
            elif k:
                hdrs[k.strip()] = v.strip()
        return status, hdrs, payload


# ------------------------------------------------------------------------------------------------------------------ the profile

FAKES = {"model": ModelServer, "web": WebHost, "git": GitHost, "registry": RegistryServer, "matrix": MatrixHome}


class NetProfile:
    """The set of fakes one run needs. `netdev_option()` goes into the guest's `-netdev user,...` so each fake has its own address in the guest."""

    def __init__(self, names, base_port=0):
        """base_port 0: free ports. Otherwise each fake gets base_port + its place in the sorted fake names, so a guest booted with the forwards can be
        attached to again by a later run (the forward points at a fixed host port)."""
        self.base_port = base_port
        bad = [n for n in names if n not in FAKES]
        if bad:
            raise ValueError("unknown fake(s) %s; known: %s" % (", ".join(bad), ", ".join(sorted(FAKES))))
        self.names = list(dict.fromkeys(names))
        self.fakes = {}

    def start(self):
        for n in self.names:
            if n not in self.fakes:
                self.fakes[n] = FAKES[n](port=(self.base_port + sorted(FAKES).index(n)) if self.base_port else 0).start()
        return self

    def stop(self):
        for f in self.fakes.values():
            f.stop()
        self.fakes = {}

    def __enter__(self):
        return self.start()

    def __exit__(self, *a):
        self.stop()

    def __getitem__(self, name):
        return self.fakes[name]

    def __contains__(self, name):
        return name in self.fakes

    def guest_url(self, name):
        """The address a scenario gives the guest: slirp's alias of the host loopback, 10.0.2.2, and the fake's FIXED host port (base_port).
        Found in the first real run: QEMU's `guestfwd` keeps ONE chardev connection per forward, so the second connection of a guest program hangs
        (a model provider test then blocked the core and the UI program ended); the alias opens a fresh host connection every time."""
        return self.alias_url(name)

    def alias_url(self, name):
        return "http://10.0.2.2:%d" % self.fakes[name].port

    def forward_url(self, name):
        """The guestfwd address (10.0.2.10N:PORT). Only reachable when the guest was booted with netdev_option(); one connection at a time (see guest_url)."""
        return "http://%s:%d" % (GUEST_ADDR[name], GUEST_PORT[name])

    def netdev_option(self):
        return "".join(",guestfwd=tcp:%s:%d-tcp:127.0.0.1:%d" % (GUEST_ADDR[n], GUEST_PORT[n], self.fakes[n].port) for n in self.names)

    def clear(self):
        for f in self.fakes.values():
            f.clear()

    def dump(self, folder):
        os.makedirs(folder, exist_ok=True)
        for n, f in self.fakes.items():
            f.dump(os.path.join(folder, "fake-%s-requests.json" % n))


def names_from_header(text):
    """`net: model web git` (a scenario header) -> ['model', 'web', 'git']; an unknown name is an error (ValueError), never ignored."""
    names = [w for w in re.split(r"[\s,]+", text.strip()) if w]
    NetProfile(names)
    return names


if __name__ == "__main__":  # `python3 netfakes.py model web` serves them until Ctrl-C, for looking at by hand
    import sys
    with NetProfile(sys.argv[1:] or ["model", "web"]) as p:
        for n in p.names:
            print("%-9s http://127.0.0.1:%d   guest: %s (or %s)" % (n, p[n].port, p.guest_url(n), p.alias_url(n)))
        try:
            while True:
                time.sleep(1)
        except KeyboardInterrupt:
            pass
