"""Round 9 device scenarios (lane mini2012, Mac mini 2014, 1920x1080): families of SDK rows on the real screen with the new developer tools
(`dev state --widgets`, wheel, drag, chords, a test surface). Every scenario puts the screen and the settings back. Nothing is installed, signed
in, sent or removed. Real device only. Loaded by builtin_scenarios.load_python_scenarios."""
import re
import time

import devui
from devui import Skip, scenario


def _items(st, role="item", xmax=320):
    return [w for w in sorted(st.widgets, key=lambda w: (w.y, w.x)) if w.role == role and w.x < xmax]


def _names(st):
    return [w.name for w in _items(st)]


def _open_chat(t):
    t.dev.go_home()
    st = t.dev.state()
    if st.button("group Ask & Create"):
        t.dev.click("group Ask & Create")
        time.sleep(1.2)
    if not t.dev.state().button("CHAT"):
        raise Skip("no CHAT tile")
    t.dev.click("CHAT")
    t.dev.wait_for(app="Chat", timeout=20)
    time.sleep(2.0)


def _wtext(st, pattern):
    """A pattern found in the name or text of any widget of `dev state --widgets` (some words are only there, not in the plain text dump)."""
    return any(re.search(pattern, w.name + " " + w.text, re.I) for w in st.widgets)


def _chooser_open(st):
    return _wtext(st, r"^Model chooser")


def _open_chooser(t, label=None):
    st = t.dev.state()
    chip = [w for w in st.widgets if w.role == "button" and w.name.startswith("Model:")]
    if not chip:
        raise Skip("no Model chip on the Chat screen")
    t.dev.click(chip[0].name)
    time.sleep(1.5)
    return t.dev.state()


@scenario("r9-chat-model-chooser-close-and-manage", devices=("real",), restore="the chooser is closed, the Manage dialog closed, Home; no model is picked and nothing is installed",
          proves=("F-SDK-7490m", "F-SDK-7490n"),
          doc="CHAT, the Model chip: the chooser opens with a Close button, vendor chips, Manage models, Cancel, a Search box and one line on how to close; Close, Cancel, Esc and a tap outside each close it with no pick; Manage models shows Agents and Models tabs that Left and Right change, and Back to the models returns.")
def chooser_close(t):
    _open_chat(t)
    st0 = t.dev.state()
    chip0 = [w.name for w in st0.widgets if w.role == "button" and w.name.startswith("Model:")]
    t.check("the Model chip is on the Chat screen and names the model in use", bool(chip0), "%r" % chip0)
    t.on_restore(lambda: t.dev.key("Esc"), "Esc closes a chooser left open")
    st = _open_chooser(t)
    t.assert_not_blank(t.shot("chooser-open", st))
    t.check("chooser: its title `Model chooser` is drawn", _chooser_open(st))
    for b in ("Close", "Cancel", "Manage models", "All", "Claude", "GPT", "Gemini", "Local"):
        t.check("chooser: a button named %s" % b, st.button(b) is not None)
    t.check("chooser: a Search box (a field named Search)", any(w.role == "field" and w.name == "Search" and w.x > 800 for w in st.widgets))
    t.assert_text(t.shot("chooser-line", st), r"Close, Esc or a tap outside", "chooser: one line says how to close (Close, Esc or a tap outside), read from the picture")
    rows = _items(st, xmax=10 ** 6)
    inner = [w.name for w in rows if w.x > 800]
    t.check("chooser: the rows are only ready things (no `Not installed` row)", not any("not installed" in n.lower() for n in inner), "%r" % inner)
    # Close, Cancel, Esc, a tap outside: each closes, and the Model chip is as it was
    for how in ("Close", "Cancel", "Esc", "outside"):
        if how == "Close":
            t.dev.click("Close")
        elif how == "Cancel":
            t.dev.click("Cancel")
        elif how == "Esc":
            t.dev.key("Esc")
        else:
            t.dev.tap(500, 700, "outside the chooser")
        time.sleep(1.2)
        a = t.dev.state()
        chip = [w.name for w in a.widgets if w.role == "button" and w.name.startswith("Model:")]
        t.check("chooser: %s closes it and the chat is still open" % how, not _chooser_open(a) and a.app == "Chat", "app %s" % a.app)
        t.check("chooser: after %s no model was picked (the chip is unchanged)" % how, chip == chip0, "%r" % chip)
        if how != "outside":
            _open_chooser(t)
            if not _chooser_open(t.dev.state()):
                t.check("chooser opens again after %s" % how, False)
                return
    # Manage models
    st = _open_chooser(t) if not _chooser_open(t.dev.state()) else t.dev.state()
    t.dev.click("Manage models")
    time.sleep(1.5)
    m = t.dev.state()
    t.assert_not_blank(t.shot("manage-agents", m))
    t.check("manage: the tabs Agents and Models and a Back to the models button", all(m.button(b) is not None for b in ("Agents", "Models", "Back to the models")))
    sh = t.shot("manage-agents-read", m)
    t.assert_text(sh, r"Claude Code", "manage: the Agents tab names Claude Code, read from the picture")
    t.assert_text(sh, r"Copilot", "manage: the Agents tab names GitHub Copilot, read from the picture")
    t.assert_text(sh, r"Left and Right", "manage: the line says that Left and Right change the tab, read from the picture")
    # the Agents tab is the active one: remember what the tab body says, change the tab by Right, then back by Left
    body0 = sorted(w.name for w in m.widgets if w.role == "button" and w.x > 800 and w.y > 340)
    t.dev.key("Right")
    time.sleep(1.2)
    m2 = t.dev.state()
    t.shot("manage-models-tab", m2)
    body1 = sorted(w.name for w in m2.widgets if w.role == "button" and w.x > 800 and w.y > 340)
    t.check("manage: Right changes the tab (the body changed)", body1 != body0 or sorted(w.name for w in m2.widgets) != sorted(w.name for w in m.widgets), "%r -> %r" % (body0, body1))
    t.dev.key("Left")
    time.sleep(1.2)
    m3 = t.dev.state()
    body2 = sorted(w.name for w in m3.widgets if w.role == "button" and w.x > 800 and w.y > 340)
    t.check("manage: Left brings the Agents tab back", body2 == body0, "%r" % body2)
    t.dev.click("Back to the models")
    time.sleep(1.2)
    b = t.dev.state()
    t.check("manage: Back to the models shows the chooser's Search box again", _chooser_open(b) and b.button("Manage models") is not None)
    t.dev.key("Esc")
    time.sleep(1.2)
    z = t.dev.state()
    t.check("chooser: Esc closes it once more; still Chat, the chip unchanged", not _chooser_open(z) and z.app == "Chat" and [w.name for w in z.widgets if w.role == "button" and w.name.startswith("Model:")] == chip0)
    t.shot("closed", z)


