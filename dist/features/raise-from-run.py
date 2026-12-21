#!/usr/bin/env python3
"""Raise Test in FEATURES.md from the result file of a scenario run (dist/devtest/run-rows.py writes it).

  python3 dist/features/raise-from-run.py RESULT.json [--dry-run] [--features FEATURES.md] [--map dist/devtest/row-map.json] [--root DIR] [--no-migrate]

RESULT.json: {"schema": 1, "machine", "target": "real"|"qemu", "image", "date", "finished" (ISO time), "capabilities": [...],
              "runs": [{"scenario": "dist/devtest/steps/X.json", "status": "PASS"|"FAIL", "rows": [optional]}]}
For each PASS run whose scenario is in the map (dist/devtest/row-map.json), each mapped row goes to min(allowed Test of the map, what the target
allows: real 100, qemu 100; hardware rows are skipped on qemu by the capability check) when that is higher than now. The row's Notes get `Ran DATE on MACHINE (IMAGE): scenario FILE.`, the Tests cell cites
`script:FILE` if it is not there, nothing else changes; then migrate-impl-test.py runs.
It REFUSES (exit 2, nothing written) when: the target is not real or qemu (a fake or in-memory target proves nothing); a row would rise by more
than 30 points; the run finished before the last commit that edited the row; the map names a row that is not in FEATURES.md or a scenario file
that does not exist; the run lists a row the map does not give that scenario; a row would become `done` (100/100, Manual none: finish it by hand).
It never raises on FAIL, never for a scenario that is not in the map, never when the machine lacks a capability the map needs (all printed, exit 0).
"""
import argparse
import datetime
import difflib
import json
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))
sys.path.insert(0, os.path.join(ROOT, "dist", "devtest"))
import rowmap  # noqa: E402

MAX_STEP = 30
# owner 2026-12-16: a QEMU run of the gate image (real boot, core, UI program and apps; the dev client drives the real screen) counts as a real
# test for SDK and app-level rows. A row that needs a hardware part is still skipped on QEMU because a QEMU run lists no hardware capability.
TARGET_CAP = {"real": 100, "qemu": 100}
LEVELS = (0, 30, 50, 70, 100)


class Refuse(Exception):
    pass


def clean(s):
    """A value for a table cell: no line break, no `|`."""
    return re.sub(r"\s+", " ", str(s).replace("|", "/")).strip()


def parse_time(s):
    try:
        t = datetime.datetime.fromisoformat(str(s).replace("Z", "+00:00"))
    except ValueError:
        raise Refuse("the run has no readable `finished` time (%r)" % (s,))
    return t if t.tzinfo else t.astimezone()


def row_edit_time(root, rid):
    """When the last commit that touched the row's line was made (aware datetime), or None when git cannot say."""
    try:
        r = subprocess.run(["git", "log", "-1", "--format=%cI", "-G^[|] %s [|]" % re.escape(rid), "--", "FEATURES.md"], cwd=root, capture_output=True, text=True, timeout=60)
    except (OSError, subprocess.TimeoutExpired):
        return None
    out = r.stdout.strip()
    if r.returncode != 0 or not out:
        return None
    return parse_time(out)


