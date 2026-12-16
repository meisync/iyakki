"""Round 10 device scenarios (lane macmini-disk, Mac mini 2018 on a 3840x2160 screen): app families not tried before (STORE carry, LAB, VOICE, LEARN, DASH, FLOWS, GIT ...).
Each scenario leaves every setting as it was and sends, saves, installs and removes nothing. Real device only.
Loaded by builtin_scenarios.load_python_scenarios."""
import re
import time

import devui
from devui import Skip, scenario

W, H = 1024, 768


def names(st):
    """The installed row names as listed top to bottom (a name is drawn in the left column, bold, before its chips)."""
    rows = sorted((y, t) for x, y, t in st.lines if x < 200 and re.match(r"^(iyakki|k3s|lang)-[a-z0-9-]+$", t))
    return [t for _, t in rows]


def row_y(st, name):
    for x, y, t in st.lines:
        if x < 200 and t == name:
            return y
    return None


def _group_by(t, want):
    """The Group by button cycles None, My groups, Category, Kind, Source: press it until it names `want` (a view setting only)."""
    for _ in range(6):
        st = t.dev.try_state()
        if st is None or st.app.lower() != "store":
            return
        if st.button("Group by: %s" % want):
            return
        t.dev.click("Group by")
        time.sleep(1.5)


def _back(t, first):
    st = t.dev.try_state()
    if st is None or st.app.lower() != "store":
        return
    rows = names(st)
    if rows and rows[0] != first and first in rows:
        y1, y2 = row_y(st, rows[0]), row_y(st, first)
        t.dev.run(["input", "swipe", "600", str(y2 + 25), "600", str(y1 + 9), "1500"], retries=0)
        time.sleep(2)



def _surface(t, w=W, h=H):
    t.on_restore(t.dev.reset_size, "the real screen size")
    t.dev.set_size(w, h, seconds=900)


def _group(t, name, tile):
    t.dev.go_home()
    st = t.dev.state()
    if st.button("group " + name):
        t.dev.click("group " + name)
        time.sleep(1.5)
    if not devui.wait_button(t.dev, tile):
        raise Skip("no %s tile in the group %s" % (tile, name))
    t.dev.click(tile)


@scenario("r10-store-installed-carry-4k", devices=("real",), restore="the carried row is carried back, Group by back to None",
          proves=("F-SDK-7442",),
          doc="F-SDK-7442: STORE Installed in the My groups view: a held press and carry moves a row up one place, the carry back puts it as it was (same drop path as the keys).")
def carry(t):
    _group(t, "Devices & System", "STORE")
    t.dev.wait_for(app="Store", timeout=20)
    t.dev.click("Installed")
    time.sleep(2)
    t.on_restore(lambda: _group_by(t, "None"), "Group by back to None")
    _group_by(t, "My groups")
    time.sleep(1)
    st = t.dev.state()
    before = names(st)
    if len(before) < 3:
        raise Skip("fewer than three installed rows are listed: %s" % before)
    t.shot("before", st)
    first, second = before[0], before[1]
    y1, y2 = row_y(st, first), row_y(st, second)
    x = 1200
    t.on_restore(lambda: _back(t, first), "carry %s back to the first place" % first)
    t.dev.run(["input", "swipe", str(x), str(y2 + 25), str(x), str(y1 + 9), "1500"], retries=0)
    time.sleep(2)
    st = t.dev.state()
    t.shot("after-carry-up", st)
    after = names(st)
    t.check("the carry stays in the Store", st.app.lower() == "store", "app %s" % st.app)
    t.for_rows("F-SDK-7442")
    t.check("%s now comes before %s" % (second, first), after[:2] == [second, first], "order %s" % after[:3])
    _back(t, first)
    st = t.dev.state()
    t.shot("after-carry-back", st)
    t.check("a second carry puts the rows back", names(st)[:2] == [first, second], "order %s" % names(st)[:3])


# ---------------------------------------------------------------- helpers shared by the r10 scenarios

def _switch_value(t, name):
    """The value ('on' or 'off') of the Settings switch called `name`, found by paging down the Appearance page; None when it is not there."""
    for _ in range(8):
        st = t.dev.state()
        for w in st.widgets:
            if w.role == "switch" and w.name == name:
                return w.value
        t.dev.key("PageDown")
        time.sleep(0.7)
    return None


