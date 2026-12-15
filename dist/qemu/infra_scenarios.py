#!/usr/bin/env python3
"""Scenarios of the autotest infrastructure (F-QA-19 net fakes, F-QA-20 seeds, F-QA-21 cluster stub), run by infra_harness.py through core_scenarios' harness
in the real lean image in QEMU. They need things a clean guest cannot show: a model server, a Git host, a registry, a web host with /metrics, seeded data."""
import json
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import core_scenarios as C  # noqa: E402

NET = None    # the run's netfakes.NetProfile (set by infra_harness)
STUB = None   # the run's cluster.StubKubeApi, or None
INFRA = []    # (id, rows, needs)
CANDIDATES = {}   # scenario id -> text of a bug found but not yet in KNOWN-ISSUES.md; infra_harness copies it to core_scenarios.KNOWN when it runs (a KI number is the lead's to give)


def infra(sid, rows=(), needs=(), known=None):
    """Like core_scenarios.scenario, plus: the fakes' request logs are cleared before and written after the scenario."""
    def deco(fn):
        def run(c):
            if NET:
                NET.clear()
            try:
                return fn(c)
            finally:
                if NET:
                    NET.dump(os.path.join(c.out, "fakes-" + sid))
        run.__name__ = fn.__name__
        INFRA.append((sid, list(rows), list(needs)))
        if known:
            CANDIDATES[sid] = known
        C.scenario(sid, rows)(run)
        return fn
    return deco


@infra("net_fakes_reach_the_guest", ["F-QA-19"], needs=["model", "web", "git", "registry", "matrix"])
def sc_net(c):
    out = []
    for name, path in (("model", "/v1/models"), ("web", "/healthz"), ("registry", "/v2/"), ("matrix", "/_matrix/client/versions"), ("git", "/demo.git/info/refs?service=git-upload-pack")):
        base = NET.guest_url(name)
        rc, body = c.dev.sh("wget -q -T 10 -O - '%s%s' 2>&1 | head -c 300" % (base, path))
        out.append("%s %s rc=%s %s" % (name, base, rc, body[:60].replace("\n", " ")))
        assert rc == 0 and body.strip(), "the guest cannot reach the %s fake at %s: %s" % (name, base, body[:200])
        assert NET[name].saw("GET", "."), "the %s fake recorded nothing" % name
    return " | ".join(out)[:600]


sys.path.insert(0, os.path.join(HERE, "..", "autotest"))
import seeds  # noqa: E402
import time  # noqa: E402


def seed(c, header):
    """Apply a `seed:` header line to the guest through the paired developer client (dist/autotest/seeds.py)."""
    urls = {n: NET.guest_url(n) for n in NET.names} if NET else {}
    return seeds.apply(seeds.plan(seeds.parse_header(header), urls, home="/home/%s" % C.ADMIN), c.dev, c.out)


