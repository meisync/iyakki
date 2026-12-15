"""Behaviour probes for the widget panes (used by evidencerun.Runner.run_probe when evidence-run.py is given --probes).

A pane check only shows that a pane opened. A probe drives the pane through the guarded Device (keys, clicks, one swipe) and compares the
`dev state` texts before and after each step, so a pass shows the widget DOES something.

Each entry of PROBES:
  steps   list of (kind, value): ("click", label) presses a button of the pane; ("key", name) presses one of ALLOWED_KEYS; ("swipe", "up")
          swipes the content pane once (swipe_coords). Nothing types: there is no text step, and `q` is never sent.
  checks  list of dicts {"step": i, "kind": ..., "regex": ...}; `step` is the index in steps, and the check compares the text before and
          after that step:
            appears  a line text matches the regex after the step
            gone     a line text matched it before the step and none matches it after
            changes  the lines matching the regex differ between before and after (and one still matches after)

The regexes are the texts the Mac mini showed (2026-12-03: docs/evidence/macmini-2026-12-03-state and -probes2, PROBES-READ-ME.md there), with the
widget demos (crates/iyakki-app-widgets/src/demos) as the source of the wording. A widget's own report is a log line "-> <text>" in the text list.
Keys reach a widget only when it has the focus, so a probe clicks a button of its pane before it sends keys. Not probed: tooltip (hover is not
available to the runner) and multiline (text is never typed by the runner). The fixtures in dist/autotest/fixtures/probes.json are copies of real
states from the device run. Tests: dist/autotest/test_probes.py.
"""
import re

# The only keys a probe may send (never q, never a text step, never Esc on Home: the Device guard refuses that too).
ALLOWED_KEYS = ("Down", "Up", "Left", "Right", "Space", "Enter", "Esc", "Tab")
STEP_KINDS = ("click", "key", "swipe")
CHECK_KINDS = ("appears", "gone", "changes")

PROBES = {
    # Real texts (2026-12-03, Mac mini; docs/evidence/macmini-2026-12-03-state and -probes). The keys of a probe reach the pane only when it has
    # the focus: a key sent while the bench's own list has the focus moves that list (the "N of 46 · 1 chosen" line), so a probe first clicks
    # a button of the pane. The bench writes what a widget says as a log line "-> <text>" in the same text list.
    "listview": {
        # The row button "Invoice 1" is the demo's item label; the report uses the item id: the first row is "item00" (real run 2026-12-03).
        # A click selects it ("-> chosen 1 of 60: item00"); a click on the next row ("Holiday photos 1", id item01) moves the one choice to it.
        # (A Down key then Enter did not select the next row in the real run: the report line went and "All" and "None" appeared.)
        "steps": [("click", "Invoice 1"), ("click", "Holiday photos 1")],
        "checks": [
            {"step": 0, "kind": "appears", "regex": r"^-> chosen 1 of \d+: item00$"},
            {"step": 1, "kind": "appears", "regex": r"^-> chosen 1 of \d+: item01$"},
        ],
    },
    "listview_multi": {
        # A click on a row ticks it (real run: "-> chosen 1 of 60: item00"); a second click on the same row unticks it ("chosen 0 of 60")
        "steps": [("click", "Invoice 1"), ("click", "Invoice 1")],
        "checks": [
            {"step": 0, "kind": "appears", "regex": r"^-> chosen 1 of \d+: item00$"},
            {"step": 1, "kind": "changes", "regex": r"^-> chosen \d+ of \d+"},
        ],
    },
    "treeview": {
        # The real run: the Documents node was open (Work, Home, Readme.md listed); a click on "Documents" closed it ("-> activated docs" and
        # those three lines gone). A second click opens it again, so Work comes back. Keys did not reach the tree after the click.
        "steps": [("click", "Documents"), ("click", "Documents")],
        "checks": [
            {"step": 0, "kind": "gone", "regex": r"^Work$"},
            {"step": 1, "kind": "appears", "regex": r"^Work$"},
        ],
    },
    "tabs": {
        # The tab button "Details" is a button of the pane (listed by dev state); the pane shows its content sentence (forms.rs line 140)
        "steps": [("click", "Details")],
        "checks": [
            {"step": 0, "kind": "appears", "regex": r'^Content of the tab "Details"\.$'},
            {"step": 0, "kind": "changes", "regex": r'^Content of the tab "'},
        ],
    },
    "formrows": {
        # The stepper and the slider rows have buttons (Increase Volume, Increase Lock after); each press changes the row's value text:
        # "40 %" for Volume, "5 min" for Lock after (real texts). The count line of forms.rs line 81 is not on the screen.
        "steps": [("click", "Increase Volume"), ("click", "Increase Lock after")],
        "checks": [
            {"step": 0, "kind": "changes", "regex": r"^\d+ %$"},
            {"step": 1, "kind": "changes", "regex": r"^\d+ min$"},
        ],
    },
    "dialog": {
        "steps": [("click", "Open notice"), ("key", "Esc")],
        "checks": [
            {"step": 0, "kind": "appears", "regex": r"^Heads up$"},
            {"step": 1, "kind": "gone", "regex": r"^Heads up$"},
            {"step": 1, "kind": "appears", "regex": r"^notice: Esc turned it down\.$"},  # the result line the dialog writes after Esc (dialogs.rs)
        ],
    },
    "modalform": {
        "steps": [("click", "Open the form"), ("key", "Esc")],
        "checks": [
            {"step": 0, "kind": "appears", "regex": r"^Edit profile$"},
            {"step": 1, "kind": "gone", "regex": r"^Edit profile$"},
        ],
    },
    "picker": {
        "steps": [("click", "Language"), ("key", "Down"), ("key", "Enter")],
        "checks": [
            {"step": 0, "kind": "appears", "regex": r"^-> panel opened$"},  # the bench's log line for the cx.say of the demo (pickers.rs)
            {"step": 2, "kind": "appears", "regex": r"^Chosen: .+\.$"},
            {"step": 2, "kind": "gone", "regex": r"^No language chosen yet\.$"},
        ],
    },
    "scrollarea": {
        "steps": [("swipe", "up")],
        "checks": [
            {"step": 0, "kind": "changes", "regex": r"^Row \d+$"},  # the visible rows moved on
            {"step": 0, "kind": "appears", "regex": r"^-> offset [1-9]\d* of \d+$"},  # the log line of the scroll offset (scroll.rs line 51)
        ],
    },
    "toasts": {
        "steps": [("click", "Info")],
        "checks": [
            {"step": 0, "kind": "appears", "regex": r"^Info number \d+: your file is ready\.$"},
            {"step": 0, "kind": "changes", "regex": r"^\d+ showing\. A toast goes after"},  # the count line under the buttons (feedback.rs line 86)
        ],
    },
    "statusline": {
        "steps": [("click", "Set error")],
        "checks": [
            {"step": 0, "kind": "appears", "regex": r"^Error: Could not reach the server\.$"},  # the status line's own text (feedback.rs)
            {"step": 0, "kind": "appears", "regex": r'^-> line is now "Could not reach the server\."$'},  # its log line (feedback.rs line 129)
        ],
    },
}


