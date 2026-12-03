#!/usr/bin/env python3
"""Propose the FEATURES.md Test raise for the rows a REAL row-proofs run proved (dist/qemu/row-proofs.py), and apply it only when told to.

    python3 dist/features/propose-raise.py RESULTS.json            # print what would change (a dry run)
    python3 dist/features/propose-raise.py RESULTS.json --apply    # write FEATURES.md (then run migrate-impl-test.py and the feature_matrix test)

Rules (skill iyakki-feature-rows; nothing is relabelled):
  * the result file must come from a real guest run: kind row-proofs, host false, a guest identity, a date. A `--host` development run is refused;
  * only rows whose proofs ALL passed are raised; a row with Impl under 70, a row already at 70 or more and a row not in FEATURES.md are listed and left alone;
  * the raise is to Test 70 (a real run in part): the Notes get one sentence with the date, the proof and the evidence line and say that the rest of the row was not run;
    the Tests cell gets `script:dist/qemu/row-proofs.py` and `script:dist/qemu/proofs.d/NAME.proof`;
  * a FAIL never lowers a row: it is printed as a draft KNOWN-ISSUES entry for a person to file.
"""
import json, os, re, sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))


def load_results(path):
    with open(path, encoding="utf-8") as fh:
        d = json.load(fh)
    why = []
    if d.get("kind") != "row-proofs":
        why.append("not a row-proofs result file")
    if d.get("host"):
        why.append("this is a --host development run (nothing booted): not accepted for a raise")
    if not d.get("guest") or d.get("guest") == {"host": True}:
        why.append("no guest identity (a real run records the guest's kernel and release)")
    if not d.get("date"):
        why.append("no date")
    return d, why


def split_row(line):
    cells = [c for c in line.rstrip("\n").split("|")]
    # leading and trailing empty cells from the outer pipes
    return cells


def raise_line(line, row, date, guest_note):
    """The FEATURES.md line with Test 70 and the Notes and Tests extended; None when the row cannot be raised (reason returned second)."""
    cells = split_row(line)
    if len(cells) < 11:
        return None, "not a nine column row"
    impl_test = cells[6].strip()
    m = re.match(r"(\d+)/(\d+)$", impl_test)
    if not m:
        return None, "no Impl/Test value"
    impl, test = int(m.group(1)), int(m.group(2))
    if test >= 70:
        return None, "already at Test %d" % test
    if impl < 70:
        return None, "Impl %d is under 70" % impl
    names = row["proofs"]
    tests = cells[8].strip()
    add = ["script:dist/qemu/row-proofs.py"] + ["script:dist/qemu/proofs.d/%s.proof" % n for n in names]
    have = [t for t in tests.split("<br>") if t] if tests and tests != "none" else []
    for a in add:
        item = "`%s`" % a
        if item not in have:
            have.append(item)
    cells[8] = " " + "<br>".join(have) + " "
    ev = re.sub(r"/home/\S+", "<home>", row["evidence"].replace("|", "/").replace("\n", " "))       # no home paths in the matrix
    ev = re.sub(r"\s+", " ", ev)
    sentence = "Test %d to 70 %s (row proof %s of dist/qemu/row-proofs.list, %s, run for real); it saw: %s. Only what the proof shows was run; the rest of the row was not." % (
        test, date, ", ".join(names), guest_note, ev[:420].rstrip(". "))
    notes = cells[9].strip()
    cells[9] = " " + (notes + " " if notes else "") + sentence + " "
    cells[6] = " %d/70 " % impl
    return "|".join(cells) + "\n", None


def main(argv):
    if not argv or argv[0].startswith("-"):
        print(__doc__); return 2
    files = [a for a in argv if not a.startswith("--")]
    apply = "--apply" in argv
    loaded = []
    for f in files:
        r, why = load_results(f)
        if why:
            print("REFUSED %s: %s" % (f, "; ".join(why))); return 2
        loaded.append(r)
    # Several result files (two different boots): a row is raised only when it passed in EVERY one; the last file gives the evidence.
    res = loaded[-1]
    for r in loaded[:-1]:
        for rid, row in res["rows"].items():
            before = r["rows"].get(rid)
            if before is None or before["status"] != "PASS":
                if row["status"] == "PASS":
                    row = dict(row, status="SKIP", evidence="did not pass in the earlier run %s: %s" % (r["date"], (before or {}).get("evidence", "not run")[:150]))
                    res["rows"][rid] = row
    if len(loaded) > 1:
        res = dict(res, date=res["date"], runs=len(loaded))
    date = res["date"].split()[0]
    g = res.get("guest", {})
    first = next(iter(g.values()), [""])
    kernel = next((l for l in first if re.match(r"^\d+\.\d+", l)), "?")
    guest_note = "%s of the image built from commit %s, kernel %s%s" % ("%d QEMU boots" % len(loaded) if len(loaded) > 1 else "one QEMU boot", (res.get("image_commit") or "unknown")[:9], kernel, ", the proof passed in each boot" if len(loaded) > 1 else "")
    path = os.path.join(ROOT, "FEATURES.md")
    lines = open(path, encoding="utf-8").read().splitlines(keepends=True)
    index = {}
    for i, l in enumerate(lines):
        m = re.match(r"\| (F-[A-Z0-9]+-\d+[a-z]?) \|", l)
        if m:
            index[m.group(1)] = i
    raised, left, failed = [], [], []
    for rid, row in sorted(res["rows"].items()):
        if row["status"] == "FAIL":
            failed.append((rid, row)); continue
        if row["status"] != "PASS":
            left.append((rid, "status %s" % row["status"])); continue
        if rid not in index:
            left.append((rid, "not in FEATURES.md")); continue
        new, reason = raise_line(lines[index[rid]], row, date, guest_note)
        if new is None:
            left.append((rid, reason)); continue
        raised.append(rid)
        if apply:
            lines[index[rid]] = new
    print("%s: %d rows to raise to Test 70, %d left alone, %d failed" % ("APPLIED" if apply else "PROPOSED (dry run, --apply writes)", len(raised), len(left), len(failed)))
    for rid in raised:
        print("  RAISE %s  <- %s" % (rid, ", ".join(res["rows"][rid]["proofs"])))
    for rid, why_ in left:
        print("  left  %s: %s" % (rid, why_))
    for rid, row in failed:
        print("  FAIL  %s: draft KNOWN-ISSUES entry: `%s` failed in the row-proofs run of %s (%s); the row keeps its Test; evidence: %s" % (rid, ", ".join(row["proofs"]), date, guest_note, row["evidence"][:300]))
    if apply and raised:
        open(path, "w", encoding="utf-8").write("".join(lines))
        print("written; now run: python3 dist/features/migrate-impl-test.py  and  cargo test -p iyakki-core --test feature_matrix")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
