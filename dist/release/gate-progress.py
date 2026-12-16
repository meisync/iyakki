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

Failed tests are named at once (docs/development/GATE-STABILITY.md): the bar says `FAILED SO FAR: 2 (a::one, b::two)` and OUT/<layer>.failed-so-far.txt
holds every name with its program, written when libtest prints the FAILED line, not at the end of the layer.
A failure of the machine is told from a failure of the code: `--classify LOG NAME...` prints `NAME<TAB>CODE` or `NAME<TAB>ENVIRONMENT <KIND>` from the
test's own output section (KIND: ENOSPC, SUN_LEN, ADDR_IN_USE, FD_LIMIT, NO_MEMORY, TIMEOUT). With --stop-on-enospc a full disk ends the run early:
when a --watch-free folder has under --min-free-gb (default 2) free, or the tests print `No space left on device` while a watched folder is nearly
full, OUT/ENVIRONMENT.txt gets the reason and the failed names so far, the process group named in --kill-group-file gets SIGTERM, and the exit code is 28.
"""
import argparse, json, os, re, signal, sys, threading, time

RUNNING = re.compile(r"^\s*Running (?:unittests )?(\S+)(?: \((\S+)\))?")
RESULT = re.compile(r"^test (.+?) \.\.\. (ok|FAILED|ignored|bench.*)$")
SLOW = re.compile(r"^test (.+?) has been running for over \d+ seconds$")
FINAL = re.compile(r"^test result: ")
SECTION = re.compile(r"^---- (.+) stdout ----$")
ENOSPC = re.compile(r"No space left on device|os error 28\b|StorageFull")
# what the machine did, not the code; the first match in this order names the kind (a full disk also causes timeouts and refused sockets, so it is first)
ENV_KINDS = (
    ("ENOSPC", ENOSPC),
    ("SUN_LEN", re.compile(r"SUN_LEN|path too long for Unix domain socket|sun_path")),
    ("ADDR_IN_USE", re.compile(r"Address already in use|AddrInUse|os error 98\b|os error 48\b")),
    ("FD_LIMIT", re.compile(r"Too many open files|os error 24\b")),
    ("NO_MEMORY", re.compile(r"Cannot allocate memory|os error 12\b|memory allocation of \d+ bytes failed")),
    ("TIMEOUT", re.compile(r"timed out|deadline has elapsed|TimedOut|did not (?:\w+ ){1,6}(?:in time|within)")),
)
EXIT_ENVIRONMENT = 28   # the exit code of a run stopped for the machine's sake (ENOSPC is errno 28)


def classify(text, alone=False):
    """The kind of machine trouble a failure's output shows (ENOSPC, SUN_LEN, ADDR_IN_USE, FD_LIMIT, NO_MEMORY, TIMEOUT), or None: a failure of the code.
    alone: the test ran by itself, so there was no load and a timeout is not the machine's doing."""
    for kind, rx in ENV_KINDS:
        if alone and kind == "TIMEOUT":
            continue
        if rx.search(text or ""):
            return kind
    return None


def classify_log(lines, names, alone=False):
    """{name: "CODE" | "ENVIRONMENT <KIND>"} from each test's `---- name stdout ----` section of a cargo test log. A name with no section is CODE
    (nothing says the machine did it)."""
    sections, cur = {}, None
    for raw in lines:
        line = raw.rstrip("\n")
        m = SECTION.match(line)
        if m:
            cur = m.group(1)
            sections.setdefault(cur, [])
        elif line == "failures:" or line.startswith("test result: "):
            cur = None
        elif cur is not None:
            sections[cur].append(line)
    out = {}
    for n in names:
        kind = classify("\n".join(sections.get(n, [])), alone)
        out[n] = f"ENVIRONMENT {kind}" if kind else "CODE"
    return out


def free_gb(path):
    """Free space of the volume that holds path (the nearest folder that exists), in GB; None when it cannot be told."""
    p = path
    while p and not os.path.exists(p) and p != os.path.dirname(p):
        p = os.path.dirname(p)
    try:
        st = os.statvfs(p or "/")
    except OSError:
        return None
    return st.f_bavail * st.f_frsize / (1 << 30)


class EnvWatch:
    """Is the disk full? check() gives the reason in words, or None. A watched folder under the floor is enough; the words `No space left on device`
    in the output count only when a watched folder is nearly full too (under five floors), or when nothing is watched and they came three times:
    a test ABOUT a full disk prints them on a roomy machine."""

    def __init__(self, dirs, min_free_gb=2.0, free=free_gb):
        self.dirs, self.min, self.free = list(dirs), float(min_free_gb), free
        self.said, self.first = 0, ""

    def feed(self, line):
        if ENOSPC.search(line):
            self.said += 1
            self.first = self.first or line.strip()[:200]

    def check(self):
        frees = [(d, self.free(d)) for d in self.dirs]
        for d, g in frees:
            if g is not None and g < self.min:
                return f"ENOSPC: {d} has {g:.1f} GB free (under {self.min:g} GB)"
        if not self.said:
            return None
        near = [(d, g) for d, g in frees if g is not None and g < 5 * self.min]
        if near:
            return f"ENOSPC: the tests print `No space left on device` ({self.said} time(s), first: {self.first}) and {near[0][0]} has {near[0][1]:.1f} GB free"
        if not self.dirs and self.said >= 3:
            return f"ENOSPC: the tests print `No space left on device` ({self.said} times, first: {self.first})"
        return None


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
        self.failed = []          # names of tests that printed FAILED (2026-12-15: the bar counted programs finished, not passed)
        self.failed_in = []       # the program each of them ran in
        self.stopped = None       # the reason the run was stopped for the machine's sake (EnvWatch.check)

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
            if m.group(2) == "FAILED":
                self.failed.append(m.group(1))
                self.failed_in.append(self.prog or "?")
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
        s += f"  FAILED SO FAR: {len(self.failed)} ({self.failed_words()})" if self.failed and not final else ""
        if self.stopped:
            return s + f"  STOPPED: ENVIRONMENT ({self.stopped}); this is the machine, not the code"
        if final:
            return s + ("  finished, " + (f"{len(self.failed)} TESTS FAILED (programs finished is not passed)" if self.failed else "no test failed"))
        if self.prog:
            n = f", {self.tests_in_program} tests done" if self.tests_in_program else ""
            s += f"  now: {self.prog} ({hm(now - self.prog_start)}{n})"
        return s


