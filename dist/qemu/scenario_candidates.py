#!/usr/bin/env python3
"""Joins the row ids of the QEMU scenarios (core_scenarios.py, rc4_scenarios.py decorators and scenarios_defs.py screen scenarios) against FEATURES.md and lists the rows whose Test is below 70
(the candidates a passing real run on the image can raise).   scenario_candidates.py [FEATURES.md]   Prints: row, Impl/Test, scenarios."""
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))


def scenario_rows():
    """{scenario id: [row ids]} from the decorators and the screen scenario list."""
    out = {}
    for fn in ("core_scenarios.py", "rc4_scenarios.py", "extra_scenarios.py"):
        p = os.path.join(HERE, fn)
        if not os.path.exists(p):
            continue
        src = open(p).read()
        for m in re.finditer(r'@(?:C\.)?scenario\(\s*"([^"]+)"\s*,\s*\[([^\]]*)\]', src):
            out[m.group(1)] = re.findall(r'"([^"]+)"', m.group(2))
    sys.path.insert(0, HERE)
    import scenarios_defs
    for s in scenarios_defs.SCENARIOS:
        out[s["id"]] = list(s.get("rows", []))
    return out


def feature_rows(path):
    rows = {}
    for ln in open(path):
        c = [x.strip() for x in ln.split("|")]
        if len(c) >= 10 and re.match(r"F-[A-Z0-9]+-\d+[a-z]?$", c[1]):
            m = re.match(r"(\d+)/(\d+)", c[6])
            if m:
                rows[c[1]] = (int(m.group(1)), int(m.group(2)), c[4], c[2][:70])
    return rows


def main(argv):
    feats = feature_rows(argv[1] if len(argv) > 1 else os.path.join(ROOT, "FEATURES.md"))
    by_row = {}
    for sid, rs in scenario_rows().items():
        for r in rs:
            for f in feats:
                if r == f or (r.endswith("*") and f.startswith(r[:-1])):
                    by_row.setdefault(f, []).append(sid)
    for f in sorted(by_row):
        i, t, st, name = feats[f]
        if t < 70 and not st == "deprecated":
            print("%-14s %3d/%-3d %-8s %-70s %s" % (f, i, t, st, name, ",".join(sorted(set(by_row[f])))))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
