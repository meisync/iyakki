"""Round 9 device scenarios (lane hp-t7, HP Pavilion 16 on a 1920x1200 screen, no model on this machine): rows that come in families, each run once on the real screen.
Families: pointer hover (a day of the month, pictures compared), the task bar on the launcher, the Settings tree's `More (n)` rows (open, page in use, close, search),
the keyboard walk (Tab on FIREWALL, CHECK-UP, USAGE: RED, KI-9700 still happens), CHAT with no model (the pending message the rows promise: RED) and the model chooser's ways out.
Nothing is installed, saved, sent or changed; the test surface is never used here. Loaded by builtin_scenarios.load_python_scenarios."""
import os
import re
import time

import devui
from devui import Skip, scenario


def raw(t, label):
    """The whole screen at full size as a picture (PIL image), also kept as evidence."""
    t.dev.counter += 1
    os.makedirs(t.dev.scenario_dir, exist_ok=True)
    path = os.path.join(t.dev.scenario_dir, "%02d-%s.png" % (t.dev.counter, label))
    t.dev.run(["screenshot", "-o", path], retries=1, timeout=60)
    t.shots.append(devui.Shot(path, label, t.dev.counter, t.dev.state()))
    return devui.Image.open(path).convert("RGB")


def same(a, b, box):
    if not devui.HAVE_PIL:
        return None
    return devui.ImageChops.difference(a.crop(box), b.crop(box)).getbbox() is None


def box_of(w, pad=0):
    return (w.x + pad, w.y + pad, w.x + w.w - pad, w.y + w.h - pad)


def group_tile(t, group, tile):
    t.dev.go_home()
    if t.dev.state().button("group " + group):
        t.dev.click("group " + group)
        time.sleep(1.2)
    if not devui.wait_button(t.dev, tile):
        raise Skip("no %s tile in the group %s" % (tile, group))
    t.dev.click(tile)
    time.sleep(2.5)


@scenario("r9-calendar-hover-day", devices=("real",), restore="the pointer is moved off the month; nothing is pressed",
          proves=("F-SDK-2494", "F-SDK-341"),
          doc="CALENDAR at the real screen size: the pointer over a day tints that day (pictures compared), moving to the next day moves the tint with no trail, leaving puts the month back.")
