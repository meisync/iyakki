#!/usr/bin/env python3
"""The remote client modes against the release-candidate LEAN image booted in QEMU (F-SDK-1425, F-SDK-1847, F-SDK-1444): the guest's own web port (https 8443,
self-signed) reached through a QEMU forward. HTTP(S) only: no root door, no developer mode, so the core's audit log is NOT read (the checks in
session_checks_split_defs.py that read it need the QEMU harness image). Written 2026-12-04.

    lean_modes_proof.py PORT USER PASSWORD OUTDIR [phase]      phase: all (default) | pixel | picker | frame | mode3

Writes OUTDIR/modes-<phase>.json (one record per check: name, PASS/FAIL/SKIP, detail) and the pictures it saw as png; exit 0 when nothing failed.
The judging helpers (`judge_picture`, `judge_modes`, `judge_fallback`) are pure and have unit tests (tests/test_lean_modes_proof.py)."""
import json
import os
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import split_web_client as W  # noqa: E402


def judge_picture(size, colours, changed):
    """A real screen picture: at least 640x400, more than 8 colours, and a key changed more than 2% of it. Returns '' when good, else the reason."""
    w, h = size
    if w < 640 or h < 400:
        return "the picture is %dx%d, smaller than 640x400" % (w, h)
    if colours <= 8:
        return "the picture has %d colours: a blank frame" % colours
    if changed <= 0.02:
        return "the key changed %.2f%% of the picture" % (changed * 100)
    return ""


def judge_modes(answer):
    """The picker's answer must list frame, pixel, browser; each either ready or with a reason; carry the experimental label. Returns '' or the reason."""
    rows = answer.get("modes") or answer.get("rows") or []
    names = sorted(r.get("name") for r in rows)
    if names != ["browser", "frame", "pixel"]:
        return "modes listed: %r" % names
    for r in rows:
        if not (r.get("ready") or r.get("reason")):
            return "mode %s is not ready and gives no reason" % r.get("name")
    if not answer.get("experimental"):
        return "no experimental label"
    return ""


def judge_fallback(mode):
    """With the person's choice `browser` and no connect program in use, the login answer must carry the banner code mode_connect_missing and serve pixel or frame; with the
    connect program in use it must serve `browser`. Returns (ok, words)."""
    banner = mode.get("banner") or {}
    if banner:
        ok = banner.get("code") == "mode_connect_missing" and mode.get("served") in ("pixel", "frame")
        return ok, "banner %s, served %s" % (banner.get("code"), mode.get("served"))
    return mode.get("served") == "browser", "no banner, served %s" % mode.get("served")


class Run:
    def __init__(self, port, user, password, out):
        self.port, self.user, self.password, self.out = port, user, password, out
        self.records = []
        os.makedirs(out, exist_ok=True)

    def record(self, name, status, detail):
        self.records.append({"name": name, "status": status, "detail": detail})
        print("%-4s %s: %s" % (status, name, detail), flush=True)

    def guard(self, name, fn):
        try:
            fn()
        except AssertionError as e:
            self.record(name, "FAIL", str(e))
        except Skip as e:
            self.record(name, "SKIP", str(e))
        except Exception as e:  # a harness error is a failure, never a pass
            self.record(name, "FAIL", "%s: %s" % (type(e).__name__, e))



class Skip(Exception):
    pass


def login_full(r):
    st, hd, body = W.http(r.port, "POST", "/api/login", {"user": r.user, "password": r.password})
    assert st == 200, "sign-in over the web failed: %s %r" % (st, body[:120])
    cookie = (hd.get("set-cookie") or "").split(";")[0]
    ans = json.loads(body)
    return cookie, ans["csrf"], ans


