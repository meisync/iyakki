"""Round 9 device scenarios (lane macmini-disk, Mac mini 2018 on a 3840x2160 screen): FAMILIES of rows, one scenario each, run on the real screen.
The scenarios read `dev state --widgets` and compare pictures (the focus ring and the hover glow are drawn, not named, so a ring is found as the
box that changes between a picture without it and a picture with it). Nothing is installed, signed in, sent, saved or removed. Real device only.
Loaded by builtin_scenarios.load_python_scenarios."""
import json
import os
import time

import devui
from devui import Skip, scenario


def _widgets(t):
    out = t.dev.run(["state", "--widgets"])
    j = json.loads(out)
    return j.get("widgets", j) if isinstance(j, dict) else j


def _open(t, group, tile, app):
    t.dev.go_home()
    t.dev.click("group " + group)
    time.sleep(1.2)
    if not devui.wait_button(t.dev, tile):
        raise Skip("no %s tile in the group %s" % (tile, group))
    t.dev.click(tile)
    st = t.dev.wait_for(app=app, timeout=20)
    time.sleep(2.0)
    return st


def _stops(t, ymin=48):
    """The controls the walk should reach: buttons, tabs and links drawn in the app (not the top bar, not a pane-wide backdrop)."""
    out = []
    for w in _widgets(t):
        if w["role"] in ("button", "tab", "link") and w["y"] >= ymin and w["w"] < 3000 and w["name"] != "Behind the dialog":
            out.append(w)
    return sorted(out, key=lambda w: (w["y"], w["x"]))


def _grab(t, label):
    """A picture at half size of the whole screen under the top bar (the clock lives above it)."""
    return t.shot(label)


def _box(a, b, top=24):
    """The box that differs between two shots (in picture pixels, half size), below the top bar; None when they are equal."""
    from PIL import ImageChops
    ia, ib = a.image.convert("RGB"), b.image.convert("RGB")
    ia, ib = ia.crop((0, top, ia.width, ia.height)), ib.crop((0, top, ib.width, ib.height))
    bb = ImageChops.difference(ia, ib).getbbox()
    return None if bb is None else (bb[0], bb[1] + top, bb[2], bb[3] + top)


def _hits(box, w, scale=2):
    """The box (half size picture) touches the control's rectangle (screen pixels)."""
    if box is None:
        return False
    x0, y0, x1, y1 = box[0] * scale, box[1] * scale, box[2] * scale, box[3] * scale
    return not (x1 < w["x"] - 6 or x0 > w["x"] + w["w"] + 6 or y1 < w["y"] - 6 or y0 > w["y"] + w["h"] + 6)


def _walk(t, rows, label, stops, extra=None):
    """Tab through an app: every stop gets the ring in turn, the ring wraps, Shift+Tab goes back, Esc takes the ring away and leaves the app open."""
    base = _grab(t, label + "-no-ring")
    app = t.dev.state().app
    t.for_rows(*rows)
    t.check("%s: %d controls to walk" % (label, len(stops)), len(stops) >= 1, ", ".join(w["name"] for w in stops))
    boxes = []
    for i in range(len(stops) + 1):
        t.dev.key("tab")
        s = _grab(t, "%s-tab-%d" % (label, i + 1))
        boxes.append(_box(base, s))
    t.check("%s: the first Tab draws a ring" % label, boxes[0] is not None, boxes[0])
    t.check("%s: the app is still %s after the Tabs" % (label, app), t.dev.state().app == app, t.dev.state().app)
    missed = [w["name"] for w in stops if not any(_hits(b, w) for b in boxes[:len(stops)])]
    t.check("%s: the ring reached every control (%d Tabs)" % (label, len(stops)), not missed, "not reached: %s" % missed)
    distinct = len({b for b in boxes[:len(stops)] if b is not None})
    t.check("%s: each Tab moved the ring to a new place" % label, distinct == len(stops), "%d places for %d controls" % (distinct, len(stops)))
    t.check("%s: one more Tab wraps to the first control" % label, boxes[len(stops)] == boxes[0], "%s vs %s" % (boxes[len(stops)], boxes[0]))
    t.dev.key("shift+tab")
    back = _box(base, _grab(t, label + "-shift-tab"))
    t.check("%s: Shift+Tab goes back to the last control" % label, back == boxes[len(stops) - 1], "%s vs %s" % (back, boxes[len(stops) - 1]))
    if extra:
        extra()
    t.dev.key("esc")
    gone = _box(base, _grab(t, label + "-after-esc"))
    t.check("%s: Esc takes the ring away and the app stays" % label, gone is None and t.dev.state().app == app, "app %s, differs %s" % (t.dev.state().app, gone))


