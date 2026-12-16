#!/usr/bin/env python3
"""Counts, per crate, what the test framework wants to see less of in test code, and keeps the counts from growing.

  python3 dist/scripts/test-ratchets.py --counts    print `crate category count` lines
  python3 dist/scripts/test-ratchets.py --check     exit 1 when a count is above docs/development/test-ratchet.txt (the gate runs this
                                                    through the test `test_ratchets` of iyakki-core); says so when a count fell
  python3 dist/scripts/test-ratchets.py --write     lower docs/development/test-ratchet.txt to today's counts (refuses to RAISE a number)
  python3 dist/scripts/test-ratchets.py --init      write the file from today's counts whatever it held (the first time only)
  python3 dist/scripts/test-ratchets.py --list CATEGORY [CRATE]   the hits, file:line

Categories (docs/development/TEST-FRAMEWORK.md, "Ratchets"):
  sleep       a `sleep(` call in test code (thread::sleep, a helper named sleep). The cure: iyakki_testkit::sync (Watch, Signal, Counter)
              and TestClock. Counted whether or not a deadline stands near it: the flaky ratchet judges risk, this one counts the habit.
  setvar      `set_var(` / `remove_var(` in test code that is not on a line with `EnvGuard`. The cure: iyakki_testkit::EnvGuard.
  fake        a type named Fake*, Mock* or Stub* DEFINED in test code (struct or enum). The cure: a fixture on the real code
              (iyakki_testkit::fixture); fakes stay only at the true edge (hardware, outside network, speech and model engines).
  tmpdir      `temp_dir()` in test code (a folder of the test's own making under the shared temp folder). The cure: iyakki_testkit::TestRoot.
  leakallow   lines of crates/iyakki-testkit/leak-allow.txt (leaks a test may leave); counted under the crate `iyakki-testkit`.

Test code = whole files named *_tests.rs, *_test.rs, tests.rs, test.rs, testdir.rs, anything under a tests/ or benches/ folder, and in every
other file the part from the first `#[cfg(test)]` that is followed by a `mod`. The crate iyakki-testkit itself is not scanned (it is the
cure, and its own tests show the patterns on purpose). No git is needed: the build hosts' copies have none.
"""
import collections, os, re, sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
TABLE = os.path.join(ROOT, "docs", "development", "test-ratchet.txt")
CATS = ("sleep", "setvar", "fake", "tmpdir", "leakallow")

def is_test_file(rel):
    b = os.path.basename(rel)
    return b.endswith("_tests.rs") or b.endswith("_test.rs") or b in ("tests.rs", "test.rs", "testdir.rs") or "/tests/" in rel or "/benches/" in rel

def test_region(rel, lines):
    if is_test_file(rel):
        return 0
    for i, l in enumerate(lines):
        if l.strip().startswith("#[cfg(test)]") and any(re.match(r"\s*(pub(\([a-z]+\))? )?mod \w+", x) for x in lines[i + 1: i + 3]):
            return i
    return None

SLEEP = re.compile(r"\bsleep\(")
SETVAR = re.compile(r"\b(set_var|remove_var)\(")
FAKE = re.compile(r"^\s*(pub(\([a-z]+\))? )?(struct|enum) ((Fake|Mock|Stub)[A-Za-z0-9_]*)")
TMP = re.compile(r"\btemp_dir\(\)")

def scan(rel, text):
    lines = text.split("\n")
    start = test_region(rel, lines)
    if start is None:
        return []
    hits = []
    for i in range(start, len(lines)):
        l = lines[i]
        s = l.strip()
        if s.startswith("//"):
            continue
        code = l.split("//")[0] if '"' not in l else l
        if SLEEP.search(code) and "fn sleep" not in code:
            hits.append(("sleep", i + 1))
        if SETVAR.search(code) and "EnvGuard" not in l:
            hits.append(("setvar", i + 1))
        if FAKE.match(code):
            hits.append(("fake", i + 1))
        if TMP.search(code):
            hits.append(("tmpdir", i + 1))
    return hits

