#!/usr/bin/env python3
"""Score every counted FEATURES.md row whose Test is below 100, so the cheap, valuable tests are finished first.

  python3 dist/features/test-score.py                     ranked table (markdown) on stdout
  python3 dist/features/test-score.py --tsv out.tsv       all rows as tab-separated values
  python3 dist/features/test-score.py --report out.md     the full report (method, counts, top lists, lanes)
  options: --beta-bar PATH --beta-priorities PATH (the two review notes; missing files are skipped)

Counted rows: not deprecated, not listed in docs/development/parked-rows.txt, Test below 100. Text only, nothing is built or run.

VALUE 1-5 comes from points (higher = more worth proving):
  security   +3 the row names R-n / S-n / H1 (or a finding), +2 an approval card, vault, sign-in/password, encryption, update/signature,
             data loss (delete, format, erase, wipe, install) in the Feature title, +1 the same words only in Notes
  priority   P0 +3, P1 +1
  known issue +2 a BUG entry names the row ('Row:' in KNOWN-ISSUES.md), +1 an UNPROVEN entry does
  beta bar   +3 the row id is named in the beta bar or the beta test priorities note
  core facet +1 the area is a core facet many apps use (CORE, SDK facets, ACCT, VAULT, FILE, NET, SET, SHELL, UPD, BOOT, CHAT, ASSIST)
  first hour +2 a person meets it in the first hour (sign-in, Home, Settings, Files, Chat, Browser, Terminal, Update, Sound, Wi-Fi,
             Bluetooth, touch, install) found by area or by title words
  points <2 -> 1, <4 -> 2, <6 -> 3, <8 -> 4, else 5.
EFFORT 1-5 (1 = easy) is a guess from Notes, Tests and Manual, with a 'basis' column that says how sure:
  1  logic with Manual none, Notes say fakes only / pure logic: a unit or loopback test on a Mac (basis high if said, else med)
  2  Manual none, no hardware word: real files, git or loopback sockets on a Mac
  3  a QEMU scenario (a dist/autotest .scn exists, or Notes name QEMU, a guest, a boot, a screen golden)
  4  a real device or a person (sound heard, screen seen, touch, Bluetooth, a stick, a card clicked), Manual needed
  5  hardware we do not own or an outside service, model, phone, managed cluster, DRM or account
  basis: 'stated' = Notes/Manual name the class in words, 'keyword' = guessed from words, 'default' = nothing said.
PRIORITY = VALUE*2 - EFFORT; ties go to the lower Test, then the id.
"""
import argparse, collections, os, re, subprocess, sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))

