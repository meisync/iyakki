#!/usr/bin/env python3
"""Walk the WIDGETS bench page by page in a QEMU guest and keep a screenshot and the screen's own state of every page (docs/development/UI-SDK-UX-AUDIT.md).

    python3 dist/qemu/bench-audit.py BUILD_DIR --out DIR [--size 1280x800] [--looks dark,light,high] [--texts 1x,3x] [--pages id,id] [--states] [--steps] [--thread]

One guest per run (one boot, pairing by the code read off the screen, like session-checks.py). The bench is switched on through Settings, Appearance, key B and opened
in place of SAMPLE. For every page of the catalogue (read from crates/iyakki-app-widgets/src/model.rs) and every look x text size, the sample's own Options
(text size, look) are set and DIR/<size>/<look>-<text>/<page>-try.png is taken together with <page>-try.json (what `iyakki dev state` says: the texts, the buttons with
their rectangles). --states adds one picture per state of the page (empty, long text, error, ...) at the first look and text; --steps the Steps and Log tabs; the
dialog pages also get one picture per dialog they can open. --size sets the QEMU display (VGA edid xres/yres); the real size is written in the files.
--thread boots with iyakki.ui=thread (the old way, the control run): the default way cannot switch the bench on (the core's app data is not served to the UI program, F-SDK-723).
Nothing here signs in, types a password or touches power. Exit 0 when the walk ended, 1 when the bench could not be opened, 2 no guest.
"""
import argparse, json, os, re, sys, time, traceback

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))
sys.path[:0] = [HERE, os.path.join(ROOT, "dist", "devtest")]

LOOKS = {"dark": "Dark", "light": "Light", "high": "High contrast"}
TEXTS = {"1x": "1x", "1.5x": "1.5x", "2x": "2x", "3x": "3x"}


