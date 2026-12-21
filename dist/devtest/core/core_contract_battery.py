#!/usr/bin/env python3
"""The core contract over developer mode's TLS channel, run end to end against a REAL core: a QEMU guest of the gate image (dist/devtest/core/guest_repl.py).

Rows: F-CORE-10 (the channel), F-CORE-18 (pushed events), F-CORE-19 (hello deprecations, negotiate, compat report on `dev info`), F-CORE-07/08/09 (the parts a
real core can show). Every check is `check_NAME(ctx)` that returns an evidence line or raises AssertionError. `ctx` has: s (the Session), c (corecall.CoreClient),
key(k) (a key to the guest's Developer mode page), P (print). The page must be open on the paired computer (Settings, Developer mode, amd-pc) as in guest_repl.
Nothing here prints a key; the client only reads the scratch guest's own pairing.
"""
import json, re, subprocess, threading, time


def need(cond, msg):
    if not cond:
        raise AssertionError(msg)


def V(major=0, minor=3):
    return {"major": major, "minor": minor}


def sv(kind, value):
    return {"type": kind, "value": value}


class Ctx:
    def __init__(self, s, c, P, client, out):
        self.s, self.c, self.P, self.client, self.out = s, c, P, client, out

    def key(self, k, wait=0.9):
        self.s.dev("input", "key", k); time.sleep(wait)

    def scopes(self):
        st, h = self.c.hello({"contract": V(), "wants": []})
        return h["result"]["scopes"] if st == 200 and h.get("ok") else None


ALL = ["consent:read", "events:read", "flows:approve", "flows:read", "flows:run", "settings:read", "settings:write", "vault:lock", "vault:status", "vault:use"]


def set_scopes(ctx, want):
    """Make the computer hold exactly `want` by pressing j (next scope) and z (switch it) on the page, reading the scope the page names from `dev state`."""
    seen = []
    for _ in range(60):
        have = ctx.scopes()
        if have is None:
            raise AssertionError("hello refused while setting scopes")
        st = ctx.s.dev("state")[1]
        m = re.search(r"z switches the core contract scope (\S+?)\.", st)
        cur = m.group(1) if m else None
        if cur and cur not in seen:
            seen.append(cur)
        if sorted(have) == sorted(want) and len(seen) >= 10:
            return seen
        if cur and ((cur in want) != (cur in have)):
            ctx.key("z", 1.0)
        ctx.key("j", 1.0)
    raise AssertionError("could not reach the scopes %s, have %s" % (want, ctx.scopes()))


def check_off_by_default_and_switch(ctx):
    c = ctx.c
    ctx.key("K", 1.5)  # off
    a = c.hello({"contract": V(), "wants": []}); b = c.call("settings", "get", {"key": "time.zone"})
    need(a[0] == 403 and "switched off" in json.dumps(a[1]) and b[0] == 403, "contract off did not refuse: %s %s" % (a, b))
    ctx.key("K", 1.5)  # on
    st, h = c.hello({"contract": V(), "wants": []})
    need(st == 200 and h["ok"], "hello after switching on: %s" % ((st, h),))
    return "switch K off: hello and call answer 403 'the core contract is switched off'; K on: hello 200"


def check_new_computer_holds_none_and_local_not_grantable(ctx):
    seen = set_scopes(ctx, [])
    need(ctx.scopes() == [], "scopes not empty after revoking all")
    st, r = ctx.c.call("settings", "get", {"key": "time.zone"})
    need(r["ok"] is False and r["error"]["code"] == "denied", "a computer with no scope was not denied: %s" % (r,))
    need("local" not in seen and len(seen) == 10, "the page offers %s" % seen)
    return "with no scope a call answers denied; the page cycles exactly %d grantable scopes %s, `local` is not among them" % (len(seen), seen)


def check_scopes_enforced(ctx):
    c = ctx.c
    set_scopes(ctx, ["settings:read", "events:read"])
    r_ok = c.call("settings", "get", {"key": "time.zone"})[1]
    r_w = c.call("settings", "set", {"key": "time.ntp_server", "value": sv("text", "ntp.example")})[1]
    r_v = c.call("vault", "status")[1]
    need(r_ok["ok"] and r_w["ok"] is False and r_w["error"]["code"] == "denied" and r_v["ok"] is False and r_v["error"]["code"] == "denied", "scope enforcement: %s %s %s" % (r_ok, r_w, r_v))
    set_scopes(ctx, ALL)
    return "read-only holder: settings.get ok, settings.set and vault.status denied; all ten scopes granted again"


