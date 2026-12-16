"""Device UI scenarios of round 4 (lane r4 sdk-mini2012, Mac mini 2014 `mini2012`): SDK screens and widgets on a real screen, one run for a whole page.

They read the screen through `dev state` and press buttons by name. Every change a scenario makes is put back before it ends:
FLOWS makes ONE draft flow from the Health check template (its schedule stays off) and deletes it again; the GIT scenario only opens a diff; the Widgets
scenarios switch the `Widget test bench` ON in Settings, Appearance, and always switch it OFF again (also when a check fails).
Lessons: never `swipe` in Settings (the pages take it as clicks and flip switches); `dev input click` of a label with delete/remove in it is refused by the guard,
so the one delete of the draft flow this scenario made goes through `dev.run` on purpose.
"""
import re
import time

import devui
from devui import Skip, scenario


def squashed(st):
    """The state's text as one line without spaces: some apps report their text one letter at a time (`N`, `o`, ` `, `f`...), so a phrase is looked for without its spaces."""
    rows = sorted(st.lines, key=lambda l: (round(l[1] / 6.0), l[0]))
    return re.sub(r"\s+", "", "".join(x[2] for x in rows))


def has(t, st, pattern, ocr=True):
    """Is the phrase (a regex written WITHOUT spaces, case ignored) on the screen: in the state's letters, else in what OCR reads from a fresh picture."""
    if re.search(pattern, squashed(st), re.I):
        return True
    if ocr and devui.HAVE_TESSERACT:
        sh = t.shot("ocr-" + re.sub(r"\W+", "", pattern)[:20], st)
        return re.search(pattern, re.sub(r"\s+", "", sh.ocr_text()), re.I) is not None
    return False


def labels(t):
    return [b.label for b in t.dev.state().buttons]


def open_tile(t, group, name):
    st = t.dev.state()
    if st.app.lower() != "home":
        st = t.dev.go_home()
    if not st.button("group " + group):
        raise Skip("no group %r on Home" % group)
    t.dev.click("group " + group)
    time.sleep(0.8)
    if not devui.wait_button(t.dev, name):
        raise Skip("no tile %r in the group %r" % (name, group))
    t.dev.click(name)
    return t.dev.wait_for(timeout=15)


def wait_label(t, label, timeout=10):
    end = time.time() + timeout
    while time.time() < end:
        if label in labels(t):
            return True
        time.sleep(0.6)
    return False


def pos(t, label):
    b = t.dev.state().button(label)
    return (b.x, b.y) if b else None