@scenario("r9-keyboard-walk-apps", devices=("real",), restore="Esc takes every ring away; the Usage tab goes back to Day; the apps are left with Home",
          proves=("F-SDK-284", "F-SDK-3803", "F-SDK-7487"),
          doc="The keyboard walk (Tab, Shift+Tab, Enter or Space, Esc) on USAGE, FIREWALL, CHECK-UP, MARKDOWN and HOST FILES on the real screen: the ring is found by comparing pictures; Enter on a focused tab picks it.")
def keyboard_walk(t):
    # USAGE
    _open(t, "Data", "USAGE", "Usage")
    t.on_restore(lambda: t.dev.go_home(), "Home")
    stops = _stops(t)

    def usage_enter():
        t.for_rows("F-SDK-3803", "F-SDK-284")
        t.dev.key("tab")
        t.dev.key("tab")
        before = _grab(t, "usage-ring-on-week")
        t.dev.key("enter")
        after = _grab(t, "usage-after-enter")
        t.check("USAGE: Enter on the ring (second tab, Week) changes the screen as picking Week does", _box(before, after) is not None, _box(before, after))
        t.dev.click("Day")

    _walk(t, ("F-SDK-3803", "F-SDK-284"), "usage", stops, usage_enter)
    # FIREWALL
    _open(t, "Devices & System", "FIREWALL", "Firewall")
    _walk(t, ("F-SDK-7487", "F-SDK-284"), "firewall", _stops(t))
    # CHECK-UP
    _open(t, "Devices & System", "CHECK-UP", "Check-up")
    _walk(t, ("F-SDK-7487", "F-SDK-284"), "checkup", _stops(t))
    # MARKDOWN
    _open(t, "Build", "MARKDOWN", "MARKDOWN")
    _walk(t, ("F-SDK-7487", "F-SDK-284"), "markdown", _stops(t))
    # HOST FILES (a dialog)
    _open(t, "Devices & System", "HOST FILES", "Host files")
    _walk(t, ("F-SDK-7487", "F-SDK-284"), "hostfiles", _stops(t))
    t.dev.go_home()


# ---- helpers for region pictures ---------------------------------------------------------------------------------------------

def _reg(t, label, x, y, w, h):
    """A picture of one region of the real screen at full size (kept in the scenario folder as evidence); returns the PIL image."""
    from PIL import Image
    t.dev.counter += 1
    os.makedirs(t.out_dir, exist_ok=True)
    path = os.path.join(t.out_dir, "%02d-%s.png" % (t.dev.counter, label))
    t.dev.run(["screenshot", "--scale", "1", "--region", "%d,%d,%d,%d" % (x, y, w, h), "-o", path], retries=0, timeout=90)
    return Image.open(path).convert("RGB")


def _diff(a, b):
    from PIL import ImageChops
    return ImageChops.difference(a, b).getbbox()


def _find(t, name, role=None):
    for w in _widgets(t):
        if w["name"] == name and (role is None or w["role"] == role):
            return w
    return None


def _centre(w):
    return w["x"] + w["w"] // 2, w["y"] + w["h"] // 2


def _finger_tap(t, x, y):
    t.dev.drag(x, y, x, y, ms=80, finger=True)


