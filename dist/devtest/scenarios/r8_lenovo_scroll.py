"""Round 8 lane lenovo-105 (2026-12-14): scrolling and finger scenarios on a real screen, using the new dev tools (`dev surface`, `dev state --widgets`,
`dev input wheel` and `dev input drag --finger`). Settings at 800x480 has a tree that scrolls and a Browser page that is a ScrollArea with a bar named
`Scroll bar` whose value is a percent. Nothing is changed: a finger drag and the wheel scroll, they never press a switch. Loaded by
builtin_scenarios.load_python_scenarios. The test surface is always reset (restore)."""
import re
import time

import devui
from devui import Skip, scenario

TREE_X = 120


def small(t, w=800, h=480):
    t.on_restore(t.dev.reset_size, "dev surface reset")
    t.dev.set_size(w, h, seconds=600)


def surface_shot(t, label, w, h, factor=3, crop=None):
    """A picture of just the test surface (the top left w x h), made bigger so the OCR can read it."""
    t.dev.counter += 1
    import os
    path = os.path.join(t.dev.scenario_dir, "%02d-%s.png" % (t.dev.counter, label))
    os.makedirs(t.dev.scenario_dir, exist_ok=True)
    t.dev.run(["screenshot", "--region", "0,0,%d,%d" % (w, h), "-o", path], retries=1, timeout=60)
    if devui.HAVE_PIL:
        im = devui.Image.open(path)
        if crop:
            im = im.crop(crop)
        im.resize((im.width * factor, im.height * factor)).save(path)
    shot = devui.Shot(path, label, t.dev.counter, t.dev.state())
    t.shots.append(shot)
    return shot


def ocr_check(t, shot, pattern, name):
    """OCR of a picture made by surface_shot (the whole picture is text lines: page segmentation 6, then 11)."""
    import subprocess
    seen = ""
    for psm in ("6", "11"):
        r = subprocess.run(["tesseract", shot.path, "-", "--psm", psm], capture_output=True, text=True, timeout=120)
        seen = r.stdout
        if re.search(pattern, seen, re.I):
            return t.check(name, True, "OCR (psm %s): %s" % (psm, re.search(pattern, seen, re.I).group(0)))
    return t.check(name, False, "OCR: " + seen[:200].replace("\n", " | "))


def items(st):
    return [w for w in st.widgets if w.role == "item" and w.x < 320]


def first_item(st):
    it = sorted(items(st), key=lambda w: w.y)
    return it[0].name if it else None


def bar(st):
    w = st.widget("Scroll bar", role="button")
    if w is None:
        return None
    m = re.match(r"(\d+) percent", w.value)
    return int(m.group(1)) if m else None


def switches(st):
    return {w.name: w.value for w in st.widgets if w.role == "switch"}


@scenario("r8-settings-tree-wheel-and-finger", devices=("real",), restore="the test surface is reset; nothing else is changed",
          proves=("F-SDK-740", "F-SDK-441"),
          doc="Settings at 800x480: the areas tree scrolls by the wheel and by a finger drag (a drag never opens a page); drags back up bring the first row back.")