CORE_AREAS = {"CORE", "ACCT", "VAULT", "FILE", "NET", "SET", "SHELL", "UPD", "BOOT", "CHAT", "ASSIST", "SDK", "AUTH", "SEC", "DATA", "SIGN"}
FIRST_HOUR_AREAS = {"SET", "FILE", "CHAT", "BROW", "BROX", "UPD", "SND", "NET", "BT", "KBD", "INST", "BOOT", "SHELL", "TERM", "HOME", "LOGIN", "ACCT", "TOUCH", "WIFI", "SETUP"}
FIRST_HOUR_WORDS = re.compile(r"\b(sign[- ]?in|log ?in|password|home screen|settings|files|chat|browser|terminal|update|sound|volume|wi-?fi|bluetooth|touch|trackpad|install)\b", re.I)
SEC_ID = re.compile(r"\b(R-\d+|S-\d+|S\d\b|H1\b)")
SEC_STRONG = re.compile(r"approval card|\bvault\b|sign[- ]?in|password|encrypt|signature|signed|secure boot|data loss|\bdelete|\bformat|\berase|\bwipe|\binstall|\bupdate\b|\bsecurity\b|\bsandbox|\bpermission", re.I)
HW_WORDS = re.compile(r"real (device|machine|screen|computer|hardware)|sound card|speaker|heard|microphone|\bcamera|bluetooth|trackpad|touch ?screen|T2|MacBook|Mac mini|\bHP\b|Lenovo|usb stick|a stick|physical|printer|scanner|by eye|on a person|a person (clicks|taps|hears|sees)|headphone|hdmi|monitor|battery|lid", re.I)
OUTSIDE_WORDS = re.compile(r"\bphone\b|android|iphone|managed (cluster|cloud)|\bEKS\b|\bGKE\b|netflix|prime video|widevine|\bDRM\b|live (service|site|account)|real account|vendor('s)? (service|account|api|cloud|site|server)|openai|anthropic|gemini|claude api|real model|jetson|(?-i:\bWindows (PC|10|11|laptop|machine))|stripe|paypal|nordvpn|domain name|dns provider|app store account|outside (service|review)|third[- ]party service", re.I)
QEMU_WORDS = re.compile(r"\bQEMU\b|autotest|\bguest\b|\.scn\b|golden|screenshot|boots? in|VM\b|scenario", re.I)
NEEDS_REAL = re.compile(r"\b(not|never|nothing)\b[^.]{0,40}\b(tried|run|seen|heard|drawn|checked|proven|exercised)\b[^.]{0,60}\b(hardware|device|a screen|real (screen|machine|computer|touch|trackpad|service|network|wi-?fi|k3s|speaker|headphones?|disk|stick))", re.I)
FAKES_WORDS = re.compile(r"fakes? only|with fakes|fake (runner|installer|core|clock|socket)|pure logic|slot and order logic|logic only|in memory|in-memory", re.I)
REAL_RUN = re.compile(r"(?<!not )(?<!never )\b(ran|run|verified|seen|heard|proven|proved|worked)\b[^.]{0,70}\bon (the |a |an )?(Lenovo|Mac mini|HP|MacBook|Pi 5|KV260|real (device|machine|screen|computer))", re.I)
GAP = re.compile(r"(Not run:[^.]*\.|Manual needed:[^.]*\.|Still open[^.]*\.|Not (drawn|tried|seen|heard)[^.]*\.|Nothing here was tried[^.]*\.|not been (run|tried|seen)[^.]*\.)", re.I)
ROW_ID = re.compile(r"F-[A-Z0-9]+-\d+[a-z]?")


class Row(object):
    def __init__(self, c):
        self.id, self.title, self.phase, self.status, self.pri, self.it, self.manual, self.tests, self.notes = c[:9]
        m = re.match(r"(\d+)/(\d+)", self.it)
        self.impl, self.test = (int(m.group(1)), int(m.group(2))) if m else (0, 0)
        m = re.match(r"F-([A-Z0-9]+)", self.id)
        self.area = m.group(1) if m else "?"
        self.value = self.effort = self.priority = 0
        self.basis = ""
        self.reasons = []
        self.ran_real = False


def split_cells(line):
    return [x.strip().replace("\\|", "|") for x in re.split(r"(?<!\\)\|", line.strip().strip("|"))]


def read_rows(path):
    out = []
    for l in open(path, encoding="utf-8"):
        if not l.startswith("| F-"):
            continue
        c = split_cells(l)
        while len(c) < 9:
            c.append("")
        out.append(Row(c))
    return out


def read_parked(path):
    s = set()
    if os.path.exists(path):
        for l in open(path, encoding="utf-8"):
            l = l.strip()
            if l and not l.startswith("#"):
                s.add(l.split()[0])
    return s


def read_known_issues(path):
    """row id -> best class ('BUG' beats 'UNPROVEN' beats 'LIMIT')."""
    best = {}
    rank = {"BUG": 3, "UNPROVEN": 2, "LIMIT": 1}
    if not os.path.exists(path):
        return best
    for l in open(path, encoding="utf-8"):
        m = re.match(r"\* KI-\d+ \[(BUG|UNPROVEN|LIMIT)\]", l)
        if not m:
            continue
        cls = m.group(1)
        mm = re.search(r"\| Row: (.*)$", l.rstrip())
        for rid in ROW_ID.findall(mm.group(1)) if mm else []:
            if rank[cls] > rank.get(best.get(rid, ""), 0):
                best[rid] = cls
    return best


def read_ids(*paths):
    s = set()
    for p in paths:
        if p and os.path.exists(p):
            s.update(ROW_ID.findall(open(p, encoding="utf-8").read()))
    return s