def check_hello_negotiation(ctx):
    c = ctx.c
    res = {}
    for name, v, want in (("newer minor 0.9", V(0, 9), (V(0, 3), "machine")), ("other major 1.0", V(1, 0), (None, "machine")), ("too old 0.0", V(0, 0), (None, "client")), ("same 0.1", V(0, 1), (V(0, 1), None))):
        st, h = c.hello({"contract": v, "wants": ["settings", "chat"]})
        n = h["result"]["negotiated"]
        need((n["version"], n["update"]) == want, "%s: %s" % (name, n))
        res[name] = n["say"] or "agreed"
    hello = h["result"]["hello"]
    need(hello["contract"] == V() and hello["oldest_minor"] == 1 and {d["domain"] for d in hello["domains"]} >= {"settings", "vault", "flows", "consent", "appevents"}, "hello body: %s" % hello)
    dep = hello.get("deprecations") or []
    need(any(d["name"] == "stream.chunk.data_as_numbers" and d["not_before"] for d in dep), "no deprecation in hello: %s" % dep)
    st, r = c.call("settings", "get", {"key": "time.zone"}, contract=V(1, 0))
    need(r["error"]["code"] == "version_mismatch" and "Update this machine" in r["error"]["hint"], "call with another major: %s" % r)
    return "hello 0.3 (from 0.1) lists 5 domains and the deprecation stream.chunk.data_as_numbers; " + "; ".join("%s -> %s" % kv for kv in res.items()) + "; a call that says contract 1.0 answers version_mismatch, hint 'Update this machine.'"


def check_settings_calls(ctx):
    c = ctx.c; z0 = c.call("settings", "get", {"key": "time.ntp_server"})[1]["result"]["value"]
    sch = c.call("settings", "schema")[1]["result"]
    keys = {k["key"]: k for k in sch}
    need(len(sch) >= 8 and all(k["read_scope"] and k["write_scope"] and k["write_risk"] for k in sch), "schema: %s" % list(keys))
    base = c.call("settings", "watch", {"key": "time.ntp_server"})[1]["result"]
    k1 = "idem-%d" % int(time.time())
    a = c.call("settings", "set", {"key": "time.ntp_server", "value": sv("text", "ntp1.example.org"), "idempotency_key": k1})[1]
    b = c.call("settings", "set", {"key": "time.ntp_server", "value": sv("text", "ntp1.example.org"), "idempotency_key": k1})[1]
    need(a["ok"] and b["ok"], "set: %s %s" % (a, b))
    ev = c.call("settings", "watch", {"key": "time.ntp_server", "resume": {"after": base["next"]}})[1]["result"]
    need(len(ev["events"]) == 1, "the same idempotent set twice made %d events" % len(ev["events"]))
    g = c.call("settings", "get", {"key": "time.ntp_server"})[1]["result"]["value"]
    need(g == "ntp1.example.org", "read back %r" % g)
    bad = c.call("settings", "set", {"key": "time.ntp_server", "value": sv("int", 5)})[1]
    big = c.call("settings", "set", {"key": "tool_log_days", "value": sv("int", 99999)})[1]
    unk = c.call("settings", "set", {"key": "no.such", "value": sv("int", 1)})[1]
    need(all(x["ok"] is False and x["error"]["code"] in ("invalid_input", "not_found") for x in (bad, big, unk)), "bad values: %s %s %s" % (bad, big, unk))
    other = c.call("settings", "set", {"key": "time.ntp_server", "value": sv("text", "ntp2.example.org"), "idempotency_key": k1})[1]
    need(other["ok"] is False and other["error"]["code"] == "conflict", "reused key with another value: %s" % other)
    loc = c.call("settings", "set", {"key": "vault.lock_on_admin_logout", "value": sv("bool", True)})[1]
    need(loc["ok"] is False and loc["error"]["code"] in ("denied",), "local-only key written remotely: %s" % loc)
    c.call("settings", "set", {"key": "time.ntp_server", "value": sv("text", z0)})
    return "schema lists %d typed keys with read/write scope and risk; set with an idempotency key twice -> 1 event; read back; wrong type, out of range and unknown key refused with their codes; the key reused for another value -> conflict; local-only vault.lock_on_admin_logout refused (%s); restored" % (len(sch), loc["error"]["code"])


