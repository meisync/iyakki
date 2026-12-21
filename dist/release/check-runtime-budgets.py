#!/usr/bin/env python3
"""Check a runtime measurement against the runtime budgets (F-PERF-02), the sibling of check-budgets.py.

    check-runtime-budgets.py --results results.json [--budgets dist/release/runtime-budgets.json] [--strict] [--suggest]

`results.json` is what dist/qemu/measure-runtime.py writes ({"metrics": {"idle_ram_mib": 410, ...}, "unmeasured": {"id": "why"}}).
Exit 0 when nothing is over budget, 1 when something is, 2 when the arguments or a file are wrong. A budget with no measurement is `unmeasured`
(never `ok`); with --strict it also fails. A budget whose ceiling is null is `no budget` and never fails. --suggest prints, for each measured metric,
a ceiling of the measurement plus a margin (50 percent, at least 1 unit) to paste into the budget file after a review.
"""
import argparse, json, os, sys

DEFAULT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "runtime-budgets.json")


def check(budgets, results):
    rows = []  # (state, id, text)
    metrics = results.get("metrics") or {}
    why = results.get("unmeasured") or {}
    for b in budgets["metrics"]:
        v, mx, unit = metrics.get(b["id"]), b.get("max"), b.get("unit", "")
        if v is None:
            rows.append(("unmeasured", b["id"], "not measured: " + why.get(b["id"], "no value in the results file")))
        elif mx is None:
            rows.append(("no budget", b["id"], f"{v} {unit}"))
        elif v > mx:
            rows.append(("over", b["id"], f"{v} {unit} is over the {mx} budget ({b.get('source', '')})"))
        else:
            rows.append(("ok", b["id"], f"{v} of {mx} {unit}"))
    return rows


def main(argv):
    ap = argparse.ArgumentParser()
    ap.add_argument("--results", required=True)
    ap.add_argument("--budgets", default=DEFAULT)
    ap.add_argument("--strict", action="store_true")
    ap.add_argument("--suggest", action="store_true")
    a = ap.parse_args(argv)
    try:
        budgets = json.load(open(a.budgets))
        results = json.load(open(a.results))
        rows = check(budgets, results)
    except (OSError, ValueError, KeyError) as e:
        print(f"check-runtime-budgets: {e}", file=sys.stderr)
        return 2
    for state, id_, text in rows:
        print(f"{state:<10} {id_:<30} {text}")
    if a.suggest:
        print("\nsuggested (measured, ceiling = measured + 50 percent, at least 1 more):")
        for b in budgets["metrics"]:
            v = (results.get("metrics") or {}).get(b["id"])
            if v is not None:
                print(f'  {b["id"]}: "measured": {v}, "max": {round(max(v * 1.5, v + 1), 2)}')
    bad = [r for r in rows if r[0] == "over" or (a.strict and r[0] == "unmeasured")]
    print(f"{len(rows)} budgets: {sum(r[0] == 'ok' for r in rows)} ok, {sum(r[0] == 'over' for r in rows)} over, {sum(r[0] == 'unmeasured' for r in rows)} unmeasured, {sum(r[0] == 'no budget' for r in rows)} without a ceiling")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
