#!/usr/bin/env python3
"""Group every FEATURES.md row with Test 30 or 50 (and Impl >= 70) by the cheapest REAL harness that could prove it, and write
docs/development/TEST-RAISE-PLAN.md. The rule: a Test rung goes up only for what was RUN against the real thing.

    python3 dist/features/test-raise-plan.py            # print the plan
    python3 dist/features/test-raise-plan.py --write    # write docs/development/TEST-RAISE-PLAN.md (keeps its hand-written batches section)
    python3 dist/features/test-raise-plan.py --tsv      # one line per candidate row: id, test, family, harness, surface

Harness codes:
  a  QEMU session check: one boot, the guest's own `iyakki` programs, the developer-mode API, files and the boot log (dist/qemu/session-checks.py, row-proofs.py)
  b  device UI scenario in a QEMU guest: a real shell on a virtual screen, driven by dev input and read with dev state (dist/devtest, session_ui.py)
  c  real integration test: a real core or service process on loopback with real files and sockets (cargo test, no cluster)
  d  needs hardware (camera, GPU, Bluetooth, audio you hear, Apple, boards, touch): out of reach for a QEMU guest
  e  needs the internet, a cluster or a vendor service: out
  f  library only: pure code with no program of its own to run; proven only through a consumer (a tile or the SAMPLE app) that is not there yet
The classification is by words in the row's first sentence (a heuristic, reviewed by hand for the biggest groups); a `harness:X` word in a row's Notes overrides it.
"""
import re, sys, os, collections, datetime

ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))

HW = re.compile(r"camera|webcam|\bGPU\b|CUDA|ROCm|Vulkan|Bluetooth|\bBT\b|A2DP|microphone|\bmic\b|speaker|headphone|sound card|audio out|brightness|backlight|touch ?screen|touchpad|trackpad|Apple|\bMac(Book| mini)|\bT2\b|Asahi|Raspberry|\bPi ?5\b|KV260|Wi-?Fi|wlan|hotspot|\bfan\b|battery|\bHDMI\b|EDID|4Kn|Secure Boot|MOK|fingerprint|NFC|\bMIDI\b|gamepad|joystick|printer|scanner|aarch64|RTSP|\bPTZ\b|wake phrase|wake word|text to speech|speech to text|\bTTS\b|\bSTT\b|USB writer|legacy BIOS|\bNVMe\b|SMART", re.I)
NET = re.compile(r"OpenAI|Anthropic|Claude API|Gemini|\bLLM\b|model provider|yt-dlp|YouTube|Netflix|Prime Video|TikTok|Amazon|live site|live verification|internet radio|podcast|Hugging|GitHub|Gitea|registry\.|\bapt\b|Debian|Ubuntu|\bnpm\b|\bIMAP\b|\bSMTP\b|Alexa|WebRTC|STUN|Let.s Encrypt|ACME|OIDC|OAuth|Google|Microsoft|weather", re.I)
CLUSTER = re.compile(r"\bk3s\b|\bk8s\b|kubectl|Kubernetes|\bpod\b|cluster|Helm|container image|\bOCI\b|Dockerfile|buildkit|\bPVC\b", re.I)
UI = re.compile(r"Settings|\btile\b|\bTILE\b|\bpage\b|screen|button|\bcard\b|\bHome\b|launcher|dock|wallpaper|theme|\bpane\b|\bchip\b|banner|window|menu|picker|\bfooter\b|top bar|click|cursor|toast|dialog|inbox", re.I)
UI_STRONG = re.compile(r"Settings|\btile\b|TILE|\bscreen\b|\bpage\b|button|\bcard\b|launcher|\bHome\b|top bar|dock|wallpaper|toast")
CLI = re.compile(r"`iyakki [a-z]|iyakki (dev|pkg|cloud|vault|backup|user|doctor|firewall|net|storage|share|sdk|quick-install|store-server|release|dlmanifest|vpn|run|serve|web|browser-test|ledger)|\bCLI\b|command line|boot log|boot stage|kernel|initrd|GRUB|systemd|supervisor|/etc/|/var/|/proc|/sys/|nftables|firewall rule|mount|ext4|btrfs|LUKS|zram|swap|serial|dmesg|selftest|\.iyp\b|signed|signature|Ed25519|sha256|hash chain|ledger|manifest|catalog|sandbox|seccomp|landlock|WASM|wasm", re.I)
SERVICE = re.compile(r"HTTP|socket|listener|relay|server|endpoint|route|vault service|web ?service|API|protocol|TLS|WebSocket|/api/|REST|mTLS|port\b", re.I)
LIB = re.compile(r"widget|\bSDK\b|crate|trait|library|parser|codec|encoder|schema|struct|in-memory|fake|port\b", re.I)

