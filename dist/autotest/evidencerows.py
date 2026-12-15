"""Which FEATURES.md rows (CORE and SDK groups of dist/features/progress-stats.py, Test under 100) could cite which check of the evidence runner
(evidencerun.py). Read-only: it never edits FEATURES.md. A row can be re-rated only from a result that exists and passed; this script lists the candidates.
"""
import json
import os
import re

import evidencerun as E
import probes as P

# widget words in a row's Feature cell -> the pane checks of the widget app (pane:<component id>)
PANE_WORDS = [
    (r"\bListView\b", ["listview", "listview_multi"]), (r"\bTreeView\b", ["treeview"]), (r"\bScrollArea\b|\bscroll(ing)?\b", ["scrollarea"]),
    (r"\bgestures?\b|\bpinch\b|\bswipe\b", ["gesture_pad"]), (r"\bform rows?\b|\bswitch(es)?\b|\bslider\b|\bstepper\b|\bcheckbox\b", ["formrows"]),
    (r"\bTabs?\b|\bsegmented\b", ["tabs"]), (r"\bDialogs?\b", ["dialog", "dialogs"]), (r"\bModalForm\b|\bmodal form\b", ["modalform"]),
    (r"\bContextMenu\b|\bcontext menu\b", ["ctxmenu"]), (r"\bPicker\b|\bdrop-?down\b", ["picker"]), (r"\bPathField\b|\bpath field\b", ["pathfield"]),
    (r"\bMultiLine\b|\bmulti-line\b|\bTextArea\b", ["multiline"]), (r"\bRichText\b|\brich text\b", ["richtext"]), (r"\bToasts?\b", ["toasts"]),
    (r"\bStatusLine\b|\bstatus line\b", ["statusline"]), (r"\bTooltip\b", ["tooltip"]), (r"\bbadges?\b|\bchips?\b|\bprogress bar\b|\bStatCard\b|\bempty state\b", ["cards"]),
    (r"\bIcons?\b", ["icons"]), (r"\bTable\b", ["table"]), (r"\bFilesView\b", ["filesview"]), (r"\bChatView\b", ["chatview"]),
    (r"\bBrowserView\b", ["browserview"]), (r"\bTerminalView\b", ["terminalview"]), (r"\bEditorView\b", ["editorview"]),
    (r"\bAudioView\b", ["audioview"]), (r"\bCameraView\b", ["cameraview"]), (r"\bpointer\b", ["pointers"]), (r"\bkey monitor\b|\bmodifiers?\b", ["keys"]),
    (r"\btext input\b|\bIME\b", ["textin"]),
]
# words of a row -> DOCTOR rules (doctor:<rule>)
DOCTOR_WORDS = [
    (r"\bDOCTOR\b", ["doctor-report"]), (r"\bdisk (is )?(full|low|space)\b", ["disk-full", "disk-low"]), (r"\bmemory\b|\bswap\b", ["memory-low", "memory-tight", "swap-full"]),
    (r"\bclock\b|\btime sync|\bNTP\b", ["time-skew", "time-ahead", "time-unsynced", "time-off"]), (r"\bDNS\b|\bno network\b", ["net-none", "net-dns"]),
    (r"\bfirewall\b", ["firewall-off", "firewall-dev-port"]), (r"\bVPN\b", ["vpn-open", "vpn-blocked"]), (r"\bsound card\b", ["sound-none", "sound-missing"]),
    (r"\bvault\b.*\block", ["vault-locked", "vault-locked-note"]), (r"\bunclean\b|\bcrash marker\b|\bended unexpectedly\b", ["crash-marker"]),
    (r"\bupdate did not finish\b", ["update-unfinished"]), (r"\bservice(s)? (that )?failed\b|\bdid not start\b", ["service-failed"]),
    (r"\bdev cluster\b|\bk3s\b", ["cluster-stopped", "node-ip-missing"]), (r"\bdeveloper mode\b", ["dev-mode-ending", "dev-port-silent"]),
]
HARDWARE = re.compile(r"\b(real (camera|hardware|device|machine|speaker|microphone|GPU)|bluetooth|touch ?screen|speaker|microphone|webcam|GPU|battery|NVIDIA|AMD card)\b", re.I)