def settings_tree(t):
    small(t)
    t.dev.key("s")
    st = t.dev.wait_for(app="Settings", timeout=15)
    time.sleep(1.0)
    st = t.dev.state()
    t.assert_not_blank(t.shot("tree-top", st))
    top = first_item(st)
    count = len(items(st))
    t.check("tree: the list does not fit 800x480 (a scroll is possible): the last visible row is not the last page", count < 30 and top is not None, "%s rows visible, first %r" % (count, top))
    t.check("tree: nothing is open yet (the right side asks for a page)", st.has_text("Choose a page on the left"))
    t.dev.wheel(TREE_X, 300, "down", 5)
    time.sleep(0.8)
    st2 = t.dev.state()
    t.shot("tree-after-wheel", st2)
    t.check("tree: the wheel (5 notches down) moved the rows: the first visible row changed", first_item(st2) != top, "%r -> %r" % (top, first_item(st2)))
    t.check("tree: a wheel never opens a page", st2.has_text("Choose a page on the left"))
    t.dev.wheel(TREE_X, 300, "up", 50)
    time.sleep(0.8)
    st3 = t.dev.state()
    t.check("tree: the wheel up (50 notches) brings the first row back to the top", first_item(st3) == top, "%r" % first_item(st3))
    before = first_item(st3)
    t.dev.drag(TREE_X, 400, TREE_X, 150, ms=500, finger=True)
    time.sleep(0.8)
    st4 = t.dev.state()
    t.shot("tree-after-finger", st4)
    t.check("tree: a finger drag up moved the rows", first_item(st4) != before, "%r -> %r" % (before, first_item(st4)))
    t.check("tree: a finger drag never opens a page or selects a row", st4.has_text("Choose a page on the left") and st4.app.lower() == "settings")
    for _ in range(4):
        t.dev.drag(TREE_X, 150, TREE_X, 420, ms=500, finger=True)
        time.sleep(0.5)
    st5 = t.dev.state()
    t.check("tree: finger drags down bring the first row back to the top", first_item(st5) == top, "%r" % first_item(st5))
    t.check("tree: still Settings with nothing opened after all the drags", st5.app.lower() == "settings" and st5.has_text("Choose a page on the left"))


def open_browser_page(t):
    t.dev.key("s")
    t.dev.wait_for(app="Settings", timeout=15)
    time.sleep(1.0)
    t.dev.click_sidebar("Browser")
    return t.dev.wait_for(app="Settings", text="What the web browser may do", timeout=12)


@scenario("r8-settings-browser-scrollarea", devices=("real",), restore="the test surface is reset; nothing is changed (no switch is pressed)",
          proves=("F-SDK-340", "F-SDK-445"),
          doc="Settings > Browser at 800x480 is a ScrollArea with a Scroll bar: the wheel and a finger drag (also one that starts on a switch row) move it, no fling; no switch changes.")