HARNESS_NAME = {"a": "QEMU session checks", "b": "device-UI scenarios in a QEMU guest", "c": "real integration tests (real core or service on loopback)", "d": "needs hardware", "e": "needs the internet, a cluster or a vendor service", "f": "library only (needs a consumer)"}
FAMILY_E = {"GEMVOICE", "RADIO", "PODCAST", "WEATHER", "MAIL", "CAL"}
FAMILY_D = {"CAM", "SND", "BT", "GPU", "TOUCH", "DRIVERS", "HOTSPOT", "ASAHI", "T2", "KV260", "RPI", "FAN", "BATT", "MIC", "AUDIO", "VOICE"}
SURFACE_RULES = [  # first hit wins; used to rank groups inside a family
    (r"^F-CLOUD", "cloud tenants, vault, listener, roles, snapshots (iyakki cloud, iyakki vault)"),
    (r"^F-SDK", "UI SDK widgets and ports"),
    (r"^F-BROW|^F-BROX|^F-WEBDEV|^F-WEB-", "browser engine and web service"),
    (r"^F-FLOW", "flows designer, runner, nodes"),
    (r"^F-LAUNCH|^F-SHELL|^F-DISP|^F-KBD|^F-SKIN|^F-A11Y|^F-VIEW", "shell, launcher, look, keys"),
    (r"^F-CORE|^F-CLIENT|^F-SPLIT|^F-ARCH", "core contract, client protocol, split"),
    (r"^F-FLEET|^F-ROUTER|^F-MODEL|^F-AI-|^F-RAG|^F-TALES|^F-ASSIST", "fleet, model router, assistants"),
    (r"^F-NET|^F-VPN|^F-FW|^F-SHARE|^F-LIFE", "network, VPN, firewall, sharing, life"),
    (r"^F-K8S|^F-SETUP|^F-IDE|^F-GIT|^F-TCFG", "cluster, IDE, git, toolchain"),
    (r"^F-BOOT|^F-INST|^F-UPD|^F-DEVMODE|^F-DEV-|^F-LINAPP", "boot, install, update, developer mode"),
]


def rows():
    out = []
    for l in open(os.path.join(ROOT, "FEATURES.md"), encoding="utf-8"):
        if not l.startswith("| F-"):
            continue
        c = [x.strip() for x in l.strip().strip("|").split("|")]
        if len(c) < 9:
            continue
        m = re.match(r"(\d+)/(\d+)$", c[5])
        if not m:
            continue
        out.append(dict(id=c[0], feat=c[1], st=c[3], i=int(m.group(1)), t=int(m.group(2)), man=c[6], tests=c[7], notes=c[8]))
    return out


def family(rid):
    return re.match(r"F-([A-Z0-9]+)", rid).group(1)


def surface(r):
    for rx, name in SURFACE_RULES:
        if re.search(rx, r["id"]):
            return name
    return "other (%s)" % family(r["id"])


def classify(r):
    """The harness letter for a row. What cannot be reached honestly is decided first; the row's first words say what it is about
    (the Notes often mention hardware only as 'not run')."""
    m = re.search(r"harness:([a-f])", r["notes"])
    if m:
        return m.group(1)
    fam = family(r["id"])
    if fam in FAMILY_E:
        return "e"
    if fam in FAMILY_D:
        return "d"
    head = r["feat"][:260]
    if HW.search(head):
        return "d"
    if NET.search(head) and not re.search(r"loopback|127\.0\.0\.1|offline", head, re.I):
        return "e"
    cli, svc, lib = bool(CLI.search(head)), bool(SERVICE.search(head)), bool(LIB.search(head))
    if CLUSTER.search(head) and not cli:
        return "e"
    if UI_STRONG.search(head) and not re.search(r"\bSDK\b|crate|trait|widget", head):
        return "b"
    if cli and not lib:
        return "a"
    if svc and not UI.search(head):
        return "c"
    if r["id"].startswith("F-SDK") or lib:
        return "f"
    if UI.search(head):
        return "b"
    return "f"


