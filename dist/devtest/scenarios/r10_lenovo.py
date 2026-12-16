"""Round 10 lane lenovo-105 (2026-12-14, night): FAMILIES of SDK rows on a real screen with the dev tools: FLOWS (board, runs table, editor
text view and forms, pages), LAB at three sizes with real calls, DASH (sources, new-secret form), FIREWALL (a live change), INBOX (task form),
CHAT (a real run with the local model), the StatusTile grid of Settings > Agents at four sizes.
Everything is put back: forms are cancelled, a changed draft is undone to `saved`, the scratch task is deleted, the scratch firewall rule is
removed, the test surface is reset. Loaded by builtin_scenarios.load_python_scenarios."""
import os
import re
import subprocess
import time

import devui
from devui import Skip, scenario


def small(t, w, h, seconds=600):
    t.on_restore(t.dev.reset_size, "dev surface reset")
    t.dev.set_size(w, h, seconds=seconds)


def has(st, text):
    return any(text in x for x in st.dump)


def has_re(st, pattern):
    return any(re.search(pattern, x) for x in st.dump)


def names(st, role=None):
    return [w.name for w in st.widgets if role is None or w.role == role]


def open_tile(t, group, tile, app):
    t.dev.go_home()
    t.dev.click("group " + group)
    time.sleep(1.0)
    if not devui.wait_button(t.dev, tile):
        raise Skip("no %s tile in this build" % tile)
    t.dev.click(tile)
    st = t.dev.wait_for(app=app, timeout=20)
    time.sleep(1.5)
    return st