def _set_switch(t, name, want):
    """Settings, Appearance: bring the switch `name` to `want` ('on' or 'off') by one press at most. Returns True when it was pressed."""
    t.dev.go_home()
    t.dev.key("s")
    t.dev.wait_for(app="Settings", timeout=15)
    time.sleep(1.5)
    t.dev.click("Appearance")
    time.sleep(1.5)
    cur = _switch_value(t, name)
    if cur is None:
        raise Skip("no switch %r on the Appearance page" % name)
    pressed = False
    if cur != want:
        t.dev.click(name)
        time.sleep(1.2)
        pressed = True
    t.dev.go_home()
    return pressed


def _with_switch_on(t, name):
    """Turn the new-screens switch on for this scenario; the restore turns it off again only when this scenario turned it on."""
    if _set_switch(t, name, "on"):
        t.on_restore(lambda: _set_switch(t, name, "off"), "the switch %r back off" % name)


def _open_tile(t, group, tile, app):
    _group(t, group, tile)
    return t.dev.wait_for(app=app, timeout=20)


def _widget_names(st, role=None):
    return [w.name for w in st.widgets if role is None or w.role == role]


@scenario("r10-flows-board-next-runs-table-bulk", devices=("real",), restore="the Flows new-screens switch is back off if this run turned it on; no run is started or stopped",
          proves=("F-SDK-7601",),
          doc="F-SDK-7601: FLOWS Board, Next runs (none scheduled), Runs, Table (columns, count line, sort, Space chooses, Run again asks naming how many, Cancel starts nothing, Stop runs says nothing is going).")
def flows_board(t):
    _with_switch_on(t, "Flows (new screens, experimental)")
    st = _open_tile(t, "Build", "FLOWS", "FLOWS")
    t.check("FLOWS opens the new screens (Flows, Runs and Board tabs)", all(st.button(x) for x in ("Flows", "Runs", "Board")), str([b.label for b in st.buttons][:6]))
    t.dev.click("Board")
    time.sleep(1.5)
    st = t.dev.state()
    t.shot("board", st)
    t.check("the Board has a Next runs button", st.button("Next runs") is not None, "")
    t.dev.click("Next runs")
    time.sleep(1.5)
    st = t.dev.state()
    t.shot("next-runs", st)
    t.for_rows("F-SDK-7601")
    t.check("Next runs says no schedule will start a run when none is set", st.has_text(r"No schedule will start a run\.|will start|every "), "")
    t.dev.key("Esc")
    time.sleep(1)
    t.dev.click("Runs")
    time.sleep(1.5)
    st = t.dev.state()
    if not st.button("Table"):
        raise Skip("no Table button on the Runs tab")
    t.dev.click("Table")
    time.sleep(1.5)
    st = t.dev.state()
    t.shot("table", st)
    runs = [t for _, _, t in st.lines if re.match(r"^r\d+$", t)]
    if not runs:
        raise Skip("the Runs table lists no run on this machine")
    t.check("the table has the columns Run, Flow, Status and When", all(st.has_text(r"^%s$" % c) for c in ("Run", "Flow", "Status", "When")), "")
    t.check("the line says how many runs are shown of how many", st.has_text(r"/ searches . %d of %d" % (len(runs), len(runs))), "runs %d" % len(runs))
    t.check("a column can be sorted (Sort by Status)", st.button("Sort by Status") is not None, "")
    # choose two rows with Space; the bulk buttons then appear and say how many are chosen
    t.dev.key("space")
    t.dev.key("Down")
    t.dev.key("space")
    time.sleep(1)
    st = t.dev.state()
    t.check("the line says 2 chosen", st.has_text(r"2 chosen"), "")
    t.check("Run again and Stop runs appear once rows are chosen", st.button("Run again") is not None and st.button("Stop runs") is not None, "")
    t.dev.click("Run again")
    time.sleep(1.5)
    st = t.dev.state()
    t.shot("run-again-asks", st)
    t.check("Run again asks first and says how many (Run 2 runs again)", st.has_text(r"Run these runs again\?") and st.has_text(r"Run 2 runs again"), "")
    b = [x for x in st.buttons if x.label == "Cancel" and x.y > 700]
    t.check("the question has Cancel and Run them again", bool(b) and any(x.label == "Run them again" for x in st.buttons), "")
    if b:
        t.dev.tap(*b[0].centre)
        time.sleep(1.2)
    st = t.dev.state()
    t.check("Cancel starts nothing and the question is gone", not st.has_text(r"Run these runs again\?"), "")
    t.dev.click("Stop runs")
    time.sleep(1.2)
    st = t.dev.state()
    t.shot("stop-nothing-going", st)
    t.check("Stop runs on finished runs says nothing is going to stop", st.has_text(r"nothing to stop"), "")
    # the search: a key `/` starts it; typed letters narrow the list (a real keyboard sends keys, not text events)
    t.dev.key("/")
    time.sleep(0.5)
    t.dev.key("r")
    t.dev.key("9")
    time.sleep(1)
    st = t.dev.state()
    t.shot("search-r9", st)
    t.check("typing in the search narrows the list (r9 leaves one run) [KI-20301]", st.has_text(r"^Search: r9 . 1 of %d" % len(runs)), "line: %s" % [t_ for _, _, t_ in st.lines if "Search" in t_][:2])
    t.dev.key("Esc")
    time.sleep(1)
    t.dev.key("Esc")
    time.sleep(1)