def value_points(r, ki, bar):
    pts, why = 0, []
    head = r.title
    if SEC_ID.search(head) or SEC_ID.search(r.notes[:400]):
        pts += 3; why.append("security finding")
    elif SEC_STRONG.search(head):
        pts += 2; why.append("security/data words in title")
    elif SEC_STRONG.search(r.notes):
        pts += 1; why.append("security words in notes")
    if r.pri == "P0":
        pts += 3; why.append("P0")
    elif r.pri == "P1":
        pts += 1; why.append("P1")
    c = ki.get(r.id)
    if c == "BUG":
        pts += 2; why.append("open BUG")
    elif c == "UNPROVEN":
        pts += 1; why.append("UNPROVEN")
    if r.id in bar:
        pts += 3; why.append("beta bar")
    if r.area in CORE_AREAS:
        pts += 1; why.append("core area")
    if r.area in FIRST_HOUR_AREAS or FIRST_HOUR_WORDS.search(head):
        pts += 2; why.append("first hour")
    return pts, why


def value_from_points(p):
    return 1 if p < 2 else 2 if p < 4 else 3 if p < 6 else 4 if p < 8 else 5


def effort_of(r, has_scn=False):
    """(effort, basis)."""
    text = r.title + " " + r.notes + " " + r.manual
    outside = OUTSIDE_WORDS.search(text)
    hw = HW_WORDS.search(text)
    needed = r.manual.startswith("needed") or r.manual.startswith("failed")
    qemu = has_scn or QEMU_WORDS.search(r.notes)
    if outside and needed:
        return 5, "keyword"
    if needed and hw:
        return 4, "stated" if re.search(r"Manual needed", r.notes) else "keyword"
    if needed and qemu:
        return 3, "keyword"
    if needed:
        return 4, "default"
    if NEEDS_REAL.search(r.notes):
        return 4, "stated"
    if has_scn:
        return 3, "stated"
    if qemu and not FAKES_WORDS.search(r.notes):
        return 3, "keyword"
    if FAKES_WORDS.search(r.notes) and not hw:
        return 1, "stated"
    if hw:
        return 2, "keyword"
    return 2, "default"


def never_reach_100(r):
    """Reason string if the row cannot reach 100 without hardware or services we lack, else ''."""
    text = r.title + " " + r.notes + " " + r.manual
    m = OUTSIDE_WORDS.search(text)
    if m and (r.manual.startswith("needed") or "not owned" in text or "no such" in text):
        return "outside service or device: " + m.group(0).lower()
    if re.search(r"do not own|not owned|we have no (such )?(hardware|device|machine)|no such (hardware|device)|needs (a )?(second|another) (machine|computer|device)", text, re.I):
        return "hardware we do not own"
    if re.search(r"KI-\d+", r.notes) and re.search(r"cannot (be )?(proven|tested)|unreachable", text, re.I):
        return "a named issue says it cannot be proven here"
    return ""


def score_all(rows, ki, bar, scn_ids):
    for r in rows:
        pts, r.reasons = value_points(r, ki, bar)
        r.value = value_from_points(pts)
        r.effort, r.basis = effort_of(r, r.id in scn_ids)
        r.priority = r.value * 2 - r.effort
        r.ran_real = bool(REAL_RUN.search(r.notes)) and not r.manual.startswith("needed")
    return rows


def rank_key(r):
    return (-r.priority, r.test, r.id)


def gap_sentence(r):
    m = GAP.search(r.notes)
    if m:
        return re.sub(r"\s+", " ", m.group(0))[:220]
    return ""


def first_clause(r, n=150):
    t = re.sub(r"`", "", r.title)
    t = re.split(r"[:;]\s", t)[0] if len(t) > n else t
    return t[:n].rstrip()


def test_home(r):
    """Crate and file the next test would go in, from the first test the row already names."""
    for t in re.findall(r"`([^`]+)`", r.tests):
        m = re.match(r"(iyakki-[a-z0-9-]+)::([a-z0-9_]+)(::|$)", t)
        if m:
            return "crates/%s/tests/%s.rs (or src/%s.rs tests)" % (m.group(1), m.group(2), m.group(2))
    if "script:" in r.tests or ".scn" in r.tests:
        return "dist/autotest scenario"
    return "crates/<owner crate of area %s>/tests/ (row names no test yet)" % r.area