def calendar_hover(t):
    group_tile(t, "Ask & Create", "CALENDAR")
    t.dev.wait_for(app="Calendar", timeout=15)
    st = t.dev.state()
    t.shot("month", st)
    days = [w for w in st.widgets if w.role == "button" and re.fullmatch(r"\d{1,2}", w.name) and 80 <= w.w <= 200 and 60 <= w.h <= 140]
    if len(days) < 14:
        raise Skip("the month grid is not drawn as day buttons (%d found)" % len(days))
    days.sort(key=lambda w: (w.y, w.x))
    a, b = days[16], days[17]  # two neighbours in the third week
    t.on_restore(lambda: t.dev.pointer("move", 1500, 900), "the pointer off the month")
    t.dev.pointer("move", 1500, 900)
    time.sleep(1.0)
    p0 = raw(t, "pointer-away")
    t.dev.pointer("move", a.x + a.w // 2, a.y + a.h // 2)
    time.sleep(1.0)
    p1 = raw(t, "over-day-%s" % a.name)
    t.dev.pointer("move", b.x + b.w // 2, b.y + b.h // 2)
    time.sleep(1.0)
    p2 = raw(t, "over-day-%s" % b.name)
    t.dev.pointer("move", 1500, 900)
    time.sleep(1.0)
    p3 = raw(t, "pointer-away-again")
    A, B = box_of(a, 4), box_of(b, 4)
    t.check("hover: the day under the pointer (%s) is drawn differently from when the pointer is away" % a.name, same(p0, p1, A) is False)
    t.check("hover: the next day (%s) is not tinted while the pointer is on %s" % (b.name, a.name), same(p0, p1, B) is True)
    t.check("hover: the pointer on the next day (%s) tints it" % b.name, same(p1, p2, B) is False)
    t.check("hover: and the first day (%s) is back as it was: no trail" % a.name, same(p0, p2, A) is True)
    t.check("hover: the pointer away: both days are exactly as at the start", same(p0, p3, A) is True and same(p0, p3, B) is True)
    t.check("hover: still Calendar and nothing was pressed (no form, no dialog)", t.dev.state().app.lower() == "calendar")


@scenario("r9-taskbar-on-launcher", devices=("real",), restore="the app is brought back and left with Back, Home",
          proves=("F-SDK-9974",),
          doc="CALENDAR sent to the background: Home shows a chip for it at the bottom with the pointer in the middle of the screen (no send button there); a click on the chip brings the app back.")
def taskbar_launcher(t):
    group_tile(t, "Ask & Create", "CALENDAR")
    t.dev.wait_for(app="Calendar", timeout=15)
    t.dev.pointer("move", 960, t.dev.state().height - 1)
    time.sleep(1.2)
    t.check("task bar: in the app the bar comes out at the bottom edge with Send to background", t.dev.state().button("Send to background") is not None)
    t.dev.click("Send to background")
    time.sleep(2.0)
    t.dev.pointer("move", 960, 500)
    time.sleep(3.0)
    h = t.dev.state()
    t.check("task bar: Home is in front", h.app.lower() == "home", h.app)
    t.note("pointer in the middle, 3 s after: chips shown = %s" % any(w.name.startswith("Bring back") for w in h.widgets))
    t.dev.pointer("move", 960, h.height - 1)
    time.sleep(1.5)
    h = t.dev.state()
    t.shot("home-with-chip", h)
    chip = next((w for w in h.widgets if w.role == "button" and re.match(r"Bring back CALENDAR", w.name, re.I)), None)
    t.check("task bar: Home lists the background app as a chip when the pointer is at the bottom edge", chip is not None)
    t.check("task bar: the launcher bar has chips only: no Send to background button", not any(w.name == "Send to background" for w in h.widgets))
    t.check("task bar: the chip is inside the screen", chip is not None and chip.x >= 0 and chip.y + chip.h <= h.height and chip.x + chip.w <= h.width)
    if chip is None:
        return
    t.dev.click(chip.name)
    time.sleep(2.0)
    t.check("task bar: one click on the chip brings Calendar back", t.dev.state().app.lower() == "calendar")
    t.dev.go_home()


def tree_items(st):
    return [w for w in sorted(st.widgets, key=lambda w: w.y) if w.role == "item" and w.x < 320]


def more_rows(st):
    return [w for w in tree_items(st) if re.fullmatch(r"More \(\d+\)", w.name)]


@scenario("r9-settings-tree-more-rows", devices=("real",), restore="the search box is emptied, the tree's More rows are shut again, Home",
          proves=("F-SDK-9923",),
          doc="Settings page tree: a `More (n)` row opens n more pages and closes them again, the page in use stays and is not counted, a search finds a page that is behind a More row.")
def settings_more(t):
    t.dev.go_home()
    t.dev.key("s")
    t.dev.wait_for(app="Settings", timeout=20)
    time.sleep(1.5)
    t.dev.settings_clear_search()
    time.sleep(0.8)
    st = t.dev.state()
    mores = more_rows(st)
    if not mores:
        raise Skip("no More (n) row in the Settings tree")
    t.shot("tree-closed", st)
    t.check("tree: a branch is built with a limit: at least two `More (n)` rows exist (%s)" % ", ".join(w.name for w in mores), len(mores) >= 2)
    before = len(tree_items(st))
    m = mores[0]
    n = int(re.search(r"\d+", m.name).group(0))
    names0 = {w.name for w in tree_items(st)}
    t.dev.click(m.name)
    time.sleep(1.2)
    a = t.dev.state()
    t.shot("tree-opened", a)
    names1 = {w.name for w in tree_items(a)}
    new = sorted(names1 - names0)
    t.on_restore(lambda: None, "More rows are left as the tree keeps them")
    t.check("tree: the More (%d) row opened exactly %d more pages (the list shows %d rows at most, so the new names are counted)" % (n, n, before), len(new) == n, "new %r" % new)
    opened = [w for w in tree_items(a) if w.name in new][0]
    t.dev.tap(opened.x + 100, opened.y + opened.h // 2, label=opened.name)
    time.sleep(1.8)
    b = t.dev.state()
    sel = [w.name for w in tree_items(b) if "selected" in w.flags]
    mm = [w for w in more_rows(b)]
    t.shot("page-in-use", b)
    t.check("tree: a page behind More opens (it is the selected row: %r)" % sel, opened.name in sel)
    t.check("tree: the page in use is not counted in the row: it now says More (%d)" % (n - 1), any(w.name == "More (%d)" % (n - 1) for w in mm), "%r" % [w.name for w in mm])
    row = next(w for w in mm if w.name == "More (%d)" % (n - 1))
    t.dev.click(row.name)
    time.sleep(1.2)
    c = t.dev.state()
    t.shot("tree-closed-again", c)
    still = [w.name for w in tree_items(c) if "selected" in w.flags]
    others = [x for x in new if x != opened.name]
    t.check("tree: the second tap on the More row shut the others again", not any(w.name in others for w in tree_items(c)), "%r" % [w.name for w in tree_items(c) if w.name in others])
    t.check("tree: the page in use stays in the list while the rest is shut", opened.name in still, "%r" % still)
    # a search match behind a More row is shown
    t.dev.settings_find(others[0])
    time.sleep(1.2)
    d = t.dev.state()
    t.shot("search-match", d)
    t.check("tree: a search for a page behind a More row shows that page (%s)" % others[0], any(w.name == others[0] for w in tree_items(d)))
    t.dev.settings_clear_search()
    time.sleep(0.8)
    t.dev.go_home()


def firewall_open(t):
    group_tile(t, "Devices & System", "FIREWALL")
    t.dev.wait_for(app="Firewall", timeout=15)
    time.sleep(1.0)


@scenario("r9-keyboard-walk-tab-ring", devices=("real",), restore="Home; nothing is changed (Settings may be opened by Enter)",
          proves=("F-SDK-284", "F-SDK-3803", "F-SDK-7487"),
          doc="Tab on FIREWALL, CHECK-UP and USAGE: the walk should put a focus ring on the first button and Tab again on the next; Enter then presses the one with the ring (KI-9700: it does not on the dev client's Tab).")
def keyboard_walk(t):
    area = lambda st: (0, 50, st.width, st.height)
    firewall_open(t)
    st = t.dev.state()
    p0 = raw(t, "firewall-before-tab")
    btns = [w for w in st.widgets if w.role == "button" and w.y > 40 and w.y < 200 and w.name in ("Open the rules", "Read again")]
    t.check("walk: FIREWALL has its two buttons on the screen (Open the rules, Read again)", len(btns) == 2, "%r" % [w.name for w in btns])
    t.dev.key("Tab")
    time.sleep(0.8)
    p1 = raw(t, "firewall-after-tab-1")
    t.check("walk: FIREWALL: one Tab draws a focus ring (the picture below the top bar changes)", same(p0, p1, area(st)) is False)
    t.dev.key("Tab")
    time.sleep(0.8)
    p2 = raw(t, "firewall-after-tab-2")
    t.check("walk: FIREWALL: the second Tab moves the ring (the picture differs from after the first)", same(p1, p2, area(st)) is False)
    t.dev.key("Enter")
    time.sleep(2.0)
    app = t.dev.state().app.lower()
    t.check("walk: FIREWALL: Tab, Tab, Enter presses the SECOND button (Read again): Firewall stays in front (KI-9700: Settings opened, the first button)", app == "firewall", app)
    for tile, name in (("CHECK-UP", "Check-up"), ("USAGE", "Usage")):
        grp = "Devices & System" if tile == "CHECK-UP" else "Data"
        group_tile(t, grp, tile)
        time.sleep(1.5)
        s = t.dev.state()
        q0 = raw(t, tile.lower() + "-before-tab")
        t.dev.key("Tab")
        time.sleep(0.8)
        q1 = raw(t, tile.lower() + "-after-tab")
        t.check("walk: %s: one Tab draws a focus ring (the picture below the top bar changes)" % tile, same(q0, q1, area(s)) is False)
    t.dev.go_home()


@scenario("r9-chat-no-model-pending-and-chooser", devices=("real",), restore="a new chat drops the typed line; no model is chosen; nothing leaves the machine",
          proves=("F-SDK-7496", "F-SDK-8303", "F-SDK-7490m"),
          doc="CHAT on a machine with no model: a typed line sent is held as a pending message (count chip `Not sent: 1`, buttons Edit 1 and Drop 1) and not shown as a red line (RED: the red line shows); the model chooser closes by Close, Esc and a tap outside, choosing nothing.")
def chat_no_model(t):
    group_tile(t, "Ask & Create", "CHAT")
    t.dev.wait_for(app="Chat", timeout=15)
    time.sleep(1.5)
    t.on_restore(lambda: t.dev.click("+ New chat"), "a new chat drops the line")
    st = t.dev.state()
    chip = next((w for w in st.widgets if w.role == "button" and w.name.startswith("Model")), None)
    if chip is None:
        raise Skip("no Model chip")
    t.dev.click(chip.name)
    time.sleep(2.0)
    c = t.dev.state()
    t.shot("chooser-open", c)
    close = next((w for w in c.widgets if w.role == "button" and w.name == "Close"), None)
    t.check("chooser: a Close button is in the panel", close is not None)
    t.check("chooser: a panel and the area outside it are there (a tap outside can close)", any(w.name == "panel" for w in c.widgets) and any(w.name == "outside the chooser" for w in c.widgets))
    t.dev.key("Esc")
    time.sleep(1.2)
    t.check("chooser: Esc closes it, Chat stays in front", not any(w.name == "panel" for w in t.dev.state().widgets) and t.dev.state().app.lower() == "chat")
    t.dev.click(next(w.name for w in t.dev.state().widgets if w.role == "button" and w.name.startswith("Model")))
    time.sleep(1.5)
    out = next((w for w in t.dev.state().widgets if w.name == "outside the chooser"), None)
    if out:
        t.dev.tap(out.x + 100, out.y + out.h - 100, label="outside the chooser")
        time.sleep(1.2)
    t.check("chooser: a tap outside the panel closes it", not any(w.name == "panel" for w in t.dev.state().widgets))
    t.dev.click(next(w.name for w in t.dev.state().widgets if w.role == "button" and w.name.startswith("Model")))
    time.sleep(1.5)
    t.dev.click("Close")
    time.sleep(1.2)
    t.check("chooser: the Close button closes it", not any(w.name == "panel" for w in t.dev.state().widgets))
    t.check("chooser: no model was chosen (the chip still says Model)", any(w.role == "button" and w.name.startswith("Model") for w in t.dev.state().widgets))
    # a line sent with no model
    t.dev.click("message field") if t.dev.state().button("message field") else None
    t.dev.text("r9 held line")
    time.sleep(0.8)
    t.dev.click("Send")
    time.sleep(2.0)
    s = t.dev.state()
    t.shot("after-send", s)
    names = [w.name for w in s.widgets]
    t.check("pending: a count chip `Not sent: 1` is on the screen (KI-19500: absent)", any(re.match(r"Not sent", n) for n in names), "%r" % [n for n in names if "ent" in n][:6])
    t.check("pending: buttons Edit 1 and Drop 1 are on the screen (KI-19500: absent)", "Edit 1" in names and "Drop 1" in names)


def ftap(t, w):
    """A finger tap: a synthetic finger that goes down and up in one place (`dev input drag X Y X Y --finger`), touch events, never a mouse click."""
    t.dev.drag(w.x + w.w // 2, w.y + w.h // 2, w.x + w.w // 2, w.y + w.h // 2, ms=60, finger=True)
    time.sleep(1.0)


def named(st, name):
    return next((w for w in st.widgets if w.name == name), None)


@scenario("r9-finger-tap-tabs-and-form", devices=("real",), restore="the form is cancelled, the Calendar tab is back, Home; nothing is saved",
          proves=("F-SDK-442", "F-SDK-444"),
          doc="CALENDAR by a synthetic finger: a tap on a tab switches it, a 60 px finger drag that starts on a tab does not; a tap on + Event opens the form, a tap behind the panel does nothing and keeps it open, a tap on Cancel closes it once and saves nothing.")
def finger_tab_form(t):
    group_tile(t, "Ask & Create", "CALENDAR")
    t.dev.wait_for(app="Calendar", timeout=15)
    time.sleep(1.0)
    st = t.dev.state()
    cal, clk = named(st, "Calendar"), named(st, "Clock & alarms")
    if not (cal and clk):
        raise Skip("no Calendar and Clock & alarms tabs")
    has = lambda s, name: any(w.name.startswith(name) for w in s.widgets)
    t.check("tabs: the Calendar tab is open (the + Event button is there)", has(st, "+ Event"))
    t.on_restore(lambda: ftap(t, named(t.dev.state(), "Calendar")) if named(t.dev.state(), "Calendar") else None, "the Calendar tab")
    t.dev.drag(clk.x + 5, clk.y + 14, clk.x + 65, clk.y + 14, ms=300, finger=True)
    time.sleep(1.0)
    t.check("tabs: a 60 px finger drag that starts on the Clock & alarms tab does not switch it", has(t.dev.state(), "+ Event") and not has(t.dev.state(), "+ Alarm"))
    ftap(t, clk)
    s2 = t.dev.state()
    t.shot("clock-tab", s2)
    t.check("tabs: a finger tap on Clock & alarms switches to it (+ Alarm is there)", has(s2, "+ Alarm") and not has(s2, "+ Event"))
    ftap(t, named(s2, "Calendar"))
    s3 = t.dev.state()
    t.check("tabs: a finger tap on Calendar switches back, once", has(s3, "+ Event") and not has(s3, "+ Alarm"))
    ftap(t, named(s3, "+ Event (n)") or next(w for w in s3.widgets if w.name.startswith("+ Event")))
    f = t.dev.state()
    t.shot("form-open", f)
    t.check("form: a finger tap on + Event opens the New event form (a backdrop and a Cancel and Save)", named(f, "backdrop") is not None and named(f, "Cancel") is not None and named(f, "Save") is not None)
    t.dev.drag(150, 500, 150, 500, ms=60, finger=True)
    time.sleep(1.0)
    g = t.dev.state()
    t.shot("tap-behind", g)
    t.check("form: a finger tap on the dimmed month behind the panel (150,500) does not close the form", named(g, "backdrop") is not None and named(g, "Save") is not None)
    ftap(t, named(t.dev.state(), "Cancel"))
    h = t.dev.state()
    t.shot("form-closed", h)
    t.check("form: a finger tap on Cancel closes the form once (no backdrop, still Calendar)", named(h, "backdrop") is None and h.app.lower() == "calendar")
    t.dev.go_home()
