#!/usr/bin/env python3
"""Lists the tests that ran long in gate/test logs, to propose entries for dist/release/slow-tests.txt (docs/development/SLOW-TESTS.md).

  find-slow-tests.py [--min-seconds 60] [--repo DIR] [--date YYYY-MM-DD] LOG...

Evidence read from the logs: cargo test's `test NAME has been running for over N seconds` lines (libtest prints one when a test passes 60 s, and again
every further 60 s on newer toolchains) and, when a log was made with --report-time, `test NAME ... ok <75.250s>`. With --repo the package of each test is
looked up from `fn NAME(` in crates/*/ (an unambiguous hit only); a name that cannot be resolved is listed as a comment, never guessed.
The output is a proposal: it prints lines in the file format; nobody and nothing edits slow-tests.txt for you.
"""
import collections, datetime, os, re, sys

Hit = collections.namedtuple("Hit", "name seconds binary")
RUN = re.compile(r"^\s+Running (?:unittests )?(\S+)(?: \((?:\S*/)?([A-Za-z0-9_]+)-[0-9a-f]{8,}\))?")
LONG = re.compile(r"^test (\S+) has been running for over (\d+) seconds")
TIMED = re.compile(r"^test (\S+) \.\.\. (?:ok|FAILED) <([0-9.]+)s>")


def parse_log(text):
    """Hits of one log: the longest time seen per test, with the test program it ran in (crate name for a library program, the file for tests/x.rs)."""
    binary, best = "?", {}
    for line in text.splitlines():
        m = RUN.match(line)
        if m:
            path, dep = m.groups()
            binary = dep.replace("_", "-") if path == "src/lib.rs" or path.startswith("src/") else path
            if path.startswith("crates/") and dep: binary = path
            continue
        m = LONG.match(line) or TIMED.match(line)
        if m:
            n, s = m.group(1), float(m.group(2))
            if s < 1.0: continue   # report-time prints every test; sub-second ones are noise
            if n not in best or s > best[n].seconds: best[n] = Hit(n, s, binary)
    return list(best.values())


def select(hits, min_seconds):
    return [h for h in hits if h.seconds >= min_seconds]


def aggregate(per_log_hits):
    agg = {}
    for hits in per_log_hits:
        for h in hits:
            a = agg.setdefault(h.name, {"logs": 0, "max": 0.0, "binary": h.binary})
            a["logs"] += 1
            if h.seconds > a["max"]: a["max"] = h.seconds
    return agg


_INDEX = {}
FN = re.compile(r"\bfn\s+([A-Za-z_][A-Za-z0-9_]*)\s*\(")


def _index(repo):
    """fn name -> set of packages that define it, from one pass over crates/ (cached per repo)."""
    if repo in _INDEX: return _INDEX[repo]
    idx, pkgof, base = collections.defaultdict(set), {}, os.path.join(repo, "crates")
    def package(d):
        if d in pkgof: return pkgof[d]
        r = None
        if os.path.exists(os.path.join(d, "Cargo.toml")):
            try: m = re.search(r'^name\s*=\s*"([^"]+)"', open(os.path.join(d, "Cargo.toml")).read(), re.M); r = m.group(1) if m else None
            except OSError: r = None
        elif d != base and len(d) > len(base): r = package(os.path.dirname(d))
        pkgof[d] = r; return r
    for root, dirs, files in os.walk(base):
        dirs[:] = [x for x in dirs if x != "target"]
        for f in files:
            if not f.endswith(".rs"): continue
            try: src = open(os.path.join(root, f), errors="replace").read()
            except OSError: continue
            pk = package(root)
            if pk:
                for n in set(FN.findall(src)): idx[n].add(pk)
    _INDEX[repo] = idx; return idx


def resolve(repo, name):
    """The package that defines `fn <last segment>(` under crates/, only when exactly one package does."""
    pkgs = _index(repo).get(name.split("::")[-1], set())
    return next(iter(pkgs)) if len(pkgs) == 1 else None


def propose(agg, repo, date):
    out = []
    for name, a in sorted(agg.items(), key=lambda kv: -kv[1]["max"]):
        pkg = resolve(repo, name) if repo else None
        if not pkg:
            out.append(f"# unresolved package: {name} ({a['max']:.0f} s, {a['logs']} log(s), program {a['binary']})"); continue
        out.append(f"{pkg}::{name} | over {a['max']:.0f} s in {a['logs']} gate log(s), program {a['binary']} | {date}")
    return out


def main(argv):
    mn, repo, date, logs, i = 60.0, None, datetime.date.today().isoformat(), [], 0
    while i < len(argv):
        a = argv[i]
        if a == "--min-seconds": mn = float(argv[i + 1]); i += 2
        elif a == "--repo": repo = argv[i + 1]; i += 2
        elif a == "--date": date = argv[i + 1]; i += 2
        elif a in ("-h", "--help"): print(__doc__); return 0
        else: logs.append(a); i += 1
    if not logs: print(__doc__, file=sys.stderr); return 2
    per = [select(parse_log(open(p, errors="replace").read()), mn) for p in logs]
    for l in propose(aggregate(per), repo, date): print(l)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
