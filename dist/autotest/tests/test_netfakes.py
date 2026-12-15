"""F-QA-19: the host-side fakes of the autotest `net` profile answer the way the real services do and record what they saw.
Every fake is started on a free loopback port and called with urllib; nothing leaves the machine."""
import gzip
import hashlib
import io
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
import urllib.error
import urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, ".."))
import netfakes as N  # noqa: E402
import verbs  # noqa: E402
import devui  # noqa: E402


def call(url, method="GET", body=None, headers=None):
    data = body if isinstance(body, bytes) or body is None else json.dumps(body).encode()
    req = urllib.request.Request(url, data=data, method=method, headers=headers or {})
    try:
        with urllib.request.urlopen(req, timeout=10) as r:
            return r.status, dict(r.headers), r.read()
    except urllib.error.HTTPError as e:
        return e.code, dict(e.headers), e.read()


class Recording(unittest.TestCase):
    def test_a_fake_records_method_path_query_and_body_and_redacts_the_token(self):
        with N.WebHost() as w:
            call(w.url("/about?x=1"), "POST", b"hello", {"Authorization": "Bearer SECRET-TOKEN", "X-Seen": "yes"})
            r = w.requests()
            self.assertEqual(len(r), 1)
            self.assertEqual((r[0]["method"], r[0]["path"], r[0]["query"], r[0]["body"]), ("POST", "/about", "x=1", "hello"))
            self.assertEqual(r[0]["headers"]["x-seen"], "yes")
            self.assertEqual(r[0]["headers"]["authorization"], "<present>")
            self.assertNotIn("SECRET-TOKEN", json.dumps(r))

    def test_saw_matches_a_regex_on_method_and_path_and_counts(self):
        with N.WebHost() as w:
            call(w.url("/metrics"))
            call(w.url("/metrics"))
            call(w.url("/healthz"))
            self.assertEqual(w.count("GET", r"^/metrics$"), 2)
            self.assertTrue(w.saw("GET", r"health"))
            self.assertFalse(w.saw("POST", r"metrics"))
            w.clear()
            self.assertEqual(w.requests(), [])

    def test_the_body_kept_is_cut_so_a_big_upload_cannot_fill_memory(self):
        with N.WebHost() as w:
            call(w.url("/up"), "POST", b"x" * 100000)
            self.assertLessEqual(len(w.requests()[0]["body"]), N.BODY_KEEP)

    def test_a_scripted_failure_is_answered_once_then_the_normal_answer_returns(self):
        with N.ModelServer() as m:
            m.fail_next(503, "overloaded")
            self.assertEqual(call(m.url("/v1/models"))[0], 503)
            self.assertEqual(call(m.url("/v1/models"))[0], 200)


class Stall(unittest.TestCase):
    def test_a_stalled_request_is_recorded_at_once_and_answered_late_only_once(self):
        import time
        with N.WebHost() as w:
            w.stall_next(1.2)
            t0 = time.time()
            call(w.url("/healthz"))
            self.assertGreaterEqual(time.time() - t0, 1.1)
            t1 = time.time()
            call(w.url("/healthz"))
            self.assertLess(time.time() - t1, 1.0)
            self.assertEqual(len(w.requests()), 2)