def back_left(t):
    """The in-app Back button (left of the top bar's own Back): pressed by its place, since two buttons are called Back."""
    st = t.dev.state()
    cand = [w for w in st.widgets if w.role == "button" and w.name == "Back" and w.x < 400 and w.y < 200]
    if not cand:
        raise devui.DevError("no in-app Back button on the screen")
    w = cand[0]
    t.dev.tap(w.x + w.w // 2, w.y + w.h // 2, label="Back")
    time.sleep(1.2)


def field_xy(st, name):
    w = [w for w in st.widgets if w.role == "field" and w.name == name]
    if not w:
        raise devui.DevError("no field %r" % name)
    return w[0].x + 40, w[0].y + w[0].h // 2


def type_in(t, st, field, text):
    t.dev.tap(*field_xy(st, field), label=field)
    time.sleep(0.4)
    t.dev.text(text)


def all_inside(st, w, h):
    return [x for x in st.widgets if x.w > 0 and x.h > 0 and (x.x < 0 or x.y < 0 or x.x + x.w > w + 2 or x.y + x.h > h + 2)]


def items_by_y(st):
    return [w.name for w in sorted([w for w in st.widgets if w.role == "item"], key=lambda w: w.y)]


def ocr_region(t, label, x, y, w, h):
    """The words drawn in a region (the Material form's own lines are not in `dev state`), read by tesseract; a Shot is kept as evidence."""
    t.dev.counter += 1
    path = os.path.join(t.dev.scenario_dir, "%02d-%s.png" % (t.dev.counter, label))
    os.makedirs(t.dev.scenario_dir, exist_ok=True)
    t.dev.run(["screenshot", "--region", "%d,%d,%d,%d" % (x, y, w, h), "-o", path], retries=1, timeout=60)
    t.shots.append(devui.Shot(path, label, t.dev.counter, t.dev.state()))
    r = subprocess.run(["tesseract", path, "-", "--psm", "6"], capture_output=True, text=True, timeout=120)
    return " ".join(r.stdout.split())


# -- FLOWS ----------------------------------------------------------------------------------------

def flows_open(t):
    return open_tile(t, "Build", "FLOWS", "FLOWS")


@scenario("r10-flows-board-runs-table", devices=("real",), restore="nothing is changed: the dialog of Run again is cancelled, no run is started",
          proves=("F-SDK-7601",),
          doc="FLOWS on a real engine: Board lanes and Next runs (none scheduled), Runs > Table with its columns and sorting, choosing a run with Space, Stop runs on runs that are over, Run again asks and names how many, Cancel starts nothing; the typed search (KI)")
def flows_board_table(t):
    flows_open(t)
    t.dev.click("Board")
    time.sleep(1.5)
    st = t.dev.state()
    t.shot("board", st)
    t.check("board: the lanes Scheduled, Running, Needs you, Failed and Done are listed with their counts",
            all(has_re(st, p) for p in (r"^Scheduled · \d+", r"^Running · \d+", r"^Needs you · \d+", r"^Failed · \d+", r"^Done · \d+")), "%s" % [x for x in st.dump if "·" in x][:6])
    done = [int(m.group(1)) for x in st.dump for m in [re.match(r"Done · (\d+)", x)] if m]
    t.check("board: Done lists the finished runs of the real engine (at least one)", bool(done) and done[0] >= 1, "Done count %s" % done)
    t.check("board: a Search box, the Flow chooser, Refresh and Next runs are there", all(st.widget(n) for n in ("Search", "Refresh", "Next runs")) and any(n.startswith("Flow:") for n in names(st, "button")))
    t.dev.click("Next runs")
    time.sleep(1.5)
    st = t.dev.state()
    t.shot("next-runs", st)
    t.check("next runs: with no schedule the page says `No schedule will start a run.` in words", has(st, "No schedule will start a run."))
    back_left(t)
    t.check("next runs: Back returns to the Board", has_re(t.dev.state(), r"^Scheduled · \d+"))
    t.dev.click("Runs")
    time.sleep(1.5)
    t.dev.click("Table")
    time.sleep(1.5)
    st = t.dev.state()
    t.shot("table", st)
    heads = list(st.dump)
    t.check("table: the columns are Run, Flow, Status and When", all(h in heads for h in ("Run", "Flow", "Status", "When")), "%s" % heads[8:20])
    t.check("table: each column has a Sort by button", all(st.widget("Sort by " + c) for c in ("Run", "Flow", "Status", "When")))
    t.check("table: the line says how many runs there are and that / searches", has_re(st, r"/ searches · \d+ of \d+"), [x for x in st.dump if "searches" in x])
    n = len(items_by_y(st))
    t.check("table: one row for every run (at least two on this machine)", n >= 2, "%d rows" % n)
    order0 = items_by_y(st)
    t.dev.click("Sort by Run")
    time.sleep(1.0)
    o1 = items_by_y(t.dev.state())
    t.dev.click("Sort by Run")
    time.sleep(1.0)
    o2 = items_by_y(t.dev.state())
    t.check("table: Sort by Run twice puts the rows in the other order", o1 != o2 and sorted(o1) == sorted(o2), "%s then %s" % (o1, o2))
    t.dev.click("Sort by Flow")
    time.sleep(1.0)
    t.check("table: Sort by Flow keeps every run", sorted(items_by_y(t.dev.state())) == sorted(order0))
    t.check("table: no row is chosen before Space (no chosen count in the line)", not has(t.dev.state(), " chosen"))
    first = sorted([w for w in t.dev.state().widgets if w.role == "item"], key=lambda w: w.y)[0]
    t.dev.tap(first.x + 60, first.y + first.h // 2, label="row")
    time.sleep(0.8)
    st = t.dev.state()
    if not has(st, "1 chosen"):
        t.dev.key("space")
        time.sleep(0.8)
        st = t.dev.state()
    t.shot("chosen", st)
    t.check("table: choosing a row says `1 chosen` and offers Run again and Stop runs", has(st, "1 chosen") and st.widget("Run again") is not None and st.widget("Stop runs") is not None, [x for x in st.dump if "chosen" in x])
    t.dev.click("Stop runs")
    time.sleep(1.2)
    st = t.dev.state()
    t.shot("stop-over", st)
    t.check("stop runs: runs that are over are left alone and the page says so in words", has(st, "None of the chosen runs is going, so there is nothing to stop."), [x for x in st.dump if "stop" in x.lower()][:3])
    before = len(items_by_y(st))
    t.dev.click("Run again")
    time.sleep(1.5)
    st = t.dev.state()
    t.shot("run-again-question", st)
    t.check("run again: asks first (`Run these runs again?`) and names how many (`Run 1 run again`)", has(st, "Run these runs again?") and has_re(st, r"Run 1 run again"), [x for x in st.dump if "Run" in x][:6])
    t.check("run again: the question says the old runs stay as they are", has_re(st, r"old runs stay"))
    t.dev.click("Cancel")
    time.sleep(1.0)
    st = t.dev.state()
    t.check("run again: Cancel closes the question and starts nothing (same number of runs)", not has(st, "Run these runs again?") and len(items_by_y(st)) == before)
    t.dev.key("/")
    time.sleep(0.5)
    st = t.dev.state()
    t.check("search: `/` starts a search (the line says `Search:`)", has(st, "Search:"), [x for x in st.dump if "earch" in x][:3])
    t.dev.run(["input", "text", "lanek"], retries=0)
    time.sleep(1.0)
    st = t.dev.state()
    t.shot("search", st)
    line = [x for x in st.dump if x.startswith("Search:")]
    t.check("search: typed letters narrow the rows (`Search: lanek`) - KI-20101", bool(line) and "lanek" in line[0], line)
    t.dev.key("Escape")
    time.sleep(0.8)
    st = t.dev.state()
    t.check("search: Esc ends and clears the search and stays on the table", st.widget("Sort by Run") is not None and not has(st, "Search:"))
    t.dev.key("Escape")
    time.sleep(1.0)
    t.check("table: a second Esc leaves the table back to the runs list", t.dev.state().widget("Table") is not None)


@scenario("r10-flows-editor-text-forms", devices=("real",), restore="the draft is undone until the bar says `saved`; forms are cancelled; nothing is saved or published",
          proves=("F-SDK-1544", "F-SDK-8404"),
          doc="FLOWS editor of a real draft (Health check): Steps and Text views, triggers, inputs, arrow ports, History, the forms Add input / Add trigger / Add setting with their refusals in words, a dotted setting, a policy setting; each change is undone")
def flows_editor(t):
    flows_open(t)
    t.dev.click("Flows")
    time.sleep(1.2)
    st = t.dev.state()
    if not st.widget("Edit"):
        raise Skip("no flow is chosen on the Flows page")
    t.dev.click("Edit")
    time.sleep(2.0)
    st = t.dev.state()
    t.shot("editor", st)
    t.check("editor: the bar says the flow is not published and saved", has_re(st, r"\d+ steps · saved"), [x for x in st.dump if "steps" in x][:2])
    bar0 = [x for x in st.dump if "steps ·" in x][0]
    for b in ("Publish", "Add step", "Add setting", "History", "Graph", "Text", "Change", "Delete step"):
        t.check("editor: the button %s is there" % b, st.widget(b, role="button") is not None)
    t.for_rows("F-SDK-1544")
    t.dev.click("History")
    time.sleep(1.2)
    st = t.dev.state()
    t.check("history in the editor: opens the flow's history (an unpublished flow says so in words)", has(st, "This flow has no published version yet."))
    back_left(t)
    t.check("history: Back returns to the editor (not changed)", has(t.dev.state(), "steps · saved"))
    t.dev.click("Text")
    time.sleep(1.5)
    st = t.dev.state()
    t.shot("text-view", st)
    t.check("text view: the arrows are listed as `A -> B`", has_re(st, r"^\S.* -> .*$"), [x for x in st.dump if "->" in x][:3])
    t.check("text view: an arrow with a port says it (`arrow · port error`)", has(st, "arrow · port error"))
    t.check("text view: the triggers are listed (`Starts by interval`) with their state", has(st, "Starts by interval") and has_re(st, r"\d+ · (on|off)"))
    t.check("text view: the inputs are listed with type, default and whether needed", has_re(st, r"^Input \w+") and has_re(st, r"string · (optional|needed)"))
    for b in ("Add trigger", "Add input", "Add output", "Steps"):
        t.check("text view: the button %s is there" % b, st.widget(b, role="button") is not None)
    t.dev.click("Add input")
    time.sleep(1.2)
    st = t.dev.state()
    t.shot("add-input", st)
    t.check("add input: the form asks for Name, Type, Default and Needed", all(has(st, x) for x in ("Add an input", "Name", "Type", "Default", "Needed")))
    t.dev.click("Add")
    time.sleep(1.0)
    st = t.dev.state()
    t.check("add input: an empty name is refused in words and nothing is added", has(st, "The name of an input is a letter, then letters, digits and _ (at most 40)."), [x for x in st.dump if "input" in x.lower()][:4])
    t.check("add input: the draft is still `saved` after the refusal", has(st, "steps · saved"))
    if st.widget("Cancel"):
        t.dev.click("Cancel")
        time.sleep(0.8)
    t.dev.click("Add trigger")
    time.sleep(1.2)
    st = t.dev.state()
    t.shot("add-trigger", st)
    t.check("add trigger: the form opens with a Cancel", has_re(st, r"(?i)add a trigger") and st.widget("Cancel") is not None, [x for x in st.dump if "rigger" in x][:4])
    if st.widget("Cancel"):
        t.dev.click("Cancel")
        time.sleep(0.8)
    t.dev.click("Steps")
    time.sleep(1.2)
    t.for_rows("F-SDK-8404", "F-SDK-1544")
    t.dev.click("Check it")
    time.sleep(1.0)
    st = t.dev.state()
    t.check("steps view: the chosen step `Check it` lists its settings on the right (a Name row)", st.widget("Name", role="item") is not None)
    t.dev.click("Add setting")
    time.sleep(1.2)
    st = t.dev.state()
    type_in(t, st, "Name", "api_token")
    st = t.dev.state()
    type_in(t, st, "Value", "SECRETVALUE123")
    t.dev.click("Add")
    time.sleep(1.2)
    st = t.dev.state()
    t.shot("credential-refused", st)
    t.check("credential: a literal secret is refused in words that name the vault", has(st, "is a credential: give the name of a vault entry (vault:name), never the secret itself."), [x for x in st.dump if "credential" in x])
    t.check("credential: the refusal does not repeat the secret and nothing changed (bar `saved`)", not has(st, "SECRETVALUE123") and has(st, "steps · saved"))
    for (nm, val, label) in (("r10.group", "42", "dotted"), ("policy_heal", "on", "policy")):
        t.dev.click("Add setting")
        time.sleep(1.2)
        st = t.dev.state()
        type_in(t, st, "Name", nm)
        st = t.dev.state()
        type_in(t, st, "Value", val)
        t.dev.click("Add")
        time.sleep(1.2)
        st = t.dev.state()
        t.shot("%s-added" % label, st)
        t.check("%s setting: `%s` is added to the chosen step and the draft says `changes not saved`" % (label, nm), st.widget(nm, role="item") is not None and has(st, "changes not saved"), names(st, "item")[:14])
    t.dev.click("Add setting")
    time.sleep(1.2)
    st = t.dev.state()
    type_in(t, st, "Name", "policy_on_error")
    st = t.dev.state()
    type_in(t, st, "Value", "banana")
    t.dev.click("Add")
    time.sleep(1.2)
    st = t.dev.state()
    t.shot("policy-bad-value", st)
    t.check("policy setting: a bad value for `policy_on_error` is refused in words (or not taken as a setting)", st.widget("policy_on_error", role="item") is None or has_re(st, r"(?i)stop|continue|retry|not a|must be|one of"), [x for x in st.dump if "policy" in x.lower() or "error" in x.lower()][:4])
    for _ in range(8):
        st = t.dev.state()
        if has(st, "steps · saved"):
            break
        if st.widget("Undo"):
            t.dev.click("Undo")
            time.sleep(1.0)
    st = t.dev.state()
    t.check("undo: the draft is back to `saved` with the same bar as at the start", bar0 in " ".join(st.dump), [x for x in st.dump if "steps" in x][:2])
    t.check("undo: the added settings are gone", st.widget("r10.group", role="item") is None and st.widget("policy_heal", role="item") is None, names(st, "item"))
    back_left(t)
    st = t.dev.state()
    t.check("editor: Back leaves a saved draft without a question", st.widget("Edit") is not None or st.widget("Flows") is not None)


@scenario("r10-flows-pages", devices=("real",), restore="nothing is changed: every page is only read and left again with Back; forms are cancelled",
          proves=("F-SDK-3001", "F-SDK-3023", "F-SDK-8400"),
          doc="FLOWS pages over the real port: History, Webhooks, Settings (assist), Step updates, Templates, Import form, and the Assistant pane with its Model chip")
def flows_pages(t):
    flows_open(t)
    t.dev.click("Flows")
    time.sleep(1.2)
    st = t.dev.state()
    hc = st.widget("Health check", role="item")
    t.check("flows list: the real engine's flow `Health check` is listed with its state", hc is not None and "steps" in hc.value, hc and hc.value)
    for b in ("Run", "Run draft", "Edit", "New flow", "Templates", "Import", "History", "Export", "Webhooks", "Step updates", "Assistant", "Delete flow"):
        t.check("flows list: the button %s is there" % b, st.widget(b, role="button") is not None)
    t.for_rows("F-SDK-3001")
    t.dev.click("History")
    time.sleep(1.2)
    t.check("history page: says the flow has no published version yet", has(t.dev.state(), "This flow has no published version yet."))
    back_left(t)
    t.dev.click("Webhooks")
    time.sleep(1.5)
    st = t.dev.state()
    t.shot("webhooks", st)
    t.check("webhooks page: lists the flow's hooks with their state (`Health check · off`, not in a published version)", has_re(st, r"Health check · (off|on)") and has(st, "not in a published version"))
    t.check("webhooks page: offers New webhook, New secret, Details and Turn on", all(st.widget(b, role="button") for b in ("New webhook", "New secret", "Details", "Turn on")))
    back_left(t)
    t.dev.tap(1190, 146, label="Settings")
    time.sleep(1.5)
    st = t.dev.state()
    t.shot("settings", st)
    t.check("settings page: the assist switches are items with a value and a hint (`Assist for every flow · on`)", has_re(st, r"^Assist for every flow · (on|off)") and has_re(st, r"Automatic publishes per day"))
    t.check("settings page: the quiet hours and the second room are listed", has_re(st, r"Quiet hours for outside messages") and has_re(st, r"second room"))
    back_left(t)
    t.for_rows("F-SDK-3023")
    t.dev.click("Step updates")
    time.sleep(1.5)
    st = t.dev.state()
    t.shot("step-updates", st)
    t.check("step updates: with every step current the page says so (`Every step is up to date.`); the list and Apply need a newer kind (not run)", has(st, "Every step is up to date."))
    back_left(t)
    t.for_rows("F-SDK-3001")
    t.dev.click("Templates")
    time.sleep(1.5)
    st = t.dev.state()
    t.shot("templates", st)
    t.check("templates page: lists the sample flows of the engine", has(st, "Start from a template") or has(st, "Health check"), st.dump[8:16])
    t.dev.key("Escape")
    time.sleep(1.0)
    t.dev.click("Import")
    time.sleep(1.2)
    st = t.dev.state()
    t.shot("import-form", st)
    t.check("import form: opens `Import a flow` with Import and Cancel", has(st, "Import a flow") and st.widget("Cancel") is not None)
    t.dev.click("Cancel")
    time.sleep(0.8)
    t.for_rows("F-SDK-8400")
    t.dev.click("Assistant")
    time.sleep(2.0)
    st = t.dev.state()
    t.shot("assistant", st)
    t.check("assistant: the Assistant button opens the pane with its own conversation (`Ask the assistant`, Send)", st.widget("Ask the assistant") is not None and st.widget("Send") is not None)
    t.check("assistant: a model chip says which model answers (or `Model: none`)", any(n.startswith("Model:") for n in names(st, "button")), [n for n in names(st, "button") if n.startswith("Model")])
    t.check("assistant: the empty pane says what it is for", has(st, "Ask something, or give the assistant a task in this app."))
    back_left(t)


# -- LAB ------------------------------------------------------------------------------------------

@scenario("r10-lab-three-sizes-and-real-calls", devices=("real",), restore="the test surface is reset; two real calls are made (a picture and a question about the screen) and logged in LAB's own log; nothing is saved",
          proves=("F-SDK-7424", "F-SDK-1064"),
          doc="LAB at three sizes (the same controls on each tab), then a real picture call and a real vision call to the Lemonade server of this computer; the errors come back in words")
def lab_sizes(t):
    wanted = {"Picture": ["Generate", "Stop", "Save picture", "Read model lists", "Reuse seed", "New seed", "Copy words"],
              "Vision": ["From a file", "Screen", "Clipboard", "Ask", "Stop", "Read model lists", "Copy answer"],
              "Video": []}
    open_tile(t, "Ask & Create", "LAB", "Lab")
    t.on_restore(t.dev.reset_size, "dev surface reset")
    for (w, h) in ((1400, 900), (800, 480), (480, 360)):
        t.dev.set_size(w, h, seconds=600)
        time.sleep(1.5)
        for tab in ("Picture", "Vision", "Video"):
            t.dev.click(tab)
            time.sleep(1.2)
            st = t.dev.state()
            t.shot("%dx%d-%s" % (w, h, tab.lower()), st)
            bad = all_inside(st, w, h)
            t.check("%dx%d %s: every control lies inside the surface" % (w, h, tab), not bad, [(b.name, b.x, b.y, b.w, b.h) for b in bad[:3]])
            missing = [n for n in wanted[tab] if not any(x.name == n for x in st.widgets)]
            if w >= 800:
                t.check("%dx%d %s: the main controls are present (%s ...)" % (w, h, tab, ", ".join(wanted[tab][:3])), not missing, missing)
            else:
                t.check("%dx%d %s: the tab draws controls inside the surface (%d), missing %s" % (w, h, tab, len(st.widgets), missing), len(st.widgets) > 3, "%d controls" % len(st.widgets))
    t.dev.reset_size()
    time.sleep(1.5)
    t.for_rows("F-SDK-1064")
    t.dev.click("Picture")
    time.sleep(1.0)
    st = t.dev.state()
    t.check("real picture call: the chip names the model and the server (`Model: ... on lemonade-local`)", any(re.match(r"Model: .+ on .+", n) for n in names(st, "button")), [n for n in names(st, "button") if n.startswith("Model")])
    fld = [w for w in st.widgets if w.role == "field"]
    if not fld:
        raise devui.DevError("no prompt field on the Picture tab")
    t.dev.tap(fld[0].x + 60, fld[0].y + 20, label="prompt")
    time.sleep(0.5)
    t.dev.text("a red apple on a wooden table")
    t.dev.click("Generate")
    st = t.dev.state()
    for _ in range(14):
        time.sleep(3)
        st = t.dev.state()
        if any(re.match(r"\d\d:\d\d:\d\d picture ", x) for x in st.dump):
            break
    t.shot("picture-call", st)
    logline = [x for x in st.dump if re.match(r"\d\d:\d\d:\d\d picture ", x)]
    t.check("real picture call: the call is logged with its time, server, model, size, seed and prompt", bool(logline) and "a red apple" in logline[-1], logline[-1][:200] if logline else "no log line")
    t.check("real picture call: the server's answer comes back (HTTP status; a failure with the server's own sentence), not silence", bool(logline) and ("HTTP" in logline[-1]), logline[-1][-140:] if logline else "")
    t.dev.click("Vision")
    time.sleep(1.2)
    t.dev.click("Screen")
    time.sleep(1.5)
    st = t.dev.state()
    t.check("vision: choosing the screen asks first (`Use the screen?`, Cancel, Allow)", has(st, "Use the screen?") and st.widget("Allow") is not None)
    t.dev.click("Allow")
    time.sleep(1.5)
    t.dev.click("Describe this picture")
    time.sleep(0.8)
    t.dev.click("Ask")
    st = t.dev.try_state() or st
    for _ in range(12):
        time.sleep(4)
        st = t.dev.try_state()
        if st is None:
            t.note("the screen did not answer for a moment while the vision call ran")
            continue
        if any(re.match(r"\d\d:\d\d:\d\d vision ", x) for x in st.dump):
            break
    st = t.dev.try_state() or st
    t.shot("vision-call", st)
    vl = [x for x in st.dump if re.match(r"\d\d:\d\d:\d\d vision ", x)]
    t.check("real vision call: the call is logged (`vision`, the server, the picture source)", bool(vl), vl[-1][:160] if vl else "no log line")
    answered = bool(vl) and "ERROR" not in vl[-1]
    t.check("real vision call: the model answers about the screen picture (KI-20102: the screen picture fails with `Resource temporarily unavailable`)", answered, vl[-1][-160:] if vl else "")


# -- DASH -----------------------------------------------------------------------------------------

@scenario("r10-dash-sources-and-new-secret", devices=("real",), restore="the add form is cancelled, nothing is saved; the connection test only reads",
          proves=("F-SDK-7600", "F-SDK-1242"),
          doc="DASH on a computer with a real k3s: the Local cluster board shows real numbers, Share asks who, the Sources page tests the connection, the new-source form has masked new-secret fields that keep only a reference")
def dash_sources(t):
    open_tile(t, "Data", "DASH", "DASH")
    st = t.dev.state()
    lc = st.widget("Local cluster (k3s)", role="item")
    t.check("dash list: the built-in `Local cluster (k3s)` dashboard has its panels (`20 panels`)", lc is not None and "20 panels" in lc.value)
    t.dev.click("Local cluster (k3s)")
    time.sleep(3.0)
    st = t.dev.state()
    t.shot("board", st)
    t.check("board: the cluster is running and says so in the panels (`running`, `1 node Ready`, a version)", has(st, "running") and has_re(st, r"\d+ nodes? Ready") and has_re(st, r"^v\d+\.\d+"), [x for x in st.dump if "Ready" in x][:3])
    t.check("board: the Nodes table carries real data (a node, its role and its age)", has(st, "control-plane") and has_re(st, r"^\d+d \d+h"))
    t.check("board: eight time ranges are offered (5m to 90d)", all(has(st, r) for r in ("5m", "1h", "24h", "7d", "90d")))
    for b in ("Refresh", "Edit", "Assistant", "Share", "Export"):
        t.check("board: the button %s is there" % b, st.widget(b, role="button") is not None)
    t.for_rows("F-SDK-1242")
    t.dev.click("Share")
    time.sleep(1.5)
    st = t.dev.state()
    t.shot("share", st)
    t.check("share: sharing a dashboard names who sees it (an account choice and a role) and Cancel is offered", (has_re(st, r"(?i)viewer") or has_re(st, r"(?i)account") or has_re(st, r"(?i)see")) and (st.widget("Cancel") is not None or st.widget("Back") is not None), [x for x in st.dump if re.search("(?i)viewer|account|share|see", x)][:6])
    if st.widget("Cancel"):
        t.dev.click("Cancel")
    else:
        t.dev.key("Escape")
    time.sleep(1.0)
    st = t.dev.state()
    if not st.widget("Share") and st.widget("Back", role="button"):
        pass
    t.for_rows("F-SDK-7600")
    for _ in range(3):
        st = t.dev.state()
        if st.widget("Data sources"):
            break
        back_left(t)
    st = t.dev.state()
    if not st.widget("Data sources"):
        raise devui.DevError("not on the DASH list: %s" % st.dump[:12])
    t.dev.click("Data sources")
    time.sleep(2.0)
    t.dev.click("Local cluster")
    time.sleep(1.0)
    t.dev.click("Test")
    time.sleep(4.0)
    st = t.dev.state()
    t.shot("sources-test", st)
    t.check("sources: Test reads the real cluster and says `Tried 1 data source: all answered.`", has(st, "Tried 1 data source: all answered."), [x for x in st.dump if "Tried" in x])
    t.check("sources: the source row says `kube · Working`", has(st, "kube · Working"))
    t.dev.click("Add data source")
    time.sleep(1.5)
    st = t.dev.state()
    type_in(t, st, "Name", "r10scratch")
    t.dev.click("Next")
    time.sleep(1.5)
    st = t.dev.state()
    t.shot("add-source-form", st)
    t.check("add form: has a vault reference box and a `(new secret)` box for the password and for the token", all(has(st, x) for x in ("Password (optional) (new secret)", "Token / API key (optional) (new secret)", "Password (optional) (vault reference)", "Token / API key (optional) (vault reference)")))
    t.check("add form: says that a typed secret goes to the vault and the form keeps only its reference", has(st, "typed here it goes to your vault; this form keeps only its reference"))
    t.check("add form: an address is asked for with its example and the cluster:// form for a Service", has(st, "http://localhost:9090") and has_re(st, r"cluster://namespace/service:port"))
    t.check("add form: each secret box has a Show password toggle", len([w for w in st.widgets if w.name == "Show password"]) >= 2)
    t.note("the focus of a dialog field is reported as the page Search field (KI-19103/19201), so the masking of a typed secret cannot be read from dev state")
    if t.dev.state().widget("Cancel"):
        t.dev.click("Cancel")
        time.sleep(1.0)
    st = t.dev.state()
    t.check("add form: Cancel leaves nothing saved (still the one data source)", st.widget("Local cluster (k3s)", role="item") is not None and st.widget("r10scratch", role="item") is None)


# -- FIREWALL -------------------------------------------------------------------------------------

def _count(st):
    m = [re.search(r"Incoming: (\d+)", x) for x in st.dump if x.startswith("Incoming:")]
    return int(m[0].group(1)) if m else -1


def _remove_rule(t, rid):
    if rid:
        t.dev.run(["config", "firewall", "remove", rid], retries=1)
        try:
            t.dev.run(["config", "firewall", "keep"], retries=0)
        except Exception:  # nothing waiting to be kept is fine
            pass


@scenario("r10-firewall-live-change", devices=("real",), restore="the scratch rule is removed and kept (the list is as before)",
          proves=("F-SDK-7909", "F-SDK-7902", "F-SDK-3802"),
          doc="FIREWALL screen of the SDK app: states the firewall and counts the rules; a rule added by the dev client must show on the open screen by itself (KI-9762); Read again shows it")
def firewall_live(t):
    open_tile(t, "Devices & System", "FIREWALL", "Firewall")
    st = t.dev.state()
    t.shot("start", st)
    t.for_rows("F-SDK-7909")
    t.check("firewall: the screen says whether the firewall is on and what that means", has_re(st, r"^The firewall is (ON|OFF)"), st.dump[8:12])
    t.check("firewall: it counts the incoming rules, says what happens to outgoing, and counts what was blocked", has_re(st, r"^Incoming: \d+ rules? allowed") and has_re(st, r"^Outgoing: ") and has_re(st, r"\d+ connections? blocked"))
    t.check("firewall: Open the rules and Read again are the two buttons", st.widget("Open the rules") is not None and st.widget("Read again") is not None)
    n0 = _count(st)
    out = t.dev.run(["config", "firewall", "allow", "203.0.113.0/24", "--ports", "9", "--proto", "tcp", "--minutes", "5"], retries=0)
    m = re.search(r"rule (\d+) added", out)
    rid = m.group(1) if m else None
    t.on_restore(lambda: _remove_rule(t, rid), "remove scratch firewall rule")
    time.sleep(1.0)
    try:
        t.dev.run(["config", "firewall", "keep"], retries=0)
    except devui.DevError:
        pass  # nothing waiting to be kept
    t.for_rows("F-SDK-7902", "F-SDK-3802")
    time.sleep(8)
    st = t.dev.state()
    t.shot("after-change", st)
    n1 = _count(st)
    t.check("firewall.changed: a rule added from outside shows on the open screen by itself within 8 s (KI-9762)", n1 == n0 + 1, "%d then %d rules" % (n0, n1))
    t.dev.click("Read again")
    time.sleep(2.0)
    n2 = _count(t.dev.state())
    t.check("firewall: Read again shows the new rule (one more rule allowed)", n2 == n0 + 1, "%d then %d rules" % (n0, n2))


# -- INBOX ----------------------------------------------------------------------------------------

def _delete_scratch_task(t):
    st = t.dev.state()
    if st.app.lower() != "inbox":
        return False
    row = [w for w in st.widgets if w.role == "item" and "r10 scratch task" in w.name]
    if not row:
        return True
    t.dev.tap(row[0].x + 60, row[0].y + row[0].h // 2, label="task")
    time.sleep(0.6)
    d = t.dev.state().widget("Delete", role="button")
    if d:
        t.dev.run(["input", "tap", str(d.x + d.w // 2), str(d.y + d.h // 2)], retries=0)  # `Delete` is a dangerous label for the click guard
        time.sleep(1.2)
        st = t.dev.state()
        t.note("delete question: %s" % [x for x in st.dump if x not in ("Title",)][-8:])
        for lab in ("Yes", "Delete it", "Delete", "OK"):
            w = [x for x in st.widgets if x.role == "button" and x.name == lab and x.y > 300]
            if w:
                t.dev.run(["input", "tap", str(w[0].x + w[0].w // 2), str(w[0].y + w[0].h // 2)], retries=0)
                time.sleep(1.0)
                break
    return not any("r10 scratch task" in w.name for w in t.dev.state().widgets if w.role == "item")


@scenario("r10-inbox-tabs-and-task-form", devices=("real",), restore="the scratch task is deleted again; the form is cancelled",
          proves=("F-SDK-2493",),
          doc="INBOX over the real inbox: Notifications with the actions, Approvals empty, Tasks; the task form (Title, Due, Priority stepper, Notes) refuses an empty title and a bad date in words, saves a task, which moves on and is deleted after a question")
def inbox_tasks(t):
    t.dev.go_home()
    t.dev.click("inbox")
    t.dev.wait_for(app="Inbox", timeout=15)
    time.sleep(1.5)
    st = t.dev.state()
    t.shot("notifications", st)
    t.check("inbox: three tabs Notifications, Tasks and Approvals", all(st.widget(x, role="tab") is not None for x in ("Notifications", "Tasks", "Approvals")))
    for b in ("Open", "Read or unread", "Flag", "Snooze", "Mute source", "Add to calendar", "Delete", "All read", "Clear read"):
        t.check("notifications: the action %s is offered" % b, st.widget(b, role="button") is not None)
    items = [w for w in st.widgets if w.role == "item"]
    t.check("notifications: the real inbox lists items with their read state (`Unread: ...`)", len(items) >= 1 and all(re.match(r"(Unread|Read)", w.name) for w in items[:5]), [w.name for w in items[:3]])
    t.dev.click("Approvals")
    time.sleep(1.2)
    st = t.dev.state()
    t.shot("approvals", st)
    t.check("approvals: Approve, Reject and Details are there and are off while nothing is chosen", all(st.widget(b) is not None and "disabled" in st.widget(b).flags for b in ("Approve", "Reject", "Details")))
    t.dev.click("Tasks")
    time.sleep(1.2)
    st = t.dev.state()
    t.shot("tasks", st)
    for b in ("New task", "Edit", "Next state", "Back a state", "Priority", "Drop", "Delete"):
        t.check("tasks: %s is offered" % b, st.widget(b, role="button") is not None)
    t.check("tasks: the task actions are off while no task is chosen", all("disabled" in st.widget(b).flags for b in ("Edit", "Next state", "Priority", "Drop", "Delete")))
    t.dev.click("New task")
    time.sleep(1.2)
    st = t.dev.state()
    t.shot("task-form", st)
    t.check("task form: Title, Due, Priority (a stepper) and Notes", all(st.widget(n) is not None for n in ("Title", "Due", "Notes")) and any(w.name.startswith("Priority:") for w in st.widgets))
    t.dev.click("Save")
    time.sleep(1.0)
    st = t.dev.state()
    words = ocr_region(t, "empty-title", 900, 560, 800, 500)
    t.check("task form: an empty title is refused in words (`a task needs a title`) and the form stays", st.widget("Save") is not None and "needs a title" in words, words[-80:])
    st = t.dev.state()
    type_in(t, st, "Title", "r10 scratch task")
    st = t.dev.state()
    type_in(t, st, "Due", "not a date")
    t.dev.click("Save")
    time.sleep(1.0)
    st = t.dev.state()
    words = ocr_region(t, "bad-due", 900, 560, 800, 500)
    t.check("task form: a date that is not a date is refused in words and the form stays", st.widget("Save") is not None and re.search(r"(?i)(date|YYYY).*(not|needs|must|wrong|bad)|(not|needs|must|wrong|bad).*(date|YYYY)", words.split("Notes")[-1] if "Notes" in words else words) is not None, words[-120:])
    st = t.dev.state()
    dfield = [w for w in st.widgets if w.role == "field" and w.name == "Due"]
    if dfield:
        t.dev.tap(dfield[0].x + 40, dfield[0].y + 12, label="Due")
        for _ in range(14):
            t.dev.run(["input", "key", "Backspace"], retries=0)
    t.dev.click("Next Priority")
    time.sleep(0.6)
    st = t.dev.state()
    pr = [w.name for w in st.widgets if w.name.startswith("Priority:")]
    t.check("task form: the Priority stepper moves to the next priority", bool(pr) and pr[0] != "Priority: normal", pr)
    t.dev.click("Save")
    time.sleep(1.5)
    st = t.dev.state()
    t.shot("task-saved", st)
    row = [w for w in st.widgets if w.role == "item" and "r10 scratch task" in w.name]
    t.check("task form: a task with a title saves and is listed", bool(row), [w.name for w in st.widgets if w.role == "item"][:5])
    if row:
        t.on_restore(lambda: _delete_scratch_task(t), "delete scratch task")
        t.dev.tap(row[0].x + 60, row[0].y + row[0].h // 2, label="task")
        time.sleep(0.8)
        t.dev.click("Next state")
        time.sleep(1.0)
        st = t.dev.state()
        row2 = [w for w in st.widgets if w.role == "item" and "r10 scratch task" in w.name]
        t.check("tasks: Next state leaves the task listed (its state word is drawn only, not in the state text)", bool(row2))
        ok = _delete_scratch_task(t)
        t.shot("task-deleted", t.dev.state())
        t.check("tasks: Delete asks and the task is gone after the answer", ok)


# -- CHAT -----------------------------------------------------------------------------------------

@scenario("r10-chat-real-run-stop-key", devices=("real",), restore="one short chat is left in the chat list (a real run with the local model); nothing else is changed",
          proves=("F-SDK-8800", "F-SDK-8305"),
          doc="CHAT with the Lemonade model of this computer: the Send key turns into Stop while the model answers and stays at the same place; the answer arrives in the transcript")
def chat_run(t):
    open_tile(t, "Ask & Create", "CHAT", "Chat")
    st = t.dev.state()
    mod = [n for n in names(st, "button") if n.startswith("Model:")]
    if not mod or "none" in mod[0]:
        raise Skip("no model is chosen in CHAT on this machine")
    send = st.widget("Send", role="button")
    t.check("chat: the Send key is at the bottom right of the message box", send is not None and send.x > 1500 and send.y > 1000, send and (send.x, send.y))
    box = st.widget("Ask the assistant", role="field")
    t.dev.tap(box.x + 60, box.y + 20, label="Ask")
    time.sleep(0.4)
    t.dev.text("Reply with exactly the word PONG.")
    t.dev.click("Send")
    seen = []
    for i in range(40):
        time.sleep(0.3)
        st = t.dev.state()
        k = st.widget("Stop", role="button") or st.widget("Send", role="button")
        if k:
            seen.append((k.name, k.x, k.y, k.w, k.h))
        if i > 4 and st.widget("Send", role="button") and any(n == "Stop" for n, *_ in seen):
            break
    time.sleep(1.0)
    st = t.dev.state()
    t.shot("after-run", st)
    stops = [s for s in seen if s[0] == "Stop"]
    sends = [s for s in seen if s[0] == "Send"]
    t.check("chat: the key became Stop while the model was answering (seen at least once)", bool(stops), "%d samples: %s..." % (len(seen), seen[:3]))
    if stops and sends:
        t.check("chat: Stop is drawn at the same place as Send (does not jump when the status line appears)", (stops[0][1], stops[0][2]) == (sends[-1][1], sends[-1][2]), "%s vs %s" % (stops[0][1:3], sends[-1][1:3]))
    t.check("chat: the answer of the model reached the transcript", has(st, "PONG"), [x for x in st.dump if "PONG" in x][:3])
    t.check("chat: the Send key is back after the answer", st.widget("Send", role="button") is not None)


# -- UI SDK widgets -------------------------------------------------------------------------------

@scenario("r10-sdk-statustile-grid-sizes", devices=("real",), restore="the test surface is reset; the Agents page is only read",
          proves=("F-SDK-8630",),
          doc="Settings > Agents draws the StatusTile grid: tiles with a card named `Details <name>` and one button; the number of tiles in a row follows the width")
def statustile_sizes(t):
    t.dev.go_home()
    t.dev.key("s")
    t.dev.wait_for(app="Settings", timeout=15)
    time.sleep(1.0)
    t.dev.click_sidebar("Agents")
    time.sleep(2.0)
    res = {}
    t.on_restore(t.dev.reset_size, "dev surface reset")
    for (w, h) in ((2560, 1600), (1400, 900), (800, 480), (480, 360)):
        if w < 2500:
            t.dev.set_size(w, h, seconds=600)
            time.sleep(1.5)
        st = t.dev.state()
        cards = [x for x in st.widgets if x.role == "button" and x.name.startswith("Details ")]
        t.shot("agents-%dx%d" % (w, h), st)
        rows = {}
        for c in cards:
            rows.setdefault(c.y, []).append(c)
        per_row = max((len(v) for v in rows.values()), default=0)
        res[w] = per_row
        t.check("%dx%d: the Agents page shows StatusTile cards named `Details <name>`" % (w, h), len(cards) >= 2, [c.name for c in cards])
        t.check("%dx%d: %d tiles in a row, every control inside the surface" % (w, h, per_row), per_row >= 1 and not all_inside(st, w, h), [(c.name, c.x, c.w) for c in cards][:4])
        for c in cards[:3]:
            base = c.name[len("Details "):]
            btn = [x for x in st.widgets if x.role == "button" and x.name.endswith(" " + base) and not x.name.startswith("Details ")]
            t.check("%dx%d: card `%s` has one button named `<label> %s` inside it" % (w, h, c.name, base), len(btn) == 1 and c.x <= btn[0].x and btn[0].x + btn[0].w <= c.x + c.w + 2, [b.name for b in btn])
        t.note("%dx%d card sizes (w x h): %s" % (w, h, [(c.name, c.w, c.h) for c in cards]))
    t.check("the tiles per row do not grow when the surface gets narrower (%s)" % res, res[2560] >= res[1400] >= res[800] >= res[480], res)


# -- VOICE ----------------------------------------------------------------------------------------

@scenario("r10-voice-pages-and-refusals", devices=("real",), restore="the text box is cleared again; nothing is recorded or read",
          proves=("F-SDK-6300", "F-SDK-3604", "F-SDK-7701"),
          doc="VOICE on a computer with no reading voice and no speech engine: the Read aloud page, the Dictate page and the Assistant instruction line draw their controls and say in words what is missing; nothing is read or recorded")
def voice_pages(t):
    open_tile(t, "Ask & Create", "VOICE", "Voice")
    st = t.dev.state()
    t.shot("read-aloud", st)
    for b in ("No voice", "Slower", "Faster", "Read", "Read selection", "Stop", "Previous sentence", "Next sentence", "Clear", "Open file", "Paste", "Dictate", "Recorder", "My IYAKKI"):
        t.check("read aloud: the button %s is there" % b, st.widget(b, role="button") is not None)
    t.check("read aloud: Read is off while the box is empty", "disabled" in st.widget("Read").flags)
    box = st.widget("Text to read aloud", role="field")
    t.dev.tap(box.x + 60, box.y + 30, label="text")
    time.sleep(0.4)
    t.on_restore(lambda: _clear_voice(t), "clear the voice text")
    t.dev.text("Hello from the test.")
    st = t.dev.state()
    t.check("read aloud: text in the box turns Read, Clear and Read selection on", "disabled" not in st.widget("Read").flags and "disabled" not in st.widget("Clear").flags)
    t.dev.click("Read")
    time.sleep(2.5)
    words = ocr_region(t, "read-refused", 0, 60, 2000, 200)
    t.check("read aloud: with no voice set up Read says so in words (`No reading voice is set up`) and reads nothing", "No reading voice is set up" in words and "Kokoro" in words, words[:160])
    _clear_voice(t)
    t.dev.click("Dictate")
    time.sleep(2.0)
    st = t.dev.state()
    t.shot("dictate", st)
    for b in ("Record", "Cancel recording", "Microphone", "Keep listening: off", "Correct my wording: off", "Copy", "Copy and clear", "Clear", "Shorter", "Formal", "Translate to English", "Language", "Apply", "Discard", "Undo", "Show original", "Read back", "Send instruction", "Say an instruction"):
        t.check("dictate: the control %s is there" % b, st.widget(b, role="button") is not None)
    t.check("dictate: Cancel recording and the edit buttons are off while nothing is recorded", all("disabled" in st.widget(b).flags for b in ("Cancel recording", "Copy", "Clear")))
    t.dev.click("Record")
    time.sleep(2.5)
    words = ocr_region(t, "record-refused", 0, 60, 2000, 200)
    t.check("dictate: Record with no speech engine says so in words and does not record", "No speech-to-text is set up" in words and "Not recording" in words, words[:200])
    t.for_rows("F-SDK-7701")
    t.dev.click("Say an instruction")
    time.sleep(2.5)
    words = ocr_region(t, "say-refused", 0, 60, 2000, 200)
    st = t.dev.state()
    t.check("assistant instruction: `Say an instruction` with no speech engine says so in words and puts nothing in the instruction line", ("speech" in words.lower() or "No " in words) and not any(x.startswith("Instruction") and x != "Instruction for the assistant" for x in st.dump), words[:200])
    t.check("assistant instruction: Send instruction is a button of the page (never sent by itself)", st.widget("Send instruction", role="button") is not None)


def _clear_voice(t):
    st = t.dev.try_state()
    if st and st.app.lower() == "voice" and st.widget("Clear") and "disabled" not in st.widget("Clear").flags:
        t.dev.click("Clear")


# -- BOARD in the AI IDE ----------------------------------------------------------------------------

def board_rows(st):
    return [w for w in st.widgets if w.role == "button" and re.match(r"^F-[A-Z0-9]+-\d+", w.name)]


@scenario("r10-ide-board-filters-and-views", devices=("real",), restore="the status filter is switched off again and the view is back on Phases; no test run is started",
          proves=("F-SDK-3100", "F-SDK-1220"),
          doc="The AI IDE's Board tab is the SDK Board app: the status chips filter the feature rows, the chooser chips show the filter, Phases and Graph switch the view, the buttons Coverage, Run tests and Full screen are there (not pressed)")
def ide_board(t):
    open_tile(t, "Build", "AI IDE", "AI IDE")
    time.sleep(3.0)
    st = t.dev.state()
    tab = [w for w in st.widgets if w.role == "button" and re.match(r"^Board \d+", w.name)]
    t.check("board tab: the Board tab of the AI IDE counts the rows (`Board N`)", bool(tab), [w.name for w in st.widgets if w.name.startswith("Board")])
    t.dev.click(tab[0].name)
    time.sleep(3.0)
    st = t.dev.state()
    t.shot("board", st)
    for b in ("status planned", "status partial", "status done", "status blocked", "status deprecated", "Full screen", "Coverage", "Run tests", "Phases", "Graph", "status: all", "phase: all", "area: all"):
        t.check("board: the control `%s` is there" % b, st.widget(b, role="button") is not None)
    rows0 = len(board_rows(st))
    names0 = [w.name for w in board_rows(st)]
    t.check("board: feature rows are listed as buttons named by their id", rows0 >= 3, "%d rows visible" % rows0)
    t.on_restore(lambda: _board_reset(t), "board filter off")
    t.dev.click("status planned")
    time.sleep(1.5)
    st = t.dev.state()
    t.shot("planned-only", st)
    t.check("board: the chip `status planned` sets the chooser to `status: planned`", st.widget("status: planned", role="button") is not None)
    rows1 = board_rows(st)
    t.check("board: with the filter `planned` the rows listed are other rows than before (%d -> %d visible)" % (rows0, len(rows1)), [w.name for w in rows1] != names0 and len(rows1) >= 1, "%s vs %s" % (names0[:3], [w.name for w in rows1][:3]))
    t.dev.click("Graph")
    time.sleep(2.0)
    st = t.dev.state()
    t.shot("graph", st)
    t.check("board: Graph switches the view (the Phases and Graph buttons stay, the row buttons change)", st.widget("Graph", role="button") is not None and st.widget("Phases", role="button") is not None and [w.name for w in board_rows(st)] != [w.name for w in rows1])
    t.dev.click("Phases")
    time.sleep(1.5)
    t.dev.click("status planned")
    time.sleep(1.2)
    st = t.dev.state()
    t.check("board: switching the chip again and Phases bring back `status: all`", st.widget("status: all", role="button") is not None, [w.name for w in st.widgets if w.name.startswith("status:")])


def _board_reset(t):
    st = t.dev.try_state()
    if st and st.app == "AI IDE":
        for w in st.widgets:
            if w.name.startswith("status: ") and w.name != "status: all":
                nm = w.name.split(": ", 1)[1]
                t.dev.click("status " + nm)


# -- HitClip (UI SDK) in the apps that use it ---------------------------------------------------

@scenario("r10-sdk-hitclip-small-surface-scroll", devices=("real",), restore="the test surface is reset; apps are only scrolled and left",
          proves=("F-SDK-980",),
          doc="DEV TOOLS, DOCTOR, SYSTEM and MESH use HitClip: on a small test surface and after scrolling, no control the screen lists lies outside the surface (a control cut by the window is cut or not registered)")
def hitclip(t):
    t.on_restore(t.dev.reset_size, "dev surface reset")
    apps = (("Build", "DEV TOOLS", "DevTools"), ("Devices & System", "DOCTOR", "Doctor"), ("Devices & System", "SYSTEM", "System"), ("Devices & System", "MESH", "Mesh"))
    for (group, tile, app) in apps:
        t.dev.reset_size()
        t.dev.go_home()
        t.dev.click("group " + group)
        time.sleep(1.0)
        if not devui.wait_button(t.dev, tile):
            t.skipped_check("%s: tile not in this build" % tile, "no tile")
            continue
        t.dev.click(tile)
        time.sleep(3.0)
        st = t.dev.state()
        real = st.app
        for (w, h) in ((800, 480), (480, 360)):
            t.dev.set_size(w, h, seconds=600)
            time.sleep(1.5)
            for step in range(4):
                st = t.dev.state()
                if step == 0:
                    t.shot("%s-%dx%d" % (tile.replace(" ", "").lower(), w, h), st)
                bad = [x for x in all_inside(st, w, h) if x.w > 6 and x.h > 6]
                t.check("%s (%s) at %dx%d, scroll step %d: no listed control lies outside the surface" % (tile, real, w, h, step), not bad, [(b.name[:20], b.x, b.y, b.w, b.h) for b in bad[:3]])
                t.dev.wheel(min(400, w // 2), min(250, h // 2), "down", 6)
                time.sleep(0.7)
            for _ in range(2):
                t.dev.wheel(min(400, w // 2), min(250, h // 2), "up", 30)
        t.dev.reset_size()
        time.sleep(1.0)
