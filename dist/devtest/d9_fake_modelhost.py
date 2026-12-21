#!/usr/bin/env python3
"""Fake model servers for a real-device run of Settings, Model host (F-MODELHOST-02 and -03; lane dev9, 2026-12-16).

Run it on a computer in the same /24 as the device (standard library only):

  d9_fake_modelhost.py ADDRESS            e.g. 192.0.2.103

One listener per behaviour, each on its own port of ADDRESS (the address itself, so a local server on 127.0.0.1 of the same ports is not touched):

  11434  a good OpenAI-compatible server: /v1/models lists two models, /v1/chat/completions streams a short answer
  8080   a web server that is not a model server (plain HTML for every path)
  1234   a server that wants a key: 401 for every path
  8000   /v1/models answers 200 with text that is not JSON (malformed)
  8091   /v1/models answers with a JSON list far over the size the Test reads (too large)
  8092   accepts the connection and never answers (timeout)
  8093   /v1/models is good but the chat answer is a 500 (chat failed)

Prints one line per request so the run shows what the device asked. Stop with Ctrl+C.
"""
import http.server
import json
import socketserver
import sys
import threading
import time

ADDR = sys.argv[1] if len(sys.argv) > 1 else "0.0.0.0"
MODELS = {"object": "list", "data": [{"id": "fake-chat-small", "object": "model"}, {"id": "fake-chat-large", "object": "model"}]}


def make(port, mode):
    class H(http.server.BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.0"

        def log_message(self, fmt, *a):
            print("%s:%d %s %s" % (self.client_address[0], port, self.command, self.path), flush=True)

        def send(self, code, body, ctype="application/json"):
            b = body if isinstance(body, bytes) else body.encode()
            self.send_response(code)
            self.send_header("Content-Type", ctype)
            self.send_header("Content-Length", str(len(b)))
            self.end_headers()
            self.wfile.write(b)

        def do_GET(self):
            if mode == "web":
                return self.send(200, "<html><title>My web server</title><body>hello</body></html>", "text/html")
            if mode == "401":
                return self.send(401, json.dumps({"error": {"message": "invalid api key"}}))
            if mode == "malformed":
                return self.send(200, "{this is not json", "application/json")
            if mode == "large":
                big = {"object": "list", "data": [{"id": "m%06d" % i, "object": "model"} for i in range(400000)]}
                return self.send(200, json.dumps(big))
            if mode == "timeout":
                time.sleep(120)
                return
            if self.path.rstrip("/").endswith("/v1/models") or self.path.rstrip("/").endswith("/api/tags"):
                return self.send(200, json.dumps(MODELS))
            return self.send(404, "{}")

        def do_POST(self):
            n = int(self.headers.get("Content-Length") or 0)
            self.rfile.read(n)
            if mode == "chatfail":
                return self.send(500, json.dumps({"error": {"message": "model failed to load"}}))
            if mode != "good":
                return self.send(404, "{}")
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream")
            self.end_headers()
            for i, w in enumerate(["Hello", " from", " the", " fake", " model", " server", "."]):
                chunk = {"id": "c1", "object": "chat.completion.chunk", "choices": [{"index": 0, "delta": {"content": w}}]}
                self.wfile.write(("data: %s\n\n" % json.dumps(chunk)).encode())
                self.wfile.flush()
                time.sleep(0.08)
            self.wfile.write(b"data: [DONE]\n\n")

    return H


class Srv(socketserver.ThreadingMixIn, http.server.HTTPServer):
    daemon_threads = True
    allow_reuse_address = True


def main():
    plan = [(11434, "good"), (8080, "web"), (1234, "401"), (8000, "malformed"), (8091, "large"), (8092, "timeout"), (8093, "chatfail")]
    for port, mode in plan:
        srv = Srv((ADDR, port), make(port, mode))
        threading.Thread(target=srv.serve_forever, daemon=True).start()
        print("listening on %s:%d (%s)" % (ADDR, port, mode), flush=True)
    # port 8093 is "chatfail": its /v1/models is the good list (the GET branch above answers it)
    while True:
        time.sleep(3600)


if __name__ == "__main__":
    main()