class Model(unittest.TestCase):
    def test_models_list_in_the_openai_shape_and_the_ollama_shape(self):
        with N.ModelServer(models=["fake-small", "fake-large"]) as m:
            st, _, b = call(m.url("/v1/models"))
            j = json.loads(b)
            self.assertEqual((st, j["object"], [x["id"] for x in j["data"]]), (200, "list", ["fake-small", "fake-large"]))
            tags = json.loads(call(m.url("/api/tags"))[2])
            self.assertEqual([x["name"] for x in tags["models"]], ["fake-small", "fake-large"])

    def test_chat_completion_answers_the_script_in_order_and_records_the_prompt(self):
        with N.ModelServer(answers=["one", "two"]) as m:
            req = {"model": "fake-small", "messages": [{"role": "user", "content": "Say hi"}]}
            a = json.loads(call(m.url("/v1/chat/completions"), "POST", req, {"Content-Type": "application/json"})[2])
            b = json.loads(call(m.url("/v1/chat/completions"), "POST", req)[2])
            c = json.loads(call(m.url("/v1/chat/completions"), "POST", req)[2])
            self.assertEqual([x["choices"][0]["message"]["content"] for x in (a, b, c)], ["one", "two", "one"], "the script cycles")
            self.assertEqual(a["model"], "fake-small")
            self.assertEqual(a["choices"][0]["finish_reason"], "stop")
            self.assertEqual(m.prompts()[0]["messages"][0]["content"], "Say hi")
            self.assertEqual(len(m.prompts()), 3)

    def test_streaming_gives_server_sent_events_that_end_with_done(self):
        with N.ModelServer(answers=["alpha beta"]) as m:
            st, h, b = call(m.url("/v1/chat/completions"), "POST", {"model": "x", "stream": True, "messages": []})
            self.assertEqual(st, 200)
            self.assertIn("text/event-stream", h["Content-Type"])
            lines = [l for l in b.decode().split("\n") if l.startswith("data: ")]
            self.assertEqual(lines[-1], "data: [DONE]")
            text = "".join(json.loads(l[6:])["choices"][0]["delta"].get("content", "") for l in lines[:-1])
            self.assertEqual(text, "alpha beta")

    def test_embeddings_are_deterministic_and_one_per_input(self):
        with N.ModelServer() as m:
            e = json.loads(call(m.url("/v1/embeddings"), "POST", {"model": "e", "input": ["a", "b", "a"]})[2])
            vs = [d["embedding"] for d in e["data"]]
            self.assertEqual(len(vs), 3)
            self.assertEqual(vs[0], vs[2])
            self.assertNotEqual(vs[0], vs[1])
            self.assertEqual(len(vs[0]), N.EMBED_DIM)

    def test_a_bad_json_body_is_a_400_not_a_crash(self):
        with N.ModelServer() as m:
            self.assertEqual(call(m.url("/v1/chat/completions"), "POST", b"{not json")[0], 400)
            self.assertEqual(call(m.url("/v1/nothing"))[0], 404)


class Registry(unittest.TestCase):
    def test_v2_ping_tags_manifest_and_blob_are_consistent(self):
        with N.RegistryServer() as r:
            st, h, _ = call(r.url("/v2/"))
            self.assertEqual(st, 200)
            self.assertEqual(h["Docker-Distribution-Api-Version"], "registry/2.0")
            tags = json.loads(call(r.url("/v2/library/hello/tags/list"))[2])
            self.assertEqual((tags["name"], tags["tags"]), ("library/hello", ["latest"]))
            st, h, mb = call(r.url("/v2/library/hello/manifests/latest"), headers={"Accept": "application/vnd.oci.image.manifest.v1+json"})
            self.assertEqual(st, 200)
            self.assertEqual(h["Docker-Content-Digest"], "sha256:" + hashlib.sha256(mb).hexdigest())
            man = json.loads(mb)
            for d in [man["config"]] + man["layers"]:
                st, _, blob = call(r.url("/v2/library/hello/blobs/" + d["digest"]))
                self.assertEqual(st, 200)
                self.assertEqual(len(blob), d["size"])
                self.assertEqual("sha256:" + hashlib.sha256(blob).hexdigest(), d["digest"])
            layer = call(r.url("/v2/library/hello/blobs/" + man["layers"][0]["digest"]))[2]
            names = __import__("tarfile").open(fileobj=io.BytesIO(gzip.decompress(layer))).getnames()
            self.assertIn("hello.txt", names)

    def test_an_unknown_image_is_the_registry_error_json_with_404(self):
        with N.RegistryServer() as r:
            st, _, b = call(r.url("/v2/nope/manifests/latest"))
            self.assertEqual(st, 404)
            self.assertEqual(json.loads(b)["errors"][0]["code"], "MANIFEST_UNKNOWN")
            self.assertEqual(json.loads(call(r.url("/v2/nope/blobs/sha256:" + "0" * 64))[2])["errors"][0]["code"], "BLOB_UNKNOWN")

    def test_auth_mode_answers_401_with_a_bearer_challenge_until_a_token_is_sent(self):
        with N.RegistryServer(require_auth=True) as r:
            st, h, _ = call(r.url("/v2/"))
            self.assertEqual(st, 401)
            self.assertIn("Bearer", h["Www-Authenticate"])
            self.assertEqual(call(r.url("/v2/"), headers={"Authorization": "Bearer t"})[0], 200)