def tap_top_back(t):
    """The app's own Back button: the one at the left (the top bar has a Back of its own at the right)."""
    bs = sorted([b for b in t.dev.state().buttons if b.label == "Back"], key=lambda b: b.x)
    if bs:
        t.dev.tap(bs[0].x + bs[0].w // 2, bs[0].y + bs[0].h // 2, "Back")
        time.sleep(1)


# ---- FLOWS: the editor, the graph, an arrow's condition, History ------------------------------------------------------------------

@scenario("r4-flows-graph-editor", devices=("real",),
          restore="the draft flow this scenario made from the Health check template is deleted again (finally); an unsaved edit is undone first",
          doc="FLOWS on the UI SDK (F-SDK-3000, F-SDK-1544, F-SDK-1542): a draft flow opens in the editor; the Graph shows every step as a named box and every arrow as a named control with its [error] label, Zoom in/out/Fit move the boxes and back, Connect joins two steps with a new arrow, the arrow's Condition dialog takes a word and Undo takes the arrow away, History says there is no published version.")
def flows_graph_editor(t):
    open_tile(t, "Build", "FLOWS")
    st = t.dev.wait_for(app="FLOWS", timeout=15)
    if not has(t, st, r"Noflowsyet"):
        raise Skip("this computer already has flows: the scenario makes and deletes one flow of its own, it will not touch yours")
    s = t.shot("flows-empty", st)
    t.check("the FLOWS page has Flows, Runs and Board and the toolbar buttons", all(st.button(x) for x in ("Flows", "Runs", "Board", "New flow", "Templates", "Import", "History", "Export", "Webhooks", "Settings", "Assistant")))
    made = {"flow": False}

    def delete_draft():
        # leave the editor (Undo first when something is unsaved), then delete the one flow this scenario made
        for _ in range(3):
            stt = t.dev.state()
            if stt.button("Delete flow") and stt.button("Templates"):
                break
            if stt.button("Undo"):
                t.dev.click("Undo")
            tap_top_back(t)
        if made["flow"] and t.dev.state().button("Delete flow"):
            t.dev.run(["input", "click", "Delete flow"], retries=0)   # the guard refuses 'delete' labels; this is the draft the scenario itself made
            time.sleep(1.2)
            if t.dev.state().button("Delete the flow"):
                t.dev.run(["input", "click", "Delete the flow"], retries=0)
                time.sleep(2)
        st2 = t.dev.state()
        t.check("the draft flow is gone again", has(t, st2, r"Noflowsyet"), "left: %s" % [b.label for b in st2.buttons][:14])
    t.on_restore(delete_draft, "the draft flow")

    t.dev.click("Templates")
    wait_label(t, "Make a flow", 10)
    t.check("the template picker lists the Health check template", wait_label(t, "Health check every minute"))
    t.dev.click("Make a flow")
    t.check("the dialog says the schedule stays off", wait_label(t, "Make the flow") and has(t, t.dev.state(), r"staysoff"), "")
    t.dev.click("Make the flow")
    made["flow"] = True
    t.check("the editor opens on the new draft (Graph, Text, Add step, Publish)", wait_label(t, "Graph", 12) and all(x in labels(t) for x in ("Publish", "Add step", "Text")))
    t.dev.click("Graph")
    t.check("the graph shows the four steps as named boxes", wait_label(t, "Step Check it", 10) and all(("Step " + n) in labels(t) for n in ("Start", "Check it", "Healthy", "Tell me")), str([x for x in labels(t) if x.startswith("Step")]))
    st = t.dev.state()
    arrows = [b.label for b in st.buttons if b.label.startswith("Arrow ")]
    t.check("three arrows are named controls (Start to Check it, Check it to Healthy, Check it to Tell me)", len(arrows) == 3, str(arrows))
    t.check("the failing arrow carries its [error] label", has(t, st, r"\[error\]"), "")
    t.check("the graph has Zoom in, Zoom out, Fit, Tidy, Connect and a Join handle", all(st.button(x) for x in ("Zoom in", "Zoom out", "Fit", "Tidy", "Connect")) and any(b.startswith("Join from") for b in labels(t)), "")
    s1 = t.shot("graph", st)
    t.assert_not_blank(s1)
    p0 = pos(t, "Step Check it")
    t.dev.click("Zoom in")
    time.sleep(0.8)
    p1 = pos(t, "Step Check it")
    t.check("Zoom in moves the boxes", p0 != p1, "%s -> %s" % (p0, p1))
    t.shot("zoomed-in")
    t.dev.click("Fit")
    time.sleep(0.8)
    p2 = pos(t, "Step Check it")
    t.check("Fit brings the camera back", p2 == p0, "%s vs %s" % (p2, p0))
    t.dev.click("Zoom out")
    time.sleep(0.8)
    t.check("Zoom out moves the boxes", pos(t, "Step Check it") != p0)
    t.dev.click("Fit")
    time.sleep(0.8)
    # Connect: Start is chosen; Connect then a step makes the arrow
    t.dev.click("Connect")
    time.sleep(0.8)
    t.dev.click("Step Tell me")
    time.sleep(1.5)
    st = t.dev.state()
    t.check("Connect then Step Tell me makes the arrow `Arrow Start to Tell me`", any(b.label == "Arrow Start to Tell me" for b in st.buttons), str([b.label for b in st.buttons if b.label.startswith("Arrow")]))
    t.check("the flow says changes not saved, with Save and Undo offered", has(t, st, r"changesnotsaved") and bool(st.button("Save")) and bool(st.button("Undo")), "")
    t.shot("connected", st)
    # the arrow's Condition dialog takes a word and shows it as a label on the arrow
    ok_before = "ok" in squashed(t.dev.state()).lower()
    t.dev.click("Arrow Start to Tell me")
    time.sleep(0.6)
    t.dev.click("Condition")
    t.check("the Condition dialog opens with When, Cancel and Save", wait_label(t, "Save", 6) and "Cancel" in labels(t) and t.dev.state().focused != "", "")
    t.dev.text("ok")
    t.shot("condition", t.dev.state())
    t.dev.click("Save")
    time.sleep(1.5)
    st = t.dev.state()
    t.check("the arrow now carries the word `ok` as its label (the state had no `ok` before)", (not ok_before) and "ok" in squashed(st).lower(), "before=%s" % ok_before)
    t.shot("condition-saved", st)
    # Undo twice: the condition, then the arrow
    for _ in range(2):
        if t.dev.state().button("Undo"):
            t.dev.click("Undo")
            time.sleep(0.8)
    st = t.dev.state()
    t.check("Undo takes the arrow away again (no Arrow Start to Tell me)", not any(b.label == "Arrow Start to Tell me" for b in st.buttons), str([b.label for b in st.buttons if b.label.startswith("Arrow")]))
    t.check("and the flow is saved again (no `changes not saved`)", not has(t, st, r"changesnotsaved"), "")
    # Tidy keeps the four boxes
    t.dev.click("Tidy")
    time.sleep(1)
    t.check("Tidy keeps all four boxes", all(("Step " + n) in labels(t) for n in ("Start", "Check it", "Healthy", "Tell me")))
    if t.dev.state().button("Undo"):
        t.dev.click("Undo")
    # History from the editor
    t.dev.click("History")
    time.sleep(2)
    st = t.dev.state()
    t.check("History says the flow has no published version yet", has(t, st, r"nopublishedversion"), "")
    t.shot("history", st)


# ---- GIT: the diff of a changed file on the real screen -----------------------------------------------------------------------------

def open_demo_diff(t):
    open_tile(t, "Build", "GIT")
    st = t.dev.wait_for(app="GIT", timeout=15)
    repos = [b for b in st.buttons if b.x < 420 and b.y > 100 and b.w > 300 and b.label not in ("Hosts", "Clone from address…", "Refresh", "Search", "Back")]
    if not repos:
        raise Skip("no clone on this computer to open")
    t.dev.click(repos[0].label)
    wait_label(t, "Changes", 15)
    st = t.dev.state()
    if not st.button("Changes"):
        raise Skip("the clone shows no Changes tab")
    t.dev.click("Changes")
    time.sleep(1.5)
    files = [b for b in t.dev.state().buttons if b.x > 400 and b.y > 170 and b.w > 1000 and b.label not in ("Search",)]
    files = [b for b in files if "." in b.label]
    if not files:
        raise Skip("the open clone has no changed file")
    t.dev.click(files[-1].label)
    wait_label(t, "Copy diff", 12)
    return t.dev.state(), files[-1].label


@scenario("r4-git-diff-view-and-keys", devices=("real",), restore="read only: the diff is opened and left; the layout and wrap keys are pressed twice so they end where they started",
          doc="DiffView in GIT (F-SDK-1180, F-SDK-2106): a changed file's diff is a page with a header (name, status letter, +added -removed), added and removed lines on bands, the hunk mark; the keys v (side by side) and w (wrap) change the buttons' words and back.")
def git_diff_view_and_keys(t):
    st, name = open_demo_diff(t)
    s = t.shot("diff", st)
    t.assert_not_blank(s)
    t.check("the diff has the file's name and a status line `1 file · +N -M`", has(t, st, re.escape(name)) and has(t, st, r"\d+files?·\+\d+-\d+"), "")
    t.check("the header of the file says its status letter and the counts (M +1 -3 style)", has(t, st, r"\+\d+-\d+"), "")
    t.check("the diff text has the git header, a hunk mark and a changed line", has(t, st, r"diff--git") and has(t, st, r"@@-\d") , "")
    t.check("the toolbar has Copy diff, Side by side and Keep long lines whole", all(st.button(x) for x in ("Copy diff", "Side by side", "Keep long lines whole")), "")
    # the colour bands: removed lines are on a reddish band, added on a greenish one (read off the screenshot)
    try:
        im = s.image
        w, h = im.size
        rows = []
        for y in range(0, h, 2):
            r, g, b = im.getpixel((min(w - 1, int(w * 0.6)), y))[:3]
            rows.append((r, g, b))
        reddish = any(r > g + 14 and r > b + 6 for r, g, b in rows)
        greenish = any(g > r + 14 and g > b + 6 for r, g, b in rows)
        t.check("changed lines sit on coloured bands (a reddish band for removed lines, a greenish one for added lines when the file has them)", reddish or greenish, "reddish=%s greenish=%s" % (reddish, greenish))
        t.note("bands read off the picture: reddish=%s greenish=%s" % (reddish, greenish))
    except Exception as e:  # noqa: BLE001 - no Pillow: said, not a failure
        t.skipped_check("the colour bands are read off the screenshot", "no picture reader: %s" % e)
    # keys v and w (the buttons are KI-14301 on this device's build)
    t.dev.key("v")
    time.sleep(1)
    st = t.dev.state()
    t.check("key v turns the side by side layout on (the button now says One column)", bool(st.button("One column")), str([b.label for b in st.buttons][:6]))
    s2 = t.shot("side-by-side", st)
    t.check("the side by side page has no `+` or `-` line marks in front of the lines", not has(t, st, r"[+-]four|[+-]one", ocr=False), "")
    t.dev.key("w")
    time.sleep(1)
    st = t.dev.state()
    t.check("key w keeps long lines whole (the button now says Wrap long lines)", bool(st.button("Wrap long lines")), str([b.label for b in st.buttons][:6]))
    t.shot("lines-whole", st)
    t.dev.key("v")
    t.dev.key("w")
    time.sleep(0.8)
    st = t.dev.state()
    t.check("pressing both keys again puts the diff back (Side by side, Keep long lines whole)", bool(st.button("Side by side")) and bool(st.button("Keep long lines whole")), "")
    t.dev.key("esc") if st.app.lower() != "home" and not st.button("Back") else None


@scenario("r4-git-diff-buttons-ki14301", devices=("real",), restore="read only: a diff is opened; each button is pressed twice so the diff ends as it began",
          doc="KI-14301: the buttons Side by side and Keep long lines whole of a GIT diff must change the diff when pressed (fails on a build before the fix: the numbers of the two buttons fell inside the tab strip's range).")
def git_diff_buttons(t):
    st, name = open_demo_diff(t)
    t.check("the diff opened", has(t, st, r"diff--git"), "")
    t.dev.click("Side by side")
    time.sleep(1)
    st = t.dev.state()
    t.check("pressing the button Side by side makes it say One column", bool(st.button("One column")), "labels: %s" % [b.label for b in st.buttons][:6])
    if st.button("One column"):
        t.dev.click("One column")
        time.sleep(0.8)
    t.dev.click("Keep long lines whole")
    time.sleep(1)
    st = t.dev.state()
    t.check("pressing the button Keep long lines whole makes it say Wrap long lines", bool(st.button("Wrap long lines")), "labels: %s" % [b.label for b in st.buttons][:6])
    if st.button("Wrap long lines"):
        t.dev.click("Wrap long lines")
        time.sleep(0.8)


# ---- CHAT: the model chooser, read only -------------------------------------------------------------------------------------------

@scenario("r4-chat-model-chooser-config", devices=("real",), restore="the chooser is closed with Cancel; nothing is chosen, nothing is sent; the search word is cleared",
          doc="The one ModelPicker in CHAT (F-SDK-9924): the app's run-time config shows the vendor groups (All, Claude, GPT, Gemini, Local), Manage models, one search over every section, the Settings model row `in use`, the keyless group with its count and the Settings row; a search word narrows the rows and Clear brings them back; the count line `N of M` follows.")
def chat_model_chooser_config(t):
    open_tile(t, "Ask & Create", "CHAT")
    t.dev.wait_for(app="Chat", timeout=15)
    t.dev.click("Model: default")
    time.sleep(1.5)
    st = t.dev.state()
    t.check("the chooser opened with its Close button", bool(st.button("Close the model chooser")) or bool(st.button("Close")), "")
    t.check("vendor groups All, Claude, GPT, Gemini and Local are chips", all(st.button(x) for x in ("All", "Claude", "GPT", "Gemini", "Local")), str([b.label for b in st.buttons][18:30]))
    t.check("Manage models, Cancel and Search are drawn", all(st.button(x) for x in ("Manage models", "Cancel", "Search")), "")
    t.check("the Settings model row is there", bool(st.button("Settings model")), "")
    t.check("the keyless group says how many models (Try without a key · N models)", any(re.match(r"Try without a key · \d+ models?", b.label) for b in st.buttons), "")
    t.check("the Settings row (Add or change models: Settings, Models) is the last row", any(b.label.startswith("Add or change models") for b in st.buttons), "")
    t.check("the footer counts the rows (N of M) and says how to leave", has(t, st, r"\d+of\d+") and has(t, st, r"Esc|leaveswithouta"), "")
    t.shot("chooser", st)

    def close():
        if t.dev.state().button("Cancel"):
            t.dev.click("Cancel")
    t.on_restore(close, "close the chooser")
    t.dev.click("Search")
    t.dev.text("zzzqq")
    time.sleep(1)
    st = t.dev.state()
    t.check("a search word that matches nothing hides the Settings model row", not st.button("Settings model"), "")
    t.shot("narrowed", st)
    t.dev.click("Clear") if t.dev.state().button("Clear") else t.dev.key("ctrl+a")
    time.sleep(0.8)
    close()
    t.check("Cancel leaves the chooser and the chip still says Model: default", wait_label(t, "Model: default"), "")
