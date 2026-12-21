#!/usr/bin/env python3
"""SDK Test 50 to 70 scenarios on a freshly booted DEFAULT image (lane qemu-sdk100c, 2026-12-20). Same runner shape as sdk100_scenarios.py (one guest, paired through developer
mode, the scripted chat model on the host, Trusted dev computer switched off so asks are cards); every scenario `scn_NAME(s)` returns its evidence or raises. Rows in ROWS.

    TMPDIR=~/iyakki-work/qemu-sdk100c/tmp IYAKKI_QEMU_ROOT_KEY=KEY IYAKKI_CLIENT=BIN python3 dist/qemu/sdk100c_scenarios.py IMAGE_DIR [--only NAME,NAME] [--out DIR]
"""
import json, os, re, sys, time, traceback
HERE = os.path.dirname(os.path.abspath(__file__)); sys.path.insert(0, HERE)
import sdk100_scenarios as S  # noqa: E402
from sdk100_scenarios import need, UiFail, raw, state, text, click, buttons, home, shot, run_calls, audit_tail  # noqa: E402

ROWS = {}


def scenario(*rows):
    def deco(fn):
        ROWS[fn.__name__[4:]] = list(rows)
        return fn
    return deco


LESSON = "# Variables and types\n\n" + "".join("## Part %d\n\n%s\n\n" % (i, " ".join("Sentence %d of part %d about bindings and types in Rust." % (j, i) for j in range(1, 14))) for i in range(1, 7)) \
    + "## Last part\n\nQEMU-LAST-PART-MARK end.\n"


class LessonModel(S.ToolModel):
    """The scripted tool model, and a fixed lesson text for a request that is about writing a lesson (no CALL in the person's text)."""
    def respond(self, method, path, query, headers, body):
        try:
            req = json.loads(body.decode() or "{}") if method == "POST" else {}
        except ValueError:
            req = {}
        users = [m for m in req.get("messages", []) if m.get("role") == "user"]
        ut = users[-1].get("content") if users else ""
        ut = ut if isinstance(ut, str) else json.dumps(ut)
        if method == "POST" and path.rstrip("/").endswith("/chat/completions") and "CALL " not in (ut or "") and "lesson" in json.dumps(req.get("messages", [])).lower():
            with self._lock:
                self._prompts.append(req)
            return self._reply(req.get("model") or "fake-large", LESSON, req.get("stream"))
        return super().respond(method, path, query, headers, body)


S.ToolModel = LessonModel


def open_app(s, label):
    home(s)
    for g in ("group Ask & Create", "group Build", "group Media", "group Data", "group Devices & System"):
        click(s, g, 0.8)
        if label in buttons(s):
            click(s, label, 2.5)
            return
    raise UiFail("no %s on any launcher group" % label)


