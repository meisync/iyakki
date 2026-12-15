#!/usr/bin/env python3
"""A text progress bar for a gate test layer (F-REL-gate-progress).

  cargo test ... 2>&1 | gate-progress.py --layer core --dir OUT --total 660 --log OUT/test.log --log OUT/core.progress.log

Reads the output of `cargo test` as it arrives, copies every line at once to each --log file (so a long layer is visible while it runs, not only at
the end), and every --every seconds (default 30) rewrites OUT/PROGRESS.txt:

  core [██████░░░░] 62%  412/660 test programs  elapsed 2h10  about 1h20 left  now: iyakki-remote render_measure (14 min)

PROGRESS.txt holds one line per layer (the files OUT/.progress-<layer>.line, joined). A test program that shows no new test result for --stall
minutes (default 20) gets a `STALL: <program> <tests still running>` line, in PROGRESS.txt and in the logs (the names come from libtest's
`test X has been running for over 60 seconds` lines). It only reports: it never kills anything.
On a terminal the bar is redrawn in place with \\r; otherwise a plain line is printed when the count changes and every 5 minutes.
Inside a long program the bar still moves: `now:` shows how many tests of the running program finished (`now: iyakki-shell (14 min, 3120 tests done)`), and when
--tests-file FILE (JSON {program: tests}, written at the end of every run) holds the test count of that program from the last run, the percent gets one decimal
and counts the finished share of the running program (60.4%). Without the file no fraction is invented: the percent counts whole programs and only the counter moves.
The total is --total (count of test executables from `cargo test --no-run --message-format json`, see --count-json); without it the bar shows no percent.
"""
import argparse, json, os, re, sys, threading, time

RUNNING = re.compile(r"^\s*Running (?:unittests )?(\S+)(?: \((\S+)\))?")
RESULT = re.compile(r"^test (.+?) \.\.\. (ok|FAILED|ignored|bench.*)$")
SLOW = re.compile(r"^test (.+?) has been running for over \d+ seconds$")
FINAL = re.compile(r"^test result: ")