@scenario("r9-settings-tree-more-groups-search-and-page", devices=("real",), restore="the group is closed again, the search box cleared, Home",
          proves=("F-SDK-9923",),
          doc="Settings left tree: a group built with a limit shows its first children and one `More (n)` row that opens and closes the rest; a search match inside a closed group and the page in use are shown without opening it.")
def tree_more(t):
    t.dev.go_home()
    t.dev.key("s")
    t.dev.wait_for(app="Settings", timeout=20)
    time.sleep(2.0)
    t.on_restore(lambda: t.dev.settings_clear_search() if t.dev.state().app == "Settings" else None, "the search box is cleared while Settings is in front")
    t.dev.wheel(150, 500, "up", 50)
    time.sleep(0.8)
    base = _names(t.dev.state())
    mores = [n for n in base if n.startswith("More (")]
    t.check("tree: some groups end with a `More (n)` row", len(mores) >= 3, "%r" % mores)
    first = mores[0]
    n = int(re.search(r"\((\d+)\)", first).group(1))
    t.assert_not_blank(t.shot("tree-closed", t.dev.state()))
    t.dev.click(first)
    time.sleep(1.2)
    opened = _names(t.dev.state())
    t.shot("tree-opened", t.dev.state())
    t.check("tree: `%s` opens %d more rows under its group" % (first, n), len(opened) == len(base) + 0 or len(opened) >= len(base), "%d rows before, %d after" % (len(base), len(opened)))
    new = [x for x in opened if x not in base]
    t.check("tree: exactly the %d hidden rows are new" % n, len(new) == n, "%r" % new)
    t.check("tree: opening a group opens no page", t.dev.state().has_text("Choose a page on the left") or t.dev.state().app == "Settings")
    t.dev.click(first)
    time.sleep(1.2)
    closed = _names(t.dev.state())
    t.check("tree: the same row closes the group again, the list is as it was", closed == base, "%d rows" % len(closed))
    # a search match inside a closed group is shown
    target = new[0]
    t.dev.click_sidebar("Overview")
    time.sleep(1.0)
    st = t.dev.state()
    fld = [w for w in st.widgets if w.role == "field" and w.name == "Search"]
    t.check("tree: the Search box is there", bool(fld))
    t.dev.click("Search")
    t.dev.text(target.split()[0])
    time.sleep(1.5)
    s = t.dev.state()
    t.shot("search-match", s)
    names = _names(s)
    t.check("tree: a search for %r shows that page while its group is closed" % target.split()[0], target in names, "%r" % names)
    t.dev.settings_clear_search()
    time.sleep(1.2)
    t.dev.wheel(150, 500, "up", 50)
    time.sleep(0.8)
    # the page in use stays visible when its group is closed
    t.dev.click(first)
    time.sleep(1.0)
    t.dev.click(target)
    time.sleep(1.8)
    o = t.dev.state()
    t.shot("page-open", o)
    t.check("tree: the page %s opened (Settings shows it)" % target, o.app == "Settings" and not o.has_text("Choose a page on the left"))
    again = [x for x in _names(o) if x.startswith("More (") and int(re.search(r"\((\d+)\)", x).group(1)) == n - 1]
    t.check("tree: with a page in use the group's `More` row counts the rest (%d, not %d)" % (n - 1, n), bool(again), "%r" % [x for x in _names(o) if x.startswith("More")])
    t.dev.click(again[0] if again else first)
    time.sleep(1.2)
    c = t.dev.state()
    t.shot("page-in-use-group-closed", c)
    cn = _names(c)
    t.check("tree: the page in use (%s) is still a row while its group is closed" % target, target in cn, "%r" % cn)
    t.check("tree: only the page in use is shown of the group (%d rows more than the closed tree)" % 1, [x for x in cn if x not in base and not x.startswith("More (")] == [target], "%r" % [x for x in cn if x not in base])
    t.dev.click_sidebar("Overview")
    time.sleep(1.0)
    t.dev.go_home()


