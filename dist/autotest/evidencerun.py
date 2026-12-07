"""The bulk evidence runner's library (used by dist/autotest/evidence-run.py): drives a paired computer through `iyakki dev`, runs the DOCTOR report,
visits every pane of the widget app (the SAMPLE tile) and writes one JSON result per check.

The honesty rule is in code: `make_result` refuses a `pass` without something that was observed, and a `could-not-run` without a reason. Nothing here
types into a screen: panes are opened by clicking a button that `dev state` lists, and `refuse_input` says no to typing without an app and a focused
field, to a secret field, to a button that is not on the screen, and to Esc or q on Home (that signs the person out).
"""
import json
import os
import re
import struct
import subprocess
import tempfile
import time
import zlib

import probes as P  # the behaviour probes of the widget panes (--probes)

STATUSES =("pass", "fail", "could-not-run")

# ---- the DOCTOR rules (crates/iyakki-shared/src/doctor.rs): id -> (pattern of the sentence, kind, what a quiet report means / why it cannot be judged)
# kind "probe": the rule reads this machine on every report (disk, memory, clock, network, firewall...), so a report without its finding is a real
#   observation of absence (strength "absence-of-finding": the probe's own input is not checked here).
# kind "condition": the rule fires only when a condition holds that this report does not show (a VPN switched on, a vault with something waiting...);
#   a quiet report says nothing about the rule, so it is could-not-run.
# kind "hardware": the rule is about a device that may be absent; when it fires because the hardware is absent it is could-not-run.
DOCTOR_RULES = {
    "cluster-stopped": (r"^The dev cluster (stopped|is stopped)", "probe"),
    "node-ip-missing": (r"^The dev cluster's own network address is missing", "probe"),
    "firewall-dev-port": (r"^The firewall blocks the developer-mode port", "condition"),
    "dev-mode-ending": (r"^Developer mode switches off in", "condition"),
    "vault-locked": (r"^Your vault is locked and .*waiting to be saved", "condition"),
    "engine-graphics-fallback": (r"^The browser draws in software", "condition"),
    "engine-crashed": (r"^The web engine stopped unexpectedly", "condition"),
    "engine-camera": (r"^The web engine had trouble using the camera", "hardware"),
    "engine-microphone": (r"^The web engine had trouble using the microphone", "hardware"),
    "sound-none": (r"^No sound card was found", "hardware"),
    "sound-missing": (r"^The sound output you chose is not connected", "hardware"),
    "disk-full": (r"^The disk is almost full", "probe"),
    "disk-low": (r"^The disk is getting full", "probe"),
    "time-skew": (r"^The clock looks wrong", "probe"),
    "time-ahead": (r"^The clock is ahead of the network time", "probe"),
    "time-off": (r"^Network time is switched off", "probe"),
    "time-unsynced": (r"^The clock has not been set from the network time", "probe"),
    "exposure": (r"^A service of the dev cluster is open to the local network", "condition"),
    "model-unreachable": (r"^(A model server does not answer|\d+ model servers do not answer)", "condition"),
    "net-none": (r"^This computer is not connected to a network", "probe"),
    "net-dns": (r"^The network is connected but names do not resolve", "probe"),
    "dev-port-silent": (r"^Developer mode is on but nothing answers on its port", "probe"),
    "memory-low": (r"^The computer is almost out of memory", "probe"),
    "memory-tight": (r"^Memory is getting tight", "probe"),
    "swap-full": (r"^The swap space is nearly full", "probe"),
    "camera-none": (r"^No camera was found", "hardware"),
    "firewall-off": (r"^The firewall is switched off", "probe"),
    "vault-locked-note": (r"^Your vault is locked, so saved passwords", "condition"),
    "update-unfinished": (r"^A system update did not finish", "probe"),
    "crash-marker": (r"^The last session ended unexpectedly", "probe"),
    "vpn-open": (r"^A VPN is switched on but not connected", "condition"),
    "vpn-blocked": (r"^A VPN is switched on but down", "condition"),
    "service-failed": (r" did not start\.$", "probe"),
}
# One real sentence per rule (a test checks each maps back to its id).
SAMPLE_SENTENCES = {
    "cluster-stopped": "The dev cluster stopped with an error.",
    "node-ip-missing": "The dev cluster's own network address is missing, so it cannot start properly.",
    "firewall-dev-port": "The firewall blocks the developer-mode port, so a connected computer cannot reach this one.",
    "dev-mode-ending": "Developer mode switches off in 20 minutes.",
    "vault-locked": "Your vault is locked and a password is waiting to be saved in it (Wi-Fi).",
    "engine-graphics-fallback": "The browser draws in software (slower) because the last session stopped right after it started on this graphics card.",
    "engine-crashed": "The web engine stopped unexpectedly in the last day.",
    "engine-camera": "The web engine had trouble using the camera in the last day (another program may be holding it).",
    "engine-microphone": "The web engine had trouble using the microphone in the last day.",
    "sound-none": "No sound card was found.",
    "sound-missing": "The sound output you chose is not connected, so nothing is heard.",
    "disk-full": "The disk is almost full.",
    "disk-low": "The disk is getting full.",
    "time-skew": "The clock looks wrong.",
    "time-ahead": "The clock is ahead of the network time and was left alone until you agree to put it back.",
    "time-off": "Network time is switched off, so the clock is not checked.",
    "time-unsynced": "The clock has not been set from the network time.",
    "exposure": "A service of the dev cluster is open to the local network and is not on the list of services that should be.",
    "model-unreachable": "2 model servers do not answer.",
    "net-none": "This computer is not connected to a network.",
    "net-dns": "The network is connected but names do not resolve, so websites and updates will not load.",
    "dev-port-silent": "Developer mode is on but nothing answers on its port, so a connected computer cannot reach this one.",
    "memory-low": "The computer is almost out of memory; close an app or a browser tab.",
    "memory-tight": "Memory is getting tight; close what you are not using.",
    "swap-full": "The swap space is nearly full, so the computer will slow down.",
    "camera-none": "No camera was found (fine if this computer has none).",
    "firewall-off": "The firewall is switched off, so every service on this computer is open to the network.",
    "vault-locked-note": "Your vault is locked, so saved passwords and keys are not available until you unlock it.",
    "update-unfinished": "A system update did not finish.",
    "crash-marker": "The last session ended unexpectedly; its last kernel messages were kept.",
    "vpn-open": "A VPN is switched on but not connected, so traffic goes direct.",
    "vpn-blocked": "A VPN is switched on but down; the guard blocks the traffic that must not go direct.",
    "service-failed": "ClickHouse did not start.",
}

