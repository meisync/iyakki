#!/usr/bin/env python3
"""Mutation check for Rust sources (in-house, Python 3 standard library only).

For each target (a Rust source file plus a test-name filter) the script makes ONE small change at a
time to a COPY of the worktree, runs the named test on that copy through the build wrapper, and records
whether a test failed (caught) or everything passed (survived). A survivor means no test notices that
line: the test number for that code is not earned.

Operators (each changes one line):
  eq-to-ne      ==  becomes  !=        (and !=  becomes  ==)
  lt-to-ge      " < " becomes " >= "   (and " > " becomes " <= ")
  bool-flip     true becomes false     (and false becomes true)
  num-plus1     a number literal + 1   (and num-minus1 for a number above 0)
  str-first     the first character of a string literal is replaced
  delete-stmt   one whole statement line is removed (delete-return when it is a return)

Never mutated: test code (#[test], #[cfg(test)], mod tests, *_tests.rs, tests/ folders), comment
text, string contents other than the first character, use/attribute lines, and any line containing
unsafe, libc::, fs::remove, rm -rf or a network call.

Usage (run from the worktree, or give --worktree):
  python3 dist/autotest/mutate.py --target crates/iyakki-ui-sdk/src/treeview.rs#treeview --n 20
  python3 dist/autotest/mutate.py --worktree DIR --target PATH#FILTER [--target PATH#FILTER ...] \
      [--n 20] [--seed 1] [--cargo-cmd ~/iyakki-work/bin/mcargo] [--cargo-arg=--features --cargo-arg=uikit] \
      [--scratch ~/iyakki-work/mutants] [--json-out F.json] [--md-out F.md]
  python3 dist/autotest/mutate.py ... --replay PREVIOUS.json   # same mutants again; only the non-caught ones re-run
  python3 dist/autotest/mutate.py --target PATH#FILTER --list  # print the candidate mutants, run nothing

--n is the number of mutants that BUILT and ran (an unbuildable mutant, e.g. a deleted line that
breaks compilation, is recorded as unbuildable and does not count). The copy lives under --scratch,
named after the worktree, so the build wrapper reuses its target folder between runs. The real
worktree is only read; its file hashes are checked at the end and recorded in the JSON.
"""
from __future__ import annotations

import argparse
import datetime
import hashlib
import json
import os
import random
import re
import shutil
import subprocess
import sys
import time
from pathlib import Path

FORBIDDEN_TOKENS = (
    "unsafe", "libc::", "fs::remove", "rm -rf", "TcpStream", "TcpListener", "UdpSocket",
    "std::net", "reqwest", "ureq::", "hyper::", "http://", "https://",
)
DECL_RE = re.compile(
    r"^\s*(pub(\([^)]*\))?\s+)?(let|use|const|static|type|mod|struct|enum|impl|fn|trait|extern|"
    r"macro_rules!|async\s+fn|unsafe)\b"
)
TEST_ATTR_RE = re.compile(r"^\s*#\[(cfg\(test\)|cfg\(all\(test|test\b|tokio::test)")
MOD_TESTS_RE = re.compile(r"^\s*(pub\s+)?mod\s+tests\b")
CHAR_LIT_RE = re.compile(r"'(\\.[^']*|[^'\\])'")
RAW_STR_RE = re.compile(r"(?<![\w])r#*\"")
TEST_PATH_RE = re.compile(r"(_tests\.rs$)|(^|/)tests/")
DEFAULT_CARGO = "~/iyakki-work/bin/mcargo"
DEFAULT_SCRATCH = "~/iyakki-work/mutants"
DEFAULT_MD = "docs/development/MUTATION-RESULTS-2026-12-03.md"
DEFAULT_JSON = "docs/development/MUTATION-RESULTS-2026-12-03.json"


class Mutant:
    __slots__ = ("id", "line", "op", "col", "before", "after")

    def __init__(self, line, op, col, before, after):
        self.line = line
        self.op = op
        self.col = col
        self.before = before
        self.after = after
        self.id = f"L{line}-{op}-{col}"

    def as_dict(self):
        return {"id": self.id, "line": self.line, "op": self.op, "before": self.before, "after": self.after}