def _group(rid, feature):
    a = rid.split("-")[1]
    t = re.sub(r"[`*]", "", feature)
    if a == "CORE":
        return "CORE"
    if a == "SDK":
        return "APPS" if (re.match(r"^[A-Z][A-Z0-9 /&-]{2,} on the (UI )?SDK", t) or re.match(r"^The full [A-Z ]+ (screen )?(as|on)", t)) else "SDK"
    return "OTHER"


def parse_rows(text):
    """Live CORE and SDK-building-block rows with Test under 100, as dicts."""
    out = []
    for line in text.splitlines():
        if not line.startswith("| F-"):
            continue
        c = [x.strip() for x in line.strip().strip("|").split("|")]
        if len(c) < 9:
            continue
        m = re.match(r"(\d+)/(\d+)", c[5])
        if not m or c[3] == "deprecated" or int(m.group(2)) >= 100:
            continue
        g = _group(c[0], c[1])
        if g in ("CORE", "SDK"):
            out.append({"id": c[0], "feature": c[1], "status": c[3], "impl": int(m.group(1)), "test": int(m.group(2)), "manual": c[6], "group": g})
    return out


def cites(row):
    """The checks whose subject the row's Feature text names (candidates only: whether a pass lifts the row's Test is the row's own meaning)."""
    f = row["feature"]
    out = []
    comp = {cid for cid, _g, _t in E.WIDGET_COMPONENTS}
    for pat, ids in PANE_WORDS:
        if re.search(pat, f, re.I if pat.startswith(r"\bscroll") else 0):
            out += ["pane:" + i for i in ids if i in comp]
    for pat, ids in DOCTOR_WORDS:
        if re.search(pat, f, re.I):
            out += ["doctor:" + i for i in ids]
    seen = []
    for x in out:
        if x not in seen:
            seen.append(x)
    return seen


def probe_cites(row):
    """The behaviour probes (probe:<pane>, dist/autotest/probes.py) of the panes that cites() names and that have one. Same mapping as the pane
    checks: a pass of probe:<pane> can back the row of that widget, because the probe drives the widget and compares the screen texts before and
    after. The pane mapping itself (cites) is unchanged."""
    return ["probe:" + c[len("pane:"):] for c in cites(row) if c.startswith("pane:") and c[len("pane:"):] in P.PROBES]


def classify(row):
    if row["impl"] < 100:
        return "code-not-finished"
    if row["manual"].startswith("needed") or HARDWARE.search(row["feature"]):
        return "needs-hardware-or-decision"
    return "coverable" if cites(row) else "no-check"


def load_results(folder):
    """{check: result} of the valid results (the newest per check). A file that is not valid JSON, lacks a field, or is a pass without an observation is ignored."""
    out = {}
    if not os.path.isdir(folder):
        return out
    for n in sorted(os.listdir(folder)):
        if not n.endswith(".json"):
            continue
        try:
            with open(os.path.join(folder, n)) as f:
                r = json.load(f)
        except (OSError, ValueError):
            continue
        if not isinstance(r, dict) or not all(r.get(k) for k in ("check", "device", "time", "status")) or r["status"] not in E.STATUSES:
            continue
        if r["status"] == "pass" and not r.get("observed"):
            continue
        if r["check"] not in out or r["time"] >= out[r["check"]]["time"]:
            out[r["check"]] = r
    return out


def report(rows, results):
    lines = []
    for r in rows:
        cs = cites(r) + probe_cites(r)
        if not cs:
            continue
        def pick(st):
            return ",".join(c for c in cs if c in results and results[c]["status"] == st) or "-"
        none = ",".join(c for c in cs if c not in results) or "-"
        lines.append("%s | Test %d | %s | pass: %s | could-not-run: %s | fail: %s | no result: %s" % (r["id"], r["test"], classify(r), pick("pass"), pick("could-not-run"), pick("fail"), none))
    return lines


def counts(rows):
    c = {"CORE": {}, "SDK": {}}
    for r in rows:
        k = classify(r)
        c[r["group"]][k] = c[r["group"]].get(k, 0) + 1
    return c