def check_watch_wait_and_resume(ctx):
    c = ctx.c
    base = c.call("settings", "watch", {"key": "time.ntp_server"})[1]["result"]
    out = {}
    def waiter():
        t0 = time.time(); out["r"] = c.call("settings", "watch", {"key": "time.ntp_server", "resume": {"after": base["next"]}, "wait_ms": 8000})[1]; out["dt"] = time.time() - t0
    th = threading.Thread(target=waiter); th.start(); time.sleep(1.5)
    c.call("settings", "set", {"key": "time.ntp_server", "value": sv("text", "wait.example.org")})
    th.join(15)
    r = out["r"]["result"]
    need(len(r["events"]) == 1 and 1.0 < out["dt"] < 6.0, "the waiting watch: %s after %.1fs" % (r, out["dt"]))
    c.call("settings", "set", {"key": "time.ntp_server", "value": sv("text", "a.example.org")}); c.call("settings", "set", {"key": "time.ntp_server", "value": sv("text", "b.example.org")})
    missed = c.call("settings", "watch", {"key": "time.ntp_server", "resume": {"after": r["next"]}})[1]["result"]
    need(len(missed["events"]) == 2 and [e["seq"] for e in missed["events"]] == sorted(e["seq"] for e in missed["events"]), "resume: %s" % missed)
    c.call("settings", "set", {"key": "time.ntp_server", "value": sv("text", "")})
    return "a watch with wait_ms=8000 answered after %.1f s when the set happened (1 event); resuming from its sequence number returned exactly the 2 missed events in order" % out["dt"]