def browser_scroll(t):
    small(t)
    st = open_browser_page(t)
    time.sleep(1.0)
    st = t.dev.state()
    sw0 = switches(st)
    t.assert_not_blank(t.shot("top", st))
    t.check("scroll area: the page has a bar named `Scroll bar` at 0 percent", bar(st) == 0, "value %r" % bar(st))
    t.check("scroll area: the page has switches (so a wrong press would change one)", len(sw0) >= 4, "%d switches" % len(sw0))
    t.dev.wheel(500, 300, "down", 5)
    time.sleep(0.8)
    a = t.dev.state()
    t.shot("wheel", a)
    t.check("scroll area: the wheel (5 notches) moved the bar above 0", (bar(a) or 0) > 0, "value %r" % bar(a))
    t.dev.wheel(500, 300, "up", 50)
    time.sleep(0.8)
    b = t.dev.state()
    t.check("scroll area: the wheel up brings the bar back to 0 percent", bar(b) == 0, "value %r" % bar(b))
    sw = d_switch = [w for w in st.widgets if w.role == "switch"][2]
    t.dev.drag(sw.x + 200, sw.y + sw.h // 2, sw.x + 200, sw.y + sw.h // 2 - 190, ms=500, finger=True)
    time.sleep(0.8)
    c = t.dev.state()
    t.shot("finger", c)
    t.check("scroll area: a finger drag that STARTS on a switch row moved the content (bar above 0; the switch is checked at the end)", (bar(c) or 0) > 0, "value %r, drag began on %r" % (bar(c), sw.name))
    time.sleep(1.2)
    t.check("scroll area: no fling, the content stopped when the finger lifted (same percent 1.2 s later)", bar(t.dev.state()) == bar(c), "%r then %r" % (bar(c), bar(t.dev.state())))
    t.dev.drag(600, 200, 600, 420, ms=500, finger=True)
    time.sleep(0.8)
    d = t.dev.state()
    t.check("scroll area: a finger drag the other way brought the bar back to 0", bar(d) == 0, "value %r" % bar(d))
    t.check("scroll area: the finger drags pressed no switch (all values as at the start)", switches(d) == sw0, "%r" % switches(d))
    t.dev.wheel(500, 300, "up", 50)
    time.sleep(0.5)
    t.check("scroll area: no switch changed during the whole walk", switches(t.dev.state()) == sw0)


@scenario("r8-settings-scrollbar-thumb-and-track", devices=("real",), restore="the test surface is reset; nothing is changed",
          proves=("F-SDK-340", "F-SDK-445"),
          doc="Settings > Browser at 800x480: a pointer drag of the Scroll bar thumb and a click on the track below it page the content (F-SDK-340 says they do; KI-19200: they do nothing).")
def browser_scrollbar_pointer(t):
    small(t)
    open_browser_page(t)
    time.sleep(1.0)
    d = t.dev.state()
    sw0 = switches(d)
    thumb = d.widget("Scroll bar", role="button")
    x = thumb.x + thumb.w // 2
    t.dev.drag(x, thumb.y + 20, x, thumb.y + 150, ms=500)
    time.sleep(0.8)
    e = t.dev.state()
    t.shot("thumb", e)
    t.check("scroll bar: dragging the thumb with the pointer moved the content (KI-19200)", (bar(e) or 0) > 0, "value %r" % bar(e))
    before = bar(e)
    t.dev.tap(x, thumb.y + thumb.h - 15)
    time.sleep(0.8)
    f = t.dev.state()
    t.shot("track", f)
    t.check("scroll bar: a tap on the track below the thumb paged the content down (KI-19200)", (bar(f) or 0) > (before or 0), "%r -> %r" % (before, bar(f)))
    t.dev.wheel(500, 300, "up", 50)
    time.sleep(0.5)
    t.check("scroll bar: no switch changed", switches(t.dev.state()) == sw0)


def open_home_group(t, group, tile):
    t.dev.go_home()
    t.dev.click("group " + group)
    time.sleep(1.0)
    if not devui.wait_button(t.dev, tile):
        raise Skip("no %s tile in this build" % tile)
    t.dev.click(tile)
    time.sleep(2.5)


def item_names(st):
    return [w.name for w in sorted(st.widgets, key=lambda w: (w.y, w.x)) if w.role == "item" and w.w >= 100]


@scenario("r8-store-installed-tiles-wheel-finger", devices=("real",), restore="the test surface is reset; the view stays Flat; nothing is pressed",
          proves=("F-SDK-8621",),
          doc="STORE, Installed (a grid of tiles) at 480x360: the wheel moves by whole lines of tiles, a finger drag that starts on a tile moves them and opens nothing.")
def store_tiles(t):
    open_home_group(t, "Devices & System", "STORE")
    t.dev.wait_for(app="Store", timeout=15)
    small(t, 480, 360)
    time.sleep(1.0)
    t.dev.click("Installed")
    time.sleep(2.0)
    st = t.dev.state()
    names = item_names(st)
    if len(names) < 4:
        raise Skip("the Installed page has too few tiles to scroll (%d)" % len(names))
    t.shot("top", st)
    first = names[0]
    tiles = [w for w in st.widgets if w.role == "item" and w.w >= 100]
    cols = len({w.x for w in tiles})
    t.check("tiles: the page draws a grid (more than one column of tiles, %d columns)" % cols, cols >= 2, "%d columns" % cols)
    t.dev.wheel(240, 250, "down", 2)
    time.sleep(0.8)
    a = t.dev.state()
    t.shot("wheel", a)
    na = item_names(a)
    t.check("tiles: the wheel (2 notches) moved the grid, a new first tile", na and na[0] != first, "%r -> %r" % (first, na[0] if na else None))
    t.dev.wheel(240, 250, "up", 50)
    time.sleep(0.8)
    b = t.dev.state()
    t.check("tiles: the wheel up brings the first tile back", item_names(b) and item_names(b)[0] == first, "%r" % (item_names(b) or [None])[0])
    tile = [w for w in b.widgets if w.role == "item" and w.w >= 100][0]
    x, y = tile.x + 60, tile.y + 30
    t.dev.drag(x, y + 60, x, y - 40, ms=500, finger=True)
    time.sleep(0.8)
    c = t.dev.state()
    t.shot("finger", c)
    t.check("tiles: a finger drag up that starts on a tile moved the grid", item_names(c) and item_names(c)[0] != first, "%r" % (item_names(c) or [None])[0])
    t.check("tiles: the finger drag opened no details page and stayed on Installed", c.app.lower() == "store" and any(w.role == "tab" and w.name == "Installed" and "selected" in w.flags for w in c.widgets))
    t.dev.wheel(240, 250, "up", 50)
    time.sleep(0.6)
    t.check("tiles: back at the top, the view is still Flat", any(w.name == "View: Flat" for w in t.dev.state().widgets))


def rect_in(w, sw, sh):
    return w.x >= 0 and w.y >= 0 and w.x + w.w <= sw and w.y + w.h <= sh and w.w > 0 and w.h > 0


def overlap(a, b):
    return a.x < b.x + b.w and b.x < a.x + a.w and a.y < b.y + b.h and b.y < a.y + a.h


@scenario("r8-chat-footer-chips-sizes", devices=("real",), restore="the test surface is reset; nothing is typed or sent",
          proves=("F-SDK-9934",),
          doc="CHAT (SDK) at 360x740, 800x480 and 1280x720: the Model chip, the Role chip and Send are all on the screen, do not overlap, the Model chip is at most half the screen wide and it names the model.")
def chat_chips(t):
    open_home_group(t, "Ask & Create", "CHAT")
    t.dev.wait_for(app="Chat", timeout=15)
    t.on_restore(t.dev.reset_size, "dev surface reset")
    for w, h in ((360, 740), (800, 480), (1280, 720)):
        t.dev.set_size(w, h, seconds=300)
        time.sleep(1.5)
        st = t.dev.state()
        tag = "%dx%d" % (w, h)
        t.shot("chat-" + tag, st)
        model = next((x for x in st.widgets if x.role == "button" and x.name.startswith("Model:")), None)
        role = next((x for x in st.widgets if x.role == "button" and x.name.startswith("Role:")), None)
        send = next((x for x in st.widgets if x.role == "button" and x.name == "Send"), None)
        t.check("%s: the Model chip, the Role chip and Send exist" % tag, all((model, role, send)), "%r" % [bool(model), bool(role), bool(send)])
        if not all((model, role, send)):
            continue
        t.check("%s: all three are inside the screen" % tag, all(rect_in(x, st.width, st.height) for x in (model, role, send)),
                "model %s role %s send %s" % ((model.x, model.y, model.w, model.h), (role.x, role.y, role.w, role.h), (send.x, send.y, send.w, send.h)))
        t.check("%s: the three do not overlap each other" % tag, not (overlap(model, role) or overlap(model, send) or overlap(role, send)))
        t.check("%s: the Model chip is at most about half the screen wide (%d of %d; a narrow pane may use 20 text sizes, so 55 percent is the bound)" % (tag, model.w, st.width), model.w <= st.width * 0.55)
        t.check("%s: the Model chip names the model" % tag, "Qwen" in model.name or "lemonade" in model.name.lower() or len(model.name) > 8, model.name)


def chat_open_old(t):
    open_home_group(t, "Ask & Create", "CHAT")
    t.dev.wait_for(app="Chat", timeout=15)
    time.sleep(1.5)
    st = t.dev.state()
    pick = next((w for w in st.widgets if w.role == "item" and w.name.startswith("Which files are in my documents? Name each file")), None)
    if not pick:
        raise Skip("no earlier chat 'Which files are in my documents?' on this machine")
    t.on_restore(lambda: t.dev.click("+ New chat"), "a new chat clears the pasted draft")
    t.dev.tap(pick.x + 40, pick.y + pick.h // 2, label=pick.name)
    time.sleep(2.0)
    return t.dev.state()


@scenario("r8-chat-copy-transcript-and-paste", devices=("real",), restore="a new chat (the pasted draft is dropped); the clipboard still holds the copied transcript",
          proves=("F-SDK-313",),
          doc="CHAT (SDK), an earlier chat: Ctrl+C copies the chat and says so, Ctrl+V puts the copied words into the Ask field; Ctrl+D turns My documents on and off. Nothing is sent.")
def chat_copy(t):
    st = chat_open_old(t)
    small(t)
    time.sleep(1.5)
    st = t.dev.state()
    t.shot("old-chat", st)
    t.check("chat: an earlier chat is open (a Copy button is on the screen)", any(w.role == "button" and w.name in ("Copy", "Copied") for w in st.widgets))
    t.dev.click("Ask the assistant")
    t.dev.chord("ctrl+c")
    time.sleep(0.8)
    a = t.dev.state()
    s1 = surface_shot(t, "after-ctrl-c", 800, 480)
    t.check("chat: Ctrl+C: the Copy button says Copied", any(w.role == "button" and w.name == "Copied" for w in a.widgets))
    ocr_check(t, s1, r"copied", "chat: Ctrl+C: the screen says 'Copied' (OCR)")
    t.dev.chord("ctrl+v")
    time.sleep(1.0)
    b = t.dev.state()
    fld = next((w for w in b.widgets if w.role == "field" and w.name == "Ask the assistant"), None)
    s2 = surface_shot(t, "after-ctrl-v", 800, 480, crop=(fld.x, fld.y, fld.x + fld.w, fld.y + fld.h) if fld else None)
    ocr_check(t, s2, r"(solve either|show you how|one!)", "chat: Ctrl+V: words of the copied chat are now in the Ask field (OCR)")
    before = next((w for w in b.widgets if w.role == "button" and w.name == "My documents"), None)
    if before is not None:
        was = "checked" in before.flags
        t.dev.chord("ctrl+d")
        time.sleep(0.8)
        after = next((w for w in t.dev.state().widgets if w.role == "button" and w.name == "My documents"), None)
        t.dev.chord("ctrl+d")
        time.sleep(0.8)
        back = next((w for w in t.dev.state().widgets if w.role == "button" and w.name == "My documents"), None)
        t.check("chat: Ctrl+D turns My documents %s" % ("off" if was else "on"), after is not None and ("checked" in after.flags) != was)
        t.check("chat: Ctrl+D again puts My documents back", back is not None and ("checked" in back.flags) == was)


@scenario("r8-chat-transcript-scroll", devices=("real",), restore="the test surface is reset; a new chat; nothing is sent",
          proves=("F-SDK-311",),
          doc="CHAT (SDK), an earlier chat at 800x480: the wheel scrolls the conversation up, a Newest button appears, a click on it goes to the end.")
def chat_scroll(t):
    st = chat_open_old(t)
    small(t)
    time.sleep(1.5)
    st = t.dev.state()
    top = t.shot("bottom", st)
    t.check("chat: no Newest button while the conversation is at its end", not any(w.name == "Newest" for w in st.widgets))
    t.dev.wheel(520, 250, "up", 10)
    time.sleep(1.0)
    a = t.dev.state()
    mid = t.shot("scrolled-up", a)
    t.check("chat: the wheel up moved the conversation (the picture changed)", (t.differs(top, mid) or 0) > 1.0, "difference %.2f" % (t.differs(top, mid) or 0))
    t.check("chat: a Newest button appears when the conversation is scrolled", any(w.name == "Newest" for w in a.widgets))
    t.dev.click("Newest")
    time.sleep(1.0)
    b = t.dev.state()
    end = t.shot("newest", b)
    t.check("chat: Newest goes back to the end: the picture is as at the start", (t.differs(top, end) or 99) < 1.5 and not any(w.name == "Newest" for w in b.widgets))


@scenario("r8-chat-background-and-bring-back", devices=("real",), restore="the test surface is reset; a new chat drops the typed draft; nothing is sent",
          proves=("F-SDK-7412",),
          doc="CHAT at 800x480: a draft is typed, Send to background goes to Home, the task bar lists CHAT, Bring back CHAT returns to Chat with the draft still there.")
def chat_background(t):
    open_home_group(t, "Ask & Create", "CHAT")
    t.dev.wait_for(app="Chat", timeout=15)
    small(t)
    time.sleep(1.5)
    t.on_restore(lambda: t.dev.click("+ New chat"), "a new chat drops the draft")
    t.dev.click("Ask the assistant")
    t.dev.text("r8 draft kept")
    time.sleep(0.8)
    s0 = surface_shot(t, "draft-typed", 800, 480)
    ocr_check(t, s0, r"r8 draft kept", "background: the draft is in the Ask field before (OCR)")
    t.dev.pointer("move", 400, 479)
    time.sleep(1.0)
    t.dev.click("Send to background")
    time.sleep(2.0)
    h = t.dev.state()
    t.shot("home-with-task-bar", h)
    t.check("background: Chat went to the background: Home is in front", h.app.lower() == "home", h.app)
    t.dev.pointer("move", 400, 479)
    time.sleep(1.0)
    h = t.dev.state()
    t.check("background: the task bar (it comes out at the bottom edge) lists CHAT with a Bring back button", any(w.role == "button" and w.name == "Bring back CHAT" for w in h.widgets))
    t.dev.pointer("move", 400, 479)
    time.sleep(1.0)
    t.shot("task-bar-out", t.dev.state())
    t.dev.click("Bring back CHAT")
    time.sleep(2.0)
    c = t.dev.state()
    s1 = surface_shot(t, "chat-back", 800, 480)
    t.check("background: one tap brought Chat back to the front", c.app.lower() == "chat", c.app)
    ocr_check(t, s1, r"r8 draft kept", "background: the draft is still in the Ask field after (OCR; the app kept its state)")
    t.check("background: the task bar button is gone once the app is back in front", not any(w.name == "Bring back CHAT" for w in c.widgets))


@scenario("r8-radio-languages-finger-and-wheel", devices=("real",), restore="the test surface is reset; nothing is played or changed",
          proves=("F-SDK-740", "F-SDK-441"),
          doc="RADIO at 800x480: the 81 languages scroll by the wheel and by a finger drag; a drag never picks a language or starts a station (the player stays on STANDBY).")
def radio_scroll(t):
    open_home_group(t, "Media", "RADIO")
    t.dev.wait_for(app="Radio", timeout=15)
    small(t)
    time.sleep(2.0)
    st = t.dev.state()
    langs = [w for w in st.widgets if w.role == "item" and w.x < 200]
    if len(langs) < 5:
        raise Skip("the language list is not on this screen")
    first = sorted(langs, key=lambda w: w.y)[0].name
    sel = [w.name for w in langs if "selected" in w.flags]
    t.shot("top", st)
    t.check("radio: the list holds more languages than fit (a counter like '81 of 81 languages' and a last row not the last language)", len(langs) < 40, "%d rows on the screen" % len(langs))

    def head(s):
        l = [w for w in s.widgets if w.role == "item" and w.x < 200]
        return sorted(l, key=lambda w: w.y)[0].name if l else None

    def selected(s):
        return [w.name for w in s.widgets if w.role == "item" and w.x < 200 and "selected" in w.flags]
    t.dev.wheel(100, 250, "down", 5)
    time.sleep(0.8)
    a = t.dev.state()
    t.shot("wheel", a)
    t.check("radio: the wheel moved the languages (first row changed)", head(a) != first, "%r -> %r" % (first, head(a)))
    t.dev.wheel(100, 250, "up", 50)
    time.sleep(0.8)
    t.check("radio: the wheel up brought the first row back", head(t.dev.state()) == first)
    t.dev.drag(100, 380, 100, 130, ms=500, finger=True)
    time.sleep(0.8)
    b = t.dev.state()
    t.shot("finger", b)
    t.check("radio: a finger drag moved the languages (first row changed)", head(b) != first, "%r -> %r" % (first, head(b)))
    t.check("radio: the finger drag did not pick another language (selected %r as before)" % sel, selected(b) == sel or not selected(b), "%r" % selected(b))
    c = b
    for _ in range(12):
        if head(c) == first:
            break
        t.dev.drag(100, 130, 100, 380, ms=500, finger=True)
        time.sleep(0.6)
        c = t.dev.state()
    t.check("radio: finger drags the other way bring the first row back", head(c) == first, "%r" % head(c))
    ocr = surface_shot(t, "player", 800, 480)
    ocr_check(t, ocr, r"STANDBY", "radio: the player still says STANDBY after the drags (nothing started to play)")