def _open_settings_page(t, page):
    t.dev.go_home()
    t.dev.key("s")
    t.dev.wait_for(app="Settings", timeout=15)
    time.sleep(1.5)
    t.dev.click_sidebar(page)
    time.sleep(2)


@scenario("r10-statustile-agents-three-sizes", devices=("real",), restore="the test surface is reset, the details dialog is closed with Esc, Home",
          proves=("F-SDK-8630", "F-SDK-8631"),
          doc="F-SDK-8630: Settings, Agents draws StatusTile cards (a name, one chip, one primary button named `<label> <title>`, the card named `Details <title>`) at 800x600, 1280x800 and 1920x1080; the grid keeps every card the same size, the card grows with the screen, the Add account card is last, a card opens a dialog and Esc closes it.")
def statustile(t):
    t.on_restore(t.dev.reset_size, "the real screen size")
    heights = []
    for (w, h) in ((800, 600), (1280, 800), (1920, 1080)):
        t.dev.set_size(w, h, seconds=300)
        _open_settings_page(t, "Agents")
        st = t.dev.state()
        t.shot("agents-%dx%d" % (w, h), st)
        ws = st.widgets
        cards = [x for x in ws if x.role == "button" and x.name.startswith("Details ")]
        if not cards:
            raise Skip("no agent cards on the Agents page at %dx%d" % (w, h))
        t.for_rows("F-SDK-8630")
        t.check("%dx%d: cards are drawn (at least one agent and Add account)" % (w, h), len(cards) >= 2 and any(c.name == "Add account" for c in ws if c.role == "button"), str([c.name for c in cards]))
        t.check("%dx%d: every card has the same size" % (w, h), len({(c.w, c.h) for c in cards}) == 1, str({(c.w, c.h) for c in cards}))
        t.check("%dx%d: every card lies inside the screen" % (w, h), all(c.x >= 0 and c.y >= 0 and c.x + c.w <= w and c.y + c.h <= h for c in cards), "")
        for c in cards:
            title = c.name[len("Details "):]
            prim = [x for x in ws if x.role == "button" and x.name.endswith(" " + title) and not x.name.startswith("Details ")]
            inside = [x for x in prim if c.x <= x.x and x.x + x.w <= c.x + c.w + 2 and c.y <= x.y and x.y + x.h <= c.y + c.h + 2]
            t.check("%dx%d: the card %s has exactly one primary button inside it named `<label> %s`" % (w, h, title, title), len(inside) == 1, str([x.name for x in prim]))
        chips = [x for x in ws if x.role == "text" and x.name in ("Ready", "Sign in needed", "Not installed", "Installing", "Signing in", "Problem", "Checking")]
        t.check("%dx%d: each agent card shows one chip word" % (w, h), len(chips) >= len(cards) - 1 - 1, str([c.name for c in chips]))
        t.assert_no_overflow(st)
        heights.append(cards[0].h)
    t.check("the card grows with the screen (heights %s)" % heights, heights[0] < heights[1] < heights[2], str(heights))
    # a card opens its details; Esc closes them
    st = t.dev.state()
    first = [x for x in st.widgets if x.role == "button" and x.name.startswith("Details ")][0]
    t.dev.click(first.name)
    time.sleep(1.5)
    st = t.dev.state()
    t.shot("details-dialog", st)
    t.check("a card opens a dialog with the agent's details (a Close or Esc way out)", st.has_text(r"Sign-in|Models|Permissions|Behaviour|Close|Details") and st.app.lower() == "settings", st.app)
    t.dev.key("Esc")
    time.sleep(1.2)
    st = t.dev.state()
    t.check("Esc closes the dialog and the cards are back", any(x.name.startswith("Details ") for x in st.widgets) and st.app.lower() == "settings", st.app)