def check_pixel(r):
    st, _h, body = W.http(r.port, "GET", "/")
    assert st == 200 and b"<html" in body.lower(), "GET / is not the page: %s" % st
    cookie, csrf, ans = login_full(r)
    ws = W.WS(r.port, "/ws?csrf=%s" % csrf, cookie)
    assert ws.status == 101, "the WebSocket did not open: %s" % ws.reply
    cv = W.Canvas()
    try:
        ws.send_json({"t": "size", "w": 1024, "h": 640})
        ws.send_json({"t": "full"})
        cv.pump(ws, 25)
        assert cv.im is not None, "no picture in 25 s (messages %s)" % cv.texts[:4]
        cv.im.save(os.path.join(r.out, "pixel-before.png"))
        before = cv.snapshot()
        ws.send_json({"t": "key", "key": "Escape", "code": "Escape"})
        cv.pump(ws, 8)
        cv.im.save(os.path.join(r.out, "pixel-after-key.png"))
        frac = W.changed_fraction(before, cv.snapshot())
        n = W.distinct_colours(cv.im)
        why = judge_picture(cv.im.size, n, frac)
        assert not why, why
    finally:
        ws.close()
    st, _h, _b = W.http(r.port, "POST", "/api/logout", None, {"Cookie": cookie, "X-CSRF": csrf})
    assert st == 200, "sign-out answered %s" % st
    r.record("pixel_stream", "PASS", "sign-in, %dx%d picture with %d colours from the program, a key (Escape) changed %.1f%% of it, sign-out 200 (mode answer: requested %s served %s). Audit and /run/iyakki/web NOT read (no root door)" % (cv.im.size[0], cv.im.size[1], n, frac * 100, (ans.get("mode") or {}).get("requested"), (ans.get("mode") or {}).get("served")))


def check_refusals(r):
    st, _c, _csrf, msg = W.login(r.port, r.user, "not-the-password")
    assert st == 401, "wrong password gave %s" % st
    st, _h, _b = W.http(r.port, "GET", "/api/session")
    assert st == 401, "/api/session without a cookie gave %s" % st
    bad = W.WS(r.port, "/ws?csrf=forged", "iyakki_session=forged")
    assert bad.status == 401, "forged cookie WebSocket got %s" % bad.status
    bad.close()
    cookie, csrf, _a = login_full(r)
    wrong = W.WS(r.port, "/ws?csrf=wrong", cookie)
    assert wrong.status == 403, "wrong CSRF WebSocket got %s" % wrong.status
    wrong.close()
    st, _h, _b = W.http(r.port, "POST", "/api/logout", None, {"Cookie": cookie, "X-CSRF": csrf, "Origin": "https://evil.example"})
    assert st in (401, 403), "a foreign Origin was not refused: %s" % st
    W.http(r.port, "POST", "/api/logout", None, {"Cookie": cookie, "X-CSRF": csrf})
    r.record("refusals", "PASS", "wrong password 401, no cookie 401, forged cookie WebSocket 401, wrong CSRF WebSocket 403, foreign Origin refused (%s)" % st)


def check_picker(r):
    cookie, csrf, _a = login_full(r)
    hdrs = {"Cookie": cookie, "X-CSRF": csrf}
    st, _h, body = W.http(r.port, "GET", "/modes", None, {"Cookie": cookie})
    if st == 404:
        raise Skip("this image answers 404 for /modes (client connections are off: Settings, Connect a client)")
    assert st == 200, "GET /modes: %s" % st
    first = json.loads(body)
    open(os.path.join(r.out, "modes.json"), "w").write(json.dumps(first, indent=1))
    why = judge_modes(first)
    assert not why, why
    st, _h, _b = W.http(r.port, "POST", "/modes", {"mode": "nonsense"}, hdrs)
    assert st == 400, "a word that is not a mode was not refused (400): %s" % st
    st, _h, body = W.http(r.port, "POST", "/modes", {"mode": "frame"}, hdrs)
    assert st == 200 and json.loads(body).get("person") == "frame", "frame not kept: %s %r" % (st, body[:100])
    try:
        st, _h, body = W.http(r.port, "GET", "/modes", None, {"Cookie": cookie})
        assert json.loads(body).get("person") == "frame", "the choice was not read back"
    finally:
        st, _h, body = W.http(r.port, "POST", "/modes", {"mode": "default"}, hdrs)
    assert st == 200 and json.loads(body).get("person") in (None, ""), "the choice was not put back: %r" % body[:100]
    r.record("mode_picker", "PASS", "/modes lists frame, pixel, browser with readiness and the experimental label; frame set, read back and put back; a nonsense word 400. Audit NOT read")