def validate(spec):
    """Problems of one probe spec (empty list: good). A key that is not allowed, a text step, a check on a missing step, an unknown check kind or a
    regex that does not compile are all problems."""
    problems = []
    steps = spec.get("steps") or []
    if not steps:
        problems.append("no steps")
    for i, (kind, value) in enumerate(steps):
        if kind not in STEP_KINDS:
            problems.append("step %d: kind %r is not one of %s" % (i, kind, STEP_KINDS))
        elif kind == "key" and value not in ALLOWED_KEYS:
            problems.append("step %d: key %r is not allowed" % (i, value))
        elif kind == "click" and not value:
            problems.append("step %d: click needs a label" % i)
        elif kind == "swipe" and value != "up":
            problems.append("step %d: swipe %r is not one of up" % (i, value))
    for j, c in enumerate(spec.get("checks") or []):
        if not 0 <= c.get("step", -1) < len(steps):
            problems.append("check %d: step %r is not a step of this probe" % (j, c.get("step")))
        if c.get("kind") not in CHECK_KINDS:
            problems.append("check %d: kind %r is not one of %s" % (j, c.get("kind"), CHECK_KINDS))
        try:
            re.compile(c.get("regex", ""))
        except (re.error, TypeError):
            problems.append("check %d: regex %r does not compile" % (j, c.get("regex")))
    if not spec.get("checks"):
        problems.append("no checks")
    return problems


def swipe_coords(state):
    """One swipe up in the middle of the content pane (right of the list, which ends before CONTENT_X), from low to high."""
    w, h = (state or {}).get("screen") or [1920, 1080]
    x = int(w * 0.6)
    return x, int(h * 0.7), x, int(h * 0.3)


def describe(pane):
    """One line per probe step, for the dry run."""
    spec = PROBES[pane]
    steps = []
    for kind, value in spec["steps"]:
        steps.append("click %r" % value if kind == "click" else ("key %s" % value if kind == "key" else "swipe up in the content pane"))
    checks = ["step %d %s %r" % (c["step"], c["kind"], c["regex"]) for c in spec["checks"]]
    return "probe %s: %s; expect %s" % (pane, "; ".join(steps), "; ".join(checks))