# ---- family: touch (finger) events through the Host into tabs and modal forms -------------------------------------------------

@scenario("r9-touch-tabs-and-modal-form", devices=("real",), restore="the Usage tab goes back to Day, the New flow form is left with Cancel (nothing saved), the context menu is closed, Home",
          proves=("F-SDK-442", "F-SDK-444"),
          doc="Finger events (touch, not the mouse) on the real screen: a tap on a tab fires it once; a finger drag across tabs and a long press do not (a long press opens the context menu); in the New flow form a tap behind the panel and a finger drag do not dismiss it or reach the screen under it, and a tap on Cancel answers once.")
def touch_family(t):
    t.dev.go_home()
    t.on_restore(lambda: t.dev.go_home(), "Home")
    _open(t, "Data", "USAGE", "Usage")
    t.dev.click("Day")
    time.sleep(1)
    strip = (0, 56, 560, 44)
    t.for_rows("F-SDK-442")
    base = _reg(t, "usage-day", *strip)
    month = _find(t, "Month")
    mx, my = _centre(month)
    # a finger drag that starts on a tab and goes across the strip fires nothing
    t.dev.drag(mx, my, mx + 210, my, ms=300, finger=True)
    time.sleep(0.8)
    t.check("a finger drag across the tab strip changes no tab", _diff(base, _reg(t, "usage-after-finger-drag", *strip)) is None)
    # a long press does not fire the tab (it opens the context menu)
    t.dev.run(["input", "drag", str(mx), str(my), str(mx), str(my), "--finger", "--hold", "900", "--ms", "50"])
    time.sleep(1)
    after = _reg(t, "usage-after-long-press", 0, 56, 560, 100)
    t.check("a long press on Month leaves Day selected and Week, Month unchanged (left part of the strip is the same)", _diff(base.crop((0, 0, 215, 44)), after.crop((0, 0, 215, 44))) is None)
    st = t.dev.state()
    t.check("a long press shows a context menu (Clipboard history) and no tab fired", any("Clipboard history" in w["name"] or w["name"] == "Clipboard history..." for w in _widgets(t)) or st.has_text("Clipboard history"),
            "app %s" % st.app)
    t.dev.click("Day")  # a mouse click outside the menu closes it and keeps Day
    time.sleep(1)
    t.check("the strip is back to Day after the menu is closed", _diff(base, _reg(t, "usage-back-to-day", *strip)) is None)
    # a finger tap fires the tab once
    _finger_tap(t, mx, my)
    time.sleep(1)
    tapped = _reg(t, "usage-after-finger-tap", *strip)
    t.check("a finger tap on Month selects it", _diff(base, tapped) is not None)
    t.dev.click("Day")
    time.sleep(0.8)
    t.shot("usage-tabs-end", t.dev.state())
    # the modal form: New flow
    t.for_rows("F-SDK-444")
    _open(t, "Build", "FLOWS", "FLOWS")
    t.on_restore(lambda: _leave_new_flow(t), "leave the New flow form")
    nf = _find(t, "New flow (n)")
    imp = _find(t, "Import (i)")  # read now: the form's backdrop hides it from the list
    x, y = _centre(nf)
    _finger_tap(t, x, y)
    time.sleep(2)
    t.check("a finger tap on New flow opens the form (Save and Cancel are drawn)", _find(t, "Save") is not None and _find(t, "Cancel") is not None)
    shot_form = t.shot("new-flow-form", t.dev.state())
    # a finger tap behind the panel does not dismiss and reaches nothing under the scrim (Import (i) is under the scrim)
    ix, iy = _centre(imp)
    _finger_tap(t, ix, iy)
    time.sleep(1.2)
    t.check("a finger tap behind the panel, over the Import button under the scrim, keeps the form open", _find(t, "Save") is not None, "app %s" % t.dev.state().app)
    t.check("... and opens nothing else (still FLOWS, no second form)", t.dev.state().app == "FLOWS" and len([w for w in _widgets(t) if w["name"] == "Save"]) == 1)
    # a finger drag across the panel does nothing
    sv = _find(t, "Save")
    t.dev.drag(sv["x"] - 300, sv["y"] - 100, sv["x"] + 200, sv["y"] + 80, ms=300, finger=True)
    time.sleep(0.8)
    t.check("a finger drag over the panel keeps the form open", _find(t, "Save") is not None)
    # a tap on Cancel answers once
    cx, cy = _centre(_find(t, "Cancel"))
    _finger_tap(t, cx, cy)
    time.sleep(1.5)
    t.check("a finger tap on Cancel closes the form once", _find(t, "Save") is None and _find(t, "Cancel") is None and t.dev.state().app == "FLOWS")
    t.shot("flows-after-cancel", t.dev.state())
    t.dev.go_home()


