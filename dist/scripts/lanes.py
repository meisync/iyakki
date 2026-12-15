#!/usr/bin/env python3
"""lanes.py: no lane's work is lost or done twice (owner, 2026-12-01).

  lanes.py check [--release BRANCH]     exit 1 if a branch holds work the release lacks and is not in docs/development/LANE-LEDGER.txt with a state and a note
  lanes.py unmerged [--release BRANCH]  the branches with work the release lacks (by content, so a squash or a cherry-pick counts as present), commits ahead
  lanes.py row F-SDK-327                every commit on every branch that names the row: READ THIS BEFORE a lane starts on a row

Why: four lanes stopped by the usage limit left their work on their own branches, the rows stayed planned, and later lanes wrote the same code again.
"By content" is `git cherry`: a commit the release holds under another hash (squash, cherry-pick, conflict-resolved merge of the same change) is not reported."""
import os, re, subprocess, sys

LEDGER = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "docs", "development", "LANE-LEDGER.txt")
STATES = {
    "merged": "its work is in the release (squashed, cherry-picked or merged under other hashes)",
    "superseded": "the same work was redone and merged elsewhere (the note names where)",
    "parked": "kept on purpose, not merged yet (the note says why and who takes it)",
    "site": "the public site or an export, not product code",
    "open": "a lane that is running now",
}
SKIP = re.compile(r"^(origin$|origin/HEAD|HEAD$|gate/|worktree-agent-|merge/)")


def git(repo, *args):
    return subprocess.run(["git", "-C", repo, *args], capture_output=True, text=True).stdout


def branches(repo):
    out = git(repo, "for-each-ref", "--format=%(refname:short)", "refs/heads", "refs/remotes/origin").split()
    seen, keep = set(), []
    for b in out:
        name = b[len("origin/"):] if b.startswith("origin/") else b
        if SKIP.match(b) or SKIP.match(name) or name in seen:
            continue
        seen.add(name); keep.append(b)
    return keep


def unmerged(repo, release):
    """[(branch, commits ahead by content)] for the branches that hold work the release lacks."""
    found = []
    for b in branches(repo):
        if b == release or b == f"origin/{release}":
            continue
        n = sum(1 for l in git(repo, "cherry", release, b).splitlines() if l.startswith("+"))
        if n:
            found.append((b[len("origin/"):] if b.startswith("origin/") else b, n))
    return found


def read_ledger(path):
    rows = {}
    for l in open(path).read().splitlines() if os.path.exists(path) else []:
        if not l.strip() or l.startswith("#"):
            continue
        f = l.split("\t")
        rows[f[0]] = (f[1] if len(f) > 1 else "", f[2].strip() if len(f) > 2 else "")
    return rows


def check(repo, release, ledger=LEDGER):
    problems = []
    rows = read_ledger(ledger)
    live = {b for b in (x.replace("origin/", "", 1) if x.startswith("origin/") else x for x in branches(repo))}
    for b, n in unmerged(repo, release):
        if b not in rows:
            problems.append(f"{b}: {n} commit(s) the release lacks and the branch is not in the ledger (add a line: branch<TAB>state<TAB>note)")
    for b, (state, note) in rows.items():
        if state not in STATES:
            problems.append(f"{b}: the state {state!r} is not one of {sorted(STATES)}")
        elif not note:
            problems.append(f"{b}: a note is required (say where the work went or why it waits)")
        if b not in live:
            problems.append(f"{b}: the ledger names a branch that no longer exists (delete the line)")
    return problems


def row_history(repo, row_id):
    """[(branch, short hash, subject)] of commits on any branch whose message names the row (not a longer id that starts the same)."""
    pat = re.compile(rf"(?<![0-9A-Za-z]){re.escape(row_id)}(?![0-9A-Za-z])")
    out, seen = [], set()
    for l in git(repo, "log", "--all", "--format=%h%x09%s%x09%D").splitlines():
        h, s, refs = (l.split("\t") + ["", ""])[:3]
        if not pat.search(s) or h in seen:
            continue
        seen.add(h)
        names = [r.strip().replace("origin/", "", 1) for r in refs.split(",") if r.strip() and not r.strip().startswith(("HEAD", "tag:"))]
        names = [n.split(" -> ")[-1] for n in names] or ["(in history)"]
        out.append((names[0], h, s))
    return out


def main(argv):
    release = "release/alpha.13"
    if "--release" in argv:
        i = argv.index("--release"); release = argv[i + 1]; del argv[i:i + 2]
    repo = os.getcwd()
    cmd = argv[0] if argv else "check"
    if cmd == "check":
        problems = check(repo, release)
        for p in problems:
            print("lanes:", p)
        print("lanes: ledger ok" if not problems else f"lanes: {len(problems)} problem(s): record every branch that holds work in docs/development/LANE-LEDGER.txt")
        return 1 if problems else 0
    if cmd == "unmerged":
        for b, n in unmerged(repo, release):
            print(f"{n:4d}  {b}")
        return 0
    if cmd == "row" and len(argv) > 1:
        for b, h, s in row_history(repo, argv[1]):
            print(f"{h}  {b:34s}  {s[:100]}")
        return 0
    print(__doc__)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