# ---- the widget app (the SAMPLE tile opens it; crates/iyakki-app-widgets/src/model.rs): groups, then (id, group index, title) of every component
WIDGET_APP = "Widgets"
WIDGET_GROUPS = ["Lists and trees", "Scrolling and gestures", "Forms", "Dialogs", "Choosers", "Text", "Feedback", "Tables", "Files", "Embedded views", "Input diagnostics", "Results"]
WIDGET_COMPONENTS = [
    ("listview", 0, "ListView (one choice)"), ("listview_multi", 0, "ListView (many choices)"), ("treeview", 0, "TreeView"),
    ("scrollarea", 1, "ScrollArea"), ("gesture_pad", 1, "Gestures (tap, press, drag, swipe, pinch)"), ("refresh", 1, "Refresh heartbeat"),
    ("formrows", 2, "Form rows (switch, check, radio, slider, stepper)"), ("tabs", 2, "Tab strip and segmented control"),
    ("dialog", 3, "Dialog (notice, confirm, danger)"), ("dialogs", 3, "Dialogs of three regions (footers, sizes, skins)"),
    ("modalform", 3, "Modal form (text, secret, path, number, choice)"), ("ctxmenu", 3, "Context menu"),
    ("picker", 4, "Picker (drop-down with search)"), ("pathfield", 4, "Path field (browse the person's folders)"),
    ("multiline", 5, "Multi-line text field"), ("richtext", 5, "Rich text (links, selection)"),
    ("toasts", 6, "Toasts"), ("statusline", 6, "Status line"), ("tooltip", 6, "Tooltip and hover"),
    ("cards", 6, "Cards: badges, chips, progress, stats, legend, empty state"), ("icons", 6, "Icons"),
    ("table", 7, "Table"), ("filesview", 8, "Files view (the sample home)"),
    ("chatview", 9, "Chat view (a scripted assistant)"), ("browserview", 9, "Browser view (sample pages)"),
    ("terminalview", 9, "Terminal view (a scripted shell)"), ("editorview", 9, "Editor view (a sample file)"),
    ("audioview", 9, "Audio view (a sample player)"), ("cameraview", 9, "Camera view (sample cameras)"),
    ("pointers", 10, "Pointer monitor"), ("keys", 10, "Key monitor (keys and modifiers)"), ("textin", 10, "Text input monitor"),
]
RESULTS_PAGES = ["Summary", "Reports"]
# Words a pane must show, when its title alone is not a safe proof. The Form rows pane (crates/iyakki-app-widgets/src/demos/forms.rs) draws its
# rows as "Wi-Fi", "Keep my files in sync", "Text size", "Volume", "Lock after"; its title is dropped when the pane is short for its text
# size (view.rs, draw_page: `compact`), so the title is not expected there (the old expectation was the stale "Form rows (switch)").
PANE_TEXT = {"formrows": ["Wi-Fi", "Volume"]}


def expected_for(check_id, title):
    """The texts a pane's screen must show: its own words when it has a list in PANE_TEXT, else its title."""
    return list(PANE_TEXT.get(check_id, [title]))
CONTENT_X = 300  # the list on the left ends before this; a heading at or beyond it belongs to the pane
MAX_SWIPES = 8  # the most swipes of the list one search makes (find_button): the list is longer than a screen, eight swipes reach its end


