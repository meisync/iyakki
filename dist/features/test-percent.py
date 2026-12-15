#!/usr/bin/env python3
"""The numbers to report after a batch of tests: the matrix averages (what the progress page shows) and the unit-test count.

  python3 dist/features/test-percent.py

Impl and Test averages are over the rows that are not deprecated (same rule as dist/site/build-site.py). The unit-test count is the number of
`#[test]` attributes in the Rust sources of the repository: it grows with every batch, but the Test column only moves when a row's Tests cell or
a real run changes (see docs/development/TEST-PENDING-MAP.md), so both numbers are printed.
"""
import collections, os, re, subprocess
root = subprocess.check_output(["git", "rev-parse", "--show-toplevel"], text=True).strip()
rows = []
for l in open(os.path.join(root, "FEATURES.md")):
    if not l.startswith("| F-"): continue
    c = [x.strip() for x in l.strip().strip("|").split("|")]
    if len(c) < 9 or c[3] == "deprecated": continue
    m = re.match(r"(\d+)/(\d+)", c[5])
    if m: rows.append((int(m.group(1)), int(m.group(2))))
n = len(rows)
dist = collections.Counter(t for _, t in rows)
out = subprocess.run(["git", "grep", "-c", r"#\[test\]", "--", "*.rs"], cwd=root, capture_output=True, text=True).stdout
tests = sum(int(x.rsplit(":", 1)[1]) for x in out.splitlines() if ":" in x)
print("rows %d | Impl %.1f%% | Test %.1f%% | at 0/30/50/70/100: %s | unit tests (#[test]): %d" % (
    n, sum(i for i, _ in rows) / n, sum(t for _, t in rows) / n, "/".join(str(dist[k]) for k in (0, 30, 50, 70, 100)), tests))

# the second number: coverage by module (a different thing from the proof-level Test % above)
try:
    r = subprocess.run(["python3", os.path.join(root, "dist/features/untested-modules.py")], cwd=root, capture_output=True, text=True, timeout=300).stdout.strip().splitlines()
    if r: print("modules of 100+ lines without tests: " + r[-1].split(" ", 1)[1])
except Exception as e:
    print("untested-modules: not available (%s)" % e)