def candidates():
    return [r for r in rows() if r["st"] != "deprecated" and r["t"] in (30, 50) and r["i"] >= 70]


# The honest share of the candidate rows of a harness that a check can prove for what the row says, in one week of three or more agents.
# Calibration: the older session checks (51 checks proved 82 rows) and the first row-proofs batch (16 proofs, 26 rows, one afternoon; see Batches in the plan).
# The easy rows are gone (most rows that name a program were raised already), so the shares are low.
YIELD = {"a": (0.15, 0.30), "b": (0.20, 0.35), "c": (0.10, 0.25), "d": (0.0, 0.0), "e": (0.0, 0.0), "f": (0.02, 0.06)}


def build():
    live = [r for r in rows() if r["st"] != "deprecated"]
    cand = candidates()
    for r in cand:
        r["h"], r["fam"], r["surf"] = classify(r), family(r["id"]), surface(r)
    return live, cand


def render(live, cand):
    avg = sum(r["t"] for r in live) / len(live)
    dist = collections.Counter(r["t"] for r in live)
    n = len(live)
    w = []
    p = w.append
    p("# Test raise plan: from %.1f towards 75 without relabelling" % avg)
    p("")
    p("**For:** the owner and the agents that write proofs. **You will get:** every row with Test 30 or 50 (and Impl 70 or more) grouped by the cheapest real harness that could prove it, the biggest groups, an honest estimate of how far Test can go in a week, and the next batches. Generated %s by `python3 dist/features/test-raise-plan.py --write` from `FEATURES.md`; regenerate when the matrix changes. The section `Batches` at the end is written by hand and kept by the generator." % datetime.date.today())
    p("")
    p("## The rule that does not bend")
    p("")
    p("A row's Test goes up only for what was actually RUN against the real thing (skill `iyakki-feature-rows`): 70 is a real run in part, 100 a real run of the whole row; tests with fakes stop at 50. Nothing here relabels a row. The levers are (1) a QEMU guest with a real Linux kernel and the real core and shell, driven by scripts (`dist/qemu`, `dist/devtest`), and (2) real in-process integration tests on loopback. One boot proves many rows, each with a named evidence line.")
    p("")
    p("## Where the Test column stands")
    p("")
    p("%d rows that are not deprecated, average Test **%.1f**. Distribution: %s. To reach 75 the sum of Test must rise by about %d points: %d rows from 50 to 70 (or %d rows from 30 to 70)." % (
        n, avg, ", ".join("%d: %d" % (k, dist[k]) for k in sorted(dist)), round((75 - avg) * n), round((75 - avg) * n / 20), round((75 - avg) * n / 40)))
    p("")
    p("Candidates (Test 30 or 50, Impl 70 or more): **%d rows** (%d at 50, %d at 30)." % (len(cand), sum(r["t"] == 50 for r in cand), sum(r["t"] == 30 for r in cand)))
    p("")
    p("## The harnesses")
    p("")
    p("| Code | Harness | Candidate rows | Honest yield for a week (share of the rows that can reach 70) |")
    p("|---|---|---|---|")
    byh = collections.Counter(r["h"] for r in cand)
    est_lo = est_hi = 0
    for h in "abcdef":
        lo, hi = YIELD[h]
        est_lo += byh[h] * lo
        est_hi += byh[h] * hi
        p("| %s | %s | %d | %s |" % (h, HARNESS_NAME[h], byh[h], "out of reach" if hi == 0 else "%d%% to %d%% (about %d to %d rows)" % (lo * 100, hi * 100, byh[h] * lo, byh[h] * hi)))
    p("")
    gain_lo, gain_hi = est_lo * 20 / n, est_hi * 20 / n
    p("## How far can Test honestly go in a week")
    p("")
    p("Rows that can reach 70 honestly in one week: **about %d to %d**. Each gains 20 points (50 to 70), a few gain 40 (30 to 70), so the overall Test rises by about **%.1f to %.1f points**: from %.1f to **about %.1f to %.1f**. (For comparison: 70 overall would take about %d rows, 75 about %d.)" % (est_lo, est_hi, gain_lo, gain_hi, avg, avg + gain_lo, avg + gain_hi, round((70 - avg) * n / 20), round((75 - avg) * n / 20)))
    p("")
    need = round((75 - avg) * n / 20)
    if avg + gain_hi < 75:
        p("**75 is NOT reachable honestly in one week.** It would take about %d rows moved from 50 to 70; the harnesses above can prove at most about %d of them for what the rows say. The rest is pure library code with no program to run, hardware, a cluster or a vendor service. Relabelling them would be dishonest and is not done. The honest number for the end of the week is the upper figure above, with three or more parallel agents each taking a batch from `Batches`. Anything beyond it needs one of: a real consumer for the library rows (the SAMPLE app or a tile that exercises each widget in the guest), a real k3s in the guest image, or hardware runs by the owner." % (need, round(est_hi)))
    else:
        p("75 looks reachable if every group below is done.")
    p("")
    p("## Per family: candidates by harness")
    p("")
    fams = collections.defaultdict(collections.Counter)
    for r in cand:
        fams[r["fam"]][r["h"]] += 1
    p("| Family | a session | b UI | c integration | d hardware | e internet or cluster | f library | total |")
    p("|---|---|---|---|---|---|---|---|")
    for f, c in sorted(fams.items(), key=lambda x: -sum(x[1].values())):
        if sum(c.values()) < 4:
            continue
        p("| F-%s | %d | %d | %d | %d | %d | %d | %d |" % (f, c["a"], c["b"], c["c"], c["d"], c["e"], c["f"], sum(c.values())))
    small = [f for f, c in fams.items() if sum(c.values()) < 4]
    p("")
    p("Families with fewer than four candidates (%d families, %d rows) are not listed." % (len(small), sum(sum(fams[f].values()) for f in small)))
    p("")
    p("## The biggest groups (surface and harness), ranked")
    p("")
    g = collections.Counter((r["surf"], r["h"]) for r in cand if r["h"] in "abcf")
    p("| # | Surface | Harness | Rows | At 30 |")
    p("|---|---|---|---|---|")
    for k, ((s, h), cnt) in enumerate(g.most_common(15), 1):
        p("| %d | %s | %s | %d | %d |" % (k, s, h, cnt, sum(1 for r in cand if r["surf"] == s and r["h"] == h and r["t"] == 30)))
    p("")
    p("## The factory")
    p("")
    p("* `dist/qemu/row-proofs.list`: one line per proof, `ROW[,ROW] | PROOF | profile | what it proves`; the proof's guest script and expectations are in `dist/qemu/proofs.d/PROOF.proof`.")
    p("* `dist/qemu/row-proofs.py`: boots the image ONCE per profile, runs every proof, writes `results.json` with PASS, FAIL or SKIP per row and the evidence line, and a `NAME.txt` per proof.")
    p("* `dist/features/propose-raise.py RESULTS.json`: proposes the FEATURES.md raise (Test to 70 with a Notes sentence naming the date, the guest and the proof) for rows whose proofs all passed; it prints a diff and applies it only with `--apply`, and only for a results file written by a real row-proofs run; a FAIL never lowers a row and is printed as a draft KNOWN-ISSUES entry.")
    p("* tests of the factory: `python3 -m unittest discover dist/features/tests`.")
    p("")
    p("## Batches")
    p("")
    return "\n".join(w) + "\n", est_lo, est_hi, avg


def main():
    live, cand = build()
    if "--tsv" in sys.argv:
        for r in cand:
            print("\t".join([r["id"], str(r["t"]), r["fam"], r["h"], r["surf"]]))
        return 0
    text, lo, hi, avg = render(live, cand)
    if "--write" in sys.argv:
        path = os.path.join(ROOT, "docs", "development", "TEST-RAISE-PLAN.md")
        old = open(path, encoding="utf-8").read() if os.path.exists(path) else ""
        tail = old.split("## Batches\n", 1)[1] if "## Batches\n" in old else "\n"
        open(path, "w", encoding="utf-8").write(text.rstrip("\n") + "\n" + tail)
        print("wrote", path)
    else:
        print(text)
    return 0


if __name__ == "__main__":
    sys.exit(main())
