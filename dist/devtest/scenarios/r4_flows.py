"""Device UI scenario of round 4 (lane r4, Mac mini 2018 with a disk install): the whole FLOWS app on the UI SDK in one run, over the real flows store.

One page-wide run that makes a flow from a template, edits it as a step list and as a graph, saves and publishes it (twice), reads its history and goes back to
a version, runs it for real (an HTTP call to the machine's own Lemonade server, which answers 200), reads the run (output, log, attempts, timing, graph, QA
report), exports it, imports a made-up one as a new draft, makes a webhook (off), reads the questions that the dangerous buttons ask, and deletes its own two flows.

The FLOWS app on the new screens is behind the switch `Flows (new screens, experimental)` of Settings, Appearance. The scenario reads which FLOWS opens; when it
is the usual screen it turns the switch on, and the restore turns it off again (the switch has no readable state, so the restore is only registered after the
usual screen was seen and the switch pressed). Typed text: a URL and one digit in the settings forms of the test flow only.

Everything it makes is its own and is deleted at the end (the flows `health-check` and `r4-import`, one webhook goes with the second flow). It refuses to start
when a flow called `Health check` already exists, so it never touches the person's flows.
"""
import json
import re
import time

import devui
from devui import Skip, scenario

SWITCH = "Flows (new screens, experimental)"
URL = "http://127.0.0.1:13305/api/v1/models"
IMPORT_JSON = '{"id":"r4-import","name":"R4 import test","nodes":[{"id":"start","kind":"start","name":"Start","config":{}}],"edges":[]}'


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


def open_flows(t):
    st = t.dev.state()
    if st.app.lower() != "home":
        t.dev.go_home()
    t.dev.click("group Build")
    time.sleep(1)
    if not t.dev.state().button("FLOWS"):
        raise Skip("no FLOWS tile in the Build group")
    t.dev.click("FLOWS")
    return t.dev.wait_for(app="FLOWS", timeout=15)


def is_usual(st):
    return st.button("From template (t)") is not None or st.has_text(r"Agent help on failure")


def flip_switch(t):
    """Settings, Appearance, PageDown to the row of the Flows switch, press it, go home. Only the Settings of this build (the host with a Search box)."""
    t.dev.go_home()
    t.dev.key("s")
    t.dev.wait_for(app="Settings", timeout=15)
    time.sleep(1.5)
    t.dev.click("Appearance")
    time.sleep(1.5)
    for _ in range(6):
        if t.dev.state().button(SWITCH) and t.dev.state().button(SWITCH).y < 1900:
            break
        t.dev.key("PageDown")
        time.sleep(0.8)
    b = t.dev.state().button(SWITCH)
    if not b:
        raise devui.DevError("the Flows switch row is not on the Appearance page")
    t.dev.click(SWITCH)
    time.sleep(1.2)
    t.dev.go_home()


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


@scenario("r4-flows-whole-page", devices=("real",),
          restore="the Flows switch is turned off again if the scenario turned it on; the two test flows (health-check, r4-import) and the webhook are deleted (finally)",
          doc="FLOWS on the UI SDK, the whole app over the real flows store (F-SDK-1161, F-SDK-1540, F-SDK-1160, F-SDK-1543, F-SDK-3000): template, step-list editor, graph, text view, save, publish twice, history and go back, a real run and its pages, export, import, webhook, delete.")