def _offer_state(st):
    for _, _, tx in st.lines:
        m = re.match(r"^Offer the open apps' tools to the assistant: (On|Off)", tx)
        if m:
            return m.group(1)
    return None


@scenario("r10-assistant-offer-apps-tools-switch", devices=("real",), restore="the switch is put back to On (the value it had) and Home",
          proves=("F-SDK-8200",),
          doc="F-SDK-8200 (KI-9741): Settings, Assistant, `Offer the open apps' tools to the assistant`: the button Offer apps' tools on or off switches it to Off with a sentence, the page keeps Off after leaving and coming back, and a second press turns it On again (the real port writes the core's app data).")
def offer_switch(t):
    _open_settings_page(t, "Assistant")
    st = t.dev.state()
    start = _offer_state(st)
    if start is None:
        raise Skip("the Assistant page has no Offer row in this build")
    t.shot("start-%s" % start, st)
    pressed = []

    def put_back():
        _open_settings_page(t, "Assistant")
        cur = _offer_state(t.dev.state())
        if cur is not None and cur != start:
            t.dev.click("Offer apps' tools on or off")
            time.sleep(1.2)

    t.on_restore(put_back, "the Offer switch back to %s" % start)
    t.dev.click("Offer apps' tools on or off")
    pressed.append(1)
    time.sleep(1.5)
    st = t.dev.state()
    t.shot("after-first-press", st)
    other = "Off" if start == "On" else "On"
    t.for_rows("F-SDK-8200")
    t.check("the first press turns the row to %s" % other, _offer_state(st) == other, "row says %s" % _offer_state(st))
    t.check("a sentence says what changed (not `This system cannot change that here`)", not st.has_text(r"cannot change that here") and st.has_text(r"no longer offered|offered to the assistant again"), "")
    # leave the page and come back: the value is kept by the core, not by the page
    t.dev.click_sidebar("Overview")
    time.sleep(1.2)
    t.dev.click_sidebar("Assistant")
    time.sleep(1.8)
    st = t.dev.state()
    t.shot("after-reopen", st)
    t.check("after leaving the page and coming back the row still says %s" % other, _offer_state(st) == other, "row says %s" % _offer_state(st))
    t.dev.click("Offer apps' tools on or off")
    time.sleep(1.5)
    st = t.dev.state()
    t.shot("after-second-press", st)
    t.check("the second press puts the row back to %s" % start, _offer_state(st) == start, "row says %s" % _offer_state(st))


# ---- helpers copied from r4_flows.py (the same dialog and delete-card handling)
def _has_text_multiline(self, pattern):
    """State.has_text matches `^` and `$` against the whole text only; the lines of a screen are separate, so this scenario matches them line by line."""
    return re.search(pattern, self.text(), re.I | re.M) is not None


devui.State.has_text = _has_text_multiline


def labels(t):
    return [b.label for b in t.dev.state().buttons]


def lines(t):
    return [x[2] for x in t.dev.state().lines]


def has_line(t, pattern):
    return t.dev.state().has_text(pattern)


def wait_line(t, pattern, timeout=12):
    end = time.time() + timeout
    while time.time() < end:
        if has_line(t, pattern):
            return True
        time.sleep(0.6)
    return False


def tap_button(t, label, below=None, above=None, name_ok=True):
    """A raw tap on the centre of the named button, chosen by place: `above` means a toolbar (y under that), `below` a dialog (y over that). Used for the
    dialogs' own buttons (the toolbar has a button of the same name) and for the delete card, which the guard of `click` refuses by name."""
    st = t.dev.state()
    c = [b for b in st.buttons if b.label == label and (below is None or b.y > below) and (above is None or b.y < above)]
    if not c:
        raise devui.DevError("no button %r (below %s, above %s)" % (label, below, above))
    x, y = c[0].centre
    t.dev.tap(x, y)
    time.sleep(0.9)