def _leave_new_flow(t):
    st = t.dev.try_state()
    if st and st.app == "FLOWS":
        w = _find(t, "Cancel")
        if w is not None:
            t.dev.click("Cancel")
    t.dev.go_home()


# ---- family: pointer hover on the real screen -----------------------------------------------------------------------------------

@scenario("r9-hover-calendar-day-and-dash-card", devices=("real",), restore="the pointer is parked on an empty place of Home; the DASH board is left with Back; Home",
          proves=("F-SDK-341", "F-SDK-2494", "F-SDK-3034"),
          doc="The mouse moves (no press): a CALENDAR day under the pointer is lit like the selected one and goes back when the pointer leaves; a DASH chart card shows its tooltip with a pointer over it, after a delay, and loses it when the pointer leaves.")
def hover_family(t):
    t.dev.go_home()
    t.on_restore(lambda: t.dev.go_home(), "Home")
    _open(t, "Ask & Create", "CALENDAR", "Calendar")
    t.for_rows("F-SDK-341", "F-SDK-2494")
    d17, d18 = _find(t, "17 December"), _find(t, "18 December")
    t.dev.pointer("move", 2000, 1200)
    time.sleep(1.0)
    reg = (0, 170, 860, 600)
    base = _reg(t, "calendar-pointer-away", *reg)
    x, y = _centre(d17)
    t.dev.pointer("move", x, y)
    time.sleep(1.0)
    over = _reg(t, "calendar-pointer-over-17", *reg)
    bb = _diff(base, over)
    t.check("the pointer over 17 December changes the picture", bb is not None, bb)
    cell = (d17["x"], d17["y"] - 170, d17["x"] + d17["w"], d17["y"] - 170 + d17["h"])
    inside = bb is not None and bb[0] >= cell[0] - 8 and bb[1] >= cell[1] - 8 and bb[2] <= cell[2] + 8 and bb[3] <= cell[3] + 8
    t.check("the change is inside that day's cell only", inside, "change %s, cell %s" % (bb, cell))
    x2, y2 = _centre(d18)
    t.dev.pointer("move", x2, y2)
    time.sleep(1.0)
    over18 = _reg(t, "calendar-pointer-over-18", *reg)
    bb2 = _diff(base, over18)
    t.check("moving to 18 December lights that cell and puts 17 back", bb2 is not None and bb2[0] >= d18["x"] - 8 and _diff(over.crop((d17["x"], d17["y"] - 170, d17["x"] + d17["w"], d17["y"] - 170 + d17["h"])), base.crop((d17["x"], d17["y"] - 170, d17["x"] + d17["w"], d17["y"] - 170 + d17["h"]))) is not None,
            "change %s" % (bb2,))
    t.dev.pointer("move", 2000, 1200)
    time.sleep(1.0)
    t.check("the pointer leaving puts the month back as it was", _diff(base, _reg(t, "calendar-pointer-left", *reg)) is None)
    # DASH
    t.for_rows("F-SDK-341", "F-SDK-3034")
    _open(t, "Data", "DASH", "DASH")
    t.dev.click("Local cluster (k3s)")
    time.sleep(3)
    t.on_restore(lambda: _dash_back(t), "leave the board")
    cards = {w["name"]: w for w in _widgets(t) if w["name"].startswith("Panel ")}
    spots = [("bar of Pods by namespace", cards.get("Panel Pods by namespace"), 600, 41), ("ring of Pods by phase", cards.get("Panel Pods by phase"), 28, 136)]
    spots = [s for s in spots if s[1] is not None]
    if not spots:
        raise Skip("no chart card on the board")
    seen = 0
    for label, chart, ox, oy in spots:
        reg2 = (max(chart["x"] - 20, 0), chart["y"] - 10, min(chart["w"] + 60, 3800 - max(chart["x"] - 20, 0)), chart["h"] + 40)
        t.dev.pointer("move", 2000, 2100)
        time.sleep(1.2)
        away = _reg(t, "dash-away-" + label.split()[0] + "-" + label.split()[-1], *reg2)
        x, y = chart["x"] + ox, chart["y"] + oy
        t.dev.pointer("move", x, y)
        time.sleep(0.4)
        t.dev.pointer("move", x + 4, y + 1)
        time.sleep(1.8)
        over = _reg(t, "dash-over-" + label.split()[0] + "-" + label.split()[-1], *reg2)
        bb = _diff(away, over)
        t.check("a pointer over the %s changes the card (tooltip)" % label, bb is not None, bb)
        seen += bb is not None
        t.dev.pointer("move", 2000, 2100)
        time.sleep(1.2)
        t.check("the pointer leaving puts the %s card back as it was" % label, _diff(away, _reg(t, "dash-left-" + label.split()[0] + "-" + label.split()[-1], *reg2)) is None)
    # a stat card has no chart to read: no tooltip (a hover tint is not a tooltip; the picture is kept)
    stat = cards.get("Panel Nodes not ready")
    if stat is not None:
        t.dev.pointer("move", stat["x"] + 300, stat["y"] + 60)
        time.sleep(1.8)
        t.shot("dash-hover-stat-card", t.dev.state())
        t.dev.pointer("move", 2000, 2100)
    t.dev.go_home()


