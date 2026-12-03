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

STATUSES = ("pass", "fail", "could-not-run")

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
CONTENT_X = 300  # the list on the left ends before this; a heading at or beyond it belongs to the pane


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
def refuse_input(state, kind, value):
    """None when the input is allowed, else the reason it is refused. `state` is the parsed `dev state --json` taken just before."""
    app = state.get("app", "")
    if kind == "key" and app == "Home" and str(value).lower() in ("esc", "escape", "q"):
        return "Esc and q on Home sign the person out"
    if kind in ("text", "key"):
        if not app:
            return "no app is known"
        if kind == "text" and not state.get("focused"):
            return "no field has the focus"
        if state.get("focused_secret"):
            return "the focused field is secret"
        return None
    if kind == "click":
        for b in state.get("buttons") or []:
            if b.get("label") == value:
                return "that button is secret" if b.get("secret") else None
        return "no button called %r on the screen" % value
    return "unknown kind of input %r" % kind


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
    def __init__(self, dev, device, results, sleep=time.sleep, now=None, settle=8):
        self.dev, self.device, self.results, self.sleep = dev, device, results, sleep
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
        rc, out = self.dev(["state", "--json"])
        try:
            return json.loads(out) if rc == 0 else None
        except ValueError:
            return None

    def run_doctor(self):
        rc, out = self.dev(["doctor"])
        for r in doctor_results(out if rc == 0 else None, "dev", self.device, self.now()):
            self._put(r)
        rc, out = self.dev(["doctor", "--all"])
        for r in doctor_all_results(out if rc == 0 else None, "dev", self.device, self.now()):
            self._put(r)

    def click(self, label):
        st = self.state()
        if st is None:
            return False
        if refuse_input(st, "click", label):
            return False
        rc, _ = self.dev(["input", "click", label])
        return rc == 0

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
            rc, _ = self.dev(["screenshot", "-o", path])
            if rc != 0:
                return None
            with open(path, "rb") as f:
                return f.read()
        finally:
            os.unlink(path)

    def _has_button(self, st, label):
        return any(b.get("label") == label and not b.get("secret") for b in (st or {}).get("buttons") or [])

    def visit(self, check, label, expected, parent=None):
        what = "clicked %r in the %s app, waited for the screen, read `dev state` and a screenshot" % (label, WIDGET_APP)
        when = self.now()
        if parent and not self._has_button(self.state(), label):
            self.click(parent)  # only when its list is folded: a click on an open group folds it
            self.wait_state(lambda s: self._has_button(s, label))
        if not self.click(label):
            return self._put(make_result(check, self.device, "could-not-run", "the button %r was not on the screen (or state could not be read)" % label, what, when))
        st, ok = self.wait_state(lambda s: not check_pane(s, WIDGET_APP, expected))
        if st is None:
            return self._put(make_result(check, self.device, "could-not-run", "the screen state could not be read", what, when))
        return self._judge(check, st, expected, CONTENT_X, what, when)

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
                    self.visit("pane:" + cid, title, [title], parent=g)
            if g == "Results":
                for p in RESULTS_PAGES:
                    self.visit("pane:results-" + p.lower(), p, [p], parent=g)

    def open_widgets(self):
        """Leave the current app by its Back affordance and open the SAMPLE tile from Home (a tap on labels `dev state` shows). Returns an error text or None."""
        st = self.state()
        if st is None:
            return "state could not be read"
        if st.get("app") == WIDGET_APP:
            return None
        return "the %s app is not open: open the SAMPLE tile first (the runner does not guess its way around Home)" % WIDGET_APP