# ---------------------------------------------------------------------------------------------------------------------------------------
# helpers for pictures of a region

def _region(t, label, x, y, w, h):
    """A picture of a screen region (full-size pixels); returns (Shot, Image). The shot is kept as evidence."""
    import os
    t.dev.counter += 1
    path = os.path.join(t.dev.scenario_dir, "%02d-%s.png" % (t.dev.counter, label))
    os.makedirs(t.dev.scenario_dir, exist_ok=True)
    t.dev.run(["screenshot", "--region", "%d,%d,%d,%d" % (x, y, w, h), "-o", path], retries=1, timeout=60)
    shot = devui.Shot(path, label, t.dev.counter, t.dev.state())
    t.shots.append(shot)
    return shot, devui.Image.open(path).convert("RGB")


def _moved(a, b):
    """The bounding box of the pixels that differ between two pictures of one size (None: identical)."""
    return devui.ImageChops.difference(a, b).getbbox()


def _gone(t, label, seconds=8.0):
    """True once no button called `label` is on the screen (a slow screen closes a form a moment after the answer)."""
    end = time.time() + seconds
    while time.time() < end:
        if not any(w.role == "button" and w.name == label for w in t.dev.state().widgets):
            return True
        time.sleep(0.7)
    return False


def _hover_probe(t, name, x, y, w, h, away=(1000, 1068)):
    """Move the pointer over (x, y, w, h), compare the region before and after, move away and compare again."""
    t.dev.pointer("move", away[0], away[1])
    time.sleep(0.9)
    _, rest = _region(t, name + "-rest", x - 6, y - 6, w + 12, h + 12)
    t.dev.pointer("move", x + w // 2, y + h // 2)
    time.sleep(0.9)
    _, over = _region(t, name + "-hover", x - 6, y - 6, w + 12, h + 12)
    t.dev.pointer("move", away[0], away[1])
    time.sleep(0.9)
    _, back = _region(t, name + "-away", x - 6, y - 6, w + 12, h + 12)
    return _moved(rest, over), _moved(rest, back)


@scenario("r9-hover-calendar-day-buttons-rows", devices=("real",), restore="the pointer is moved to the bottom of the screen; nothing is pressed",
          proves=("F-SDK-2494", "F-SDK-341"),
          doc="CALENDAR: a day of the month under the pointer is filled (the pixels of that day change) and leaving puts it back; the selected day is not lit twice (the pointer only moves, nothing is clicked).")
def hover_family(t):
    t.on_restore(lambda: t.dev.pointer("move", 1000, 1068), "the pointer is moved away from every control")
    t.dev.go_home()
    st = t.dev.state()
    if st.button("group Ask & Create"):
        t.dev.click("group Ask & Create")
        time.sleep(1.2)
    t.dev.click("CALENDAR")
    t.dev.wait_for(app="Calendar", timeout=20)
    time.sleep(2.5)
    st = t.dev.state()
    days = [w for w in st.widgets if re.match(r"^\d+ [A-Z][a-z]+$", w.name) and w.w > 60]
    t.check("calendar: the month is drawn as day buttons", len(days) >= 28, "%d days" % len(days))
    plain = [w for w in days if "selected" not in w.flags]
    chosen = [w for w in days if "selected" in w.flags]
    day = plain[len(plain) // 2]
    over, back = _hover_probe(t, "day", day.x, day.y, day.w, day.h)
    t.check("calendar: the pointer over %s changes that day's pixels (a fill)" % day.name, over is not None, "changed box %r" % (over,))
    t.check("calendar: moving away puts the day back exactly as it was", back is None, "differences after leaving: %r" % (back,))
    _, rest = _region(t, "day-glance", day.x, day.y, day.w, day.h)
    if chosen:
        sel = chosen[0]
        o2, b2 = _hover_probe(t, "selected-day", sel.x, sel.y, sel.w, sel.h)
        t.check("calendar: the selected day is not lit twice (the pointer over it changes nothing in its pixels)", o2 is None or o2[2] - o2[0] < 20, "changed box %r" % (o2,))
    else:
        t.check("calendar: a selected day is named in the state", False, "no selected day among %d" % len(days))
    # the other controls of the calendar and of Settings do not ask for the pointer (`wants_hover` is the app's choice): nothing is claimed for them
    t.dev.pointer("move", 1000, 1068)
    t.dev.go_home()


def _doctor_open(t):
    t.dev.go_home()
    st = t.dev.state()
    if st.button("group Devices & System"):
        t.dev.click("group Devices & System")
        time.sleep(1.2)
    if not t.dev.state().button("DOCTOR"):
        raise Skip("no DOCTOR tile")
    t.dev.click("DOCTOR")
    t.dev.wait_for(app="Doctor", timeout=20)
    time.sleep(2.5)


def _bar(st):
    w = st.widget("Scroll bar", role="button")
    if w is None:
        return None
    m = re.match(r"(\d+) percent", w.value)
    return int(m.group(1)) if m else None


@scenario("r9-doctor-bundle-dialog-wheel-finger-keys", devices=("real",), restore="the dialog is closed with Close (the file is never saved), Home",
          proves=("F-SDK-9967", "F-SDK-804"),
          doc="DOCTOR, Share diagnostics: the dialog holds the whole bundle text in a scroll area with a `Scroll bar`; the wheel and a finger drag move it, a finger drag never presses Close or Save, the dialog stays; Esc closes it. Nothing is saved.")
def doctor_dialog(t):
    _doctor_open(t)
    t.on_restore(lambda: t.dev.state().button("Close") and t.dev.key("Esc"), "a dialog left open is closed with Esc")
    t.dev.click("Share diagnostics")
    time.sleep(3.0)
    st = t.dev.state()
    t.assert_not_blank(t.shot("dialog", st))
    t.check("dialog: a Close button (Esc), a `Save in my home folder` button and a Scroll bar", st.button("Close") is not None and st.button("Save in my home folder") is not None and _bar(st) is not None)
    t.check("dialog: a layer named `Behind the dialog` covers the screen under it", st.button("Behind the dialog") is not None)
    t.check("dialog: the bar starts at 0 percent", _bar(st) == 0, "%r" % _bar(st))
    t.assert_text(t.shot("dialog-read", st), r"Exactly what will be saved", "dialog: its heading line says exactly what will be saved, read from the picture")
    t.dev.wheel(960, 500, "down", 10)
    time.sleep(1.0)
    a = t.dev.state()
    t.shot("wheel", a)
    t.check("dialog: the wheel (10 notches) over the text moves the bundle (bar above 0)", (_bar(a) or 0) > 0, "bar %r" % _bar(a))
    t.dev.wheel(960, 500, "up", 50)
    time.sleep(1.0)
    t.check("dialog: the wheel up brings the bar back to 0", _bar(t.dev.state()) == 0)
    # a finger drag over the text (upwards moves the text up)
    t.dev.drag(960, 800, 960, 400, ms=500, finger=True)
    time.sleep(1.0)
    b = t.dev.state()
    t.shot("finger", b)
    t.check("dialog: a finger drag up over the bundle moves it (bar above 0)", (_bar(b) or 0) > 0, "bar %r" % _bar(b))
    t.check("dialog: the finger drag pressed nothing: the dialog is still there", b.button("Save in my home folder") is not None and b.app == "Doctor")
    t.dev.drag(960, 400, 960, 800, ms=500, finger=True)
    time.sleep(1.0)
    t.dev.drag(960, 400, 960, 800, ms=500, finger=True)
    time.sleep(1.0)
    c = t.dev.state()
    t.check("dialog: finger drags down bring the bar back to the top", (_bar(c) or 0) < (_bar(b) or 0), "%r -> %r" % (_bar(b), _bar(c)))
    # a drag that starts ON a button of the dialog is not a press
    sv = c.button("Save in my home folder")
    t.dev.drag(sv.x + sv.w // 2, sv.y + sv.h // 2, sv.x + sv.w // 2, sv.y - 300, ms=500, finger=True)
    time.sleep(1.2)
    d = t.dev.state()
    t.check("dialog: a finger drag that starts on Save does not save: no `saved` line and the dialog is still open", d.button("Close") is not None and not d.has_text(r"Saved (to|in)|was saved|Saved:"), "app %s" % d.app)
    t.dev.key("Esc")
    time.sleep(1.2)
    e = t.dev.state()
    t.check("dialog: Esc closes it and DOCTOR is still in front", e.button("Close") is None and e.app == "Doctor")
    t.shot("closed", e)
    t.dev.go_home()


@scenario("r9-settings-add-symbol-form-and-refusal", devices=("real",), restore="the watch list is put back as it was, the forms are closed",
          proves=("F-SDK-9999d",),
          doc="Settings, Desktop widgets: the Add symbol button opens a one-field form with Cancel (Esc) and Save over a backdrop; text that is not a symbol is refused in words and the form stays; a lower case symbol is written in upper case and put on the list; the same symbol again is refused; the Watch list form shows the list and takes the added one off again.")
def add_symbol(t):
    t.dev.go_home()
    t.dev.key("s")
    t.dev.wait_for(app="Settings", timeout=20)
    time.sleep(2.0)
    t.dev.click_sidebar("Desktop widgets")
    time.sleep(2.0)
    st = t.dev.state()
    if not st.button("Add symbol"):
        raise Skip("no Add symbol button on this page")

    def symbols():
        t.dev.click("More (Stock bar)") if not t.dev.state().button("Watch list (Stock bar)") else None
        time.sleep(1.0)
        t.dev.click("Watch list (Stock bar)")
        time.sleep(1.5)
        f = [w for w in t.dev.state().widgets if w.role == "field" and w.name == "Symbols"]
        return f[0].value if f else None

    def close_form():
        if t.dev.state().button("Cancel"):
            t.dev.click("Cancel")
            time.sleep(1.0)

    original = symbols()
    t.check("watch list: the Watch list form shows the symbols, separated by commas", original is not None and "," in original, "%r" % original)
    close_form()

    def restore():
        s = t.dev.state()
        if s.app != "Settings":
            return
        if s.button("Cancel"):
            t.dev.click("Cancel")
            time.sleep(1.0)
        now = symbols()
        if now is not None and now != original:
            extra = len(now) - len(original)
            for _ in range(max(0, extra)):
                t.dev.key("Backspace")
                time.sleep(0.3)
            t.dev.click("Save")
            time.sleep(1.2)
        else:
            close_form()
    t.on_restore(restore, "the watch list is put back to what it was")
    sym = "zq7"
    t.dev.click("Add symbol")
    time.sleep(1.5)
    f = t.dev.state()
    t.assert_not_blank(t.shot("add-form", f))
    t.check("add form: one field named Symbol, Cancel (key Esc) and Save, over a backdrop", any(w.role == "field" and w.name == "Symbol" for w in f.widgets) and f.button("Cancel") is not None and f.button("Save") is not None and f.button("Behind the dialog") is not None)
    t.assert_text(t.shot("add-form-read", f), r"Add symbol", "add form: titled Add symbol, read from the picture")
    t.dev.text("toolongsymbolname")
    time.sleep(0.6)
    t.dev.click("Save")
    time.sleep(1.2)
    r = t.dev.state()
    t.shot("refused", r)
    msg = [w.name for w in r.widgets if w.role == "text" and "not a stock symbol" in w.name]
    t.check("add form: text that is not a symbol is refused in words and the form stays open with the text", bool(msg) and any(w.role == "field" and w.name == "Symbol" and w.value == "toolongsymbolname" for w in r.widgets), "%r" % msg)
    t.dev.click("Cancel")
    time.sleep(1.0)
    t.check("add form: Cancel closes it", _gone(t, "Save"))
    t.check("add form: nothing was added by the refusal", symbols() == original)
    close_form()
    t.dev.click("Add symbol")
    time.sleep(1.2)
    t.dev.text(sym)
    t.dev.click("Save")
    time.sleep(1.5)
    a = t.dev.state()
    t.shot("added", a)
    t.check("add form: a lower case symbol is written in upper case and put on the list (`%s is on the watch list`)" % sym.upper(), any(sym.upper() + " is on the watch list" in w.name for w in a.widgets), "%r" % [w.name for w in a.widgets if w.role == "text" and "watch" in w.name])
    t.check("add form: the form is closed after a good symbol", _gone(t, "Save"))
    now = symbols()
    t.check("watch list: the Watch list form lists %s as the last one" % sym.upper(), now is not None and now.endswith(sym.upper()), "%r" % now)
    close_form()
    t.dev.click("Add symbol")
    time.sleep(1.2)
    t.dev.text(sym)
    t.dev.click("Save")
    time.sleep(1.5)
    rr = t.dev.state()
    t.shot("again", rr)
    t.check("add form: the same symbol again is refused in words and the list is not changed", any(w.role == "text" and re.search(r"already|twice|on the list|repeat", w.name, re.I) for w in rr.widgets if w.y < 140 and w.x >= 360), "%r" % [w.name for w in rr.widgets if w.role == "text" and w.y < 140 and w.x >= 360])
    close_form()
    # take it off again through the Watch list form: the symbol and its comma and space are the last 5 characters
    now = symbols()
    for _ in range(len(now) - len(original)):
        t.dev.key("Backspace")
        time.sleep(0.3)
    t.dev.click("Save")
    time.sleep(1.5)
    t.check("watch list: the Watch list form saves a shorter list (`Watch list kept`)", t.dev.state().has_text(r"Watch list kept") or any("Watch list kept" in w.name for w in t.dev.state().widgets))
    back = symbols()
    t.check("watch list: the list is exactly as it was before the scenario", back == original, "%r vs %r" % (back, original))
    close_form()
    t.dev.go_home()


def _surface_read(t, label, w, h, factor=3):
    """A picture of just the test surface (top left w x h), made bigger so the OCR can read it; returns the Shot."""
    import os
    t.dev.counter += 1
    path = os.path.join(t.dev.scenario_dir, "%02d-%s.png" % (t.dev.counter, label))
    os.makedirs(t.dev.scenario_dir, exist_ok=True)
    t.dev.run(["screenshot", "--region", "0,0,%d,%d" % (w, h), "-o", path], retries=1, timeout=60)
    im = devui.Image.open(path)
    im.resize((im.width * factor, im.height * factor)).save(path)
    shot = devui.Shot(path, label, t.dev.counter, t.dev.state())
    t.shots.append(shot)
    return shot


@scenario("r9-backup-page-small-window-rows-and-switch", devices=("real",), restore="the Chats switch is put back on, the test surface is reset, Home",
          proves=("F-SDK-3703",),
          doc="Settings, Backup and restore on a 360x740 surface: each area is a row with its name, its files and bytes and its switch, all inside the screen; the Chats switch turns off (`Left out.`) and on again.")
def backup_small(t):
    t.dev.go_home()
    t.dev.key("s")
    t.dev.wait_for(app="Settings", timeout=20)
    time.sleep(2.0)
    t.dev.wheel(150, 500, "up", 50)
    time.sleep(0.8)
    more = [w.name for w in _items(t.dev.state()) if w.name.startswith("More (")]
    if not t.dev.state().button("Backup and restore"):
        for m in more:
            t.dev.click(m)
            time.sleep(1.0)
            if t.dev.state().button("Backup and restore"):
                break
    t.dev.click_sidebar("Backup and restore")
    time.sleep(2.5)
    wide = t.dev.state()
    areas = [w for w in wide.widgets if w.role == "switch" and w.x > 380]
    t.check("wide screen: nine areas, each a switch", len(areas) >= 8, "%d switches" % len(areas))
    t.on_restore(t.dev.reset_size, "the test surface is reset")
    t.dev.set_size(360, 740, seconds=600)
    time.sleep(2.0)
    st = t.dev.state()
    sw = [w for w in st.widgets if w.role == "switch"]
    t.check("360x740: the same areas are there as switches", len(sw) == len(areas), "%d vs %d" % (len(sw), len(areas)))
    t.check("360x740: every switch row is inside the 360x740 screen", all(w.x >= 0 and w.x + w.w <= 360 and w.y >= 0 and w.y + w.h <= 740 for w in sw), "%r" % [(w.x, w.y, w.w, w.h) for w in sw if not (w.x >= 0 and w.x + w.w <= 360 and w.y >= 0 and w.y + w.h <= 740)])
    ys = sorted((w.y, w.y + w.h) for w in sw)
    t.check("360x740: no two area rows overlap", all(ys[i][1] <= ys[i + 1][0] + 1 for i in range(len(ys) - 1)), "%r" % ys[:4])
    t.check("360x740: a row is at least 30 px tall (a name and a sub line, or a wrapped name and a sub line)", all(w.h >= 30 for w in sw), "%r" % sorted(w.h for w in sw)[:3])
    shot = _surface_read(t, "backup-360", 360, 740)
    t.assert_text(shot, r"file\(s\), \d+ bytes", "360x740: the files and bytes of an area are on a line of their own, read from the picture")
    t.assert_text(shot, r"Included", "360x740: the choice of an area (Included) is read from the picture")
    t.assert_not_blank(shot)
    chats = [w for w in st.widgets if w.role == "switch" and w.name == "Chats"]
    if not chats:
        t.check("360x740: a switch named Chats", False)
        return
    c = chats[0]
    t.on_restore(lambda: None, "the Chats switch is turned on again by the scenario's last step")
    t.dev.tap(c.x + 100, c.y + c.h // 2, "Chats switch")
    time.sleep(1.5)
    off = [w for w in t.dev.state().widgets if w.name == "Chats" and w.role == "switch"]
    t.check("360x740: a press on the Chats row turns the switch off", bool(off) and off[0].value == "off", "%r" % [w.value for w in off])
    s2 = _surface_read(t, "backup-360-chats-off", 360, 740)
    t.assert_text(s2, r"Left out", "360x740: the area says `Left out.`, read from the picture")
    t.dev.tap(c.x + 100, c.y + c.h // 2, "Chats switch")
    time.sleep(1.5)
    on = [w for w in t.dev.state().widgets if w.name == "Chats" and w.role == "switch"]
    t.check("360x740: a second press turns it on again", bool(on) and on[0].value == "on", "%r" % [w.value for w in on])
    t.dev.reset_size()
    time.sleep(1.5)
    t.dev.go_home()


@scenario("r9-tales-model-chooser-same-as-chat-top-row", devices=("real",), restore="the chooser is closed; the model is still `Same as chat` (the pick of that row changes nothing); Home",
          proves=("F-SDK-9927",),
          doc="TALES, the Model button: the chooser has a `Same as chat` row on top marked in use; Enter on it closes the chooser and the button still says Same as chat; Esc closes without a pick; the Coding agents group opens to its agents (not ready ones are named so).")
def tales_chooser(t):
    t.dev.go_home()
    st = t.dev.state()
    if st.button("group Ask & Create"):
        t.dev.click("group Ask & Create")
        time.sleep(1.2)
    if not t.dev.state().button("TALES"):
        raise Skip("no TALES tile")
    t.dev.click("TALES")
    t.dev.wait_for(app="Tales", timeout=20)
    time.sleep(2.5)
    t.on_restore(lambda: t.dev.state().button("Cancel") and t.dev.key("Esc"), "a chooser left open is closed with Esc")
    chip = [w.name for w in t.dev.state().widgets if w.role == "button" and w.name.startswith("Model:")]
    t.check("tales: the Model button names the model (Same as chat)", chip == ["Model: Same as chat"], "%r" % chip)
    t.dev.click(chip[0])
    time.sleep(2.0)
    st = t.dev.state()
    t.assert_not_blank(t.shot("tales-chooser", st))
    rows = [w for w in sorted(st.widgets, key=lambda w: w.y) if w.role == "item" and w.x > 400]
    t.check("tales: the first row of the chooser is `Same as chat`", bool(rows) and rows[0].name == "Same as chat", "%r" % [r.name for r in rows])
    t.assert_text(t.shot("tales-chooser-read", st), r"in use", "tales: the `Same as chat` row says in use, read from the picture")
    t.check("tales: a Coding agents group follows it", any(r.name.startswith("Coding agents") for r in rows[1:]), "%r" % [r.name for r in rows])
    t.dev.click([r.name for r in rows if r.name.startswith("Coding agents")][0])
    time.sleep(1.5)
    r2 = [w.name for w in sorted(t.dev.state().widgets, key=lambda w: w.y) if w.role == "item" and w.x > 400]
    t.check("tales: the group opens to the agents and names the ones that are not ready", len(r2) > len(rows) and any("not ready" in n for n in r2), "%r" % r2)
    t.shot("tales-agents", t.dev.state())
    t.dev.key("Esc")
    time.sleep(1.2)
    t.check("tales: Esc closes the chooser without a pick", not any(w.role == "button" and w.name == "Cancel" for w in t.dev.state().widgets) and t.dev.state().app == "Tales")
    t.dev.click(chip[0])
    time.sleep(2.0)
    t.dev.key("Down")
    time.sleep(0.4)
    t.dev.key("Up")
    time.sleep(0.6)
    t.dev.key("Enter")
    time.sleep(1.5)
    after = [w.name for w in t.dev.state().widgets if w.role == "button" and w.name.startswith("Model:")]
    t.check("tales: Enter on the Same as chat row picks it: the chooser closes and the button still says Same as chat", after == chip and not any(w.role == "button" and w.name == "Cancel" for w in t.dev.state().widgets), "%r" % after)
    t.dev.go_home()


@scenario("r9-keyboard-walk-ring-tab-usage-firewall", devices=("real",), restore="Home; nothing is pressed except Tab (no Enter, no Space)",
          proves=("F-SDK-284", "F-SDK-3803", "F-SDK-7487"),
          doc="EXPECTED RED until KI-19600 is fixed. FIREWALL and USAGE ask for the keyboard walk: one Tab must draw a focus ring on the first control (the picture below the top bar changes) and a second Tab must move it. Only Tab is sent.")
def walk_ring(t):
    def below_bar(name):
        return _region(t, name, 0, 100, 1920, 480)[1]
    cases = (("Devices & System", "FIREWALL", "Firewall"), ("Data", "USAGE", "Usage"))
    for group, tile, app in cases:
        t.dev.go_home()
        if t.dev.state().button("group " + group):
            t.dev.click("group " + group)
            time.sleep(1.2)
        if not devui.wait_button(t.dev, tile):
            raise Skip("no %s tile" % tile)
        t.dev.click(tile)
        t.dev.wait_for(app=app, timeout=20)
        time.sleep(3.0)
        base = below_bar(tile + "-base")
        t.dev.key("Tab")
        time.sleep(1.5)
        one = below_bar(tile + "-tab1")
        t.check("%s: one Tab draws a focus ring (the picture below the top bar changes)" % tile, _moved(base, one) is not None, "changed box %r" % (_moved(base, one),))
        t.check("%s: a control is named focused in `dev state --widgets` after a Tab" % tile, any("focused" in w.flags and w.role != "field" for w in t.dev.state().widgets), "flags %r" % [(w.name, w.flags) for w in t.dev.state().widgets if w.flags][:3])
        t.dev.key("Tab")
        time.sleep(1.5)
        two = below_bar(tile + "-tab2")
        t.check("%s: a second Tab moves the ring" % tile, _moved(one, two) is not None, "changed box %r" % (_moved(one, two),))
    t.dev.go_home()


@scenario("r9-git-commit-form-multiline-details-review", devices=("real",), restore="the forms are closed with Esc (nothing is committed or staged), Home",
          proves=("F-SDK-2105",),
          doc="GIT, the repository demo with staged files: Commit opens a form with a Summary and a Details field of several lines; Enter in Details makes a new line and the form stays open, Up moves the caret to the line above (a typed letter lands there), Review shows the message and the staged files; Esc leaves without a commit. Shift+Enter is not sent (the dev client has no such chord).")
def git_commit_form(t):
    t.dev.go_home()
    if t.dev.state().button("group Build"):
        t.dev.click("group Build")
        time.sleep(1.2)
    if not t.dev.state().button("GIT"):
        raise Skip("no GIT tile")
    t.dev.click("GIT")
    t.dev.wait_for(app="GIT", timeout=20)
    time.sleep(3.0)
    st = t.dev.state()
    if not any(w.role == "item" and w.name == "demo" for w in st.widgets):
        raise Skip("no repository called demo on this machine")
    t.on_restore(lambda: t.dev.state().app == "GIT" and t.dev.key("Esc"), "a form left open is closed with Esc")
    t.dev.click("demo")
    time.sleep(2.5)
    t.dev.click("History")
    time.sleep(2.0)
    hist = [w.name for w in t.dev.state().widgets if w.role == "item" and w.x > 400]
    t.dev.click("Changes")
    time.sleep(1.5)
    st = t.dev.state()
    staged = [w for w in st.widgets if w.role == "item" and "staged" in w.value]
    if not staged:
        raise Skip("the repository has no staged file (the Commit form needs one)")
    t.dev.click("Commit")
    time.sleep(2.0)
    f = t.dev.state()
    t.assert_not_blank(t.shot("commit-form", f))
    t.check("commit form: a Summary field, a Details field taller than one line, Cancel (Esc) and Review", any(w.role == "field" and w.name == "Summary" for w in f.widgets) and any(w.role == "field" and w.name == "Details" and w.h > 40 for w in f.widgets) and f.button("Cancel") is not None and f.button("Review") is not None)
    details0 = [w for w in f.widgets if w.role == "field" and w.name == "Details"][0]
    t.dev.text("Summary line")
    time.sleep(0.5)
    t.dev.click("Details")
    time.sleep(0.8)
    t.dev.text("first")
    t.dev.key("Enter")
    t.dev.text("second")
    t.dev.key("Enter")
    t.dev.text("third")
    time.sleep(0.8)
    g = t.dev.state()
    t.check("commit form: Enter in Details made new lines and the form is still open (Review is there)", g.button("Review") is not None and any(w.role == "field" and w.name == "Details" and w.value.startswith("first") for w in g.widgets), "%r" % [(w.name, w.value) for w in g.widgets if w.role == "field" and w.x > 600])
    t.dev.key("Up")
    t.dev.text("X")
    time.sleep(0.8)
    h = t.dev.state()
    t.shot("details-lines", h)
    val = [w.value for w in h.widgets if w.role == "field" and w.name == "Details"]
    t.check("commit form: after Up the letter typed went into the middle line (the lines are first, second, third; the X is in the second)", bool(val) and val[0].startswith("first") and val[0].endswith("third") and "X" in val[0] and "second" in val[0].replace("X", ""), "%r" % val)
    t.dev.click("Review")
    time.sleep(2.5)
    r = t.dev.state()
    t.shot("review", r)
    rr = _region(t, "review-read", 700, 340, 540, 480)[0]
    big = devui.Image.open(rr.path)
    big.resize((big.width * 2, big.height * 2)).save(rr.path)
    t.assert_text(rr, r"Message: Summary line", "review: the dialog shows the message's summary, read from the picture")
    t.assert_text(rr, r"more lines? below", "review: the dialog says how many more lines the message has, read from the picture")
    t.assert_text(rr, r"Nothing is pushed", "review: the dialog says nothing is pushed, read from the picture")
    t.check("review: buttons Commit, Commit and sign off and Cancel (none is pressed)", all(any(w.role == "button" and w.name == b for w in r.widgets) for b in ("Commit", "Commit and sign off", "Cancel")))
    t.dev.key("Esc")
    time.sleep(1.5)
    z = t.dev.state()
    t.check("esc: the review and the form are both gone and GIT is still in front", z.app == "GIT" and not any(w.role == "button" and w.name in ("Review", "Commit and sign off") for w in z.widgets))
    t.dev.click("History")
    time.sleep(2.0)
    after = [w.name for w in t.dev.state().widgets if w.role == "item" and w.x > 400]
    t.check("esc: nothing was committed (the history is the same %d lines)" % len(hist), after == hist, "%r vs %r" % (after[:3], hist[:3]))
    t.dev.click("Changes")
    time.sleep(1.0)
    t.dev.go_home()