class Web(unittest.TestCase):
    def test_metrics_page_is_prometheus_text_and_counts_its_own_scrapes(self):
        with N.WebHost() as w:
            a = call(w.url("/metrics"))[2].decode()
            b = call(w.url("/metrics"))[2].decode()
            self.assertIn("# TYPE fake_requests_total counter", a)
            self.assertIn("fake_up 1", a)
            self.assertIn("fake_requests_total 1", a)
            self.assertIn("fake_requests_total 2", b)

    def test_pages_and_missing_page(self):
        with N.WebHost(pages={"/about": "<h1>About the fake</h1>"}) as w:
            self.assertIn(b"About the fake", call(w.url("/about"))[2])
            self.assertEqual(call(w.url("/healthz"))[2], b"ok\n")
            self.assertEqual(call(w.url("/missing"))[0], 404)


class Matrix(unittest.TestCase):
    def test_versions_login_whoami_createroom_send_and_sync(self):
        with N.MatrixHome() as m:
            self.assertIn("v1.6", json.loads(call(m.url("/_matrix/client/versions"))[2])["versions"])
            self.assertEqual(json.loads(call(m.url("/.well-known/matrix/client"))[2])["m.homeserver"]["base_url"], m.base())
            login = json.loads(call(m.url("/_matrix/client/v3/login"), "POST", {"type": "m.login.password", "identifier": {"type": "m.id.user", "user": "bot"}, "password": "pw"})[2])
            self.assertTrue(login["access_token"])
            self.assertEqual(login["user_id"], "@bot:fake.test")
            H = {"Authorization": "Bearer " + login["access_token"]}
            self.assertEqual(json.loads(call(m.url("/_matrix/client/v3/account/whoami"), headers=H)[2])["user_id"], "@bot:fake.test")
            room = json.loads(call(m.url("/_matrix/client/v3/createRoom"), "POST", {"name": "ops"}, H)[2])["room_id"]
            ev = json.loads(call(m.url("/_matrix/client/v3/rooms/%s/send/m.room.message/t1" % room), "PUT", {"msgtype": "m.text", "body": "hello room"}, H)[2])
            self.assertTrue(ev["event_id"].startswith("$"))
            self.assertEqual([x["body"] for x in m.messages()], ["hello room"])
            sync = json.loads(call(m.url("/_matrix/client/v3/sync"), headers=H)[2])
            self.assertIn(room, sync["rooms"]["join"])

    def test_a_call_without_a_token_is_m_missing_token(self):
        with N.MatrixHome() as m:
            st, _, b = call(m.url("/_matrix/client/v3/account/whoami"))
            self.assertEqual((st, json.loads(b)["errcode"]), (401, "M_MISSING_TOKEN"))