def check_frame(r):
    cookie, csrf, _a = login_full(r)
    st, hd, body = W.http(r.port, "GET", "/frame/")
    if st == 404:
        raise Skip("this image answers 404 for /frame/ (the frame mode is not served)")
    assert st == 200 and b"IYAKKI frame" in body, "GET /frame/ is not the frame page: %s %r" % (st, body[:60])
    csp = hd.get("content-security-policy", "")
    assert "script-src 'self'" in csp and "frame-ancestors 'none'" in csp, "frame page policy: %r" % csp
    for path in ("/frame/app.js", "/frame/shell.css", "/frame/style.css"):
        s2, _h, b2 = W.http(r.port, "GET", path)
        assert s2 == 200 and len(b2) > 20, "%s answered %s" % (path, s2)
    st, _h, body = W.http(r.port, "POST", "/frame/open", {"address": "127.0.0.1:8123"}, {"Cookie": cookie, "X-CSRF": csrf})
    assert st == 403, "a loopback address was not refused with 403: %s %r" % (st, body[:120])
    st, hd, _b = W.http(r.port, "GET", "/frame/view?v=not-a-token-that-was-given")
    assert st == 403 and "location" not in hd, "a made-up view token gave %s" % st
    r.record("mode1_frame_page", "PASS", "/frame/ served with the shell policy, its three files 200, a loopback address refused 403, a made-up view token refused with no redirect. A page of the open internet NOT fetched. Audit NOT read")


def check_mode3_fallback(r):
    cookie, csrf, _a = login_full(r)
    hdrs = {"Cookie": cookie, "X-CSRF": csrf}
    st, _h, body = W.http(r.port, "POST", "/modes", {"mode": "browser"}, hdrs)
    if st == 404:
        raise Skip("/modes answers 404")
    assert st == 200, "setting browser: %s %r" % (st, body[:100])
    try:
        st, _h, body = W.http(r.port, "POST", "/api/login", {"user": r.user, "password": r.password})
        assert st == 200, "second sign-in: %s" % st
        mode = json.loads(body).get("mode") or {}
        ok, words = judge_fallback(mode)
        assert ok, "unexpected answer: %s" % words
        st2, _h, _b = W.http(r.port, "GET", "/connect/download")
        assert st2 in (200, 404), "/connect/download answered %s" % st2
    finally:
        W.http(r.port, "POST", "/modes", {"mode": "default"}, hdrs)
    r.record("mode3_fallback_answer", "PASS", "choice browser answered openly (%s); /connect/download %s; choice put back" % (words, st2))


PHASES = {"pixel": [("pixel_stream", check_pixel), ("refusals", check_refusals)], "picker": [("mode_picker", check_picker)],
          "frame": [("mode1_frame_page", check_frame)], "mode3": [("mode3_fallback_answer", check_mode3_fallback)]}


def main(argv):
    if len(argv) < 5:
        print(__doc__)
        return 2
    port, user, password, out = int(argv[1]), argv[2], argv[3], argv[4]
    phase = argv[5] if len(argv) > 5 else "all"
    W.SCHEME = "https"
    r = Run(port, user, password, out)
    names = list(PHASES) if phase == "all" else [phase]
    for p in names:
        for name, fn in PHASES[p]:
            r.guard(name, lambda fn=fn: fn(r))
    with open(os.path.join(out, "modes-%s.json" % phase), "w") as f:
        json.dump({"date": time.strftime("%Y-%m-%d %H:%M:%S"), "port": port, "records": r.records}, f, indent=1)
    return 1 if any(x["status"] == "FAIL" for x in r.records) else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
