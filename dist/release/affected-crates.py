#!/usr/bin/env python3
"""Which workspace crates does a change touch? The base of a "smart gate" that tests only what a diff can have broken.

  dist/release/affected-crates.py [--base REV] [--head REV] [--dirty] [--layer core|apps] [--p | --names | --explain] [--strict]

A crate is affected when a changed file lies under its folder, or when it depends (normal, dev or build) on an affected crate. The graph
comes from `cargo metadata` (no build, no download). Three kinds of change are not about one crate:

  * ALL     a root manifest or lock file, the toolchain, a cargo config, the gate's own scripts and lists: every crate is affected.
  * CONTRACT  the files the contract tests of the core layer read (FEATURES.md, KNOWN-ISSUES.md, docs, legal, the ratchet data of iyakki-core):
            iyakki-core and iyakki-core-api are affected (their tests are the gate's contract tests and take seconds once built).
  * PYTHON  files under dist/autotest or dist/scripts: the Python tests have to run (`python3 -m unittest discover -s dist/autotest/tests`).

A changed file that is none of these and lies under no crate is listed as UNMAPPED; with --strict it counts as ALL, so a new kind of file can
never be missed silently. The smart gate is a daily check; the full gate (release-green) is still what a release needs.

Output (default): one affected crate name per line, then lines starting with `#` (mode, counts, python, unmapped).
  --p        `-p a -p b` for cargo
  --names    names only, no comments
  --explain  for each affected crate, why (changed itself, or depends on X)
  --layer    keep only the crates of that test layer (dist/scripts/testlayers.py)
"""
import argparse
import json
import os
import subprocess
import sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))

ALL_EXACT = {"Cargo.toml", "Cargo.lock", "rust-toolchain", "rust-toolchain.toml", "run.sh", "dist/scripts/testlayers.py",
             "dist/release/known-flaky.txt", "dist/release/test-layer.sh", "dist/release/test-with-rerun.sh", "dist/release/release-green.sh",
             "dist/release/env.sh", "dist/release/affected-crates.py", "dist/release/smart-gate.sh"}
ALL_PREFIX = (".cargo/",)
CONTRACT_EXACT = {"FEATURES.md", "KNOWN-ISSUES.md", "README.md", "SECURITY.md", "CHANGELOG.md"}
CONTRACT_PREFIX = ("docs/", "legal/", "crates/iyakki-core/tests/data/")
CONTRACT_CRATES = ("iyakki-core", "iyakki-core-api")
PYTHON_PREFIX = ("dist/autotest/", "dist/scripts/", "dist/features/")
IGNORED_PREFIX = (".claude/", "site/", "dist/site/", "dist/brand/", "target/")


def classify(path, crate_dirs):
    """-> ('crate', name) | ('all', None) | ('contract', None) | ('python', None) | ('ignore', None) | ('unmapped', None)."""
    if path in ALL_EXACT or path.startswith(ALL_PREFIX):
        return ("all", None)
    best = None
    for d, name in crate_dirs:
        if path == d or path.startswith(d + "/"):
            if best is None or len(d) > len(best[0]):
                best = (d, name)
    if best:
        if path.startswith("crates/iyakki-core/tests/data/"):
            return ("contract", None)
        return ("crate", best[1])
    if path in CONTRACT_EXACT or path.startswith(CONTRACT_PREFIX):
        return ("contract", None)
    if path.startswith(PYTHON_PREFIX):
        return ("python", None)
    if path.startswith(IGNORED_PREFIX):
        return ("ignore", None)
    return ("unmapped", None)


def reverse_closure(seeds, dependents):
    """Every crate that depends, directly or not, on a seed (the seeds included)."""
    out, why, todo = set(seeds), {s: "changed" for s in seeds}, list(seeds)
    while todo:
        cur = todo.pop()
        for d in dependents.get(cur, ()):
            if d not in out:
                out.add(d)
                why[d] = "depends on " + cur
                todo.append(d)
    return out, why


def graph(meta):
    """(crate_dirs, dependents) of the workspace members of a `cargo metadata` document."""
    members = set(meta["workspace_members"])
    byid = {p["id"]: p for p in meta["packages"]}
    crate_dirs = []
    for pid in members:
        p = byid[pid]
        crate_dirs.append((os.path.relpath(os.path.dirname(p["manifest_path"]), meta["workspace_root"]).replace(os.sep, "/"), p["name"]))
    dependents = {}
    for node in meta["resolve"]["nodes"]:
        if node["id"] not in members:
            continue
        me = byid[node["id"]]["name"]
        for dep in node["deps"]:
            if dep["pkg"] in members:
                dependents.setdefault(byid[dep["pkg"]]["name"], set()).add(me)
    return crate_dirs, dependents