def tap_button(c, label, nth=0):
    """Press the nth button whose label is exactly `label` by tapping its centre (a plain `click` refuses when two buttons match, e.g. `Test` and `Test chat`)."""
    st = C.screen_app(c)[1]
    hits = [b for b in C.buttons_of(st) if b[4] == label]
    assert len(hits) > nth, "no button %r on the screen (buttons: %s)" % (label, [b[4] for b in C.buttons_of(st)][:40])
    x, y, w, h, _ = hits[nth]
    rc, out = c.dev.run("input", "tap", str(x + w // 2), str(y + h // 2))
    assert rc == 0, "tap on %r failed: %s" % (label, out)


def tap_text(c, text):
    """Tap the text row that starts with `text` (a list row that is not a button); the row is found in `dev state` by its coordinates."""
    st = C.screen_app(c)[1]
    for ln in st.split("\n"):
        m = re.match(r"^\s+(\d+),(\d+)\s+(?:\d+x\d+\s+)?(.*)$", ln)
        if m and m.group(3).startswith(text):
            rc, out = c.dev.run("input", "tap", str(int(m.group(1)) + 30), str(int(m.group(2)) + 5))
            assert rc == 0, out
            return
    raise AssertionError("no text row %r on the screen" % text)


def wait_words(c, needle, seconds=40):
    """Poll `dev state` until a text row contains `needle`; returns the rows. Raises with the last rows when it never shows."""
    end, rows = time.time() + seconds, []
    while time.time() < end:
        rows = C.screen_words(C.screen_app(c)[1])
        if any(needle in r for r in rows):
            return rows
        time.sleep(2)
    raise AssertionError("%r never appeared on the screen within %d s; rows: %s" % (needle, seconds, [r for r in rows if len(r) > 3][:25]))


def ui_alive(c):
    rc, out = c.dev.run("state", timeout=30)
    return rc == 0 and out.startswith("app:")


@infra("model_provider_test_and_chat_against_a_fake_model_server", ["F-MODELPICK-02", "F-ROUTER-04"], needs=["model"])
def sc_model(c):
    """A provider that points at a model server on another machine: Settings, Models, `Test` asks it for its models, the chat model is chosen, `Test chat` sends one real chat request."""
    done = seed(c, "provider:fakeai")
    w = C.settings_open(c, "model", "Models")
    assert any("fakeai" in x and "OpenAI-compatible" in x for x in w), "the provider is not on the Models page: %s" % [x for x in w if "fake" in x]
    tap_button(c, "Test")
    rows = wait_words(c, "model(s) available")
    line = [r for r in rows if "model(s) available" in r][0]
    assert "fakeai: connected" in line and "2 model(s) available" in line, line
    reqs = NET["model"].requests()
    models = [r for r in reqs if r["method"] == "GET" and r["path"] == "/v1/models"]
    assert models, "the model server never saw GET /v1/models: %s" % [(r["method"], r["path"]) for r in reqs]
    assert models[0]["headers"].get("authorization") == "<present>", "the key was not sent as a bearer token: %s" % models[0]["headers"]
    assert not any("seed-key" in json.dumps(r) for r in reqs), "the key leaked into the recorded request"
    rc, out = c.dev.run("config", "set", "model.chat", "fakeai/fake-large")
    assert rc == 0, out
    rows = wait_words(c, "Chat model: fakeai/fake-large", 20)
    NET["model"].clear()
    tap_button(c, "Test chat")
    rows = wait_words(c, "The fake model says hello", 60)
    chats = [r for r in NET["model"].requests() if r["method"] == "POST" and r["path"] == "/v1/chat/completions"]
    assert chats, "no chat request reached the model server: %s" % [(r["method"], r["path"]) for r in NET["model"].requests()]
    body = json.loads(chats[0]["body"])
    assert body.get("model") == "fake-large", "the chat request names %r, not the chosen model" % body.get("model")
    assert body.get("messages"), "the chat request carries no messages"
    assert ui_alive(c), "the screen is gone after the chat test"
    return "seed %s; Test: %s; chat model fakeai/fake-large chosen; Test chat sent POST /v1/chat/completions model=%s (%d message(s)) and the screen shows the fake's answer" % (done, line.strip(), body["model"], len(body["messages"]))


@infra("git_clone_and_fetch_against_a_fake_git_host", ["F-GIT-05"], needs=["git"])
def sc_git(c):
    """The image's own Git, as the restricted account, clones a repository over Git smart HTTP from a host that is not this machine, then fetches a later commit; the host records both."""
    g = NET["git"]
    url = NET.guest_url("git") + "/demo.git"
    dest = "/tmp/iyakki-dev/fakeclone"   # the guest shell (nobody) writes only here
    out = c.shell_ok("rm -rf %s; GIT_TERMINAL_PROMPT=0 git clone -q %s %s 2>&1; echo rc=$?; cd %s && git log --oneline | wc -l && ls" % (dest, url, dest, dest))
    assert "rc=0" in out, "git clone failed: %s" % out[:300]
    lines = out.split("\n")
    assert "2" in lines, "the clone does not hold the two commits: %s" % out
    assert "README.md" in lines and "notes.txt" in lines, "files of the repository are missing: %s" % lines
    assert g.saw("GET", r"/demo\.git/info/refs$") and g.saw("POST", r"/demo\.git/git-upload-pack$"), "the host did not see a smart-HTTP clone: %s" % [(r["method"], r["path"]) for r in g.requests()]
    before = len(g.requests())
    head = g.add_commit("a later commit")
    out = c.shell_ok("cd %s && GIT_TERMINAL_PROMPT=0 git fetch -q origin 2>&1; echo rc=$?; git rev-parse origin/main; git log --oneline origin/main | wc -l" % dest)
    assert "rc=0" in out and head in out, "fetch did not bring the new head %s: %s" % (head, out)
    assert out.strip().split("\n")[-1] == "3", "origin/main should now hold three commits: %s" % out
    assert len(g.requests()) > before and g.saw("POST", r"git-upload-pack$"), "the host saw no fetch"
    rc, push = c.dev.sh("cd %s && echo x > pushed.txt && git add pushed.txt && git -c user.name=x -c user.email=x@x commit -q -m p && GIT_TERMINAL_PROMPT=0 git push origin main 2>&1 | tail -3" % dest)
    assert "403" in push or "not allowed" in push or "denied" in push.lower() or "unable to access" in push.lower(), "a push to the read-only fake host should be refused: %s" % push
    assert not g.saw("POST", r"git-receive-pack$"), "the push reached receive-pack"
    c.dev.sh("rm -rf %s" % dest)
    return "clone of %s over smart HTTP: 2 commits and 2 files; the host saw GET info/refs and POST git-upload-pack; after one new commit on the host a fetch brought %s (3 commits); a push is refused (%s)" % (url, head[:8], push.strip().replace("\n", " ")[:90])


@infra("seeded_dashboard_opens_in_the_dash_tile", ["F-DASH-08"], needs=[])
def sc_dash(c):
    """A dashboard made as a file in the account's Dashboards folder is found and drawn by the DASH tile of the real image."""
    done = seed(c, "dashboard:seed-board")
    rc, out = c.dev.run("files", "ls", "Dashboards")
    assert "seed-board.json" in out, "the seed file is not in the Dashboards folder: %s" % out
    app, st = C.open_tile(c, "DASH")
    assert app == "Dashboards", "the DASH tile did not open (app %r)" % app
    rows = wait_words(c, "Seeded board", 30)
    assert any("2 panel(s) · seed-board" in r for r in rows), "the list does not show the seeded board with its two panels: %s" % [r for r in rows if len(r) > 3][:30]
    tap_text(c, "Seeded board")
    rows = wait_words(c, "Seed panel one", 30)
    assert any("Seed panel two" in r for r in rows), "the second panel is not drawn: %s" % [r for r in rows if len(r) > 3][:30]
    assert ui_alive(c)
    c.dev.run("files", "rm", "Dashboards/seed-board.json")
    c.dev.run("input", "click", "home")
    return "seed %s: the DASH tile lists 'Seeded board' (2 panels) and, opened, draws both panels by title" % done


@infra("seeded_flow_runs_and_calls_the_fake_web_host", ["F-FLOW-28"], needs=["web"])
def sc_flow(c):
    """A flow made as a file runs when Run is pressed: its HTTP node calls the web host (which records it) and the Flows tile shows a finished run."""
    done = seed(c, "flow:seed-flow")
    app, st = C.open_tile(c, "FLOWS")
    assert app == "FLOWS", "the FLOWS tile did not open (app %r)" % app
    rows = wait_words(c, "Seeded flow", 30)
    NET["web"].clear()
    rc, out = c.dev.run("input", "click", "Seeded flow")
    assert rc == 0, out
    wait_words(c, "Run (r)", 20)
    rc, out = c.dev.run("input", "click", "Run (r)")
    assert rc == 0, out
    end = time.time() + 60
    while time.time() < end and not NET["web"].saw("GET", r"^/healthz$"):
        time.sleep(2)
    assert NET["web"].saw("GET", r"^/healthz$"), "the flow's HTTP node never called the web host; screen: %s" % [r for r in C.screen_words(C.screen_app(c)[1]) if len(r) > 3][:25]
    rows = wait_words(c, "took", 40)
    run_line = [r for r in rows if "Seeded flow v" in r and "took" in r][0]
    bad = [r for r in rows if r.startswith("Run failed")]
    assert not bad, "the run failed: %s" % bad
    assert any(r.strip() in ("succeeded", "done", "finished", "ok") for r in rows), "the run is not shown as succeeded: %s" % [r for r in rows if len(r) > 2][:25]
    assert ui_alive(c)
    return "seed %s: Run on the seeded flow made GET /healthz on the fake web host; the tile shows the run: %s" % (done, run_line.strip())


@infra("seeded_ide_workspace_is_a_git_repository_with_a_board", ["F-IDE-02"], needs=[])
def sc_ide(c):
    """The seeded workspace is a real Git repository (two commits) with a FEATURES.md board of three rows, in the account's Documents folder, ready for the AI IDE."""
    done = seed(c, "ide-workspace:seed-ws")
    rc, out = c.dev.run("files", "ls", "Workspaces/seed-ws")
    names = [n for _, n in C.parse_files_ls(out)[1]]
    assert "README.md" in names and "FEATURES.md" in names and ".git/" in names, "the workspace folder lacks files: %s" % names
    rc, out = c.dev.run("files", "ls", "Workspaces/seed-ws/.git")
    git_names = [n for _, n in C.parse_files_ls(out)[1]]
    assert "objects/" in git_names and "refs/" in git_names and "HEAD" in git_names, ".git is not a repository folder: %s" % git_names
    local = os.path.join(c.out, "seed-ws-FEATURES.md")
    rc, out = c.dev.run("files", "pull", "Workspaces/seed-ws/FEATURES.md", local)
    assert rc == 0, out
    text = open(local).read()
    rows = [l for l in text.split("\n") if l.startswith("| F-DEMO-")]
    assert len(rows) == 3 and all(len(l.strip().strip("|").split("|")) == 9 for l in rows), "the board file: %s" % text[:300]
    rc, out = c.dev.run("files", "pull", "Workspaces/seed-ws/.git/HEAD", os.path.join(c.out, "seed-ws-HEAD"))
    assert open(os.path.join(c.out, "seed-ws-HEAD")).read().strip() == "ref: refs/heads/main"
    return "seed %s: Workspaces/seed-ws holds README.md, FEATURES.md (3 rows of 9 columns) and a .git folder on branch main, read back through the files scope" % done


def model_host_page(c, nick, address, button, seconds=40, expect=None):
    """Settings, Model host: fill the details form, press `button`, wait for the page to say `expect` (a word of the answer). Returns the answer lines of the page."""
    C.settings_open(c, "model host", "Model host")
    rc, out = c.dev.run("input", "click", "Edit details")
    assert rc == 0, out
    time.sleep(1.5)
    C.fill_field(c, "Nickname", nick)
    C.fill_field(c, "Address", address)
    C.click_dialog(c, "Save")
    time.sleep(2)
    tap_button(c, button)
    rows = wait_words(c, expect or "Reachable", seconds)
    return [r for r in rows if len(r) > 25 and ("Reachable" in r or "refused" in r.lower() or "401" in r or "not " in r.lower() or "Added" in r or "answer" in r.lower())]


@infra("model_host_test_says_plainly_why_a_host_is_refused", ["F-MODELHOST-02"], needs=["model", "web"])
def sc_modelhost_errors(c):
    """The same Test against a server that answers 401, and against a web server that is not a model server: each failure has its own plain sentence, and nothing is registered."""
    seen = {}
    NET["model"].fail_next(401, "bad key")
    seen["401"] = " ".join(model_host_page(c, "badkey", "10.0.2.2:%d" % NET["model"].port, "Test", expect="401"))
    seen["not-openai"] = " ".join(model_host_page(c, "webhost", "10.0.2.2:%d" % NET["web"].port, "Test", expect="OpenAI"))
    rc, cfg = c.dev.run("config", "list")
    assert "mac-badkey" not in cfg and "mac-webhost" not in cfg, "a refused host was registered anyway"
    assert "401" in seen["401"] and ("key" in seen["401"].lower()), seen["401"]
    assert "OpenAI" in seen["not-openai"], seen["not-openai"]
    return "401 -> %s | web server -> %s | no provider registered for either" % (seen["401"][:140], seen["not-openai"][:140])


@infra("model_host_test_adds_a_reachable_host_after_a_streamed_chat", ["F-MODELHOST-02"], needs=["model"])
def sc_modelhost(c):
    """Settings, Models, Model host: the typed address is a server on another machine; `Test and add to Models` lists its models, runs a tiny streamed chat and registers the provider."""
    port = NET["model"].port
    NET["model"].clear()
    lines = model_host_page(c, "fakehost", "10.0.2.2:%d" % port, "Test and add to Models", expect="Added to Models as mac-fakehost")
    text = " ".join(lines)
    assert "2 model(s) listed" in text and "fake-small answered" in text and "tokens" in text, text[:300]
    reqs = NET["model"].requests()
    assert [r["path"] for r in reqs if r["method"] == "GET"] == ["/v1/models"], [(r["method"], r["path"]) for r in reqs]
    chat = [r for r in reqs if r["method"] == "POST" and r["path"] == "/v1/chat/completions"]
    assert chat, "no chat request: %s" % [(r["method"], r["path"]) for r in reqs]
    body = json.loads(chat[0]["body"])
    assert body["model"] == "fake-small" and body.get("max_tokens", 0) <= 64 and body["messages"][0]["role"] == "user", "the test chat is not the bounded one: %s" % body
    rc, cfg = c.dev.run("config", "list")
    assert re.search(r"^\s+mac-fakehost\s+compat\s+http://10\.0\.2\.2:%d/v1" % port, cfg, re.M), "the provider mac-fakehost is not registered: %s" % cfg[-300:]
    return "Test and add: %s; the server saw GET /v1/models and a bounded POST /v1/chat/completions (model fake-small, max_tokens %s); provider mac-fakehost registered" % (text.strip()[:170], body.get("max_tokens"))


@infra("expect_http_judges_the_guests_web_port", ["F-QA-19", "F-WEB-14"], needs=[])
def sc_expect_http(c):
    """The `expect-http` verb of the autotest runner against the real guest: it used to be skipped on QEMU; now `{http}` is the guest's forwarded web port."""
    import verbs
    import devui

    class T:
        def __init__(self):
            self.checks = []

        def check(self, name, ok, detail=""):
            self.checks.append((name, bool(ok), detail))
            if not ok:
                raise devui.CheckFailed("%s: %s" % (name, detail))

        def note(self, t):
            pass
    verbs.Active.reset("F-QA-19")
    verbs.Active.http_base = "https://127.0.0.1:%d" % C.WEB_PORT
    t = T()
    verbs.v_expect_http(t, "{http}/healthz 200")
    try:
        verbs.v_expect_http(T(), "{http}/this-page-does-not-exist 200")
        raise AssertionError("expect-http passed for a missing page")
    except devui.CheckFailed:
        pass
    verbs.Active.http_base = None
    try:
        verbs.v_expect_http(T(), "{http}/healthz 200")
        raise AssertionError("expect-http without a forwarded port must skip, not pass")
    except devui.Skip:
        pass
    return "{http}/healthz answered 200 from the guest's own web port; a missing page failed the check; with no forwarded port the verb skips"


@infra("provider_that_never_answers_does_not_take_the_screen_down", ["F-MODELPICK-02"], needs=["model"], known="KI-candidate: a stalled model provider ends the UI program")
def sc_stall(c):
    """A model server that accepts the call and never answers must not cost the person their screen: `Test` may take a while, the UI stays up."""
    seed(c, "provider:fakeai")
    w = C.settings_open(c, "model", "Models")
    NET["model"].stall_next(45)
    tap_button(c, "Test")
    time.sleep(30)
    alive = ui_alive(c)
    app = C.screen_app(c)[0] if alive else "(no screen)"
    NET["model"].clear()
    if not alive or app == "Sign in":
        try:
            C.sign_in_by_keys(c.g, c.out)   # put the person back so later scenarios can use the screen; the verdict below does not depend on it
        except AssertionError:
            pass
    assert alive and app == "Settings", "30 s after Test against a stalled provider the screen is %s" % app
    return "the screen stayed up while the provider stalled"


if __name__ == "__main__":
    import infra_harness
    sys.exit(infra_harness.main(sys.argv))