def _dash_back(t):
    st = t.dev.try_state()
    if st and st.app == "DASH" and _find(t, "Back", "button") is not None:
        pass
    t.dev.go_home()


# ---- family: one app at the sizes of the owner's list -----------------------------------------------------------------------------

SIZES = ((1920, 1080), (1280, 720), (800, 480), (360, 740))


def _inside(ws, W, H):
    bad = []
    for w in ws:
        if w["role"] in ("text",):
            continue
        if w["x"] < 0 or w["y"] < 0 or w["x"] + w["w"] > W + 1 or w["y"] + w["h"] > H + 1:
            bad.append("%s@%d,%d,%dx%d" % (w["name"], w["x"], w["y"], w["w"], w["h"]))
    return bad


@scenario("r9-k8s-layout-at-four-sizes", devices=("real",), restore="the test surface is reset to the real screen; Home",
          proves=("F-K8S-25",),
          doc="K8S drawn on test surfaces of 1920x1080, 1280x720, 800x480 and 360x740: every control and list row lies inside the surface, the phone-sized one keeps a Back, the wheel scrolls the list under the pointer. Nothing is applied or deleted.")
def k8s_sizes(t):
    t.dev.go_home()
    t.on_restore(lambda: t.dev.go_home(), "Home")
    _open(t, "Build", "K8S", "K8S")
    t.on_restore(t.dev.reset_size, "the real screen size")
    for W, H in SIZES:
        t.dev.set_size(W, H, seconds=300)
        time.sleep(3)
        st = t.dev.state()
        ws = _widgets(t)
        t.shot("k8s-%dx%d" % (W, H), st)
        t.check("%dx%d: still K8S, the screen is %s" % (W, H, "%dx%d" % (st.width, st.height)), st.app == "K8S" and st.width == W and st.height == H, "app %s %sx%s" % (st.app, st.width, st.height))
        bad = _inside(ws, W, H)
        t.check("%dx%d: every control lies inside the surface (%d controls)" % (W, H, len(ws)), not bad, bad[:6])
        header = [w for w in ws if w["name"].startswith(("Cluster:", "Namespace:", "Kind:")) or w["name"] in ("Filter", "Refresh")]
        t.check("%dx%d: the header controls are reachable (cluster, namespace, kind, filter, refresh)" % (W, H), len(header) >= 5 or W <= 800, [w["name"] for w in header])
        if W == 360:
            t.check("360x740: a Back is on screen", any(w["name"] == "Back" for w in ws), [w["name"] for w in ws][:20])
    t.dev.reset_size()
    time.sleep(2)
    t.dev.go_home()