def tap_last(s, label):
    """Tap the last box that carries exactly `label` (the button of a dialog is listed after the page's own)."""
    rc, o = s.dev("state")
    xy = [l.split() for l in o.splitlines() if re.match(r"\s+\d+,\d+\s+\d+x\d+\s+%s$" % re.escape(label), l)]
    need(xy, "no box %r" % label)
    x, y = xy[-1][0].split(","); w, h = xy[-1][1].split("x")
    raw(s, "tap", str(int(x) + int(w) // 2), str(int(y) + int(h) // 2)); time.sleep(2)


@scenario("F-SDK-5601")
def scn_screen_size_and_wallpaper_picture(s, model):
    """`display_screen_size` (free) names the real size of the guest's screen as the core knows it; `display_wallpaper_picture_set` (asks) with an SVG of 400 by 250 and no `width` is drawn at that
    size (1280 by 800 here) and kept as the wallpaper picture; the card names the file and the audit says approved by user."""
    ev = []
    svg = '<svg xmlns="http://www.w3.org/2000/svg" width="400" height="250" viewBox="0 0 400 250"><rect width="400" height="250" fill="#204080"/><circle cx="200" cy="125" r="80" fill="#e0a020"/></svg>'
    rc, o = s.root("mkdir -p /home/admin/Pictures && cat > /home/admin/Pictures/lake.svg <<'EOF'\n%s\nEOF\n" % svg)
    need(rc == 0, o)
    res, cards = run_calls(s, model, [("display_screen_size", {}), ("display_wallpaper_picture_set", {"file": "Pictures/lake.svg"})], "Allow")
    m = re.search(r"(\d+) x (\d+) pixels", res[0])
    need(m, "no size in the answer: %s" % res[0])
    need(len(cards) == 1 and "Pictures/lake.svg" in cards[0], "the card did not name the file: %s" % cards)
    need("wallpaper now" in res[1], res[1])
    rc, o = s.root("od -An -tu1 -j16 -N8 /var/lib/iyakki/themes/*/wallpaper.png")
    b = [int(x) for x in o.split()]
    w, h = b[0] * 16777216 + b[1] * 65536 + b[2] * 256 + b[3], b[4] * 16777216 + b[5] * 65536 + b[6] * 256 + b[7]
    need((w, h) == (int(m.group(1)), int(m.group(1)) * 250 // 400), "the kept picture is %dx%d, the core said %s" % (w, h, m.group(0)))
    lines = audit_tail(s, "display_wallpaper_picture_set|settings.display.wallpaper")
    need(any("approved by user" in l for l in lines) and any("picture svg" in l for l in lines), "audit lines missing: %s" % lines[-2:])
    ev.append("display_screen_size: %s; card [%s]; the kept wallpaper.png is %dx%d (the 400x250 SVG drawn at the core's width); audit: approved by user + settings.display.wallpaper picture svg" % (res[0], cards[0][:80], w, h))
    return " | ".join(ev)


@scenario("F-SDK-18")
def scn_look_and_dock_through_the_core(s, model):
    """The Look, dock and wallpaper ports as the person's assistant reaches them: `display_look`, `display_dock` (free); `display_dock_set` (asks) keeps a pinned app in the person's file and
    `display_look_set` (asks) chooses the Compact Look, which the screen draws within seconds (a different picture of the Home screen). The pinned app's button on the live dock is read back too."""
    from PIL import Image, ImageChops
    ev = []
    home(s)
    p0 = shot(s, "look-before")
    d0 = [b for b in buttons(s) if b.startswith("dock ")]
    res, cards = run_calls(s, model, [("display_dock_set", {"app": "learn", "op": "pin"}), ("display_dock", {})], "Allow")
    need(len(cards) == 1 and "pin learn" in cards[0], "dock card: %s" % cards)
    need('"learn"' in res[1].split('"pinned"')[1], "learn is not in the pinned list: %s" % res[1][-120:])
    rc, o = s.root("cat /var/lib/iyakki/ui-admin.json")
    need('"learn"' in o, "the person's file does not hold the pin: %s" % o)
    ev.append("dock_set pin learn: card [%s]; the person's ui file holds %s" % (cards[0][:70], re.search(r'"dock_items":\[[^\]]*\]', o).group(0)))
    res, cards = run_calls(s, model, [("display_look_set", {"look": "compact"})], "Allow")
    need(len(cards) == 1 and "compact" in cards[0].lower(), "look card: %s" % cards)
    time.sleep(5); home(s); time.sleep(2)
    p1 = shot(s, "look-after")
    box = ImageChops.difference(Image.open(p0).convert("RGB"), Image.open(p1).convert("RGB")).getbbox()
    need(box, "the Home screen did not change after the Look was chosen")
    d1 = [b for b in buttons(s) if b.startswith("dock ")]
    res2, _ = run_calls(s, model, [("display_look", {})])
    need("Chosen: compact" in res2[0], "display_look does not read the choice back: %s" % res2[0][:120])
    lines = audit_tail(s, "display_look_set")
    need(any("approved by user" in l for l in lines), "no audit line approved by user: %s" % lines[-2:])
    ev.append("look_set compact: card [%s]; the Home screen changed (difference box %s); display_look reads 'Chosen: compact'; audit approved by user" % (cards[0][:70], box))
    ev.append("live dock buttons before %s, after %s: %s" % (len(d0), len(d1), "LEARN shown" if "dock LEARN" in d1 else "the pinned LEARN is NOT on the live dock (KI-49900)"))
    return " | ".join(ev)


@scenario("F-SDK-3602")
def scn_learn_lesson_notice_write_and_jump(s, model):
    """LEARN lesson page: a plan made by the chat tool, its day 1 opened, Write lesson asks first because the writing model (the scripted server) is on another machine; Cancel sends nothing;
    Send writes the lesson (kept in the core's study store); a click on `Jump to Part 6` scrolls the lesson."""
    ev = []
    args = {"topic": "Rust basics", "unit": "days", "count": 2, "sessions": [{"title": "Variables and types", "notes": "practice"}, {"title": "Ownership", "notes": "review"}]}
    res, cards = run_calls(s, model, [("study_plan_create", args)], "Allow", group="calendar")
    need("Saved the study plan" in res[0], res[0][:200])
    open_app(s, "LEARN")
    click(s, "Open", 1.5); click(s, "Open the lesson", 1.5)
    need("Day 1: Variables and types" in text(s), "no lesson page: %s" % text(s)[:200])
    n0 = len(model.prompts())
    click(s, "Write lesson", 2.0)
    need("Send this to another machine?" in text(s), "no notice before writing with a model on another machine: %s" % text(s)[-300:])
    ev.append("Write lesson: the notice 'Send this to another machine?' names the assistant fakeai (10.0.2.2)")
    click(s, "Cancel", 2.0); time.sleep(3)
    need(len(model.prompts()) == n0, "a request went to the model after Cancel")
    need("No lesson is written" in text(s), "the page changed after Cancel")
    ev.append("Cancel: nothing sent (the model server saw 0 requests), no lesson")
    click(s, "Write lesson", 2.0); click(s, "Send", 2.0)
    for _ in range(40):
        time.sleep(2)
        if "Jump to Part 6" in buttons(s):
            break
    need("Jump to Part 6" in buttons(s), "the lesson did not appear: %s" % text(s)[:300])
    need(len(model.prompts()) == n0 + 1, "the model saw %d requests after Send" % (len(model.prompts()) - n0))
    rc, o = s.root("grep -rl QEMU-LAST-PART-MARK /var/lib/iyakki/study 2>/dev/null | head -3")
    need("lesson.json" in o, "the lesson is not kept in the study store: %r" % o)
    ev.append("Send: one request to the model, the lesson is drawn (%d jump buttons) and kept in %s" % (len([b for b in buttons(s) if b.startswith("Jump")]), o.strip().splitlines()[0]))

    def ypos(pat):
        return [y for x, y, t in state(s).lines if re.search(pat, t)]
    p6, p1 = ypos(r"^Part 6$"), ypos(r"^Part 1$")
    click(s, "Jump to Part 6", 1.5)
    q6, q1 = ypos(r"^Part 6$"), ypos(r"^Part 1$")
    need(p6 and q6 and q6[0] < p6[0] and q1[0] < p1[0], "the click did not scroll the lesson: Part 6 %s -> %s, Part 1 %s -> %s" % (p6, q6, p1, q1))
    ev.append("Jump to Part 6: the page scrolled (Part 6 at y %s -> %s, Part 1 at %s -> %s; the scroll range of this page is short, so it ends there)" % (p6[0], q6[0], p1[0], q1[0]))
    return " | ".join(ev)


@scenario("F-APPSTORE-20")
def scn_store_installed_lifecycle(s):
    """STORE, Installed, from the core's lifecycle layer: the skills shipped with the image listed with version and publisher; Check for news with no catalog says so and the core audits
    `store.check`; Discover says the catalogs are off."""
    ev = []
    open_app(s, "STORE")
    need("The catalogs are switched off" in text(s), "Discover does not say the catalogs are off: %s" % text(s)[:300])
    click(s, "Installed", 2.0)
    b = buttons(s)
    names = [x for x in b if x in ("iyakki-app-author", "k3s-build-and-deploy", "lang-rust", "lang-python")]
    need(len(names) == 4 and "Updates: 0" in b, "Installed list: %s" % b[:20])
    need(re.search(r"Skills . 1\.0\.0 . IYAKKI", text(s)), "no kind, version, publisher line")
    n_on = len([x for x in b if x == "On"])
    ev.append("Installed: %d shipped skills with 'Skills 1.0.0 IYAKKI' lines and an On switch each, Updates: 0" % n_on)
    click(s, "Check for news", 4.0)
    need("Catalogs are up to date." in text(s), "no answer after Check for news: %s" % text(s)[-200:])
    lines = audit_tail(s, "store.check")
    need(any("0 catalogs" in l for l in lines), "no store.check audit line: %s" % lines[-2:])
    ev.append("Check for news: 'Catalogs are up to date.'; audit store.check '0 catalogs'")
    return " | ".join(ev)


NEEDS_MODEL = {"screen_size_and_wallpaper_picture", "look_and_dock_through_the_core", "learn_lesson_notice_write_and_jump"}
ORDER = ["screen_size_and_wallpaper_picture", "look_and_dock_through_the_core", "learn_lesson_notice_write_and_jump", "store_installed_lifecycle"]


def main():
    import argparse, session_lib, devui
    ap = argparse.ArgumentParser()
    ap.add_argument("build"); ap.add_argument("--only"); ap.add_argument("--out")
    a = ap.parse_args()
    client = os.environ.get("IYAKKI_CLIENT") or os.path.join(HERE, "..", "..", "target", "debug", "iyakki")
    out = os.path.abspath(a.out or os.path.join(os.path.expanduser("~"), "iyakki-work", "qemu-sdk100c", "runs", time.strftime("%Y%m%d-%H%M%S")))
    os.makedirs(out, exist_ok=True)
    names = a.only.split(",") if a.only else ORDER
    s = session_lib.Session(os.path.abspath(a.build), client, out, ui_default=True)
    s.boot()
    model = S.start_model(s)
    results = []
    try:
        S.trust_off(s)
        for n in names:
            fn = globals()["scn_" + n]
            t0 = time.time()
            try:
                ev, st = (fn(s, model) if n in NEEDS_MODEL else fn(s)), "PASS"
            except devui.Skip as e:
                ev, st = "skipped: %s" % e, "SKIP"
            except BaseException as e:  # noqa: BLE001
                ev, st = "%s: %s\n%s" % (type(e).__name__, e, traceback.format_exc()[-500:]), "FAIL"
            results.append({"name": n, "rows": ROWS.get(n, []), "status": st, "seconds": round(time.time() - t0, 1), "evidence": ev})
            print("%s %s %s (%.0f s)\n    %s" % (st, ",".join(ROWS.get(n, [])), n, time.time() - t0, ev[:900].replace("\n", "\n    ")), flush=True)
            json.dump({"date": time.strftime("%Y-%m-%d %H:%M:%S"), "build": a.build, "results": results}, open(os.path.join(out, "results.json"), "w"), indent=1)
    finally:
        model.stop()
        s.stop()
    print("evidence: %s" % out)
    return 1 if any(r["status"] == "FAIL" for r in results) else 0


if __name__ == "__main__":
    sys.exit(main())