def by_hand(r):
    text = r.title + " " + r.notes + " " + r.manual
    a = []
    if re.search(r"sound|audio|speaker|volume|heard|microphone|radio", text, re.I): a.append("listen")
    if re.search(r"screen|drawn|card|page|golden|colour|font", text, re.I): a.append("look at the screen")
    if re.search(r"touch|trackpad|click|tap|keyboard|press", text, re.I): a.append("touch/click/type")
    if re.search(r"usb|stick|disk|plug|cable|install", text, re.I): a.append("plug in or write a stick")
    if re.search(r"bluetooth|wi-?fi|network|hotspot", text, re.I): a.append("pair or join a network")
    return ", ".join(a) or "read the result and mark Manual passed"


def recipe_of(r, scn_ids, hw_ids, qemu_ids):
    out = []
    if r.id in scn_ids: out.append("dist/autotest/scenarios/%s.scn (exists)" % r.id)
    if r.id in hw_ids: out.append("dist/hwtest recipe (names the row)")
    if r.id in qemu_ids: out.append("dist/qemu scenario (names the row)")
    if out: return "; ".join(out)
    if HW_WORDS.search(r.title + r.notes) or r.manual.startswith("needed"):
        return "new dist/hwtest recipe (page read) + a person for the rest"
    return "new dist/qemu or dist/autotest .scn"


def grep_ids(paths):
    s = set()
    for p in paths:
        try: s.update(ROW_ID.findall(open(p, encoding="utf-8", errors="replace").read()))
        except OSError: pass
    return s


def lanes(rows, n=4):
    """Assign areas (SDK split by number) to n lanes, balancing the count of rows worth doing (value>=3)."""
    w = collections.Counter()
    key = {}
    for r in rows:
        k = r.area
        if r.area == "SDK":
            m = re.search(r"-(\d+)", r.id)
            k = "SDK-%s" % (["0-3999", "4000-6999", "7000+"][0 if not m or int(m.group(1)) < 4000 else 1 if int(m.group(1)) < 7000 else 2])
        key[r.id] = k
        w[k] += 1 + (r.value >= 3)
    bins = [[0, []] for _ in range(n)]
    for k, wt in w.most_common():
        b = min(bins, key=lambda x: x[0]); b[0] += wt; b[1].append(k)
    return bins, key


def md_table(rows, cols):
    o = ["| " + " | ".join(cols) + " |", "|" + "---|" * len(cols)]
    for r in rows:
        o.append("| " + " | ".join(str(v).replace("|", "/") for v in cols_of(r, cols)) + " |")
    return "\n".join(o)


def cols_of(r, cols):
    d = {"id": r.id, "area": r.area, "Impl": r.impl, "Test": r.test, "Manual": r.manual.split(" ")[0] if r.manual else "",
         "VALUE": r.value, "EFFORT": r.effort, "PRIORITY": r.priority, "basis": r.basis}
    return [d[c] for c in cols]


COLS = ["id", "area", "Impl", "Test", "Manual", "VALUE", "EFFORT", "PRIORITY", "basis"]


def load(root, beta_bar, beta_prio):
    rows = read_rows(os.path.join(root, "FEATURES.md"))
    parked = read_parked(os.path.join(root, "docs/development/parked-rows.txt"))
    ki = read_known_issues(os.path.join(root, "KNOWN-ISSUES.md"))
    bar = read_ids(beta_bar, beta_prio)
    all_n = len(rows)
    counted = [r for r in rows if r.status != "deprecated" and r.id not in parked and r.test < 100]
    scn = set(os.path.basename(p)[:-4] for p in __import__("glob").glob(os.path.join(root, "dist/autotest/scenarios/*.scn")))
    score_all(counted, ki, bar, scn)
    meta = {"all": all_n, "parked": len(parked), "deprecated": sum(1 for r in rows if r.status == "deprecated"), "ki": ki, "bar": bar, "scn": scn}
    return counted, meta