def hm(secs):
    secs = int(max(0, secs))
    h, m = divmod(secs // 60, 60)
    return f"{h}h{m:02d}" if h else f"{m} min"


def program_name(path, dep):
    """`crates/iyakki-remote/tests/render_measure.rs` -> `iyakki-remote render_measure`; a unit-test binary -> its crate."""
    m = re.match(r"(?:.*/)?crates/([^/]+)/(.*)$", path or "")
    crate, rest = (m.group(1), m.group(2)) if m else (None, path or "")
    t = re.match(r"(?:.*/)?tests/(.+?)(?:\.rs)?$", rest)
    stem = t.group(1) if t else None
    if crate is None and dep and not stem:
        crate = re.sub(r"-[0-9a-f]{8,}$", "", os.path.basename(dep)).replace("_", "-")
    return " ".join(x for x in (crate, stem) if x) or path


class Progress:
    def __init__(self, layer, total=0, stall_secs=1200, start=None, expected=None):
        self.layer, self.total, self.stall_secs = layer, total, stall_secs
        self.expected = expected or {}   # program name -> tests the last run finished in it (load_counts)
        self.counts = {}                 # the same for this run, written at the end (save_counts)
        self.tests_in_program = 0
        self.start = time.time() if start is None else start
        self.done = 0
        self.prog = None          # name of the program running now
        self.prog_start = 0.0
        self.last_result = 0.0
        self.slow = {}            # test name -> True while libtest says it runs long
        self.stalled = set()      # programs already reported

    def feed(self, line, now):
        """Returns the list of lines to add to the logs (a STALL line, once per program)."""
        line = line.rstrip("\n")
        m = RUNNING.match(line)
        if m:
            self.prog, self.prog_start, self.last_result, self.slow = program_name(m.group(1), m.group(2)), now, now, {}
            self.tests_in_program = 0
            return []
        if FINAL.match(line):
            if self.prog:
                self.counts[self.prog] = self.counts.get(self.prog, 0) + self.tests_in_program
            self.done += 1
            self.prog, self.slow = None, {}
            return []
        m = RESULT.match(line)
        if m:
            self.last_result = now
            self.tests_in_program += 1
            self.slow.pop(m.group(1), None)
            return []
        m = SLOW.match(line)
        if m:
            self.slow[m.group(1)] = True
        return []

    def stall(self, now):
        if self.prog and now - self.last_result >= self.stall_secs:
            return f"STALL: {self.prog} (no test result for {hm(now - self.last_result)}) still running: {', '.join(self.slow) or 'names unknown (libtest has not said)'}"
        return None

    def fraction(self):
        """Share (0 to 0.99) of the running program already finished, from the test count the last run had in it; None when that is not known."""
        exp = self.expected.get(self.prog) if self.prog else None
        if not exp or exp <= 0 or self.tests_in_program <= 0:
            return None
        return min(self.tests_in_program / exp, 0.99)

    def bar(self, now, final=False):
        el = now - self.start
        if self.total > 0:
            done = min(self.done, self.total)
            frac = self.fraction()
            if final:
                pct, shown = 100, "100%"
            elif frac is None:
                pct = int(100 * done / self.total)
                shown = f"{pct}%"
            else:
                pct = min(100 * (done + frac) / self.total, 99.9)
                shown = f"{pct:.1f}%"
            fill = int(pct) // 10
            s = f"{self.layer} [{'█' * fill}{'░' * (10 - fill)}] {shown}  {done}/{self.total} test programs  elapsed {hm(el)}"
            if not final and 0 < done < self.total:
                s += f"  about {hm(el / done * (self.total - done))} left"
        else:
            s = f"{self.layer} [{'░' * 10}] ?%  {self.done} test programs done  elapsed {hm(el)}"
        if final:
            return s + "  finished"
        if self.prog:
            n = f", {self.tests_in_program} tests done" if self.tests_in_program else ""
            s += f"  now: {self.prog} ({hm(now - self.prog_start)}{n})"
        return s


def count_json(fh):
    """Number of test executables in the output of `cargo test --no-run --message-format json`."""
    seen = set()
    for raw in fh:
        try:
            j = json.loads(raw)
        except ValueError:
            continue
        if j.get("reason") == "compiler-artifact" and j.get("executable") and j.get("profile", {}).get("test"):
            seen.add(j["executable"])
    return len(seen)


def load_counts(path):
    """The tests per program of the last run (a JSON object); {} when the file is missing or broken."""
    try:
        j = json.load(open(path))
        return {str(k): int(v) for k, v in j.items() if int(v) > 0} if isinstance(j, dict) else {}
    except (OSError, ValueError, TypeError):
        return {}


def save_counts(path, counts):
    """Merges this run's counts into the file (programs this run did not reach keep their old number)."""
    if not path or not counts:
        return
    merged = load_counts(path)
    merged.update(counts)
    tmp = path + ".tmp"
    with open(tmp, "w") as f:
        json.dump(merged, f, indent=1, sort_keys=True)
    os.replace(tmp, path)


def write_status(d, p, now, final=False):
    os.makedirs(d, exist_ok=True)
    text = p.bar(now, final)
    st = p.stall(now)
    with open(os.path.join(d, f".progress-{p.layer}.line"), "w") as f:
        f.write(text + "\n" + (st + "\n" if st else ""))
    names = sorted(n for n in os.listdir(d) if n.startswith(".progress-") and n.endswith(".line"))
    body = "".join(open(os.path.join(d, n)).read() for n in names)
    tmp = os.path.join(d, ".PROGRESS.tmp")
    with open(tmp, "w") as f:
        f.write(body)
    os.replace(tmp, os.path.join(d, "PROGRESS.txt"))
    return text, st


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--layer", default="test")
    ap.add_argument("--dir", required=True)
    ap.add_argument("--total", type=int, default=0)
    ap.add_argument("--count-json", metavar="FILE", help="print the number of test executables in a cargo --message-format json file and exit")
    ap.add_argument("--log", action="append", default=[])
    ap.add_argument("--tests-file", metavar="FILE", help="JSON {program: tests}: read at the start (gives the percent a fraction inside a running program), written at the end")
    ap.add_argument("--every", type=float, default=30)
    ap.add_argument("--stall-minutes", type=float, default=20)
    ap.add_argument("--input", default="-")
    a = ap.parse_args(argv)
    if a.count_json:
        print(count_json(open(a.count_json, errors="replace")))
        return 0
    logs = [open(p, "a", buffering=1, errors="replace") for p in a.log]
    p = Progress(a.layer, a.total, a.stall_minutes * 60, expected=load_counts(a.tests_file) if a.tests_file else None)
    lock, stop = threading.Lock(), threading.Event()
    tty = sys.stderr.isatty()
    state = {"printed_done": -1, "printed_at": 0.0, "stall_logged": set()}

    def emit(final=False):
        now = time.time()
        with lock:
            text, st = write_status(a.dir, p, now, final)
            new_stall = bool(st) and p.prog not in state["stall_logged"]
            if new_stall:
                state["stall_logged"].add(p.prog)
                for lg in logs:
                    lg.write(st + "\n")
        if tty:
            sys.stderr.write("\r" + text + ("  " + st if st else "") + ("\n" if final else "\x1b[K"))
            sys.stderr.flush()
        elif final or new_stall or p.done != state["printed_done"] or now - state["printed_at"] >= 300:
            print(text + (("\n" + st) if st else ""), file=sys.stderr, flush=True)
            state["printed_done"], state["printed_at"] = p.done, now

    def ticker():
        while not stop.wait(a.every):
            emit()

    emit()
    t = threading.Thread(target=ticker, daemon=True)
    t.start()
    src = sys.stdin if a.input == "-" else open(a.input, errors="replace")
    for line in src:
        with lock:
            for lg in logs:
                lg.write(line if line.endswith("\n") else line + "\n")
            p.feed(line, time.time())
    stop.set()
    emit(final=True)
    if a.tests_file:
        save_counts(a.tests_file, p.counts)
    return 0


if __name__ == "__main__":
    sys.exit(main())
