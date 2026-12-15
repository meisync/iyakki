#!/usr/bin/env python3
"""The slow/hanging-test bucket of the gate (F-REL-slow-bucket; docs/development/SLOW-TESTS.md).

dist/release/slow-tests.txt lists tests that run very long or hang, one per line:   package::test_path | reason | YYYY-MM-DD
The normal core/apps layers skip them (`cargo test ... -- --exact --skip NAME`), dist/release/slow-layer.sh runs them afterwards one by one with a
hard timeout, and `report` turns the result into the RESULT.txt lines. A timeout is `hung`, never `failed`.

  slow_tests.py check [FILE]                    parse the file (exit 1 with the line number on a bad line)
  slow_tests.py skip-args LAYER [FILE]          the cargo test arguments after `--` for the layer (core|apps), one per line; nothing when none apply
  slow_tests.py entries [--layer LAYER] [FILE]  `package<TAB>test` per line (the slow layer reads this)
  slow_tests.py report RESULT_TSV [--blocks]    notes/failures for release-green.sh as `NOTE text` / `FAIL text` / `COUNTS ok=.. failed=..` lines
"""
import collections, os, re, subprocess, sys

HERE = os.path.dirname(os.path.abspath(__file__))
DEFAULT_FILE = os.path.join(HERE, "slow-tests.txt")
Entry = collections.namedtuple("Entry", "package test reason date")
Result = collections.namedtuple("Result", "status name seconds")
Report = collections.namedtuple("Report", "counts fails notes")


def parse_entries(text):
    out, seen = [], set()
    for no, raw in enumerate(text.splitlines(), 1):
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        parts = [p.strip() for p in line.split(" | ")]
        if len(parts) != 3:
            raise ValueError(f"line {no}: need `package::test | reason | YYYY-MM-DD`: {raw}")
        name, reason, date = parts
        if "::" not in name or name.startswith("::") or name.endswith("::"):
            raise ValueError(f"line {no}: the name must be package::test_path: {raw}")
        if not reason:
            raise ValueError(f"line {no}: a reason is required: {raw}")
        if not re.fullmatch(r"\d{4}-\d{2}-\d{2}", date):
            raise ValueError(f"line {no}: the date must be YYYY-MM-DD: {raw}")
        pkg, test = name.split("::", 1)
        if name in seen:
            raise ValueError(f"line {no}: listed twice: {name}")
        seen.add(name)
        out.append(Entry(pkg, test, reason, date))
    return out


def load(path=None):
    path = path or DEFAULT_FILE
    return parse_entries(open(path).read()) if os.path.exists(path) else []


def for_packages(entries, packages):
    return [e for e in entries if packages is None or e.package in packages]


def skip_args(entries, packages=None):
    """Arguments for after `--` in `cargo test`: exact matching, one --skip per entry (a name skipped by exact match cannot hide a longer one)."""
    sel = for_packages(entries, packages)
    if not sel:
        return []
    args = ["--exact"]
    for e in sel:
        args += ["--skip", e.test]
    return args


def classify(rc, passed):
    """ok / failed / hung / stale. 124 is `timeout`, 137 is its kill after the grace time: both are `hung`."""
    if rc in (124, 137):
        return "hung"
    if rc != 0:
        return "failed"
    return "ok" if passed > 0 else "stale"


def parse_results(text):
    return [Result(*l.split("\t")[:2], float(l.split("\t")[2]) if len(l.split("\t")) > 2 and l.split("\t")[2] else 0.0) for l in text.splitlines() if l.strip()]


def report(results, blocks=False):
    counts = {k: 0 for k in ("ok", "failed", "hung", "stale")}
    for r in results:
        counts[r.status] = counts.get(r.status, 0) + 1
    why = {"hung": " (hung: hard timeout)", "stale": " (stale: ran no test)", "failed": ""}
    bad = [r for r in results if r.status != "ok"]
    fails = [f"slow: {r.name}{why[r.status]}" for r in bad] if blocks else []
    mode = "BLOCKS the verdict (--slow-blocks)" if blocks else "does not block the verdict (use --slow-blocks to make it block)"
    notes = [f"slow bucket: {len(results)} listed test(s), {counts['ok']} ok, {counts['failed']} failed, {counts['hung']} hung (timeout), {counts['stale']} stale; the bucket {mode}"]
    notes += [f"slow bucket {r.status}: {r.name} ({r.seconds:.0f}s)" for r in bad]
    return Report(counts, fails, notes)


def layer_packages(layer):
    out = subprocess.run([sys.executable, os.path.join(HERE, "..", "scripts", "testlayers.py"), "crates", layer], capture_output=True, text=True, check=True).stdout
    return set(out.split())


def main(argv):
    if not argv or argv[0] in ("-h", "--help"):
        print(__doc__); return 0
    cmd, rest = argv[0], argv[1:]
    try:
        if cmd == "check":
            e = load(rest[0] if rest else None); print(f"slow-tests: {len(e)} listed"); return 0
        if cmd == "skip-args":
            layer = rest[0]; e = load(rest[1] if len(rest) > 1 else None)
            for a in skip_args(e, layer_packages(layer)): print(a)
            return 0
        if cmd == "entries":
            layer = None; path = None; i = 0
            while i < len(rest):
                if rest[i] == "--layer": layer = rest[i + 1]; i += 2
                else: path = rest[i]; i += 1
            for x in for_packages(load(path), layer_packages(layer) if layer and layer != "all" else None): print(f"{x.package}\t{x.test}")
            return 0
        if cmd == "report":
            blocks = "--blocks" in rest; rest = [a for a in rest if a != "--blocks"]
            r = report(parse_results(open(rest[0]).read()) if os.path.exists(rest[0]) else [], blocks)
            print("COUNTS " + " ".join(f"{k}={v}" for k, v in r.counts.items()))
            for n in r.notes: print("NOTE " + n)
            for f in r.fails: print("FAIL " + f)
            return 0
    except ValueError as e:
        print(f"slow-tests: {e}", file=sys.stderr); return 1
    print(__doc__, file=sys.stderr); return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