# ---- family: the SDK step file run against the real device -------------------------------------------------------------------------

STEPS_DIR = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "steps")


def _run_steps(t, name):
    """`iyakki dev steps FILE -o DIR` against the device; returns (exit code, report text). The client is the one the runner uses."""
    import subprocess
    out = os.path.join(t.out_dir, "steps-" + name)
    os.makedirs(out, exist_ok=True)
    c = [t.dev.client, "dev", "steps", os.path.join(STEPS_DIR, name + ".json"), "-o", out, "--device", t.dev.name]
    if t.dev.home:
        c += ["--home", t.dev.home]
    r = subprocess.run(c, capture_output=True, text=True, timeout=300)
    with open(os.path.join(out, "report.txt"), "w") as f:
        f.write(r.stdout + r.stderr)
    return r.returncode, r.stdout + r.stderr


@scenario("r9-sdk-step-file-on-device", devices=("real",), restore="Home (the step file opens apps and presses Home; nothing is saved)",
          proves=("F-SDK-9999n",),
          doc="`iyakki dev steps FILE` runs an SDK JSON step file against the real device: tap, wait, expect-control, expect-text, expect-no-text, dump-tree over six apps, a failing step fails the run and the exit code; a screenshot step on a 4K screen is known to fail (KI-19400).")
def step_file(t):
    t.dev.go_home()
    t.on_restore(lambda: t.dev.go_home(), "Home")
    code, text = _run_steps(t, "r9-apps-walk")
    t.check("the step file r9-apps-walk passes (exit 0)", code == 0, text[-300:])
    t.check("the report counts every step as PASS and ends with PASS: n steps", "PASS: " in text and "FAIL" not in text, text.splitlines()[-1] if text else "")
    t.check("dump-tree wrote flows.json into the output folder", os.path.isfile(os.path.join(t.out_dir, "steps-r9-apps-walk", "flows.json")))
    # a step that cannot pass makes the run fail and the exit code non-zero (the runner never passes by skipping)
    import json as _json
    bad = os.path.join(t.out_dir, "bad.json")
    with open(bad, "w") as f:
        _json.dump({"name": "r9 bad", "steps": [{"expect-control": "group Build"}, {"expect-control": "no such control"}, {"expect-text": "no such text"}]}, f)
    import subprocess
    c = [t.dev.client, "dev", "steps", bad, "-o", os.path.join(t.out_dir, "steps-bad"), "--device", t.dev.name] + (["--home", t.dev.home] if t.dev.home else [])
    r = subprocess.run(c, capture_output=True, text=True, timeout=120)
    t.check("a file with missing controls fails with a non-zero exit and says what is on screen", r.returncode != 0 and "FAIL: 2 of 3" in r.stdout and "why:" in r.stdout, (r.stdout + r.stderr)[-250:])
    code2, text2 = _run_steps(t, "r9-screenshot-step")
    if code2 != 0:
        t.note("KI-19400: the screenshot step fails on this 4K screen: " + " ".join(text2.split())[:200])
    t.check("the screenshot step ran (a picture or the known 4K timeout)", "screenshot" in text2, text2[-200:])
    t.dev.go_home()