def catalogue():
    src = open(os.path.join(ROOT, "crates", "iyakki-app-widgets", "src", "model.rs"), encoding="utf-8").read()
    out = []
    for m in re.finditer(r'c!\("([a-z_]+)", "([^"]+)", (\d+), \[([^\]]*)\]', src):
        states = [{"EMPTY": "Empty", "ONE": "One item", "MANY": "Many items", "LONG": "Long text", "DISABLED": "Disabled", "ERROR": "Error", "BUSY": "Busy", "NORMAL": "Normal", "GRID": "Theme x skin grid"}[x.strip()] for x in m.group(4).split(",") if x.strip()]
        out.append({"id": m.group(1), "title": m.group(2), "group": int(m.group(3)), "states": states})
    return out


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[1])
    ap.add_argument("build")
    ap.add_argument("--out", required=True)
    ap.add_argument("--size", default="")
    ap.add_argument("--looks", default="dark,light,high")
    ap.add_argument("--texts", default="1x,3x")
    ap.add_argument("--pages")
    ap.add_argument("--states", action="store_true")
    ap.add_argument("--steps", action="store_true")
    ap.add_argument("--thread", action="store_true")
    a = ap.parse_args()
    import session_lib, session_ui as ui
    pages = catalogue()
    if a.pages:
        pages = [p for p in pages if p["id"] in a.pages.split(",")]
    extra = []
    if a.size:
        w, h = a.size.split("x")
        extra = ["-global", "VGA.edid=on", "-global", "VGA.xres=%s" % w, "-global", "VGA.yres=%s" % h]
    out = os.path.abspath(a.out)
    os.makedirs(out, exist_ok=True)
    build = os.path.abspath(a.build)
    log = open(os.path.join(out, "walk.log"), "a")

    def say(*x):
        line = " ".join(str(i) for i in x)
        print(line, flush=True)
        log.write(line + "\n"); log.flush()

    kw = {"extra_qemu": extra}
    if a.thread:
        kw["append"] = "iyakki.ui=thread"
        s = session_lib.Session(build, os.path.join(build, "iyakki"), out, **kw)
    else:
        s = session_lib.Session(build, os.path.join(build, "iyakki"), out, ui_default=True, **kw)
    ok = False
    for attempt in (1, 2, 3):
        try:
            s.boot(); ok = True; break
        except Exception as e:  # noqa: BLE001
            say("boot attempt %d failed: %s" % (attempt, e)); s.stop()
            s = session_lib.Session(build, os.path.join(build, "iyakki"), out, **({"ui_default": True} if not a.thread else {}), **kw)
    if not ok:
        return 2
    summary = {"pages": {}, "errors": []}
    try:
        shots = os.path.join(out, "shots"); os.makedirs(shots, exist_ok=True)

        def keep(rel, extra_info=None):
            """One picture and the screen's state, named REL (a path under `out`, no extension)."""
            path = os.path.join(out, rel)
            os.makedirs(os.path.dirname(path), exist_ok=True)
            rc, o = s.dev("screenshot", "-o", path + ".png")
            st = ui.state(s)
            rec = {"app": st.app, "screen": [st.width, st.height], "lines": st.lines, "buttons": [[b.label, b.x, b.y, b.w, b.h] for b in st.buttons], "shot_rc": rc}
            rec.update(extra_info or {})
            json.dump(rec, open(path + ".json", "w"))
            return st

        def open_sample():
            """Home, the group that holds the SAMPLE tile (the launcher pages differently at each size: PageDown through the pages of a group), the tile."""
            ui.home(s)
            for g in ("Ask & Create", "Build", "Media", "Data", "Devices & System"):
                ui.click(s, "group " + g, 0.8)
                for _page in range(5):
                    if ui.has_button(s, "SAMPLE"):
                        ui.click(s, "SAMPLE", 2.5)
                        return
                    ui.key(s, "PageDown", 0.6)
            keep("sample-tile-not-found")
            ui.click(s, "SAMPLE", 2.5)

        ui.open_settings(s, "Appearance")
        ui.key(s, "B", 1.0)
        t = ui.text(s)
        if "keeps no app data" in t:
            say("the bench cannot be switched on: this core keeps no app data (the default way, F-SDK-723)")
            keep("bench-switch-refused"); return 1
        open_sample()
        st = ui.state(s)
        if "Widgets" not in st.text() and "Lists and trees" not in st.text():
            say("the bench did not open; the screen shows", st.text()[:120]); keep("bench-not-open"); return 1
        size = "%dx%d" % (st.width, st.height)
        say("bench open on a %s screen" % size)

        VALUES = ("Empty", "One item", "Many items", "Long text", "Disabled", "Error", "Busy", "Normal", "Host", "1x", "1.5x", "2x", "3x", "Dark", "Light", "High contrast",
                  "Full width", "Large (960)", "Medium (560)", "Small (320)")

        def field_value(label):
            st = ui.state(s)
            y0 = [y for x, y, tx in st.lines if tx == label]
            if not y0:
                return None
            vals = [tx for x, y, tx in st.lines if 0 < y - y0[0] < 60 and tx in VALUES]
            return vals[0] if vals else None

        def set_options(look=None, text=None, state=None):
            """The Options form: fields State, Text size, Look, Width; Tab goes down, Right steps the choice, Save closes it."""
            ui.click(s, "Options", 0.8)
            for i, (label, want) in enumerate((("State", state), ("Text size of the sample", text), ("Theme of the sample", look))):
                if i > 0:
                    ui.key(s, "Tab", 0.3)
                if want is None:
                    continue
                for _ in range(8):
                    if field_value(label) == want:
                        break
                    ui.key(s, "Right", 0.25)
            ui.key(s, "Tab", 0.3)      # Width, then Skin, the last: Enter saves (a page may have a Save button of its own, so the form's is not clicked by name)
            ui.key(s, "Tab", 0.3)
            ui.key(s, "Enter", 0.9)

        def close_dialog():
            """Close a dialog or form by its own safe button (Cancel, No, Close, OK); Esc only when none is there (Esc may reach the list behind the dialog: see the esc probe)."""
            for turn in range(30):   # a Busy dialog has no button: it ends by itself, so the screen is asked again (bounded), no sleep
                labels = [b.label for b in ui.state(s).buttons]
                if "Behind the dialog" not in labels:
                    return
                if turn < 2 and not any(l in labels for l in ("Cancel", "No", "Close", "OK", "Not now", "Later")):
                    continue
                for lab in ("Cancel", "No", "Close", "OK", "Not now", "Later"):
                    if lab in labels:
                        mine = [x for x in ui.state(s).buttons if x.label == lab and x.x > 300][-1:]   # the dialog's own button, not one of the page behind it
                        if mine:
                            ui.raw(s, "tap", str(mine[0].x + mine[0].w // 2), str(mine[0].y + mine[0].h // 2)); time.sleep(0.6)
                            break
                else:
                    ui.key(s, "Tab", 0.4)   # the keys may be on the list behind the dialog: Tab moves them to the page, then Esc turns the dialog down
                    ui.key(s, "Esc", 0.6)

        def go(page):
            """Open a page by the list's search box (and the List button on a narrow pane)."""
            st = ui.state(s)
            if not any(b.label == "Report issue" for b in st.buttons):   # the bench was left (a key went to the shell): open it again
                say("the bench was not on the screen (%s): opening it again" % st.app)
                open_sample()
            if ui.has_button(s, "List"):
                ui.click(s, "List", 0.6)
            sb = sorted([b for b in ui.state(s).buttons if "earch" in b.label], key=lambda b: (b.x, b.y))
            if sb:
                b = sb[0]
                ui.raw(s, "tap", str(b.x + 10), str(b.y + b.h // 2)); time.sleep(0.3)
                cl = sorted([c for c in ui.state(s).buttons if c.label == "Clear" and c.y < 140], key=lambda c: c.x)
                if cl:   # the search box keeps the last words: Clear (the left one, beside the box) empties it
                    ui.raw(s, "tap", str(cl[0].x + cl[0].w // 2), str(cl[0].y + cl[0].h // 2)); time.sleep(0.4)
                    sb = [b for b in ui.state(s).buttons if "earch" in b.label] or sb
                    ui.raw(s, "tap", str(sb[0].x + 10), str(sb[0].y + sb[0].h // 2)); time.sleep(0.3)
                ui.typ(s, page["title"], 0.6)
            try:
                ui.click(s, page["title"], 0.9)
            except Exception:  # noqa: BLE001
                ui.key(s, "Down", 0.3); ui.key(s, "Down", 0.3); ui.key(s, "Enter", 0.9)
            return ui.state(s)

        looks = [x for x in a.looks.split(",") if x]
        texts = [x for x in a.texts.split(",") if x]
        first = True
        for look in looks:
            for text in texts:
                combo = "%s-%s" % (look, text)
                try:
                    go(pages[0])   # a narrow pane shows the list first: the Options button is on a page
                    set_options(look=LOOKS[look], text=TEXTS[text])
                except Exception as e:  # noqa: BLE001
                    summary["errors"].append("options %s: %s" % (combo, e)); say("options failed", combo, e)
                for p in pages:
                    try:
                        close_dialog()
                        go(p)
                        rel = "%s/%s/%s-try" % (size, combo, p["id"])
                        keep(rel, {"page": p["id"], "title": p["title"], "look": look, "text": text, "tab": "try"})
                        if p["id"] in ("dialog", "modalform", "ctxmenu", "dialogs"):
                            chrome = {"Try it", "Steps", "Log", "Search", "Clear", "Report issue", "Options", "List", "Event log strip"}
                            if p["id"] == "dialogs":   # the Dialogs page: every button inside the sample opens one dialog (footers, sizes, states)
                                now = ui.state(s).buttons
                                tryb = [b for b in now if b.label == "Try it"]
                                top = (tryb[0].y + tryb[0].h) if tryb else 170
                                left = 0 if ui.state(s).width <= 700 else (tryb[0].x if tryb else 340)
                                todo = [b.label for b in now if b.y > top and b.x >= left and b.label not in chrome and b.h < 90 and not b.label.startswith("Event")]
                            else:
                                todo = [b.label for b in ui.state(s).buttons if b.label.startswith("Open ")]
                            for btn in todo:
                                try:
                                    ui.click(s, btn, 0.8)
                                    shot_name = "%s/%s/%s-%s" % (size, combo, p["id"], re.sub(r"[^a-z0-9]+", "-", btn.lower()).strip("-"))
                                    keep(shot_name, {"page": p["id"], "open": btn, "look": look, "text": text})
                                    if first and p["id"] == "dialog" and btn == "Open notice":   # does Esc reach the dialog that is open, or the list behind it?
                                        ui.key(s, "Esc", 0.8)
                                        st2 = keep(shot_name + "-after-esc", {"page": p["id"], "note": "one Esc pressed with the dialog open and the list's search box last used"})
                                        summary["esc_probe"] = {"dialog_still_open": any(b.label == "Behind the dialog" for b in st2.buttons), "lines": [t for _x, _y, t in st2.lines if "Esc" in t or "Nothing opened" in t or "button" in t][:3]}
                                        say("esc probe", summary["esc_probe"])
                                    close_dialog()
                                except Exception as e:  # noqa: BLE001
                                    summary["errors"].append("%s %s: %s" % (combo, btn, e))
                        if first and a.steps:
                            for tab in ("Steps", "Log"):
                                ui.click(s, tab, 0.6)
                                keep("%s/%s/%s-%s" % (size, combo, p["id"], tab.lower()), {"page": p["id"], "tab": tab.lower()})
                            ui.click(s, "Try it", 0.5)
                        summary["pages"].setdefault(p["id"], []).append(combo)
                        say("shot", combo, p["id"])
                    except Exception as e:  # noqa: BLE001
                        summary["errors"].append("%s %s: %s" % (combo, p["id"], e)); say("FAILED", combo, p["id"], str(e)[:160])
                        try:
                            keep("%s/%s/%s-failed" % (size, combo, p["id"]))
                            close_dialog()
                        except Exception:  # noqa: BLE001
                            pass
                if first and a.states:
                    for p in pages:
                        for stn in p["states"][1:]:
                            try:
                                go(p); set_options(state=stn)
                                keep("%s/%s/%s-state-%s" % (size, combo, p["id"], re.sub(r"[^a-z0-9]+", "-", stn.lower())), {"page": p["id"], "state": stn, "look": look, "text": text})
                                say("state", p["id"], stn)
                                set_options(state=p["states"][0])
                            except Exception as e:  # noqa: BLE001
                                summary["errors"].append("state %s %s: %s" % (p["id"], stn, e)); say("FAILED state", p["id"], stn, str(e)[:120])
                first = False
        return 0
    except Exception as e:  # noqa: BLE001
        summary["errors"].append(traceback.format_exc()[-800:]); say("walk stopped:", e); return 1
    finally:
        json.dump(summary, open(os.path.join(out, "summary.json"), "w"), indent=1)
        s.stop()


if __name__ == "__main__":
    sys.exit(main())