def list_swipe(state):
    """(x1, y1, x2, y2) of one swipe that moves the list on the left up by about half a screen: it starts low and ends high, in the list's
    column (left of CONTENT_X), so the swipe never touches the pane."""
    w, h = (state.get("screen") or [1920, 1080])[:2]
    x = min(150, max(40, w // 8))
    return x, int(h * 0.8), x, int(h * 0.3)


def _screen_signature(state):
    """What the screen shows, for the test whether a swipe moved anything: the lines and the buttons."""
    return json.dumps([state.get("lines") or [], state.get("buttons") or []], sort_keys=True)


# ---------------------------------------------------------------------------------------------------------- results
def make_result(check, device, status, reason, what, when, observed=None, **extra):
    """One result. `observed` is what was really seen (required for a pass); `reason` says why (required unless it is a pass)."""
    if status not in STATUSES:
        raise ValueError("status %r is not one of %s" % (status, STATUSES))
    if status == "pass" and not observed:
        raise ValueError("a pass needs something observed: %s" % check)
    if status != "pass" and not reason:
        raise ValueError("%s needs a reason: %s" % (status, check))
    r = {"check": check, "device": device, "time": when, "status": status, "reason": reason, "what": what, "observed": list(observed or [])}
    r.update(extra)
    return r


def result_filename(check):
    return re.sub(r"[^A-Za-z0-9._-]+", "-", check.replace(":", "_", 1)).strip("-") + ".json"


def write_result(folder, result):
    os.makedirs(folder, exist_ok=True)
    path = os.path.join(folder, result_filename(result["check"]))
    tmp = path + ".part"
    with open(tmp, "w") as f:
        json.dump(result, f, indent=2, sort_keys=True)
        f.write("\n")
    os.replace(tmp, path)
    return path


# ---------------------------------------------------------------------------------------------------------- DOCTOR
def parse_doctor_report(text):
    """The lines of `iyakki dev doctor` (iyakki_shared::doctor::report_lines): `[Severity] sentence`, then indented detail and `fix: label`."""
    out = []
    for line in text.splitlines():
        m = re.match(r"^\[(Problem|Warning|Note)\] (.*)$", line)
        if m:
            out.append({"severity": m.group(1), "text": m.group(2), "detail": "", "fix": ""})
        elif out and line.startswith("    "):
            s = line.strip()
            if s.startswith("fix:"):
                out[-1]["fix"] = s[4:].strip()
            else:
                out[-1]["detail"] = s
    return out


def rule_id(sentence):
    # vault-locked-note and vault-locked differ by their sentence; service-failed is the generic tail and goes last (dict order).
    for rid, (pat, _k) in DOCTOR_RULES.items():
        if re.search(pat, sentence):
            return rid
    return None


def doctor_results(report_text, mode, device, when):
    """Results for the report itself and for every rule. `report_text` None: the report could not be run."""
    what = "iyakki dev doctor (the DOCTOR report of the device, rules of iyakki_shared::doctor)"
    if report_text is None:
        why = "the DOCTOR report could not be run on the device"
        return [make_result("doctor:doctor-report", device, "could-not-run", why, what, when)] + \
               [make_result("doctor:" + rid, device, "could-not-run", why, what, when) for rid in DOCTOR_RULES]
    found = parse_doctor_report(report_text)
    by_rule, unmatched = {}, []
    for f in found:
        rid = rule_id(f["text"])
        (by_rule.setdefault(rid, []) if rid else unmatched).append(f)
    out = [make_result("doctor:doctor-report", device, "pass", "", what, when, observed=["the report ran and returned %d finding(s)" % len(found)], mode=mode)]
    for rid, (_pat, kind) in DOCTOR_RULES.items():
        check = "doctor:" + rid
        hits = by_rule.get(rid)
        if hits:
            f = hits[0]
            if kind == "hardware" and rid in ("camera-none", "sound-none", "sound-missing"):
                out.append(make_result(check, device, "could-not-run", "hardware is absent on this computer, so the rule cannot be judged (%s)" % f["text"], what, when, ran=True))
            else:
                out.append(make_result(check, device, "fail", "the rule fired: %s" % f["text"], what, when, ran=True, severity=f["severity"]))
        elif kind == "probe":
            out.append(make_result(check, device, "pass", "", what, when, observed=["the report ran and did not list this rule"], strength="absence-of-finding"))
        else:
            out.append(make_result(check, device, "could-not-run", "the rule fires only when its condition holds, and a quiet report does not show that the condition was checked", what, when))
    for i, f in enumerate(unmatched):
        out.append(make_result("doctor:unmatched-%d" % (i + 1), device, "fail", "a finding no rule of this runner knows: %s" % f["text"], what, when, ran=True, severity=f["severity"]))
    return out


# rules (names of `dev doctor --all`) whose finding only says that the hardware is absent here
ABSENT_HARDWARE_RULES = ("no_camera", "no_sound", "engine_camera", "engine_microphone")


def doctor_all_results(report_text, mode, device, when):
    """Results for the lines of `iyakki dev doctor --all` (one line per rule: `[ok] name` or `[Severity] name: sentence`). The rule is named
    exactly by the device, so an `[ok]` line is a real statement that the rule ran and found nothing. Nothing is made up when the report
    could not be run (`None` or empty)."""
    what = "iyakki dev doctor --all (one line per rule of iyakki_shared::doctor)"
    out = []
    for line in (report_text or "").splitlines():
        m = re.match(r"^\[ok\] ([a-z_]+)$", line)
        if m:
            out.append(make_result("doctor-rule:" + m.group(1), device, "pass", "", what, when, observed=[line], mode=mode, strength="named-rule-ran"))
            continue
        m = re.match(r"^\[(Problem|Warning|Note)\] ([a-z_]+): (.*)$", line)
        if not m:
            continue
        sev, name, text = m.groups()
        check = "doctor-rule:" + name
        if name in ABSENT_HARDWARE_RULES:
            out.append(make_result(check, device, "could-not-run", "hardware is absent on this computer, so the rule cannot be judged (%s)" % text, what, when, ran=True))
        else:
            out.append(make_result(check, device, "fail", "the rule fired: %s" % text, what, when, ran=True, severity=sev))
    return out


# ---------------------------------------------------------------------------------------------------------- screen checks
def _texts(state):
    """The texts of the lines of a `dev state` document, in order."""
    return [l.get("text", "") for l in (state or {}).get("lines") or []]


def dump_text(state, label, group):
    """The file --dump-state writes for one pane: a header (app, screen, the pane clicked, its group, the buttons), then every line of the
    `dev state` text, with its position, in order. The texts are as the device gives them (long ones end in an ellipsis)."""
    head = ["app: %s" % state.get("app", ""), "screen: %s" % "x".join(str(v) for v in state.get("screen") or []), "clicked: %s" % label,
            "group: %s" % group, "focused: %s" % (state.get("focused") or "(nothing)"), "buttons:"]
    head += ["  %s" % b.get("label", "") for b in state.get("buttons") or []]
    body = ["text:"] + ["  %s,%s  %s" % (l.get("x", ""), l.get("y", ""), l.get("text", "")) for l in state.get("lines") or []]
    return "\n".join(head + body) + "\n"


def probe_holds(check, before, after):
    """(holds, detail) for one check of a probe, on the line texts before and after its step (kinds: see dist/autotest/probes.py)."""
    rx = re.compile(check["regex"])
    b = [t for t in before if rx.search(t)]
    a = [t for t in after if rx.search(t)]
    kind = check["kind"]
    if kind == "appears":
        holds = bool(a)
    elif kind == "gone":
        holds = bool(b) and not a
    else:  # changes
        holds = bool(a) and b != a
    return holds, "%s %r: before %r, after %r" % (kind, check["regex"], b, a)


def check_pane(state, app, expected_texts, content_x=CONTENT_X):
    """Problems of one visited pane (empty: all good). Every expected text must be on a line at or right of `content_x`."""
    problems = []
    if state.get("app") != app:
        problems.append("the app is %r, not %r" % (state.get("app"), app))
    if state.get("text_hidden"):
        problems.append("the screen text is hidden")
    lines = state.get("lines") or []
    for t in expected_texts:
        if not any(l.get("text", "") == t and l.get("x", 0) >= content_x for l in lines):
            problems.append("text not in the content pane: %r" % t)
    return problems


def frame_is_blank(data):
    """(blank?, why). Uses PIL when installed; otherwise the PNG's own bytes: a flat frame has (almost) one filtered byte value and compresses to nothing."""
    try:
        from io import BytesIO
        from PIL import Image  # type: ignore
        im = Image.open(BytesIO(data)).convert("RGB")
        im.thumbnail((240, 135))
        b = im.tobytes()
        colours = len(set(zip(b[0::3], b[1::3], b[2::3])))
        return colours < 8, "%d distinct colours in a reduced copy" % colours
    except ImportError:
        pass
    except Exception as e:  # not an image
        return True, "not a readable picture (%s)" % type(e).__name__
    if not data.startswith(b"\x89PNG\r\n\x1a\n"):
        return True, "not a PNG"
    idat, pos = b"", 8
    while pos + 8 <= len(data):
        n, t = struct.unpack(">I4s", data[pos:pos + 8])
        if t == b"IDAT":
            idat += data[pos + 8:pos + 8 + n]
        pos += 12 + n
    try:
        raw = zlib.decompress(idat)
    except zlib.error:
        return True, "the picture data is damaged"
    distinct = len(set(raw))
    return distinct < 8, "%d distinct byte values in the picture data" % distinct


# ---------------------------------------------------------------------------------------------------------- input guard
class Refused(RuntimeError):
    """An input the guard will not send. Raised, never swallowed: the run stops with a non-zero exit and the message says why."""


# Words that end a run when they are on the screen: a Power menu or an approval card owns every key and click.
APPROVAL_BUTTONS = ("Approve", "Deny")


def blocking_screen(state):
    """The reason no input may go to this screen at all (a Power menu or an approval card is open), else None."""
    app = str((state or {}).get("app", ""))
    if app == "Power menu":
        return "the Power menu is open"
    if "approval" in app.lower():
        return "an approval card is open"
    labels = {b.get("label") for b in (state or {}).get("buttons") or []}
    if all(b in labels for b in APPROVAL_BUTTONS):
        return "an approval card is open (its Approve and Deny buttons are on the screen)"
    return None


def input_check(state, kind, value, expect_app=None, expect_focus=None):
    """(hard, reason). `reason` is None when the input is allowed. `hard` says the run must stop (the input would be blind or unsafe); a click on
    a button that is not on the screen, or on a secret one, is not hard: the caller records it as could-not-run.
    `state` is the parsed `dev state --json` taken just before the input; `kind` is text, key, click, tap or swipe."""
    blocking = blocking_screen(state)
    if blocking:
        return True, blocking + ": nothing is typed, pressed or clicked over it"
    app = state.get("app", "")
    if expect_app and app != expect_app:
        return True, "the app is %r, not %r" % (app, expect_app)
    if kind == "key" and app == "Home" and str(value).lower() in ("esc", "escape", "q"):
        return True, "Esc and q on Home sign the person out"
    if kind in ("text", "key", "tap", "swipe") and not app:
        return True, "no app is known"
    if kind in ("text", "key") and state.get("focused_secret"):
        return True, "the focused field is secret"
    if kind == "text":
        focused = state.get("focused") or ""
        if not focused:
            return True, "no field has the focus"
        if expect_focus and expect_focus.lower() not in focused.lower():
            return True, "the focus is %r, not %r" % (focused, expect_focus)
    if kind == "key" and expect_focus:
        focused = state.get("focused") or ""
        if expect_focus.lower() not in focused.lower():
            return True, "the focus is %r, not %r" % (focused, expect_focus)
    if kind == "click":
        for b in state.get("buttons") or []:
            if b.get("label") == value:
                return (False, "that button is secret") if b.get("secret") else (False, None)
        return False, "no button called %r on the screen" % value
    if kind in ("text", "key", "tap", "swipe"):
        return False, None
    return True, "unknown kind of input %r" % kind


def refuse_input(state, kind, value, expect_app=None, expect_focus=None):
    """None when the input is allowed, else the reason it is refused (hard or not, see input_check)."""
    hard, reason = input_check(state, kind, value, expect_app, expect_focus)
    return reason


class Device:
    """Every call the runner makes to the device goes through here. `run(args)` returns (exit code, output text) for the arguments after
    `iyakki dev` (the real one is `dev_runner`; the unit tests pass a fake). Each input first reads `dev state --json` and is refused, with
    `Refused`, when the screen does not allow it; a click on a button that is not there returns False."""

    def __init__(self, run, device=""):
        self.run = run
        self.device = device

    def state(self):
        rc, out = self.run(["state", "--json"])
        if rc != 0:
            return None
        try:
            return json.loads(out)
        except ValueError:
            return None

    def _checked(self, st, kind, value, expect_app, expect_focus):
        if st is None:
            raise Refused("the screen state could not be read, so nothing was sent (%s)" % kind)
        hard, reason = input_check(st, kind, value, expect_app, expect_focus)
        if reason and hard:
            raise Refused("refused (%s): %s" % (kind, reason))
        return reason

    def key(self, name, app=None, focus=None):
        self._checked(self.state(), "key", name, app, focus)
        rc, _ = self.run(["input", "key", name])
        return rc == 0

    def text(self, s, app=None, focus=None):
        self._checked(self.state(), "text", s, app, focus)
        # text that starts with "-" goes after a bare `--`, so the client does not read it as a flag (see cli_adb.rs)
        args = ["input", "text", "--", s] if str(s).startswith("-") else ["input", "text", s]
        rc, _ = self.run(args)
        return rc == 0

    def click(self, label, app=None):
        st = self.state()
        if st is None:
            return False
        if self._checked(st, "click", label, app, None):
            return False  # a button that is not on the screen, or a secret one: could not run, nothing sent
        rc, _ = self.run(["input", "click", label])
        return rc == 0

    def tap(self, x, y, app=None):
        self._checked(self.state(), "tap", (x, y), app, None)
        rc, _ = self.run(["input", "tap", str(int(x)), str(int(y))])
        return rc == 0

    def swipe(self, x1, y1, x2, y2, ms=300, app=None):
        self._checked(self.state(), "swipe", (x1, y1, x2, y2), app, None)
        rc, _ = self.run(["input", "swipe", str(int(x1)), str(int(y1)), str(int(x2)), str(int(y2)), str(int(ms))])
        return rc == 0

    def screenshot(self, path):
        rc, _ = self.run(["screenshot", "-o", path])
        return rc == 0 and os.path.exists(path)


# ---------------------------------------------------------------------------------------------------------- the Check-ups file (F-SDK-7504)
CHECKUPS_IMPORT = "checkups-import.json"
CHECKUPS_REMOTE = "~/.iyakki/" + CHECKUPS_IMPORT


def _outcome(results):
    """(state word, one sentence) of a set of results: any fail is a fail (the first reason), all could-not-run is could-not-run, else pass."""
    fails = [r for r in results if r["status"] == "fail"]
    if fails:
        more = " (and %d more)" % (len(fails) - 1) if len(fails) > 1 else ""
        return "fail", (fails[0]["check"] + ": " + fails[0]["reason"] + more)[:300]
    if results and all(r["status"] == "could-not-run" for r in results):
        return "could-not-run", results[0]["reason"][:300]
    return "pass", ""


def checkups_document(results, device, unix):
    """The document `iyakki_shared::checkups` reads as `checkups-import.json`: this computer's DOCTOR run and the widget evidence run, from the results
    of one run. A part that was not run at all (no result) is left out, never written as a pass."""
    doc = {"doctor": {}, "evidence": None}
    doctor = [r for r in results if r["check"].startswith("doctor:")]
    panes = [r for r in results if r["check"].startswith("pane:")]
    if doctor:
        state, detail = _outcome(doctor)
        doc["doctor"][device] = {"unix": unix, "state": state, "detail": detail}
    if panes:
        state, detail = _outcome(panes)
        doc["evidence"] = {"unix": unix, "checked": sum(1 for r in panes if r["status"] != "could-not-run"), "state": state, "detail": detail}
    return doc


def push_checkups(dev, results_dir, doc):
    """Write the document into the results folder and push it to the device's home (`~/.iyakki/checkups-import.json`, replacing the last one). Returns
    an error text, or None when it went through. The runner's own exit code does not depend on it."""
    path = os.path.join(results_dir, CHECKUPS_IMPORT)
    with open(path, "w") as f:
        json.dump(doc, f, indent=2, sort_keys=True)
    rc, out = dev(["files", "push", path, CHECKUPS_REMOTE, "--force"])
    return None if rc == 0 else "the Check-ups file was not pushed: %s" % (out.strip()[:200] or "exit code %d" % rc)


# ---------------------------------------------------------------------------------------------------------- the runner
def plan_steps(device, probes=False):
    """The steps of a run, as text (`--dry-run` prints them). Makes no device call: it is built from the tables above. `probes` adds one line
    per behaviour probe (dist/autotest/probes.py), after its pane."""
    steps = [
        "dev doctor on %s: the DOCTOR report (read only)" % device,
        "dev doctor --all: one line per rule (read only)",
        "dev state --json: the %s app must be open (SAMPLE tile; Settings, Appearance, WIDGETS test bench on), or every pane is could-not-run" % WIDGET_APP,
    ]
    for gi, g in enumerate(WIDGET_GROUPS):
        steps.append("group %r: find its button (swipe the list down, at most %d swipes, until the screen stops changing), click it, wait for its first child, read state and a screenshot" % (g, MAX_SWIPES))
        for cid, cg, title in WIDGET_COMPONENTS:
            if cg == gi:
                steps.append("pane %s: find %r (same swipes), click it, read state and a screenshot, expect %s" % (cid, title, "; ".join(expected_for(cid, title))))
                if probes and cid in P.PROBES:
                    steps.append(P.describe(cid) + " (only with --probes; runs after the pane's check)")
        if g == "Results":
            for p in RESULTS_PAGES:
                steps.append("pane results-%s: find %r, click it, read state and a screenshot, expect %r" % (p.lower(), p, p))
    steps.append("push the Check-ups file to ~/.iyakki/checkups-import.json (replaces the last one)")
    steps.append("guard on every input: read state first; refused (the run stops, exit 3) on the Power menu, an approval card, another app, "
                 "Esc or q on Home, typing without a focused field or into a secret field")
    return steps


def dev_runner(client, device, extra_home=None):
    """A function args -> (exit code, output text) over the real client."""
    def run(args, timeout=90):
        cmd = [client, "dev"] + list(args) + ["--device", device]
        try:
            p = subprocess.run(cmd, capture_output=True, text=True, timeout=timeout)
            return p.returncode, (p.stdout or "") + (p.stderr or "" if p.returncode else "")
        except (OSError, subprocess.TimeoutExpired) as e:
            return 255, "%s: %s" % (type(e).__name__, e)
    return run


class Runner:
    def __init__(self, dev, device, results, sleep=time.sleep, now=None, settle=8, probes=False):
        self.dev, self.device, self.results, self.sleep = dev, device, results, sleep
        self.probes = probes  # --probes: a behaviour probe runs after the open check of each pane that has one
        self.io = Device(dev, device)  # every input and read of the device goes through the guard
        self.now = now or (lambda: time.strftime("%Y-%m-%dT%H:%M:%S"))
        self.settle = settle
        self.summary = {"pass": 0, "fail": 0, "could-not-run": 0}
        self.all = []

    def _put(self, r):
        self.all.append(r)
        write_result(self.results, r)
        self.summary[r["status"]] += 1
        return r

    def state(self):
        return self.io.state()

    def run_doctor(self):
        rc, out = self.dev(["doctor"])
        for r in doctor_results(out if rc == 0 else None, "dev", self.device, self.now()):
            self._put(r)
        rc, out = self.dev(["doctor", "--all"])
        for r in doctor_all_results(out if rc == 0 else None, "dev", self.device, self.now()):
            self._put(r)

    def click(self, label, app=None):
        """True when the click was sent; False when the button is not on the screen (could not run). Raises Refused when the screen forbids input."""
        return self.io.click(label, app=app)

    def wait_state(self, ok):
        """`dev state` can show the frame before the click; poll until `ok(state)` or the settle count runs out."""
        st = None
        for _ in range(self.settle):
            self.sleep(1)
            st = self.state()
            if st is not None and ok(st):
                return st, True
        return st, False

    def frame(self):
        fd, path = tempfile.mkstemp(suffix=".png")
        os.close(fd)
        try:
            if not self.io.screenshot(path):
                return None
            with open(path, "rb") as f:
                return f.read()
        finally:
            os.unlink(path)

    def _has_button(self, st, label):
        return any(b.get("label") == label and not b.get("secret") for b in (st or {}).get("buttons") or [])

    def find_button(self, label):
        """The state in which the button `label` is on the screen, or None. When it is not, the list is swiped down (the bench's list is longer
        than one screenful) until the button shows, the state text stops changing, or MAX_SWIPES swipes have gone out. Only swipes in the
        Widgets app (the guard refuses anything else)."""
        st = self.state()
        if st is None:
            return None
        if self._has_button(st, label):
            return st
        sig = _screen_signature(st)
        for _ in range(MAX_SWIPES):
            x1, y1, x2, y2 = list_swipe(st)
            self.io.swipe(x1, y1, x2, y2, app=WIDGET_APP)
            self.sleep(1)
            st = self.state()
            if st is None:
                return None
            if self._has_button(st, label):
                return st
            sig_now = _screen_signature(st)
            if sig_now == sig:
                return None  # the list did not move: the end of it
            sig = sig_now
        return None

    def visit(self, check, label, expected, parent=None):
        """Open a pane and check it (`_visit_pane`); with --probes, then run the pane's behaviour probe, only when the pane check passed."""
        res = self._visit_pane(check, label, expected, parent)
        cid = check[len("pane:"):] if check.startswith("pane:") else ""
        if self.probes and cid in P.PROBES:
            if res["status"] == "pass":
                self.run_probe(cid, label, expected)
            else:
                self._put(make_result("probe:" + cid, self.device, "could-not-run", "the pane did not open (its check is %s), so no probe ran" % res["status"],
                                      "the probe of %s was not run" % cid, self.now()))
        return res

    def _visit_pane(self, check, label, expected, parent=None):
        what = "clicked %r in the %s app, waited for the screen, read `dev state` and a screenshot" % (label, WIDGET_APP)
        when = self.now()
        if self._find_or_top(label) is None and parent:
            # the group may be folded: open it, then look again
            if self.click(parent):
                self.wait_state(lambda s: self._has_button(s, label))
            self._find_or_top(label)
        if not self.click(label):
            return self._put(make_result(check, self.device, "could-not-run", "the button %r was not on the screen (or state could not be read)" % label, what, when))
        st, ok = self.wait_state(lambda s: not check_pane(s, WIDGET_APP, expected))
        if st is None:
            return self._put(make_result(check, self.device, "could-not-run", "the screen state could not be read", what, when))
        return self._judge(check, st, expected, CONTENT_X, what, when)

    def send_step(self, step, st):
        """Send one probe step through the guarded Device: True when sent, False when a button is not on the screen or the device call failed.
        A key outside P.ALLOWED_KEYS (or a kind other than click, key, swipe) raises before anything is sent."""
        kind, value = step
        if kind == "key":
            if value not in P.ALLOWED_KEYS:
                raise ValueError("key %r is not allowed in a probe" % value)
            return self.io.key(value, app=WIDGET_APP)
        if kind == "click":
            return self.io.click(value, app=WIDGET_APP)
        if kind == "swipe":
            x1, y1, x2, y2 = P.swipe_coords(st)
            return self.io.swipe(x1, y1, x2, y2, app=WIDGET_APP)
        raise ValueError("step kind %r is not allowed in a probe" % kind)

    def run_probe(self, pane, title, expected):
        """Run the behaviour probe of a pane whose open check passed. Before each step: a `dev state` read and the guards (the Widgets app, no
        Power menu or approval card, no secret field with the focus). The line texts before and after each step are kept in the result; a
        check whose change does not appear is a fail. Result file: probe_<pane>.json (check `probe:<pane>`)."""
        spec = P.PROBES[pane]
        check = "probe:" + pane
        when = self.now()
        what = "ran the probe of %s in the %s app (%s), `dev state` read before and after each step" % (title, WIDGET_APP, P.describe(pane).split(": ", 1)[1])
        st = self.state()
        if st is None:
            return self._put(make_result(check, self.device, "could-not-run", "the screen state could not be read, so nothing was sent", what, when))
        blocking = blocking_screen(st)
        if blocking:
            raise Refused("refused (probe of %s): %s: nothing is pressed or clicked over it" % (pane, blocking))
        problems = check_pane(st, WIDGET_APP, expected)
        if problems:
            return self._put(make_result(check, self.device, "could-not-run", "the pane is not open: " + "; ".join(problems), what, when))
        steps = []
        for i, step in enumerate(spec["steps"]):
            before = self.state()
            if before is None:
                return self._put(make_result(check, self.device, "could-not-run", "the screen state could not be read before step %d: nothing more was sent" % i, what, when, steps=steps))
            blocking = blocking_screen(before)
            if blocking:
                raise Refused("refused (probe step %d): %s: nothing is pressed or clicked over it" % (i, blocking))
            if before.get("app") != WIDGET_APP:
                return self._put(make_result(check, self.device, "could-not-run", "the app is %r, not %r: step %d not sent" % (before.get("app"), WIDGET_APP, i), what, when, steps=steps))
            if before.get("focused_secret"):
                return self._put(make_result(check, self.device, "could-not-run", "a secret field has the focus: step %d not sent" % i, what, when, steps=steps))
            if not self.send_step(step, before):
                why = "the button %r was not on the screen" % step[1] if step[0] == "click" else "the %s was not sent" % step[0]
                return self._put(make_result(check, self.device, "could-not-run", "step %d: %s" % (i, why), what, when, steps=steps))
            after, _ok = self.wait_state(lambda s: _texts(s) != _texts(before))
            if after is None:
                return self._put(make_result(check, self.device, "could-not-run", "the screen state could not be read after step %d" % i, what, when, steps=steps))
            steps.append({"step": i, "input": "%s %s" % step, "before": _texts(before), "after": _texts(after)})
        problems, seen = [], []
        for j, c in enumerate(spec["checks"]):
            s = steps[c["step"]]
            holds, detail = probe_holds(c, s["before"], s["after"])
            (seen if holds else problems).append("check %d, step %d: %s" % (j, c["step"], detail))
        if problems:
            return self._put(make_result(check, self.device, "fail", "; ".join(problems), what, when, ran=True, steps=steps, app=WIDGET_APP))
        return self._put(make_result(check, self.device, "pass", "", what, when, observed=seen, steps=steps, app=WIDGET_APP))

    def _judge(self, check, st, expected, content_x, what, when):
        problems = check_pane(st, WIDGET_APP, expected, content_x)
        data = self.frame()
        blank, why = frame_is_blank(data) if data is not None else (True, "no screenshot")
        if data is None:
            problems.append("no screenshot")
        elif blank:
            problems.append("the frame is blank (%s)" % why)
        if problems:
            return self._put(make_result(check, self.device, "fail", "; ".join(problems), what, when, ran=True, app=st.get("app"), page=st.get("page", "")))
        return self._put(make_result(check, self.device, "pass", "", what, when,
                                     observed=["app %s, page %r, screen %sx%s" % (st.get("app"), st.get("page", ""), *st.get("screen", ["?", "?"])),
                                               "expected texts on screen: %s" % "; ".join(expected), "frame not blank (%s)" % why],
                                     app=st.get("app"), page=st.get("page", ""), screen=st.get("screen")))

    def visit_group(self, gi, g):
        """Open a group (its first child must appear in the list). A click on an open group folds it, so an open one is folded first and opened again."""
        child = self._first_child(gi)
        check = "pane:group-" + re.sub(r"\W+", "-", g.lower())
        what = "clicked the group %r in the %s app until its list showed %r, read `dev state` and a screenshot" % (g, WIDGET_APP, child)
        when = self.now()
        st = self.state()
        if st is not None and self._has_button(st, child):
            self.click(g)
            self.wait_state(lambda s: not self._has_button(s, child))
        self._find_or_top(g)  # a group below the first screenful: swipe the list to it, or back to the top when it sits above (the click below reads the state again)
        if not self.click(g):
            return self._put(make_result(check, self.device, "could-not-run", "the group button %r was not on the screen" % g, what, when))
        st, ok = self.wait_state(lambda s: self._has_button(s, child))
        if st is None:
            return self._put(make_result(check, self.device, "could-not-run", "the screen state could not be read", what, when))
        return self._judge(check, st, [child], 0, what, when)

    def _first_child(self, gi):
        if WIDGET_GROUPS[gi] == "Results":
            return RESULTS_PAGES[0]
        return next(t for _c, g, t in WIDGET_COMPONENTS if g == gi)

    def run_panes(self):
        """Visit every group and every component. Never types; opens each pane by the button `dev state` lists."""
        for gi, g in enumerate(WIDGET_GROUPS):
            self.visit_group(gi, g)
            for cid, cg, title in WIDGET_COMPONENTS:
                if cg == gi:
                    self.visit("pane:" + cid, title, expected_for(cid, title), parent=g)
            if g == "Results":
                for p in RESULTS_PAGES:
                    self.visit("pane:results-" + p.lower(), p, [p], parent=g)

    def _list_to_top(self):
        """Swipe the list on the left down (the reverse of list_swipe) until it stops moving, at most MAX_SWIPES times, so the first group is in view.
        Only swipes in the Widgets app (the guard refuses anything else)."""
        st = self.state()
        if st is None:
            return
        sig = _screen_signature(st)
        for _ in range(MAX_SWIPES):
            x1, y1, x2, y2 = list_swipe(st)
            self.io.swipe(x1, y2, x2, y1, app=WIDGET_APP)  # reversed: starts high, ends low, so the finger moves down and the list moves back up
            self.sleep(1)
            st = self.state()
            if st is None:
                return
            sig_now = _screen_signature(st)
            if sig_now == sig:
                return
            sig = sig_now

    def _find_or_top(self, label):
        """find_button (swipes down the list); when the label is not reached, the list is swiped back to its top and searched again: a label
        above the window (an earlier group, after the list went down) is only reachable from the top. Returns the state or None."""
        st = self.find_button(label)
        if st is None:
            self._list_to_top()
            st = self.find_button(label)
        return st

    def dump_panes(self, outdir):
        """--dump-state: open every group and every pane of the bench (the same buttons as run_panes, clicked the same way) and write the whole
        text list of each one to <outdir>/<pane id>.txt (results-summary / results-reports for the Results pages). Returns {file stem: "ok" or
        the reason it was not written}. No result is written and no key is sent: only clicks on buttons `dev state` lists, through the guard."""
        os.makedirs(outdir, exist_ok=True)
        out = {}
        for gi, g in enumerate(WIDGET_GROUPS):
            child = self._first_child(gi)
            st = self.state()
            if st is None or not self._has_button(st, child):
                self._find_or_top(g)
                if not self.click(g):
                    out["group-" + re.sub(r"\W+", "-", g.lower())] = "the group button %r was not on the screen" % g
                    continue
                self.wait_state(lambda s: self._has_button(s, child))
            members = [(cid, title) for cid, cg, title in WIDGET_COMPONENTS if cg == gi]
            if g == "Results":
                members = [("results-" + p.lower(), p) for p in RESULTS_PAGES]
            for stem, label in members:
                out[stem] = self._dump_one(outdir, stem, label, g)
        return out

    def _dump_one(self, outdir, stem, label, group):
        """Click one pane's button (swiping the list to it first) and write its text list; returns "ok" or the reason it was not written."""
        self._find_or_top(label)
        if not self.click(label):
            return "the button %r was not on the screen (or state could not be read)" % label
        # wait until the pane's own heading is on the screen (the same test as a pane check), not just until some text changed: a
        # screen taken between two panes can still show the previous one
        st, ok = self.wait_state(lambda s: not check_pane(s, WIDGET_APP, [label]))
        if st is None:
            return "the screen state could not be read after the click"
        with open(os.path.join(outdir, stem + ".txt"), "w") as f:
            f.write(dump_text(st, label, group))
        return "ok" if ok else "the screen did not change after the click (the file holds the screen as it was)"

    def open_widgets(self):
        """Leave the current app by its Back affordance and open the SAMPLE tile from Home (a tap on labels `dev state` shows). Returns an error text or None."""
        st = self.state()
        if st is None:
            return "state could not be read"
        if st.get("app") == WIDGET_APP:
            return None
        return "the %s app is not open: open the SAMPLE tile first (the runner does not guess its way around Home)" % WIDGET_APP