def mask_lines(lines):
    """Return one (code, strings, raw) tuple per line.

    code: the line with comment text and string/char contents blanked to spaces (same length, so
    columns match the original). strings: (start, end) columns of string literals that open and
    close on this line. raw: the line has a raw string, so it is never mutated.
    """
    result = []
    block = 0
    in_str = False
    for line in lines:
        code = list(line)
        strings = []
        n = len(line)
        i = 0
        cont = in_str  # a normal string that started on an earlier line
        str_start = 0 if in_str else None
        raw = bool(RAW_STR_RE.search(line))
        while i < n:
            if block:
                if line.startswith("*/", i):
                    block -= 1
                    code[i] = code[i + 1] = " "
                    i += 2
                elif line.startswith("/*", i):
                    block += 1
                    code[i] = code[i + 1] = " "
                    i += 2
                else:
                    code[i] = " "
                    i += 1
                continue
            if in_str:
                c = line[i]
                if c == "\\":
                    code[i] = " "
                    if i + 1 < n:
                        code[i + 1] = " "
                    i += 2
                    continue
                if c == '"':
                    in_str = False
                    if not cont:
                        strings.append((str_start, i))
                    cont = False
                else:
                    code[i] = " "
                i += 1
                continue
            if line.startswith("//", i):
                for j in range(i, n):
                    code[j] = " "
                break
            if line.startswith("/*", i):
                block = 1
                code[i] = code[i + 1] = " "
                i += 2
                continue
            c = line[i]
            if c == '"':
                in_str = True
                cont = False
                str_start = i + 1
                i += 1
                continue
            if c == "'":
                m = CHAR_LIT_RE.match(line, i)
                if m:
                    for j in range(i, m.end()):
                        code[j] = " "
                    i = m.end()
                    continue
            i += 1
        result.append(("".join(code), strings, raw))
    return result


def _item_end(masked, k):
    """Index of the last line of the item (brace block or `;`) that starts at line k."""
    depth = 0
    opened = False
    for j in range(k, len(masked)):
        for ch in masked[j][0]:
            if ch == "{":
                depth += 1
                opened = True
            elif ch == "}":
                depth -= 1
            elif ch == ";" and not opened:
                return j
        if opened and depth <= 0:
            return j
    return len(masked) - 1


def test_region(masked):
    """Set of line indexes (0-based) that belong to test code."""
    region = set()
    k = 0
    while k < len(masked):
        code = masked[k][0]
        if TEST_ATTR_RE.match(code) or MOD_TESTS_RE.match(code):
            end = _item_end(masked, k)
            region.update(range(k, end + 1))
            k = end + 1
            continue
        k += 1
    return region


def _balanced(code):
    return all(code.count(a) == code.count(b) for a, b in (("(", ")"), ("[", "]")))


def candidates(text, rel_path):
    """All candidate mutants of one source file, sorted by line, column and operator."""
    if TEST_PATH_RE.search(rel_path):
        raise ValueError(f"{rel_path} is test code; a test file is never a mutation target")
    lines = text.split("\n")
    masked = mask_lines(lines)
    tregion = test_region(masked)
    out = []

    def nonblank_code(j):
        return masked[j][0].strip() if 0 <= j < len(masked) else ""

    for idx, (code, strings, raw) in enumerate(masked):
        if idx in tregion or raw:
            continue
        orig = lines[idx]
        if any(tok in orig for tok in FORBIDDEN_TOKENS):
            continue
        s = code.strip()
        if not s or s.startswith("#") or s.startswith("use "):
            continue
        ln = idx + 1

        def add(op, col, length, repl):
            new = orig[:col] + repl + orig[col + length:]
            out.append(Mutant(ln, op, col, orig, new))

        for m in re.finditer(r"==", code):
            p = m.start()
            if (p > 0 and code[p - 1] in "=!<>") or (p + 2 < len(code) and code[p + 2] == "="):
                continue
            add("eq-to-ne", p, 2, "!=")
        for m in re.finditer(r"!=", code):
            add("eq-to-ne", m.start(), 2, "==")
        for m in re.finditer(r"(?<=\s)<(?=\s)", code):
            add("lt-to-ge", m.start(), 1, ">=")
        for m in re.finditer(r"(?<=\s)>(?=\s)", code):
            add("lt-to-ge", m.start(), 1, "<=")
        for m in re.finditer(r"\b(true|false)\b", code):
            add("bool-flip", m.start(), len(m.group(0)), "false" if m.group(0) == "true" else "true")
        for m in re.finditer(r"(?<![\w.])\d+(?![\w.])", code):
            v = int(m.group(0))
            add("num-plus1", m.start(), len(m.group(0)), str(v + 1))
            if v > 0:
                add("num-minus1", m.start(), len(m.group(0)), str(v - 1))
        for (a, b) in strings:
            if b <= a:
                continue
            c = orig[a]
            if c in "\\{}\"":
                continue
            add("str-first", a, 1, "Y" if c == "X" else "X")
        pj = _prev_nonblank(masked, idx)
        # a statement starts after nothing, or after a line that ends a statement or a block
        prev_ok = pj < 0 or nonblank_code(pj).endswith((";", "{", "}"))
        nxt = nonblank_code(_next_nonblank(masked, idx))
        next_ok = not nxt.startswith((".", ")", "]", "?", ",", "+", "-", "*", "|", "&", "=", "{"))
        if s.endswith(";") and not DECL_RE.match(orig) and _balanced(code) and prev_ok and next_ok:
            op = "delete-return" if s.startswith("return") else "delete-stmt"
            out.append(Mutant(ln, op, 0, orig, ""))
    out.sort(key=lambda m: (m.line, m.col, m.op))
    return out