def failed_words(self):
    """The failed names for the bar: all of them up to five, else the newest three and where the rest is."""
    if len(self.failed) <= 5:
        return ", ".join(self.failed)
    return f"newest: {', '.join(self.failed[-3:])}; all in {self.layer}.failed-so-far.txt"


Progress.failed_words = failed_words


def write_failed(d, p):
    """OUT/<layer>.failed-so-far.txt: `name<TAB>(program)` per failed test, rewritten whole (an old run's file never survives)."""
    os.makedirs(d, exist_ok=True)
    tmp = os.path.join(d, f".{p.layer}.failed-so-far.tmp")
    with open(tmp, "w") as f:
        f.write("".join(f"{n}\t({prog})\n" for n, prog in zip(p.failed, p.failed_in)))
    os.replace(tmp, os.path.join(d, f"{p.layer}.failed-so-far.txt"))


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
    ap.add_argument("--classify", nargs="+", metavar=("LOG", "NAME"), help="print `NAME<TAB>CODE|ENVIRONMENT KIND` for each failed test NAME of a cargo test LOG and exit")
    ap.add_argument("--alone", action="store_true", help="with --classify: the log is of tests run one at a time, so a timeout is not excused as load")
    ap.add_argument("--stop-grace", type=float, default=30, help="seconds a stopped run may take to end its output before this tool exits anyway")
    ap.add_argument("--stop-on-enospc", action="store_true", help="a full disk ends the run: ENVIRONMENT.txt, SIGTERM to the group of --kill-group-file, exit 28")
    ap.add_argument("--watch-free", action="append", default=[], metavar="DIR", help="a folder whose volume must keep --min-free-gb free (repeat)")
    ap.add_argument("--min-free-gb", type=float, default=2.0)
    ap.add_argument("--kill-group-file", metavar="FILE", help="a file with the process group id of the test run (read when the run must stop)")
    a = ap.parse_args(argv)
    if a.classify:
        names = a.classify[1:]
        got = classify_log(open(a.classify[0], errors="replace"), names, a.alone)
        for n in names:
            print(f"{n}\t{got[n]}")
        return 0
    if a.count_json:
        print(count_json(open(a.count_json, errors="replace")))
        return 0
    logs = [open(p, "a", buffering=1, errors="replace") for p in a.log]
    p = Progress(a.layer, a.total, a.stall_minutes * 60, expected=load_counts(a.tests_file) if a.tests_file else None)
    watch = EnvWatch(a.watch_free, a.min_free_gb)
    write_failed(a.dir, p)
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

    def stop_for_environment(reason):
        """Writes the verdict, ends the test run (its process group) and says so in the logs. Called once."""
        with lock:
            p.stopped = reason
            names = list(p.failed)
            text = (f"ENVIRONMENT: {reason}\nlayer: {a.layer}\nThe run was stopped: this is the machine, not the code. Free space (dist/release/preflight.sh lists what is left), then run the gate again.\n"
                    f"tests that had failed by then ({len(names)}; most are the full disk's doing):\n" + "".join(f"  {n}\n" for n in names))
            with open(os.path.join(a.dir, "ENVIRONMENT.txt"), "w") as f:
                f.write(text)
            for lg in logs:
                lg.write(f"gate-progress: STOPPED: ENVIRONMENT ({reason})\n")
        if a.kill_group_file:
            try:
                pgid = int(open(a.kill_group_file).read().strip())
                if pgid > 1 and pgid != os.getpgrp():
                    os.killpg(pgid, signal.SIGTERM)
            except (OSError, ValueError) as e:
                print(f"gate-progress: the test run could not be stopped ({e}); stop it by hand", file=sys.stderr)

    def check_environment():
        if a.stop_on_enospc and not p.stopped:
            reason = watch.check()
            if reason:
                stop_for_environment(reason)

    def ticker():
        stopped_at = None
        while not stop.wait(a.every):
            check_environment()
            emit()
            if p.stopped:
                stopped_at = stopped_at or time.time()
                if time.time() - stopped_at >= a.stop_grace:
                    # a process outside the group still holds the pipe: do not wait for it
                    emit(final=True)
                    for lg in logs:
                        lg.flush()
                    os._exit(EXIT_ENVIRONMENT)

    emit()
    t = threading.Thread(target=ticker, daemon=True)
    t.start()
    src = sys.stdin if a.input == "-" else open(a.input, errors="replace")
    for line in src:
        with lock:
            for lg in logs:
                lg.write(line if line.endswith("\n") else line + "\n")
            before = len(p.failed)
            said = watch.said
            p.feed(line, time.time())
            watch.feed(line)
            if len(p.failed) != before:
                write_failed(a.dir, p)
        if watch.said != said:
            check_environment()   # the words `No space left on device` just came: look now, not at the next tick
        if p.stopped:
            break
    stop.set()
    check_environment()
    emit(final=True)
    if p.stopped:
        return EXIT_ENVIRONMENT   # the counts of a run that was cut short are not kept
    if a.tests_file:
        save_counts(a.tests_file, p.counts)
    return 0


if __name__ == "__main__":
    sys.exit(main())