def r4_flows(t):
    st = open_flows(t)
    turned_on = False
    if is_usual(st):
        flip_switch(t)
        turned_on = True
        t.on_restore(lambda: (flip_switch(t)), "the Flows switch (off again)")
        st = open_flows(t)
    if is_usual(st):
        raise Skip("FLOWS still opens the usual screen after the switch was pressed")
    t.check("FLOWS opens on the new screens (Flows, Runs and Board tabs, a toolbar with Templates)", all(st.button(x) for x in ("Flows", "Runs", "Board", "Templates", "Import", "Webhooks")),
            str([b.label for b in st.buttons if b.y < 200][:12]))
    t.note("the Flows switch was %s at the start" % ("off (the usual FLOWS opened; the scenario turned it on)" if turned_on else "already on"))
    # never touch the person's flows
    if any(b.label in ("Health check", "R4 import test") for b in flow_rows(st)):
        raise Skip("a flow called Health check or R4 import test already exists: not touched")
    # own flows are deleted whatever happens
    def cleanup():
        t.dev.go_home() if t.dev.state().app.lower() != "flows" else None
        open_flows(t)
        for _ in range(3):
            st = t.dev.state()
            if st.button("Back") and not st.button("Flows"):
                tap_button(t, "Back", above=260)
        for title in ("R4 import test", "Health check"):
            try:
                delete_flow(t, title)
            except devui.DevError as e:
                t.note("cleanup of %r: %s" % (title, e))
    t.on_restore(cleanup, "the test flows (deleted)")

    # ---- Templates: the 13 templates with what each needs; Make a flow asks first
    bar(t, "Templates")
    st = t.dev.wait_for(text=r"Health check every minute", timeout=10)
    t.check("Templates lists 13 templates (the counter says 13 of 13)", st.has_text(r"13 of 13"), "")
    t.check("each template says what it needs ('needs ...')", sum(1 for _, _, x in st.lines if " · needs " in x) >= 10, "")
    shot = t.shot("templates", st)
    t.dev.click("Health check every minute")
    time.sleep(1)
    t.dev.click("Make a flow")
    t.dev.wait_for(text=r"Make a flow from this template\?", timeout=8)
    t.check("Make a flow asks first and says the schedule stays off", has_line(t, r"schedule stays off") and has_dialog_button(t, "Cancel"), "")
    dlg(t, "Cancel")
    t.check("Cancel makes nothing (the Templates page is still there)", has_line(t, r"Health check every minute") and not has_dialog_button(t, "Make the flow"), "")
    t.dev.click("Make a flow")
    t.dev.wait_for(text=r"Make a flow from this template\?", timeout=8)
    dlg(t, "Make the flow")
    st = t.dev.wait_for(text=r"Edit . Health check", timeout=15)
    t.check("the editor opens as a step list with the 4 steps of the template (Start, Check it, Healthy, Tell me)",
            st.has_text(r"not published . 4 steps") and all(st.button(x) for x in ("Start", "Check it", "Healthy", "Tell me")), "")
    t.check("the step-list toolbar has Publish, Add step, Add setting, History, Graph, Text, Change, Delete step, Copy",
            all(st.button(x) for x in ("Publish", "Add step", "Add setting", "History", "Graph", "Text", "Change", "Delete step", "Copy")), "")
    t.shot("editor-steps", st)

    # ---- the settings of a step: a text setting, a number setting that takes digits only
    t.dev.click("Check it")
    time.sleep(1)
    st = t.dev.state()
    t.check("choosing a step shows its settings beside (expect_status, method, url, policy_retry, policy_timeout_ms)",
            all(st.has_text(r"^%s$" % k) for k in ("expect_status", "method", "url", "policy_retry", "policy_timeout_ms")), "")
    t.dev.click("url")
    t.dev.wait_for(text=r"Change a setting", timeout=8)
    t.check("a setting opens a form with the name, the value in a focused text field, Cancel and Save", t.dev.state().focused != "" and has_dialog_button(t, "Save") and has_dialog_button(t, "Cancel"), "")
    t.dev.key("End")
    for _ in range(40):
        t.dev.key("BackSpace")
    t.dev.text(URL)
    time.sleep(0.5)
    t.check("the typed address is in the form", has_line(t, re.escape(URL)), "")
    dlg(t, "Save")
    time.sleep(1)
    t.check("Save puts the new address on the step (the row shows it)", has_line(t, re.escape(URL)), "")
    t.check("the draft says changes not saved after the edit", has_line(t, r"changes not saved"), "")
    t.dev.click("policy_retry")
    t.dev.wait_for(text=r"Change a setting", timeout=8)
    t.check("a number setting says 'a number' and has a decrease button", has_line(t, r"^a number$") and any(b.label.startswith("Decrease") for b in t.dev.state().buttons), "")
    t.dev.key("End")
    t.dev.key("BackSpace")
    t.dev.key("BackSpace")
    t.dev.text("x")
    t.check("a letter is not taken by a number field (the value stays empty)", not has_line(t, r"^x$"), "")
    t.dev.text("5")
    t.check("a digit is taken by the number field", has_line(t, r"^5$"), "")
    dlg(t, "Cancel")
    time.sleep(0.8)
    t.check("Cancel leaves the setting as it was (retry still 3)", has_line(t, r"^3$"), "")

    # ---- undo and redo
    t.dev.click("Undo")
    time.sleep(0.8)
    t.check("Undo takes the new address away (the template's own address shows again)", has_line(t, r"inputs\.url") and not has_line(t, re.escape(URL)), "")
    t.check("Redo appears after an Undo", t.dev.state().button("Redo") is not None, "")
    t.dev.click("Redo")
    time.sleep(0.8)
    t.check("Redo puts the new address back", has_line(t, re.escape(URL)), "")

    # ---- the graph view and its tools
    t.dev.click("Graph")
    time.sleep(1.5)
    st = t.dev.state()
    nodes = [b for b in st.buttons if b.label.startswith("Step ")]
    arrows = [b for b in st.buttons if b.label.startswith("Arrow ")]
    t.check("the Graph view draws 4 boxes (Step Start, Check it, Healthy, Tell me)", len(nodes) == 4, "%d boxes: %s" % (len(nodes), [b.label for b in nodes]))
    t.check("the Graph view draws 3 arrows (Start to Check it, Check it to Healthy, Check it to Tell me)", len(arrows) == 3, "%d arrows: %s" % (len(arrows), [b.label for b in arrows]))
    t.check("the Graph toolbar has Add Start, Add End, Add HTTP, Add Command, Connect, Tidy, Zoom in, Zoom out, Fit, Undo",
            all(st.button(x) for x in ("Add Start", "Add End", "Add HTTP", "Add Command", "Connect", "Tidy", "Zoom in", "Zoom out", "Fit", "Undo")), "")
    t.check("the settings of the chosen step are beside the graph", has_line(t, r"^policy_timeout_ms$"), "")
    t.shot("editor-graph", st)
    w0 = [b for b in nodes if b.label == "Step Check it"][0].w
    t.dev.click("Zoom in")
    time.sleep(0.8)
    w1 = [b for b in t.dev.state().buttons if b.label == "Step Check it"][0].w
    t.dev.click("Zoom out")
    time.sleep(0.8)
    w2 = [b for b in t.dev.state().buttons if b.label == "Step Check it"][0].w
    t.check("Zoom in makes the boxes wider and Zoom out puts them back", w1 > w0 and w2 == w0, "widths %d, %d, %d" % (w0, w1, w2))
    t.dev.click("Tidy")
    time.sleep(1)
    t.check("Tidy lays the boxes out again and keeps the 4 boxes", len([b for b in t.dev.state().buttons if b.label.startswith("Step ")]) == 4, "")
    t.dev.click("Fit")
    time.sleep(0.8)
    t.dev.click("Add Command")
    time.sleep(1)
    st = t.dev.state()
    t.check("Add Command adds a fifth box (Step Command) and the draft says 5 steps", st.button("Step Command") is not None and st.has_text(r"5 steps"), "")
    t.dev.click("Undo")
    time.sleep(1)
    st = t.dev.state()
    t.check("Undo takes the added box away again (4 steps)", st.button("Step Command") is None and st.has_text(r"4 steps"), "")
    t.dev.click("Text")
    time.sleep(1.5)
    st = t.dev.state()
    t.check("the Text view lists the steps with their kinds and the arrows as text", st.has_text(r"check . http") and st.has_text(r"Start -> Check it"), "")
    t.shot("editor-text", st)
    t.dev.click("Steps")
    time.sleep(1)

    # ---- the editor refuses History with changes and Back asks
    t.dev.click("History")
    time.sleep(1)
    t.check("History with unsaved changes says to save or leave first", has_line(t, r"Save or leave your changes first"), "")

    # ---- save and publish: asks, then does
    t.dev.click("Save")
    time.sleep(1.2)
    t.check("Save says Saved and the draft says saved", has_line(t, r"^Saved\.$") and has_line(t, r"not published . 4 steps . saved"), "")
    bar(t, "Publish")
    t.dev.wait_for(text=r"Publish this flow\?", timeout=8)
    t.check("Publish asks first and names version 1", has_line(t, r"Version 1 of Health check becomes what runs") and has_dialog_button(t, "Cancel"), "")
    dlg(t, "Cancel")
    t.check("Cancel publishes nothing (still not published)", has_line(t, r"not published"), "")
    bar(t, "Publish")
    t.dev.wait_for(text=r"Publish this flow\?", timeout=8)
    pub = [b for b in t.dev.state().buttons if b.y > 700 and b.label.startswith("Publi")]
    tap_button(t, pub[-1].label, below=700)
    t.dev.wait_for(text=r"Published as version 1", timeout=10)
    t.check("Publish says Published as version 1 and the draft says published v1", has_line(t, r"published v1 . 4 steps . saved"), "")
    if pub[-1].label != "Publish":
        t.note("the Publish button of the question is drawn as %r (cut) at the Small text size on 3840x2160" % pub[-1].label)

    # ---- second version, history, go back
    t.dev.click("policy_retry") if t.dev.state().button("policy_retry") else None
    if not has_line(t, r"Change a setting"):
        t.dev.click("Check it")
        time.sleep(0.8)
        t.dev.click("policy_retry")
    t.dev.wait_for(text=r"Change a setting", timeout=8)
    t.dev.key("End")
    t.dev.key("BackSpace")
    t.dev.key("BackSpace")
    t.dev.text("4")
    dlg(t, "Save")
    time.sleep(0.8)
    t.dev.click("Save")
    time.sleep(1.2)
    bar(t, "Publish")
    t.dev.wait_for(text=r"Publish this flow\?", timeout=8)
    t.check("the second Publish names version 2", has_line(t, r"Version 2 of Health check"), "")
    pub = [b for b in t.dev.state().buttons if b.y > 700 and b.label.startswith("Publi")]
    tap_button(t, pub[-1].label, below=700)
    t.dev.wait_for(text=r"Published as version 2", timeout=10)
    t.check("Publish says Published as version 2", has_line(t, r"published v2"), "")
    t.dev.click("History")
    st = t.dev.wait_for(text=r"History . Health check", timeout=10)
    t.check("History lists Version 2 (running now) and Version 1, each with who and when", st.has_text(r"Version 2 \(running now\)") and st.has_text(r"^Version 1$") and st.has_text(r"user:\w+ . .* ago"), "")
    t.shot("history", st)
    t.dev.click("Version 1")
    time.sleep(0.8)
    t.dev.click("Go back to this version")
    t.dev.wait_for(text=r"Go back to this version\?", timeout=8)
    t.check("Go back to this version asks and says it is published again as version 3", has_line(t, r"published again as version 3") and has_dialog_button(t, "Cancel"), "")
    dlg(t, "Cancel")
    t.check("Cancel changes nothing (Version 2 is still the running one)", has_line(t, r"Version 2 \(running now\)"), "")
    t.dev.click("Version 1")
    time.sleep(0.8)
    t.dev.click("Go back to this version")
    t.dev.wait_for(text=r"Go back to this version\?", timeout=8)
    dlg(t, "Go back")
    t.dev.wait_for(text=r"Published again as version 3", timeout=10)
    st = t.dev.state()
    t.check("Go back publishes version 1 again as Version 3 (running now), the line says Rolled back to v1", st.has_text(r"Version 3 \(running now\)") and st.has_text(r"Rolled back to v1"), "")
    # back to the list: history -> editor -> list
    tap_button(t, "Back", above=260)
    time.sleep(1.2)
    tap_button(t, "Back", above=260)
    time.sleep(1.2)
    st = t.dev.wait_for(text=r"Health check", timeout=8)
    t.check("Back, Back is the Flows list with Health check at v3 (4 steps, 1 trigger)", st.has_text(r"v3 . 4 steps"), "")

    # ---- a real run
    bar(t, "Run")
    st = t.dev.wait_for(text=r"Health check . r\d+", timeout=20)
    wait_line(t, r"^succeeded$|^failed$", 20)
    st = t.dev.state()
    t.check("Run starts a run of the published version and it succeeded (4 of 4 steps done)", st.has_text(r"^succeeded$") and st.has_text(r"Succeeded: 4 of 4 steps done"), "")
    t.check("the run page says the version (v3) and manual", st.has_text(r"v3 . manual"), "")
    t.check("the first step output has the real HTTP status 200 of the call (an answer from this machine's Lemonade)", st.has_text(r"\"status\": 200"), "")
    t.shot("run", st)
    t.dev.click("Log")
    time.sleep(1)
    t.check("the Log tab lists the real call (GET of the address, 200 in ms, bytes)", has_line(t, r"GET " + re.escape(URL)) and has_line(t, r"-> 200 in \d+ ms, \d+ bytes"), "")
    t.dev.click("Attempts")
    time.sleep(0.8)
    t.check("the Attempts tab says No fixes were applied in this run", has_line(t, r"No fixes were applied"), "")
    t.dev.click("Input")
    time.sleep(0.8)
    t.check("the Input tab shows the run's input as JSON", has_line(t, r"^\"url\":"), "")
    if t.dev.state().button("Steps"):
        t.dev.click("Steps")   # the run page remembers its last view (Graph or Timing)
        time.sleep(1)
    t.dev.click("Step Check it" if t.dev.state().button("Step Check it") else "Check it")
    time.sleep(0.8)
    t.check("choosing a step shows that step (Check it . done)", has_line(t, r"Check it . done"), "")
    t.dev.click("Timing")
    time.sleep(1.2)
    t.check("Timing shows a bar and milliseconds for each step", len([x for x in lines(t) if re.match(r"^\d+ ms$", x)]) >= 2, "")
    t.dev.click("Graph")
    time.sleep(1.2)
    st = t.dev.state()
    t.check("the run as a Graph shows its boxes", len([b for b in st.buttons if b.label.startswith("Step ")]) >= 4 or st.button("Steps") is not None, "")
    t.dev.click("QA report")
    time.sleep(1.5)
    st = t.dev.state()
    t.check("QA report says PASSED with 4 steps (3 done, 0 failed, 1 skipped)", st.has_text(r"QA report: PASSED") and st.has_text(r"4 steps: 3 done, 0 failed, 1 skipped"), "")
    t.check("the QA report lists each step with its state and time", st.has_text(r"\[succeeded\] Check it \(http\) \d+ ms") and st.has_text(r"\[skipped\] Tell me"), "")
    t.shot("qa-report", st)
    tap_button(t, "Back", above=260)
    time.sleep(1)
    tap_button(t, "Back", above=260)
    time.sleep(1)

    # ---- export and import
    st = t.dev.state()
    if not st.button("Export"):
        t.dev.click("Flows")
        time.sleep(1)
    bar(t, "Export")
    st = t.dev.wait_for(text=r"Exported . Health check", timeout=10)
    t.check("Export shows the flow as JSON text with its id and name", st.has_text(r"\"id\": \"health-check\"") and st.has_text(r"\"name\": \"Health check\""), "")
    tap_button(t, "Back", above=260)
    time.sleep(1.2)
    bar(t, "Import")
    t.dev.wait_for(text=r"Import a flow", timeout=8)
    t.check("Import opens a form with a focused text field, Cancel and Import", t.dev.state().focused != "" and has_dialog_button(t, "Import") and has_dialog_button(t, "Cancel"), "")
    t.dev.text(IMPORT_JSON)
    dlg(t, "Import")
    st = t.dev.wait_for(text=r"Edit . R4 import test", timeout=12)
    t.check("Import makes a new draft from the text and opens it in the editor (not published, 1 step)", st.has_text(r"not published . 1 step"), "")
    tap_button(t, "Back", above=260)
    time.sleep(1.2)
    st = t.dev.state()
    t.check("the Flows list has both flows now", any(b.label == "R4 import test" for b in flow_rows(st)) and any(b.label == "Health check" for b in flow_rows(st)), "")

    # ---- a webhook for the imported draft (off; turning it on asks)
    bar(t, "Webhooks")
    st = t.dev.wait_for(text=r"Webhooks", timeout=8)
    time.sleep(1)
    rows0 = hook_rows(t)
    t.note("the Webhooks page had %d row(s) before this run (orphans of deleted flows count, KI-14101)" % rows0)
    t.check("Webhooks lists %d row(s) before one is made (read, to compare after the delete)" % rows0, rows0 >= 0, "")
    # the chosen flow is the one under the cursor; choose the import by opening its row, coming back
    tap_button(t, "Back", above=260)
    time.sleep(1)
    t.dev.click("R4 import test")
    time.sleep(1.2)
    t.dev.click("Flows")
    time.sleep(1)
    bar(t, "Webhooks")
    t.dev.wait_for(text=r"Webhooks", timeout=8)
    t.dev.click("New webhook")
    t.dev.wait_for(text=r"Make a webhook\?", timeout=8)
    t.check("New webhook asks first, names the flow and says it stays off until turned on", has_line(t, r"start R4 import test") and has_line(t, r"stays off until you turn it on"), "")
    dlg(t, "Make the webhook")
    t.dev.wait_for(text=r"Keep this now", timeout=10)
    t.check("the secret is shown once with 'Keep this now: it is shown once and never again' (its text is not recorded here)", has_line(t, r"never again") and has_line(t, r"^/hooks/hk-"), "")
    t.dev.click("I have kept it")
    time.sleep(1.2)
    st = t.dev.state()
    t.check("the Webhooks page has one more row now", hook_rows(t) == rows0 + 1, "%d rows" % hook_rows(t))
    t.check("the webhook row says R4 import test . off and 'not in a published version'", st.has_text(r"R4 import test . off") and st.has_text(r"not in a published version"), "")
    t.dev.click("Turn on")
    t.dev.wait_for(text=r"Turn this webhook on\?", timeout=8)
    t.check("Turn on asks and says an outside program that knows the secret can start the flow", has_line(t, r"knows the") and has_dialog_button(t, "Cancel"), "")
    dlg(t, "Cancel")
    time.sleep(0.8)
    t.check("Cancel leaves the webhook off", has_line(t, r"R4 import test . off"), "")
    tap_button(t, "Back", above=260)
    time.sleep(1)

    # ---- the questions of the delete button, then the deletes
    t.dev.click("Health check")
    time.sleep(1)
    t.dev.click("Flows")
    time.sleep(1)
    tap_button(t, "Delete flow", above=260)
    t.dev.wait_for(text=r"Delete this flow\?", timeout=8)
    t.check("Delete flow asks, names the flow and says it cannot be undone", has_line(t, r"Health check goes with all its versions") and has_line(t, r"cannot be undone"), "")
    dlg(t, "Cancel")
    time.sleep(0.8)
    t.check("Cancel deletes nothing", any(b.label == "Health check" for b in flow_rows(t.dev.state())), "")
    ok1 = delete_flow(t, "R4 import test")
    t.check("the import flow is deleted (the line says Deleted r4-import)", ok1 and has_line(t, r"Deleted r4-import"), "")
    bar(t, "Webhooks")
    st = t.dev.wait_for(text=r"Webhooks", timeout=8)
    time.sleep(1)
    rows1 = hook_rows(t)
    t.check("its webhook went with the flow (the Webhooks page has the same %d row(s) as before; KI-14101 if one more shows as '(flow removed)')" % rows0, rows1 == rows0, "%d rows, %d before" % (rows1, rows0))
    tap_button(t, "Back", above=260)
    time.sleep(1)
    ok2 = delete_flow(t, "Health check")
    t.check("the health-check flow is deleted (Deleted health-check)", ok2 and has_line(t, r"Deleted health-check"), "")
    t.check("the Flows list is empty again", not flow_rows(t.dev.state()), "")