def check_pushed_events(ctx):
    c = ctx.c
    got = []
    t0 = time.time()
    fired = []
    def setter():
        time.sleep(2.0); fired.append(time.time()); c.call("settings", "set", {"key": "time.ntp_server", "value": sv("text", "push.example.org")})
    threading.Thread(target=setter).start()
    def on(line):
        got.append((time.time(), line))
        return not (line.get("ok") and any(e for e in line["result"].get("events", [])))
    lines = c.push("settings", "watch", {"key": "time.ntp_server"}, max_ms=12000, on_line=on)
    ev = [(t, l) for t, l in got if l.get("ok") and l["result"]["events"]]
    need(ev, "no pushed event: %s" % lines)
    lag = ev[0][0] - fired[0]
    need(lag < 3.0, "the pushed event took %.1fs" % lag)
    c.call("settings", "set", {"key": "time.ntp_server", "value": sv("text", "")})
    # the command line client prints pushed events too
    p = subprocess.Popen([ctx.client, "dev", "events", "settings", "--seconds", "10", "--home", ctx.s.home], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    time.sleep(3.0); c.call("settings", "set", {"key": "time.ntp_server", "value": sv("text", "cli.example.org")})
    o = p.communicate(timeout=30)[0]
    c.call("settings", "set", {"key": "time.ntp_server", "value": sv("text", "")})
    need("time.ntp_server" in o, "`iyakki dev events settings` printed: %s" % o[:300])
    # no scope -> a refusal line, off -> ends
    return "one open connection: the event arrived %.2f s after the set with no polling; `iyakki dev events settings` printed it: %s" % (lag, o.strip().splitlines()[-1][:120])


def check_push_needs_scope_and_ends_when_off(ctx):
    c = ctx.c
    set_scopes(ctx, ["settings:write"])
    lines = c.push("settings", "watch", {}, max_ms=3000)
    need(lines and lines[0].get("ok") is False and lines[0]["error"]["code"] == "denied", "push without events:read/settings:read: %s" % lines)
    set_scopes(ctx, ALL)
    res = {}
    def run():
        res["l"] = c.push("settings", "watch", {"key": "time.ntp_server"}, max_ms=30000)
    th = threading.Thread(target=run); th.start(); time.sleep(3.0)
    t0 = time.time(); ctx.key("K", 1.0)
    th.join(20)
    dt = time.time() - t0
    ctx.key("K", 1.5)
    need(not th.is_alive() and dt < 12, "the open stream did not end when the switch went off (%.1f s)" % dt)
    need(ctx.scopes() is not None, "contract did not come back on")
    return "a push without the read scope got one denied line; an open push stream ended %.1f s after the Developer mode switch went off" % dt


def check_vault_and_consent_local_only(ctx):
    c = ctx.c; s = ctx.s
    st = c.call("vault", "status")[1]["result"]
    r = c.call("vault", "unlock", {})[1]
    need(r["ok"] is False and r["error"]["code"] == "needs_consent", "vault.unlock: %s" % r)
    time.sleep(1.0)
    pend = c.call("consent", "pending")[1]["result"]
    need(len(pend) == 1, "consent.pending after one unlock attempt: %s" % pend)
    c.call("vault", "unlock", {})
    need(len(c.call("consent", "pending")[1]["result"]) == 1, "a second attempt raised a second question")
    ans = c.call("consent", "answer", {"id": pend[0].get("id", "x"), "allow": True})[1]
    need(ans["ok"] is False and ans["error"]["code"] == "needs_consent", "consent.answer: %s" % ans)
    scr = s.dev("state")[1]
    on_screen = "unlock the vault" in scr or "asks to unlock" in scr
    ctx.P("vault.unlock question on the screen of the app in front: %s (KI-27800: no screen reads the contract's consent queue)" % on_screen)
    need(c.call("consent", "pending")[1]["result"], "answering remotely removed the question")
    use = c.call("vault", "use_secret", {"action": "nosuch", "idempotency_key": "k1"})[1]
    lock = c.call("vault", "lock")[1]
    need(use["ok"] is False and lock["ok"], "use_secret/lock: %s %s" % (use, lock))
    return "vault.status %s; vault.unlock answered needs_consent and raised ONE question in consent.pending (twice asked, still one; NOT shown on the guest's screen, KI-27800); consent.answer from the computer answered needs_consent and did not remove it; use_secret of an unregistered action refused (%s); vault.lock ok" % (st, use["error"]["code"])


def check_rate_limit(ctx):
    c = ctx.c
    time.sleep(61)  # a fresh window
    codes = []
    for i in range(130):
        r = c.call("vault", "status")[1]
        codes.append("ok" if r["ok"] else r["error"]["code"])
    need("rate_limited" in codes and codes[:100].count("ok") >= 100, "no rate limit in 130 calls: %s" % set(codes))
    first = codes.index("rate_limited")
    st, r = c.call("vault", "status")
    wait = r["error"].get("retry_after_ms")
    time.sleep(((wait or 60000) / 1000) + 2)
    r2 = c.call("vault", "status")[1]
    need(r2["ok"], "no recovery after the wait: %s" % r2)
    return "calls 1..%d answered, call %d answered rate_limited (retry_after_ms %s, hello announces 120 per 60 s); after the wait the next call answered" % (first, first + 1, wait)


def check_audit_without_values(ctx):
    rc, out = ctx.s.root("grep -rhE 'dev\\.core|devmode\\.core' /var/lib/iyakki 2>/dev/null | tail -400", timeout=60)
    need("dev.core" in out, "no dev.core audit lines in the guest: %s" % out[:200])
    bad = [l for l in out.splitlines() if re.search(r"example\.org|ntp[12]?\.example|push\.|cli\.", l)]
    need(not bad, "an audit line carries a value: %s" % bad[:2])
    lines = [l for l in out.splitlines() if "settings.set" in l]
    return "%d audit lines mention dev.core in the guest (e.g. %r); none carries a value that was set (example.org names)" % (len(out.splitlines()), (lines or out.splitlines())[0][:140])


def check_dev_info_compat(ctx):
    rc, out = ctx.s.dev("info")
    need(re.search(r"compat\s+core \S+ . contract 0\.3 \(serves from 0\.1\)", out) and "client protocol" in out and re.search(r"compat\s+peer computer .*developer mode", out), "dev info: %s" % out[:900])
    dep = [l for l in out.splitlines() if "deprecated" in l]
    need(dep and "stream.chunk.data_as_numbers" in dep[0], "no deprecated line: %s" % dep)
    return "dev info: " + " | ".join(l.strip()[:110] for l in out.splitlines() if "compat" in l)[:700]


def check_compat_in_settings_and_support_bundle(ctx):
    """Settings, System update shows the compatibility lines; the DOCTOR tile's Share diagnostics preview has the Compatibility section with the peer and the deprecated name."""
    import os, sys
    sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "qemu"))
    import session_ui as U
    s = ctx.s; g = s.guest
    s.dev("input", "click", "home"); time.sleep(1.5)
    g._cmd("sendkey s", 2.0); g._cmd("sendkey slash", 0.5); g.clear_search(); g.vm.typ("system update"); g._cmd("sendkey down", 0.4); g._cmd("sendkey ret", 2.5)
    st = s.dev("state")[1]
    need("Compatibility: core 0.1.0-beta.1 \u00b7 contract 0.3 (serves from 0.1) \u00b7 client protocol 1 to 1" in st and "1 deprecated name(s) announced" in st and "paired computer(s) shown" in st, "Settings, System update lacks the compat lines: %s" % st[:600])
    s.dev("input", "click", "home"); time.sleep(1.5)
    U.open_tile(s, "Devices & System", "DOCTOR"); time.sleep(2)
    U.click(s, "Share diagnostics", 2.5)
    t = U.text(s)
    need("=== Compatibility ===" in t and re.search(r"peer computer \S+ . developer mode . heard \d+ s ago", t) and "deprecated other stream.chunk.data_as_numbers" in t, "the support bundle preview lacks the compat section: %s" % t[-800:])
    s.dev("input", "click", "Close"); time.sleep(1)
    return "Settings, System update: 'Compatibility: core 0.1.0-beta.1 . contract 0.3 (serves from 0.1) . client protocol 1 to 1' and '1 paired computer(s) shown . 1 deprecated name(s) announced'; DOCTOR, Share diagnostics preview (exactly what would be saved) has '=== Compatibility ===' with the same lines, the peer computer line and the deprecated name"