def report(root, rows, meta):
    import glob
    hw_ids = grep_ids(glob.glob(os.path.join(root, "dist/hwtest/recipes*.py")))
    qemu_ids = grep_ids(glob.glob(os.path.join(root, "dist/qemu/*scenarios*.py")))
    todo = [r for r in rows if not r.ran_real]
    done_real = [r for r in rows if r.ran_real]
    o = []
    A = o.append
    A("# Test score, 2026-12-10\n")
    A("Generated by `python3 dist/features/test-score.py --report` from FEATURES.md, KNOWN-ISSUES.md, docs/development/parked-rows.txt and the two beta notes. Text only; nothing built or run.\n")
    A("## (a) Method\n")
    A("1. Rows counted: not deprecated, not in parked-rows.txt, Test below 100 (%d of %d rows; %d parked, %d deprecated)." % (len(rows), meta["all"], meta["parked"], meta["deprecated"]))
    A("2. VALUE 1-5 from points: security finding or security/data words, P0/P1, an open BUG or UNPROVEN known issue naming the row, the beta bar notes, core area, first-hour area.")
    A("3. EFFORT 1-5 guessed from Notes, Tests and Manual: 1-2 Mac with fakes, real files, git or loopback; 3 QEMU scenario; 4 real device or a person; 5 hardware or service we lack.")
    A("4. The `basis` column says how sure the effort guess is: stated (the Notes name the class), keyword (guessed from words), default (nothing said).")
    A("5. PRIORITY = VALUE*2 - EFFORT; ties go to the lower Test, then the id. Highest first.")
    A("6. Rows whose Notes already record a real run on a named machine and whose Manual is not 'needed' are not listed as todo (%d rows); they are counted below." % len(done_real))
    A("7. The effort guess is a heuristic over free text: treat 'default' basis rows as a first sort, not a promise. Re-check before a lane starts.")
    A("8. Full table of every row: `python3 dist/features/test-score.py --tsv scores.tsv`.")
    A("9. The unit test is `dist/features/tests/test_test_score.py`.")
    A("10. Honest numbers: a score never changes a Test value; only a real run recorded in the row does.\n")
    A("## (b) Counts\n")
    ec = collections.Counter(r.effort for r in todo)
    A("Todo rows (no recorded real run): %d. Rows with a recorded real run but Test below 100: %d.\n" % (len(todo), len(done_real)))
    A("By effort class: " + ", ".join("%d = %d" % (k, ec[k]) for k in sorted(ec)) + ".\n")
    vc = collections.Counter(r.value for r in todo)
    A("By value: " + ", ".join("%d = %d" % (k, vc[k]) for k in sorted(vc)) + ".\n")
    bc = collections.Counter(r.basis for r in todo)
    A("By basis: " + ", ".join("%s = %d" % (k, v) for k, v in sorted(bc.items())) + ".\n")
    by = collections.defaultdict(collections.Counter)
    for r in todo: by[r.area][r.effort] += 1
    A("Per area (rows by effort 1/2/3/4/5; areas with fewer than 8 rows are summed in 'other'):\n")
    A("| area | total | 1 | 2 | 3 | 4 | 5 |\n|---|---|---|---|---|---|---|")
    other = collections.Counter()
    for a, c in sorted(by.items(), key=lambda kv: -sum(kv[1].values())):
        if sum(c.values()) < 8:
            other.update(c); continue
        A("| %s | %d | %s |" % (a, sum(c.values()), " | ".join(str(c[k]) for k in range(1, 6))))
    A("| other (%d areas) | %d | %s |\n" % (sum(1 for c in by.values() if sum(c.values()) < 8), sum(other.values()), " | ".join(str(other[k]) for k in range(1, 6))))
    low = sorted([r for r in todo if r.effort <= 2], key=rank_key)[:40]
    A("## (c) Top 40 low-hanging (effort 1-2, highest value)\n")
    A("| # | id | V/E | Test | Test to write (one sentence) | Goes in | basis |\n|---|---|---|---|---|---|---|")
    for i, r in enumerate(low, 1):
        g = gap_sentence(r)
        A("| %d | %s | %d/%d | %d | Prove on a Mac with real files, git or loopback: %s%s | %s | %s |" % (
            i, r.id, r.value, r.effort, r.test, first_clause(r).replace("|", "/"), (" (gap: %s)" % g.replace("|", "/")) if g else "", test_home(r), r.basis))
    high = sorted([r for r in todo if r.effort in (3, 4)], key=rank_key)[:40]
    A("\n## (d) Top 40 high-value needing effort 3-4 (QEMU or device)\n")
    A("| # | id | V/E | Test | Scenario or recipe | By hand | What |\n|---|---|---|---|---|---|---|")
    for i, r in enumerate(high, 1):
        A("| %d | %s | %d/%d | %d | %s | %s | %s |" % (i, r.id, r.value, r.effort, r.test, recipe_of(r, meta["scn"], hw_ids, qemu_ids), by_hand(r) if r.effort == 4 else "nothing (scenario reads the result)", first_clause(r, 110).replace("|", "/")))
    never = [(r, never_reach_100(r)) for r in todo if r.effort == 5 or never_reach_100(r)]
    never = [(r, w) for r, w in never if w]
    A("\n## (e) Rows that cannot reach 100 without hardware or services we lack\n")
    A("%d rows match the words (outside service, phone, DRM, managed cluster, vendor account, named model, unowned device) and need a person or a service. Mark each honest in its Notes ('Test stays below 100: needs X') rather than chase it. Count by reason, then the first 40 by value:\n" % len(never))
    rc = collections.Counter(w.split(": ")[-1] if ": " in w else w for _, w in never)
    A(", ".join("%s = %d" % kv for kv in rc.most_common(15)) + ".\n")
    A("| id | V | Test | reason |\n|---|---|---|---|")
    for r, w in sorted(never, key=lambda x: (-x[0].value, x[0].id))[:40]:
        A("| %s | %d | %d | %s |" % (r.id, r.value, r.test, w))
    A("\n## (f) Four lanes by area (a lane edits only its own rows, so FEATURES.md merges stay clean)\n")
    bins, key = lanes(todo)
    for i, (wt, ks) in enumerate(sorted(bins, key=lambda b: -b[0]), 1):
        n = sum(1 for r in todo if key[r.id] in ks)
        lo = sum(1 for r in todo if key[r.id] in ks and r.effort <= 2)
        hv = sum(1 for r in todo if key[r.id] in ks and r.effort in (3, 4) and r.value >= 4)
        A("- Lane %d: %d todo rows (%d effort 1-2, %d value 4+ at effort 3-4): %s" % (i, n, lo, hv, ", ".join(sorted(ks))))
    A("\nRules: one lane = one set of areas = one branch; ids of an area are adjacent in FEATURES.md, so two lanes never touch the same block. SDK is split by id number range. A row whose id area is not listed goes to the lane with the fewest rows.")
    return "\n".join(o) + "\n"


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--root", default=ROOT)
    ap.add_argument("--tsv")
    ap.add_argument("--report")
    ap.add_argument("--top", type=int, default=60)
    ap.add_argument("--beta-bar", default=os.path.expanduser("~/iyakki-work/beta-bar-2026-12-10.md"))
    ap.add_argument("--beta-priorities", default=os.path.expanduser("~/iyakki-work/beta-test-priorities-2026-12-10.md"))
    a = ap.parse_args()
    rows, meta = load(a.root, a.beta_bar, a.beta_priorities)
    rows.sort(key=rank_key)
    if a.tsv:
        with open(a.tsv, "w", encoding="utf-8") as f:
            f.write("\t".join(COLS + ["ran_real", "reasons"]) + "\n")
            for r in rows:
                f.write("\t".join(str(v) for v in cols_of(r, COLS) + [int(r.ran_real), ";".join(r.reasons)]) + "\n")
    if a.report:
        with open(os.path.expanduser(a.report), "w", encoding="utf-8") as f:
            f.write(report(a.root, rows, meta))
    if not a.tsv and not a.report:
        print(md_table(rows[: a.top], COLS))
    return 0


if __name__ == "__main__":
    sys.exit(main())