def _prev_nonblank(masked, idx):
    j = idx - 1
    while j >= 0 and not masked[j][0].strip():
        j -= 1
    return j


def _next_nonblank(masked, idx):
    j = idx + 1
    while j < len(masked) and not masked[j][0].strip():
        j += 1
    return j


def classify(rc, out, timed_out=False):
    """Return (status, failed_test_names) for one cargo test run."""
    if timed_out:
        return "timeout", []
    failed = re.findall(r"^test (\S+) \.\.\. FAILED", out, re.M)
    ran = sum(int(x) for x in re.findall(r"^running (\d+) tests?$", out, re.M))
    if failed or "test result: FAILED" in out:
        return "caught", failed
    if rc == 0 and ran > 0 and "test result: ok" in out:
        return "survived", []
    if "could not compile" in out or (re.search(r"^error(\[E\d+\])?:", out, re.M) and "test result:" not in out):
        return "unbuildable", []
    return "error", []


def find_crate(wt, rel):
    """Package name of the nearest Cargo.toml above the file."""
    d = (wt / rel).parent
    while True:
        toml = d / "Cargo.toml"
        if toml.is_file():
            txt = toml.read_text(encoding="utf-8")
            pkg = txt.find("[package]")
            if pkg >= 0:
                m = re.search(r'^name\s*=\s*"([^"]+)"', txt[pkg:], re.M)
                if m:
                    return m.group(1)
        if d == wt or d.parent == d:
            raise ValueError(f"no [package] Cargo.toml above {rel}")
        d = d.parent


def tracked_files(wt):
    try:
        r = subprocess.run(["git", "-C", str(wt), "ls-files", "-co", "--exclude-standard", "-z"],
                           capture_output=True, check=True)
        names = [p for p in r.stdout.decode("utf-8", "replace").split("\0") if p]
    except (subprocess.CalledProcessError, FileNotFoundError):
        names = []
        for root, dirs, files in os.walk(wt):
            dirs[:] = [d for d in dirs if d not in (".git", "target")]
            for f in files:
                names.append(os.path.relpath(os.path.join(root, f), wt))
    return [n for n in names if not n.startswith("target/") and "/target/" not in n]


def make_copy(wt, copy_dir):
    if copy_dir.exists():
        shutil.rmtree(copy_dir)
    copy_dir.mkdir(parents=True)
    for rel in tracked_files(wt):
        src = wt / rel
        if src.is_dir() and not src.is_symlink():
            continue  # a submodule folder or an empty placeholder
        if not (src.exists() or src.is_symlink()):
            continue
        dst = copy_dir / rel
        dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(src, dst, follow_symlinks=False)


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


class Runner:
    def __init__(self, cargo_cmd, cargo_args, timeout, log):
        self.cargo_cmd = cargo_cmd
        self.cargo_args = cargo_args
        self.timeout = timeout
        self.log = log

    def test(self, copy_dir, crate, filt):
        argv = [self.cargo_cmd, str(copy_dir), "test", "-p", crate, "--no-fail-fast", *self.cargo_args, filt]
        t0 = time.time()
        try:
            r = subprocess.run(argv, capture_output=True, text=True, timeout=self.timeout)
            out, rc, timed_out = (r.stdout or "") + (r.stderr or ""), r.returncode, False
        except subprocess.TimeoutExpired as e:
            out = (e.stdout or b"").decode("utf-8", "replace") if isinstance(e.stdout, bytes) else (e.stdout or "")
            rc, timed_out = 124, True
        status, failed = classify(rc, out, timed_out)
        return status, failed, round(time.time() - t0, 1)