@unittest.skipUnless(shutil.which("git"), "no git on this host")
class Git(unittest.TestCase):
    def test_smart_http_advertises_refs_and_a_real_clone_through_it_works(self):
        with N.GitHost() as g, tempfile.TemporaryDirectory() as td:
            st, h, b = call(g.url("/demo.git/info/refs?service=git-upload-pack"))
            self.assertEqual(st, 200)
            self.assertIn("git-upload-pack", h["Content-Type"])
            self.assertIn(b"refs/heads/main", b)
            dest = os.path.join(td, "c")
            r = subprocess.run(["git", "clone", "-q", g.url("/demo.git"), dest], capture_output=True, text=True, env=dict(os.environ, GIT_TERMINAL_PROMPT="0"))
            self.assertEqual(r.returncode, 0, r.stderr)
            self.assertTrue(os.path.isfile(os.path.join(dest, "README.md")))
            log = subprocess.run(["git", "-C", dest, "log", "--oneline"], capture_output=True, text=True).stdout.strip().split("\n")
            self.assertEqual(len(log), 2)
            self.assertTrue(g.saw("POST", r"git-upload-pack$"), "the host saw the fetch")
            self.assertTrue(g.saw("GET", r"info/refs"))

    def test_an_unknown_repository_is_404_and_a_push_is_refused(self):
        with N.GitHost() as g:
            self.assertEqual(call(g.url("/nope.git/info/refs?service=git-upload-pack"))[0], 404)
            self.assertIn(call(g.url("/demo.git/info/refs?service=git-receive-pack"))[0], (403, 404))


class Profile(unittest.TestCase):
    def test_the_guest_url_is_the_host_alias_with_the_fixed_port_and_the_guestfwd_forms_stay_available(self):
        with N.NetProfile(["model", "web", "registry"], base_port=38500) as p:
            self.assertEqual(p.guest_url("model"), "http://10.0.2.2:%d" % p["model"].port)
            self.assertEqual(p.guest_url("web"), "http://10.0.2.2:%d" % p["web"].port)
            self.assertEqual(p.forward_url("model"), "http://10.0.2.101:8001")
            self.assertEqual(p.forward_url("web"), "http://10.0.2.102:8002")
            self.assertEqual(p.forward_url("registry"), "http://10.0.2.104:5000")
            opt = p.netdev_option()
            self.assertEqual(opt.count("guestfwd="), 3)
            self.assertIn("guestfwd=tcp:10.0.2.101:8001-tcp:127.0.0.1:%d" % p["model"].port, opt)
            self.assertTrue(opt.startswith(","))
            self.assertIn("http://10.0.2.2:%d" % p["web"].port, p.alias_url("web"), "10.0.2.2 reaches the host loopback in user networking without any option")

    def test_no_two_fakes_share_a_guest_port_because_qemu_names_the_device_after_it(self):
        ports = list(N.GUEST_PORT.values())
        self.assertEqual(len(ports), len(set(ports)))
        self.assertEqual(set(N.GUEST_PORT), set(N.GUEST_ADDR))

    def test_unknown_fake_names_are_refused_not_ignored(self):
        with self.assertRaises(ValueError):
            N.NetProfile(["model", "nonsense"])

    def test_a_base_port_gives_each_fake_the_same_port_every_time(self):
        base = 38400
        with N.NetProfile(["web", "model"], base_port=base) as p:
            first = (p["web"].port, p["model"].port)
        with N.NetProfile(["model", "web"], base_port=base) as p:
            self.assertEqual((p["web"].port, p["model"].port), first)
        self.assertEqual(first, (base + sorted(N.FAKES).index("web"), base + sorted(N.FAKES).index("model")))

    def test_stop_frees_the_ports(self):
        p = N.NetProfile(["web"]).start()
        port = p["web"].port
        p.stop()
        with self.assertRaises(OSError):
            urllib.request.urlopen("http://127.0.0.1:%d/healthz" % port, timeout=2)


class FakeT:
    def __init__(self):
        self.checks, self.notes = [], []

    def check(self, name, ok, detail=""):
        self.checks.append((name, bool(ok), detail))
        if not ok:
            raise devui.CheckFailed("%s: %s" % (name, detail))

    def note(self, text):
        self.notes.append(text)


