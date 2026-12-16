#!/usr/bin/env python3
"""Which tests touch a setting or a default? (docs/development/GATE-STABILITY.md, "A changed default")

  python3 dist/scripts/tests-touching.py WORD [WORD...]                    list the tests whose code names a WORD, per crate, and the commands that run them
  python3 dist/scripts/tests-touching.py --runner "dist/buildhost/mcargo WORKTREE_DIR" WORD...     the commands use that runner instead of `cargo`
  python3 dist/scripts/tests-touching.py --regex 'user_names\\(|vault_len' ...  WORD is a regular expression
  python3 dist/scripts/tests-touching.py --crate iyakki-apps WORD            only that crate
  python3 dist/scripts/tests-touching.py --names WORD                        only `crate test_name` lines (for a script)

Why: a feature changed a default (browser data protected by default, so every new account keeps a `browser-profile` key in its vault) and tests far
away that count the names in a vault failed days later, in the gate. Before you change a default, give this script the name of the setting AND the
names through which its effect is seen (the key, the call that lists or counts: `browser-profile user_names`), and run what it prints.

It is a text search, on purpose: no build, runs in a second on any copy (no git needed). It looks at test code only (the same rule as
dist/scripts/test-ratchets.py: test files, tests/ folders, and the part of a file from its `#[cfg(test)] mod`). A test is listed when its own body names
a word, or when it calls a helper function of the same file whose body names it (one step; said as "through the helper"). It cannot see a test that
reaches the setting through product code only: for a default that changes what product code does, also run the crates that use the changed function
(dist/release/affected-crates.py) or a smart gate (`./run.sh release-green --smart`).
Exit 0: tests were found. 3: no test names any of the words (check the spelling; nothing was verified). 2: usage.
"""
import argparse, collections, os, re, sys

HERE = os.path.dirname(os.path.abspath(__file__))
DEFAULT_ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))
Hit = collections.namedtuple("Hit", "crate test rel line via")
FN = re.compile(r"^\s*(?:pub(?:\([a-z]+\))? )?(?:async )?fn ([A-Za-z0-9_]+)")
TEST_ATTR = re.compile(r"^\s*#\[(?:[A-Za-z0-9_]+::)*test\b")


def is_test_file(rel):
    b = os.path.basename(rel)
    return b.endswith("_tests.rs") or b.endswith("_test.rs") or b in ("tests.rs", "test.rs", "testdir.rs") or "/tests/" in rel or "/benches/" in rel


def test_region(rel, lines):
    """The first line of test code in a file (0 for a test file), or None (the rule of dist/scripts/test-ratchets.py)."""
    if is_test_file(rel):
        return 0
    for i, l in enumerate(lines):
        if l.strip().startswith("#[cfg(test)]") and any(re.match(r"\s*(pub(\([a-z]+\))? )?mod \w+", x) for x in lines[i + 1: i + 3]):
            return i
    return None


def functions(lines, start):
    """[(name, is_test, first_line, last_line)] of the functions from `start` on: a function runs from its `fn` line to the line before the next
    `fn` at the same or a smaller indent (good enough for a search; closures and nested functions stay inside)."""
    heads, pending_test = [], False
    for i in range(start, len(lines)):
        l = lines[i]
        if TEST_ATTR.match(l):
            pending_test = True
            continue
        m = FN.match(l)
        if m:
            heads.append((m.group(1), pending_test, i, len(l) - len(l.lstrip())))
            pending_test = False
        elif l.strip() and not l.strip().startswith("#[") and not l.strip().startswith("//"):
            pending_test = False
    out = []
    for k, (name, is_test, first, indent) in enumerate(heads):
        last = len(lines) - 1
        for _name2, _t, first2, indent2 in heads[k + 1:]:
            if indent2 <= indent:
                last = first2 - 1
                break
        out.append((name, is_test, first, last))
    return out


def scan_file(crate, rel, text, rx):
    lines = text.split("\n")
    start = test_region(rel, lines)
    if start is None:
        return []
    fns = functions(lines, start)
    touching = {}   # function name -> first line (1-based) that names a word
    for name, _is_test, first, last in fns:
        for i in range(first, last + 1):
            if not lines[i].strip().startswith("//") and rx.search(lines[i]):
                touching.setdefault(name, i + 1)
                break
    helpers = {n for n, is_test, _f, _l in fns if not is_test and n in touching}
    hits = []
    for name, is_test, first, last in fns:
        if not is_test:
            continue
        if name in touching:
            hits.append(Hit(crate, name, rel, touching[name], ""))
            continue
        body = "\n".join(lines[first:last + 1])
        for h in sorted(helpers):
            if re.search(r"\b" + re.escape(h) + r"\s*\(", body):
                hits.append(Hit(crate, name, rel, first + 1, h))
                break
    return hits


def find(root, words, regex=False, only_crate=None):
    """Every test under root/crates whose code names one of the words (or matches one of the expressions), each test once."""
    # a plain word is a whole word: `user_names` is not `user_namespace`
    rx = re.compile("|".join(w if regex else r"(?<![A-Za-z0-9_])" + re.escape(w) + r"(?![A-Za-z0-9_])" for w in words))
    hits = []
    for d, dirs, names in os.walk(os.path.join(root, "crates")):
        dirs[:] = sorted(x for x in dirs if x not in ("target", ".git", "node_modules"))
        for n in sorted(names):
            if not n.endswith(".rs"):
                continue
            rel = os.path.relpath(os.path.join(d, n), root).replace(os.sep, "/")
            crate = rel.split("/")[1]
            if only_crate and crate != only_crate:
                continue
            try:
                text = open(os.path.join(d, n), errors="replace").read()
            except OSError:
                continue
            if rx.search(text):
                hits += scan_file(crate, rel, text, rx)
    return hits


def commands(hits, runner="cargo"):
    """One command per crate that runs exactly the listed tests (cargo takes several name filters after `--`)."""
    per = collections.defaultdict(set)
    for h in hits:
        per[h.crate].add(h.test)
    return [f"{runner} test -p {crate} -- {' '.join(sorted(per[crate]))}" for crate in sorted(per)]


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("words", nargs="+", metavar="WORD")
    ap.add_argument("--root", default=DEFAULT_ROOT)
    ap.add_argument("--runner", default="cargo", help='the command before `test` in the printed commands, e.g. "dist/buildhost/mcargo WORKTREE_DIR"')
    ap.add_argument("--regex", action="store_true")
    ap.add_argument("--crate")
    ap.add_argument("--names", action="store_true", help="print only `crate test_name` lines")
    a = ap.parse_args(argv)
    hits = find(a.root, a.words, a.regex, a.crate)
    if not hits:
        print(f"no test names {' or '.join(a.words)}: check the spelling (nothing was verified)")
        return 3
    if a.names:
        for h in sorted(hits):
            print(h.crate, h.test)
        return 0
    crates = sorted({h.crate for h in hits})
    print(f"{len(hits)} test(s) in {len(crates)} crate(s) touch: {' '.join(a.words)}")
    for c in crates:
        mine = sorted((h for h in hits if h.crate == c), key=lambda h: (h.rel, h.line))
        print(f"\n{c} ({len(mine)})")
        for h in mine:
            print(f"  {h.rel}:{h.line}  {h.test}" + (f"  (through the helper `{h.via}`)" if h.via else ""))
    print("\nrun them (a run that says `0 passed` matched nothing; apps tests may need `--features testing`):")
    for cmd in commands(hits, a.runner):
        print("  " + cmd)
    return 0


if __name__ == "__main__":
    sys.exit(main())