def check_client_session_hello(ctx):
    """The client session endpoint (experimental, off by default): off answers a plain 404; with the Settings, Connect a client switch on, the WebSocket hello is answered
    with hello_ok carrying the deprecated names. The switch is pressed by the caller (guest_repl snippet) between the two calls: pass `ctx.client_switch` (a function)."""
    import sys, os
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    import corecall
    wp = ctx.s.guest.web_port
    off = corecall.client_ws_hello("127.0.0.1", wp)
    need(off[0].endswith("404 Not Found") and off[1] is None, "the endpoint was not off: %s" % (off,))
    ctx.client_switch(True)
    st, m = corecall.client_ws_hello("127.0.0.1", wp)
    need(" 101 " in st and m["t"] == "hello_ok" and m["deprecations"] == ["stream.chunk.data_as_numbers"], "client hello: %s %s" % (st, m))
    return "/client/ws with the switch off: 404; on: 101 and hello_ok v%d with deprecations %s" % (m["v"], m["deprecations"])


CHECKS = [check_off_by_default_and_switch, check_new_computer_holds_none_and_local_not_grantable, check_hello_negotiation, check_scopes_enforced, check_settings_calls,
          check_watch_wait_and_resume, check_pushed_events, check_push_needs_scope_and_ends_when_off, check_vault_and_consent_local_only, check_audit_without_values,
          check_dev_info_compat, check_compat_in_settings_and_support_bundle, check_client_session_hello, check_rate_limit]


def run_all(ctx, only=None):
    res = []
    for f in CHECKS:
        n = f.__name__[6:]
        if only and n not in only:
            continue
        t0 = time.time()
        try:
            ev = f(ctx); ok = True
        except Exception as e:  # a failed check is reported, the next one still runs
            ev = "%s: %s" % (type(e).__name__, e); ok = False
        ctx.P("%s %s (%.0fs): %s" % ("PASS" if ok else "FAIL", n, time.time() - t0, ev))
        res.append({"check": n, "pass": ok, "evidence": ev})
    return res