class Verbs(unittest.TestCase):
    def setUp(self):
        verbs.Active.reset("F-T-1")

    def test_expect_fake_saw_passes_on_a_recorded_request_and_fails_on_a_missing_one(self):
        with N.NetProfile(["web"]) as p:
            verbs.Active.fakes = p
            call(p["web"].url("/metrics"))
            t = FakeT()
            verbs.v_expect_fake_saw(t, "web GET ^/metrics$")
            self.assertTrue(t.checks[0][1])
            with self.assertRaises(devui.CheckFailed):
                verbs.v_expect_fake_saw(FakeT(), "web POST ^/metrics$")
            verbs.v_expect_fake_saw(t, "web GET ^/metrics$ 1")
            with self.assertRaises(devui.CheckFailed):
                verbs.v_expect_fake_saw(FakeT(), "web GET ^/metrics$ 2")

    def test_expect_fake_saw_without_a_net_profile_is_a_skip_never_a_pass(self):
        verbs.Active.fakes = None
        with self.assertRaises(devui.Skip):
            verbs.v_expect_fake_saw(FakeT(), "web GET /")

    def test_expect_fake_saw_names_an_unknown_fake_as_a_failure(self):
        with N.NetProfile(["web"]) as p:
            verbs.Active.fakes = p
            with self.assertRaises(devui.CheckFailed):
                verbs.v_expect_fake_saw(FakeT(), "model GET /v1/models")

    def test_expect_fake_none_proves_nothing_was_sent(self):
        with N.NetProfile(["web"]) as p:
            verbs.Active.fakes = p
            verbs.v_expect_fake_none(FakeT(), "web")
            call(p["web"].url("/x"))
            with self.assertRaises(devui.CheckFailed):
                verbs.v_expect_fake_none(FakeT(), "web")

    def test_expect_http_is_no_longer_skipped_when_the_runner_hands_over_a_base(self):
        with N.WebHost() as w:
            verbs.Active.http_base = "http://127.0.0.1:%d" % w.port
            t = FakeT()
            verbs.v_expect_http(t, "{http}/healthz 200 ^ok")
            self.assertTrue(t.checks[0][1])
            with self.assertRaises(devui.CheckFailed):
                verbs.v_expect_http(FakeT(), "{http}/missing 200")

    def test_expect_http_without_a_base_is_still_a_skip_and_a_remote_url_is_refused(self):
        verbs.Active.http_base = None
        with self.assertRaises(devui.Skip):
            verbs.v_expect_http(FakeT(), "{http}/x 200")
        with self.assertRaises(devui.CheckFailed):
            verbs.v_expect_http(FakeT(), "http://example.com/ 200")

    def test_expect_http_accepts_the_guests_https_port_on_loopback_without_checking_its_certificate(self):
        import ssl
        import threading
        import http.server
        d = tempfile.mkdtemp()
        key, crt = os.path.join(d, "k.pem"), os.path.join(d, "c.pem")
        if not shutil.which("openssl"):
            self.skipTest("no openssl")
        subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", key, "-out", crt, "-days", "1", "-subj", "/CN=x"], capture_output=True, check=True)

        class H(http.server.BaseHTTPRequestHandler):
            def do_GET(self):
                self.send_response(200)
                self.end_headers()
                self.wfile.write(b"alive")

            def log_message(self, *a):
                pass
        srv = http.server.HTTPServer(("127.0.0.1", 0), H)
        ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        ctx.load_cert_chain(crt, key)
        srv.socket = ctx.wrap_socket(srv.socket, server_side=True)
        threading.Thread(target=srv.serve_forever, daemon=True).start()
        try:
            verbs.Active.http_base = "https://127.0.0.1:%d" % srv.server_address[1]
            t = FakeT()
            verbs.v_expect_http(t, "{http}/healthz 200 alive")
            self.assertTrue(t.checks[0][1])
        finally:
            srv.shutdown()
            shutil.rmtree(d, ignore_errors=True)


if __name__ == "__main__":
    unittest.main()