def affected(changed, crate_dirs, dependents, strict=False):
    """-> dict(names=sorted list, why=dict, all=bool, python=bool, unmapped=list, ignored=int)."""
    seeds, all_, py, unm, ign, contract = set(), False, False, [], 0, False
    for path in changed:
        kind, name = classify(path, crate_dirs)
        if kind == "crate":
            seeds.add(name)
        elif kind == "all":
            all_ = True
        elif kind == "contract":
            contract = True
        elif kind == "python":
            py = True
        elif kind == "ignore":
            ign += 1
        else:
            unm.append(path)
    if strict and unm:
        all_ = True
    allnames = sorted(n for _, n in crate_dirs)
    if all_:
        return dict(names=allnames, why={n: "a change that touches every crate" for n in allnames}, all=True, python=py, unmapped=unm, ignored=ign)
    names, why = reverse_closure(seeds, dependents)
    if contract:
        # only the contract-test crates themselves, never their dependents: a changed document cannot break a crate that merely uses them
        for n in CONTRACT_CRATES:
            if n in allnames and n not in names:
                names.add(n)
                why[n] = "its contract tests read a changed document"
    return dict(names=sorted(names), why=why, all=False, python=py, unmapped=unm, ignored=ign)


def git(*args):
    return subprocess.run(["git", "-C", ROOT, *args], check=True, capture_output=True, text=True).stdout


def last_green_commit():
    """The newest full green gate run (RESULT: PASS, not PASS-WITH-FLAKES) under ~/iyakki-work/green."""
    base = os.path.join(os.path.expanduser("~"), "iyakki-work", "green")
    best = None
    if os.path.isdir(base):
        for run in sorted(os.listdir(base)):
            f = os.path.join(base, run, "RESULT.txt")
            if not os.path.isfile(f):
                continue
            txt = open(f, errors="ignore").read()
            first = txt.splitlines()[0] if txt else ""
            if first == "RESULT: PASS":
                for line in txt.splitlines():
                    if line.startswith("commit:"):
                        best = line.split(":", 1)[1].strip()
    return best


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--base")
    ap.add_argument("--head", default="HEAD")
    ap.add_argument("--dirty", action="store_true", help="also count uncommitted and untracked changes")
    ap.add_argument("--layer", choices=["core", "apps"])
    g = ap.add_mutually_exclusive_group()
    g.add_argument("--p", action="store_true")
    g.add_argument("--names", action="store_true")
    g.add_argument("--explain", action="store_true")
    ap.add_argument("--strict", action="store_true")
    a = ap.parse_args(argv)
    base = a.base or last_green_commit()
    if not base:
        print("affected-crates: no base commit (no green gate run found; pass --base REV): every crate is affected", file=sys.stderr)
    meta = json.loads(subprocess.run(["cargo", "metadata", "--format-version", "1", "--offline"], cwd=ROOT, check=True, capture_output=True, text=True).stdout)
    crate_dirs, dependents = graph(meta)
    changed = set()
    if base:
        changed.update(git("diff", "--name-only", base, a.head).split())
    if a.dirty:
        changed.update(git("diff", "--name-only", "HEAD").split())
        changed.update(git("ls-files", "--others", "--exclude-standard").split())
    res = affected(sorted(changed), crate_dirs, dependents, a.strict) if base else affected(["Cargo.lock"], crate_dirs, dependents)
    names = res["names"]
    if a.layer:
        layer = set(subprocess.run([sys.executable, os.path.join(ROOT, "dist/scripts/testlayers.py"), "crates", a.layer], check=True, capture_output=True, text=True).stdout.split())
        names = [n for n in names if n in layer]
    if a.p:
        print(" ".join("-p " + n for n in names))
    elif a.explain:
        for n in names:
            print("%-34s %s" % (n, res["why"].get(n, "")))
    else:
        for n in names:
            print(n)
        if not a.names:
            print("# base %s head %s: %d changed file(s), %d crate(s) affected%s" % ((base or "none")[:9], a.head, len(changed), len(names), " (ALL)" if res["all"] else ""))
            print("# python-tests: %s" % ("yes" if res["python"] else "no"))
            for u in res["unmapped"][:20]:
                print("# UNMAPPED %s" % u)
    return 0


if __name__ == "__main__":
    sys.exit(main())