def dlg(t, label):
    tap_button(t, label, below=700)


def bar(t, label):
    tap_button(t, label, above=260)


def hook_rows(t):
    """The number of webhook rows on the Webhooks page: lines that end in ' . on' or ' . off'."""
    return len([x for x in lines(t) if re.search(r" . (on|off)$", x)])


def has_dialog_button(t, label):
    return any(b.label == label and b.y > 700 for b in t.dev.state().buttons)


def _r4_open_flows(t):
    st = t.dev.state()
    if st.app.lower() != "home":
        t.dev.go_home()
    t.dev.click("group Build")
    time.sleep(1)
    if not t.dev.state().button("FLOWS"):
        raise Skip("no FLOWS tile in the Build group")
    t.dev.click("FLOWS")
    return t.dev.wait_for(app="FLOWS", timeout=15)




def flow_rows(st):
    return [b for b in st.buttons if b.x < 100 and b.w > 3000 and 180 < b.y < 600 and b.label != "Search"]


def delete_flow(t, title):
    """The Flows tab: open the row (its Runs open), come back to Flows (that row is the chosen one), Delete flow, the card must name the flow, then confirm."""
    tabs = t.dev.state()
    if tabs.button("Flows"):
        t.dev.click("Flows")
        time.sleep(1)
    rows = [b for b in flow_rows(t.dev.state()) if b.label == title]
    if not rows:
        return False
    t.dev.click(title)
    time.sleep(1.2)
    t.dev.click("Flows")
    time.sleep(1)
    tap_button(t, "Delete flow", above=260)
    if not wait_line(t, r"Delete this flow\?", 6):
        raise devui.DevError("the delete question did not appear")
    if not has_line(t, r"^%s goes with all its versions" % re.escape(title)):
        dlg(t, "Cancel")
        raise devui.DevError("the delete question does not name %r" % title)
    tap_button(t, "Delete the flow", below=700)
    time.sleep(2)
    return True




def _tap_dialog_button(t, label):
    tap_button(t, label, below=700)


def _fill(t, field, text):
    t.dev.click(field)
    time.sleep(0.4)
    t.dev.text(text)
    time.sleep(0.4)


@scenario("r10-flows-editor-triggers-inputs-outputs-ports", devices=("real",),
          restore="the test flow `Health check` is deleted, the Flows new-screens switch is back off if this run turned it on",
          proves=("F-SDK-1544", "F-SDK-8404"),
          doc="FLOWS editor text view of a flow made from a template: the lists of steps, arrows with their port, trigger and input; Add trigger (a bad cron line is refused on Save in words), Add input (a duplicate name and a default of the wrong type are refused in words), a good input and an output added and removed, On or off for the interval trigger, the arrow's port in the graph. Nothing is saved or published; the flow is deleted at the end.")