def plan(result, data, features_text, root, edit_time=row_edit_time):
    """Returns (changes, messages). changes = {rid: (new Test, scenario)}. Raises Refuse with every reason."""
    refusals, messages = [], []
    rows = rowmap.features_rows(features_text)
    for p in rowmap.shape_problems(data):
        refusals.append("the map: " + p)
    if refusals:
        raise Refuse("\n".join(refusals))
    target = str(result.get("target", "")).strip().lower()
    machine, image = clean(result.get("machine", "")), clean(result.get("image", ""))
    if target not in TARGET_CAP:
        refusals.append("target %r: only `real` and `qemu` runs can raise a number (a fake or in-memory target proves nothing)" % target)
    if not machine or not image:
        refusals.append("the run names no machine or no image")
    caps = set(result.get("capabilities") or [])
    changes = {}
    try:
        finished = parse_time(result.get("finished"))
    except Refuse as e:
        refusals.append(str(e))
        finished = None
    for run in result.get("runs") or []:
        scn = run.get("scenario", "")
        status = str(run.get("status", "")).upper()
        entry = data["entries"].get(scn)
        if entry is not None:
            for rid in entry["rows"]:
                if rid not in rows:
                    refusals.append("the map names %s for %s but FEATURES.md has no such row" % (rid, scn))
            if not os.path.isfile(os.path.join(root, scn)):
                refusals.append("%s: the scenario file does not exist" % scn)
            extra = [r for r in run.get("rows") or [] if r not in entry["rows"]]
            if extra:
                refusals.append("%s: the run lists rows the map does not give this scenario: %s" % (scn, ", ".join(extra)))
        if status != "PASS":
            messages.append("skip %s: the run is %s (a failed run raises nothing)" % (scn, status or "without a status"))
            continue
        if entry is None:
            messages.append("skip %s: not in the map (no row is claimed for it)" % scn)
            continue
        missing = [n for n in entry.get("needs", []) if n not in caps]
        if missing:
            messages.append("skip %s: the machine lacks %s" % (scn, ", ".join(missing)))
            continue
        for rid, allowed in entry["rows"].items():
            if rid not in rows:
                continue
            cells = rows[rid][1]
            m = re.match(r"^(\d+)/(\d+)$", cells[5])
            if not m or int(m.group(2)) not in LEVELS:
                refusals.append("%s: Impl/Test cell %r is not readable" % (rid, cells[5]))
                continue
            old = int(m.group(2))
            new = min(allowed, TARGET_CAP.get(target, 0))
            if new <= old:
                messages.append("keep %s: Test %d already at or above %d" % (rid, old, new))
                continue
            if new - old > MAX_STEP:
                refusals.append("%s: Test %d -> %d is %d points, more than %d from one run" % (rid, old, new, new - old, MAX_STEP))
                continue
            if finished is not None:
                et = edit_time(root, rid)
                if et is not None and finished < et:
                    refusals.append("%s: the run (%s) is older than the last edit of the row (%s)" % (rid, finished.isoformat(), et.isoformat()))
                    continue
            if new == 100 and int(m.group(1)) == 100 and cells[6] in ("none", ""):
                refusals.append("%s: Test 100 with Impl 100 and Manual none makes the row `done`: finish it by hand (status, Manual, partial-ceiling)" % rid)
                continue
            if rid in changes and changes[rid][0] >= new:
                continue
            changes[rid] = (new, scn)
    if refusals:
        raise Refuse("\n".join(refusals))
    return changes, messages


def apply(features_text, changes, result):
    machine, image = clean(result.get("machine", "")), clean(result.get("image", ""))
    date = clean(result.get("date") or str(result.get("finished", ""))[:10])
    lines = features_text.split("\n")
    rows = rowmap.features_rows(features_text)
    for rid, (new, scn) in changes.items():
        i, cells = rows[rid]
        old_line = lines[i]
        cells = list(cells)
        impl = cells[5].split("/")[0]
        cells[5] = "%s/%d" % (impl, new)
        cite = "script:" + scn
        if cite not in [t.strip() for t in cells[7].split("<br>")]:
            cells[7] = (cells[7] + "<br>" if cells[7] not in ("", "—") else "") + cite
        note = "Ran %s on %s (%s): scenario %s." % (date, machine, image, scn)
        base = cells[8].rstrip()
        cells[8] = (base + ("" if base.endswith((".", ";", "!", "?")) or not base else ".") + " " + note) if base else note
        lines[i] = "| " + " | ".join(cells) + " |"
        if old_line.strip() == lines[i].strip():
            lines[i] = old_line
    return "\n".join(lines)


def run_migrate(path):
    return subprocess.run([sys.executable, os.path.join(HERE, "migrate-impl-test.py"), path]).returncode


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("result")
    ap.add_argument("--features", default=os.path.join(ROOT, "FEATURES.md"))
    ap.add_argument("--map", default=rowmap.MAP_PATH)
    ap.add_argument("--root", default=ROOT, help="the repository root (scenario files, git history)")
    ap.add_argument("--dry-run", action="store_true", help="print the diff, write nothing")
    ap.add_argument("--no-migrate", action="store_true", help="do not call migrate-impl-test.py (tests)")
    a = ap.parse_args(argv)
    try:
        result = json.load(open(a.result, encoding="utf-8"))
        data = rowmap.load_map(a.map)
        text = open(a.features, encoding="utf-8").read()
    except (OSError, ValueError, rowmap.MapError) as e:
        print("refused: %s" % e, file=sys.stderr)
        return 2
    try:
        changes, messages = plan(result, data, text, a.root)
    except Refuse as e:
        print("REFUSED, nothing written:\n%s" % e, file=sys.stderr)
        return 2
    for m in messages:
        print(m)
    new_text = apply(text, changes, result)
    if not changes:
        print("no row raised")
        return 0
    if a.dry_run:
        sys.stdout.writelines(difflib.unified_diff(text.splitlines(True), new_text.splitlines(True), "FEATURES.md", "FEATURES.md (after)", n=0))
        print("dry run: %d row(s) would be raised, nothing written" % len(changes))
        return 0
    open(a.features, "w", encoding="utf-8").write(new_text)
    for rid, (new, scn) in sorted(changes.items()):
        print("raised %s to Test %d (%s)" % (rid, new, scn))
    if not a.no_migrate:
        code = run_migrate(a.features)
        if code != 0:
            print("migrate-impl-test.py exited %d" % code, file=sys.stderr)
            return code
    return 0


if __name__ == "__main__":
    sys.exit(main())
