#!/usr/bin/env python3
"""Count the rows of docs/development/OWNER-BUGS.md by state and list the ones not yet verified (used by the hourly status update)."""
import re, sys, pathlib
p = pathlib.Path(__file__).resolve().parents[2] / "docs/development/OWNER-BUGS.md"
rows = [l for l in p.read_text().splitlines() if re.match(r"\| \d+ \|", l)]
states = ["reported", "fixing", "fixed", "verified", "parked"]
count = {s: 0 for s in states}
open_rows = []
for l in rows:
    c = [x.strip() for x in l.strip("|").split("|")]
    if len(c) < 9 or c[5] not in count:
        print("bad row:", l[:80]); sys.exit(1)
    count[c[5]] += 1
    if c[5] in ("reported", "fixing", "fixed"):
        open_rows.append(f"#{c[0]} {c[5]}: {c[3][:60]}")
print("Owner bugs: " + ", ".join(f"{s} {n}" for s, n in count.items()) + f" (total {len(rows)})")
for r in open_rows: print("  " + r)