_last_stamp = [0.0]


def _write_stamped(path, text):
    """Write a file whose mtime is strictly newer than any earlier write from this run.

    rsync (used by the build wrapper) skips a file whose size and whole-second mtime match the remote copy,
    and every mutant keeps the same size. A strictly increasing mtime makes each write transfer, and it is
    newer than the last build, so cargo rebuilds."""
    path.write_text(text, encoding="utf-8", newline="")
    stamp = max(_last_stamp[0] + 1.0, time.time())
    _last_stamp[0] = stamp
    os.utime(path, (stamp, stamp))


def mutate_once(copy_file, original_text, m, lines_split):
    lines = list(lines_split)
    lines[m.line - 1] = m.after
    _write_stamped(copy_file, "\n".join(lines))


def render_md(doc, command_text):
    out = []
    out.append("# Mutation results 2026-12-03")
    out.append("")
    out.append("Generated by `dist/autotest/mutate.py` (in-house, stdlib only). One small change at a time to a copy of the")
    out.append("worktree; the named test is run on that copy through the build wrapper. **caught** = a test failed;")
    out.append("**survived** = every test passed, so no test notices that line. Catch rate = caught / (caught + survived);")
    out.append("unbuildable mutants (the change broke compilation) and timeouts are not in the rate.")
    out.append("")
    out.append(f"Command: `{command_text}`")
    out.append("")
    out.append(f"Seed {doc['seed']}, {doc['per_target']} runnable mutants per file, cargo wrapper `{doc['cargo']}`. "
               f"Real worktree unchanged by the run: {doc['real_tree_unchanged']}.")
    out.append("")
    replay = any("previous_status" in m for t in doc["targets"] for m in t["mutants"])
    out.append("## Summary")
    out.append("")
    if replay:
        out.append("| File | Test filter | Mutants | Caught | Survived | Catch rate (before) | Catch rate (after) | Unbuildable | Timeouts | Errors |")
        out.append("|---|---|---:|---:|---:|---:|---:|---:|---:|---:|")
    else:
        out.append("| File | Test filter | Mutants | Caught | Survived | Catch rate | Unbuildable | Timeouts | Errors |")
        out.append("|---|---|---:|---:|---:|---:|---:|---:|---:|")
    for t in doc["targets"]:
        s = t["summary"]
        rate = _pct(s["catch_rate"])
        if replay:
            out.append(f"| `{t['file']}` | `{t['filter']}` | {s['run']} | {s['caught']} | {s['survived']} | "
                       f"{_pct(s.get('previous_catch_rate'))} | {rate} | {s['unbuildable']} | {s['timeout']} | {s['error']} |")
        else:
            out.append(f"| `{t['file']}` | `{t['filter']}` | {s['run']} | {s['caught']} | {s['survived']} | "
                       f"{rate} | {s['unbuildable']} | {s['timeout']} | {s['error']} |")
    out.append("")
    out.append("## Survived mutations")
    out.append("")
    for t in doc["targets"]:
        surv = [m for m in t["mutants"] if m["status"] == "survived"]
        out.append(f"### `{t['file']}` (filter `{t['filter']}`)")
        out.append("")
        if not surv:
            out.append("None survived.")
            out.append("")
            continue
        out.append("| id | line | operator | original line | mutated line |")
        out.append("|---|---:|---|---|---|")
        for m in surv:
            out.append(f"| {m['id']} | {m['line']} | {m['op']} | `{_cell(m['before'])}` | `{_cell(m['after'])}` |")
        out.append("")
    out.append("## Every mutant")
    out.append("")
    for t in doc["targets"]:
        out.append(f"### `{t['file']}` (filter `{t['filter']}`, crate `{t['crate']}`)")
        out.append("")
        out.append("| id | line | operator | status | failing test(s) | seconds |")
        out.append("|---|---:|---|---|---|---:|")
        for m in t["mutants"]:
            out.append(f"| {m['id']} | {m['line']} | {m['op']} | {m['status']} | "
                       f"{_cell(', '.join(m.get('failed_tests', [])) or '-')} | {m.get('seconds', 0)} |")
        out.append("")
    return "\n".join(out) + "\n"