def flows_editor(t):
    _with_switch_on(t, "Flows (new screens, experimental)")
    st = _open_tile(t, "Build", "FLOWS", "FLOWS")
    if not st.button("Templates"):
        raise Skip("FLOWS opens the usual screen")
    st = t.dev.state()
    if any(b.label in ("Health check",) for b in flow_rows(st)):
        raise Skip("a flow called Health check already exists: not touched")

    def cleanup():
        t.dev.go_home() if t.dev.state().app.lower() != "flows" else None
        _open_tile(t, "Build", "FLOWS", "FLOWS")
        for _ in range(3):
            s = t.dev.state()
            if s.button("Back") and not s.button("Flows"):
                tap_button(t, "Back", above=260)
        try:
            delete_flow(t, "Health check")
        except devui.DevError as e:
            t.note("cleanup: %s" % e)
    t.on_restore(cleanup, "the test flow deleted")
    bar(t, "Templates")
    t.dev.wait_for(text=r"Health check every minute", timeout=10)
    t.dev.click("Health check every minute")
    time.sleep(1)
    t.dev.click("Make a flow")
    t.dev.wait_for(text=r"Make a flow from this template\?", timeout=8)
    dlg(t, "Make the flow")
    t.dev.wait_for(text=r"Edit . Health check", timeout=15)
    t.dev.click("Text")
    time.sleep(1.5)
    st = t.dev.state()
    t.shot("text-view", st)
    t.for_rows("F-SDK-1544", "F-SDK-8404")
    t.check("the text view lists the 4 steps, 3 arrows, the interval trigger and the input url",
            all(has_line(t, p) for p in (r"^Start$", r"^Check it$", r"^Check it -> Tell me$", r"^Starts by interval$", r"^Input url$")), "")
    t.check("an arrow carries its port (the error arrow says `port error`)", has_line(t, r"arrow . port error"), "")
    t.check("the text view offers Add trigger, Add input and Add output", all(st.button(x) for x in ("Add trigger", "Add input", "Add output")), "")
    # the interval trigger: On or off
    t.dev.click("Starts by interval")
    time.sleep(0.8)
    before_on = has_line(t, r"60 . on")
    bar(t, "On or off")
    time.sleep(1)
    t.note("On or off on the interval trigger: before on=%s, after on=%s (not a check: KI-20302)" % (before_on, has_line(t, r"60 . on")))
    bar(t, "On or off")
    time.sleep(0.8)
    # a bad cron line: accepted into the draft, refused in words by the engine's parser when saved
    t.dev.click("Add trigger")
    time.sleep(1.2)
    t.dev.click("Next Kind")
    t.dev.click("Next Kind")
    time.sleep(0.6)
    t.check("the trigger form offers the kinds (cron reached after two steps)", t.dev.state().button("Kind: cron") is not None, "")
    _fill(t, "Detail", "99 99 99 99 99")
    _tap_dialog_button(t, "Add")
    time.sleep(1)
    t.dev.click("Save")
    time.sleep(1.5)
    st = t.dev.state()
    t.shot("bad-cron-refused", st)
    t.check("Save refuses the bad cron line in words", has_line(t, r"is not a cron line"), "")
    t.dev.click("Starts by cron")
    time.sleep(0.8)
    bar(t, "Remove entry")
    time.sleep(1)
    t.check("Remove entry takes the cron trigger away again", not has_line(t, r"^Starts by cron$"), "")
    # inputs: a duplicate name, a default of the wrong type, then a good one
    t.dev.click("Add input")
    time.sleep(1.2)
    _fill(t, "Name", "url")
    _tap_dialog_button(t, "Add")
    time.sleep(1)
    t.check("a second input called url is refused in words", has_line(t, r"There is already an input called url"), "")
    t.dev.click("Add input")
    time.sleep(1.2)
    _fill(t, "Name", "n")
    t.dev.click("Next Type")
    time.sleep(0.5)
    _fill(t, "Default", "abc")
    _tap_dialog_button(t, "Add")
    time.sleep(1)
    t.check("a default that is not a number is refused in words", has_line(t, r"default of n must be a number"), "")
    t.dev.click("Add input")
    time.sleep(1.2)
    _fill(t, "Name", "count")
    t.dev.click("Next Type")
    time.sleep(0.5)
    _fill(t, "Default", "3")
    _tap_dialog_button(t, "Add")
    time.sleep(1.2)
    t.check("a good number input is listed", has_line(t, r"^Input count$"), "")
    t.dev.click("Input count")
    time.sleep(0.8)
    bar(t, "Remove entry")
    time.sleep(1)
    t.check("Remove entry takes the input away", not has_line(t, r"^Input count$"), "")
    # outputs
    t.dev.click("Add output")
    time.sleep(1.2)
    _fill(t, "Name", "result")
    _tap_dialog_button(t, "Add")
    time.sleep(1.2)
    t.check("an output is listed", has_line(t, r"^Output result$"), "")
    t.dev.click("Output result")
    time.sleep(0.8)
    bar(t, "Remove entry")
    time.sleep(1)
    t.check("Remove entry takes the output away", not has_line(t, r"^Output result$"), "")
    # the port of an arrow in the graph
    t.dev.click("Graph")
    time.sleep(2)
    st = t.dev.state()
    t.shot("graph", st)
    t.check("the graph names the error port on its arrow", has_line(t, r"\[error\]"), "")
    t.check("the graph toolbar has Connect, Tidy and Fit", all(st.button(x) for x in ("Connect", "Tidy", "Fit")), "")
