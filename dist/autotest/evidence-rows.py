#!/usr/bin/env python3
"""evidence-rows.py RESULTS_DIR [--counts]

Reads the results folder of evidence-run.py and prints which CORE and SDK rows of FEATURES.md (Test under 100) could cite which check, and what each
check's result is (pass, could-not-run, fail, no result). --counts prints how many rows fall into each class. Never edits FEATURES.md."""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import evidencerows as R  # noqa: E402


def main(argv):
    pos = [a for a in argv if not a.startswith("--")]
    if len(pos) != 1:
        print(__doc__)
        return 2
    root = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..")
    with open(os.path.join(root, "FEATURES.md")) as f:
        rows = R.parse_rows(f.read())
    if "--counts" in argv:
        for g, c in R.counts(rows).items():
            print(g, dict(sorted(c.items())), "total", sum(c.values()))
        return 0
    print("\n".join(R.report(rows, R.load_results(pos[0]))))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