def collect():
    res = collections.defaultdict(list)
    crates = os.path.join(ROOT, "crates")
    for dirpath, dirnames, filenames in os.walk(crates):
        dirnames[:] = sorted(d for d in dirnames if d not in ("target", ".git", "node_modules"))
        rel_dir = os.path.relpath(dirpath, ROOT).replace(os.sep, "/")
        parts = rel_dir.split("/")
        if len(parts) < 2 or parts[1] == "iyakki-testkit":
            continue
        for fn in sorted(filenames):
            if not fn.endswith(".rs"):
                continue
            rel = rel_dir + "/" + fn
            try:
                text = open(os.path.join(dirpath, fn), errors="replace").read()
            except OSError:
                continue
            for cat, ln in scan(rel, text):
                res[(parts[1], cat)].append(f"{rel}:{ln}")
    allow = os.path.join(crates, "iyakki-testkit", "leak-allow.txt")
    if os.path.exists(allow):
        for n, l in enumerate(open(allow).read().split("\n")):
            if l.strip() and not l.strip().startswith("#"):
                res[("iyakki-testkit", "leakallow")].append(f"crates/iyakki-testkit/leak-allow.txt:{n + 1}")
    return res

def read_table():
    m = {}
    if not os.path.exists(TABLE):
        return m
    for l in open(TABLE).read().split("\n"):
        l = l.strip()
        if not l or l.startswith("#"):
            continue
        c, cat, n = l.split()
        m[(c, cat)] = int(n)
    return m

def write_table(counts):
    tot = collections.Counter()
    for (c, cat), n in counts.items():
        tot[cat] += n
    head = ["# What the test framework wants less of in test code, per crate: `crate category count` (docs/development/TEST-FRAMEWORK.md, \"Ratchets\").",
            "# Generated: python3 dist/scripts/test-ratchets.py --write lowers it after a clean-up; a number never rises (the test `test_ratchets` of iyakki-core",
            "# fails when a crate is above its line). Categories: sleep, setvar, fake, tmpdir, leakallow.",
            "# Totals when written: " + ", ".join(f"{cat} {tot[cat]}" for cat in CATS)]
    body = [f"{c} {cat} {n}" for (c, cat), n in sorted(counts.items()) if n]
    open(TABLE, "w").write("\n".join(head + body) + "\n")

def main():
    res = collect()
    counts = {k: len(v) for k, v in res.items()}
    if "--list" in sys.argv:
        i = sys.argv.index("--list")
        cat = sys.argv[i + 1]
        crate = sys.argv[i + 2] if len(sys.argv) > i + 2 else None
        for (c, k), v in sorted(res.items()):
            if k == cat and (crate is None or crate == c):
                print("\n".join(v))
        return 0
    if "--counts" in sys.argv:
        for (c, cat), n in sorted(counts.items()):
            print(c, cat, n)
        return 0
    table = read_table()
    if "--init" in sys.argv:
        write_table(counts)
        print("wrote", os.path.relpath(TABLE, ROOT))
        return 0
    more = [f"{c} {cat}: {n} now, {table.get((c, cat), 0)} allowed" for (c, cat), n in sorted(counts.items()) if n > table.get((c, cat), 0)]
    fewer = [f"{c} {cat}: {counts.get((c, cat), 0)} now, {a} in the table" for (c, cat), a in sorted(table.items()) if counts.get((c, cat), 0) < a]
    if "--write" in sys.argv:
        if more:
            print("refused: these counts ROSE (a ratchet only shrinks; fix the test code):\n  " + "\n  ".join(more), file=sys.stderr)
            return 1
        write_table(counts)
        print("wrote", os.path.relpath(TABLE, ROOT), f"({len(fewer)} line(s) lowered)")
        return 0
    if "--check" in sys.argv:
        if more:
            print("WHAT: more of a pattern the test framework is removing.\nWHERE:\n  " + "\n  ".join(more) + "\nFIX: use iyakki-testkit (docs/development/TEST-FRAMEWORK.md); list the hits with python3 dist/scripts/test-ratchets.py --list CATEGORY CRATE", file=sys.stderr)
            return 1
        if fewer:
            print("LOWER-THE-TABLE: fewer than the table allows (good). Run python3 dist/scripts/test-ratchets.py --write\n  " + "\n  ".join(fewer), file=sys.stderr)
            return 2
        print("test ratchets: ok (" + ", ".join(f"{cat} {sum(n for (c, k), n in counts.items() if k == cat)}" for cat in CATS) + ")")
        return 0
    print(__doc__)
    return 0

sys.exit(main())