def _pct(v):
    return "n/a" if v is None else f"{v * 100:.1f}%"


def _cell(text):
    return text.strip().replace("|", "\\|").replace("`", "'")[:160]


def summarize(mutants):
    caught = sum(1 for m in mutants if m["status"] == "caught")
    surv = sum(1 for m in mutants if m["status"] == "survived")
    return {
        "run": caught + surv + sum(1 for m in mutants if m["status"] in ("timeout", "error")),
        "caught": caught,
        "survived": surv,
        "unbuildable": sum(1 for m in mutants if m["status"] == "unbuildable"),
        "timeout": sum(1 for m in mutants if m["status"] == "timeout"),
        "error": sum(1 for m in mutants if m["status"] == "error"),
        "catch_rate": (caught / (caught + surv)) if (caught + surv) else None,
    }


def parse_target(spec):
    if "#" not in spec:
        raise SystemExit(f"--target must be PATH#FILTER, got: {spec}")
    rel, filt = spec.split("#", 1)
    if not rel or not filt:
        raise SystemExit(f"--target needs both a path and a filter: {spec}")
    return rel, filt


def run_target(args, wt, rel, filt, copy_dir, runner, replay_map, log):
    text = (wt / rel).read_text(encoding="utf-8", newline="")
    cands = candidates(text, rel)
    by_id = {m.id: m for m in cands}
    crate = find_crate(wt, rel)
    if args.list:
        log(f"{rel}#{filt}: {len(cands)} candidates in crate {crate}")
        for op in sorted({m.op for m in cands}):
            log(f"  {op}: {sum(1 for m in cands if m.op == op)}")
        return None
    copy_file = copy_dir / rel
    if not copy_file.is_file() or copy_file.read_text(encoding="utf-8", newline="") != text:
        raise SystemExit(f"copy of {rel} does not match the worktree; the copy step failed")
    lines_split = text.split("\n")
    # baseline: the unmutated copy must pass and must run at least one test
    base_status, base_failed, base_secs = runner.test(copy_dir, crate, filt)
    log(f"baseline {rel}#{filt}: {base_status} ({base_secs}s)")
    if base_status != "survived":
        raise SystemExit(f"baseline for {rel}#{filt} is {base_status}, not a passing run with tests; "
                         "fix the filter or the crate before mutating")
    if replay_map is not None:
        order = [by_id[i] for i in replay_map if i in by_id]
        missing = [i for i in replay_map if i not in by_id]
        if missing:
            raise SystemExit(f"{len(missing)} mutants of the replay file are not candidates any more: "
                             f"{missing[:3]}; the source changed, run a fresh sample")
        prev = {i: s for i, s in replay_map.items()}
    else:
        order = sorted(cands, key=lambda m: (m.line, m.col, m.op))
        random.Random(args.seed).shuffle(order)
        prev = None
    mutants = []
    runnable = 0
    unbuilt = 0
    max_unb = args.max_unbuildable if args.max_unbuildable is not None else 2 * args.n
    try:
        for m in order:
            if replay_map is None and runnable >= args.n:
                break
            if replay_map is None and unbuilt > max_unb:
                log(f"stopping {rel}: more than {max_unb} unbuildable mutants")
                break
            rec = m.as_dict()
            prev_status = prev.get(m.id) if prev is not None else None
            if prev_status is not None:
                rec["previous_status"] = prev_status
                if prev_status in ("caught", "unbuildable"):
                    rec["status"] = prev_status
                    rec["failed_tests"] = []
                    rec["seconds"] = 0
                    rec["carried"] = True
                    mutants.append(rec)
                    log(f"  {m.id} carried: {prev_status}")
                    continue
            mutate_once(copy_file, text, m, lines_split)
            try:
                status, failed, secs = runner.test(copy_dir, crate, filt)
            finally:
                _write_stamped(copy_file, text)
            rec.update(status=status, failed_tests=failed, seconds=secs)
            mutants.append(rec)
            log(f"  {m.id} {m.op}: {status} ({secs}s)")
            if status == "unbuildable":
                unbuilt += 1
            elif status in ("caught", "survived"):
                runnable += 1
    finally:
        _write_stamped(copy_file, text)
    if replay_map is None and runnable < args.n:
        log(f"only {runnable} runnable mutants were available for {rel}")
    target = {
        "file": rel, "filter": filt, "crate": crate, "candidates": len(cands),
        "baseline": base_status, "mutants": mutants, "summary": summarize(mutants),
    }
    if prev is not None:
        pc = sum(1 for s in prev.values() if s == "caught")
        ps = sum(1 for s in prev.values() if s == "survived")
        target["summary"]["previous_catch_rate"] = (pc / (pc + ps)) if (pc + ps) else None
    return target


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--worktree", default=".", help="the repository worktree (read only)")
    ap.add_argument("--target", action="append", required=True, help="PATH#FILTER, repeatable")
    ap.add_argument("--n", type=int, default=20, help="runnable mutants per target (default 20)")
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--max-unbuildable", type=int, default=None, help="default 2 x n")
    ap.add_argument("--cargo-cmd", default=DEFAULT_CARGO, help="wrapper called as CMD DIR test -p CRATE ...")
    ap.add_argument("--cargo-arg", action="append", default=[], help="extra cargo arg, repeatable (use --cargo-arg=--features)")
    ap.add_argument("--timeout", type=int, default=1800, help="seconds per run")
    ap.add_argument("--scratch", default=DEFAULT_SCRATCH, help="folder for the copy (outside the worktree)")
    ap.add_argument("--json-out", default=None)
    ap.add_argument("--md-out", default=None)
    ap.add_argument("--replay", default=None, help="a previous JSON: same mutants, re-run the non-caught ones")
    ap.add_argument("--list", action="store_true", help="list candidate counts and run nothing")
    args = ap.parse_args(argv)

    def log(msg):
        print(msg, file=sys.stderr, flush=True)

    wt = Path(args.worktree).resolve()
    if not (wt / "Cargo.toml").exists() and not args.list:
        raise SystemExit("--worktree must be the repository worktree (it has a Cargo.toml at the top)")
    targets = [parse_target(t) for t in args.target]
    replay_doc = json.loads(Path(args.replay).read_text(encoding="utf-8")) if args.replay else None
    replay_index = {}
    if replay_doc:
        for t in replay_doc["targets"]:
            replay_index[(t["file"], t["filter"])] = {m["id"]: m["status"] for m in t["mutants"]}
    copy_dir = Path(os.path.expanduser(args.scratch)) / f"{wt.name}-mut"
    hashes = {rel: sha(wt / rel) for rel, _ in targets if (wt / rel).is_file()}
    if not args.list:
        log(f"copying the tracked files of the worktree to the scratch copy")
        make_copy(wt, copy_dir)
    cargo_cmd = os.path.expanduser(args.cargo_cmd)
    runner = Runner(cargo_cmd, args.cargo_arg, args.timeout, log)
    doc = {
        "tool": "dist/autotest/mutate.py", "date": datetime.date.today().isoformat(),
        "seed": args.seed, "per_target": args.n, "cargo": os.path.basename(cargo_cmd),
        "worktree_name": wt.name, "targets": [], "real_tree_unchanged": None,
    }
    json_out = Path(args.json_out or (wt / DEFAULT_JSON))
    md_out = Path(args.md_out or (wt / DEFAULT_MD))
    for rel, filt in targets:
        key = (rel, filt)
        t = run_target(args, wt, rel, filt, copy_dir, runner,
                       replay_index.get(key) if replay_doc else None, log)
        if t is None:
            continue
        doc["targets"].append(t)
        json_out.parent.mkdir(parents=True, exist_ok=True)
        json_out.write_text(json.dumps(doc, indent=2) + "\n", encoding="utf-8")
    if args.list:
        return 0
    doc["real_tree_unchanged"] = all(sha(wt / rel) == h for rel, h in hashes.items())
    json_out.write_text(json.dumps(doc, indent=2) + "\n", encoding="utf-8")
    cmd_text = " ".join(["python3", "dist/autotest/mutate.py"] + [a for a in sys.argv[1:]])
    # no absolute home paths in the committed report
    cmd_text = cmd_text.replace(str(wt), "<worktree>").replace(os.path.expanduser("~"), "~")
    md_out.parent.mkdir(parents=True, exist_ok=True)
    md_out.write_text(render_md(doc, cmd_text), encoding="utf-8")
    log(f"wrote {json_out} and {md_out}")
    return 0 if doc["real_tree_unchanged"] else 3


if __name__ == "__main__":
    sys.exit(main())
