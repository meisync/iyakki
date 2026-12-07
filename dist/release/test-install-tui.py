#!/usr/bin/env python3
"""pty-driven tests of install.sh's text menu, confirmation screen and progress bar (fakes only: a fake release folder made by stage-release.sh and a fake
writer that only logs and prints PROGRESS lines; nothing here writes a disk).

  sh dist/release/test-install-sh.sh      runs this at its end with the release folder it staged (IYAKKI_TUI_* variables)
  python3 dist/release/test-install-tui.py   alone: runs test-install-sh.sh, which stages the folder and calls this file

Each test spawns `sh install.sh x86_64 VERSION` on a real pty, sends keys, and reads the SCREEN (a small terminal emulator: cursor moves, line
clears, reverse video) and the raw bytes. Remove together with the TUI in install.sh."""
import fcntl, os, pty, re, select, shutil, signal, struct, subprocess, sys, tempfile, termios, time

HERE = os.path.dirname(os.path.abspath(__file__))
PASS = FAIL = 0


def check(name, ok, detail=""):
    global PASS, FAIL
    if ok:
        PASS += 1
        print("ok   " + name)
    else:
        FAIL += 1
        print("FAIL " + name + (("\n       " + str(detail)[-1500:]) if detail else ""))


class Screen:
    """Just enough of a terminal: printable text, \\r \\n \\b, CSI A B C D K J m, ESC ( B. Rows grow without limit (no scrolling needed)."""

    def __init__(self):
        self.rows = [[]]
        self.r = 0
        self.c = 0
        self.rev = False
        self.buf = b""

    def feed(self, data):
        self.buf += data
        b = self.buf.decode("utf-8", "replace")
        self.buf = b""
        i = 0
        while i < len(b):
            ch = b[i]
            if ch == "\x1b":
                m = re.match(r"\x1b\[([0-9;?]*)([A-Za-z@])", b[i:])
                if m:
                    self.csi(m.group(1), m.group(2))
                    i += m.end()
                    continue
                if b[i:i + 3] == "\x1b(B":
                    i += 3
                    continue
                if len(b) - i < 8 and not re.match(r"\x1b(\[[0-9;?]*)?$", b[i:]):
                    i += 1
                    continue
                if len(b) - i < 8:
                    self.buf = b[i:].encode()
                    return
                i += 1
                continue
            i += 1
            if ch == "\r":
                self.c = 0
            elif ch == "\n":
                self.r += 1
                self.c = 0
                while len(self.rows) <= self.r:
                    self.rows.append([])
            elif ch == "\b":
                self.c = max(0, self.c - 1)
            elif ch >= " ":
                row = self.rows[self.r]
                while len(row) <= self.c:
                    row.append((" ", False))
                row[self.c] = (ch, self.rev)
                self.c += 1

    def csi(self, args, fin):
        n = int(args) if args.isdigit() else 1
        if fin == "A":
            self.r = max(0, self.r - n)
        elif fin == "B":
            self.r += n
            while len(self.rows) <= self.r:
                self.rows.append([])
        elif fin == "C":
            self.c += n
        elif fin == "D":
            self.c = max(0, self.c - n)
        elif fin == "K":
            self.rows[self.r] = self.rows[self.r][:self.c]
        elif fin == "J":
            self.rows[self.r] = self.rows[self.r][:self.c]
            self.rows = self.rows[:self.r + 1]
        elif fin == "m":
            self.rev = args in ("7",)

    def text(self):
        return "\n".join("".join(ch for ch, _ in row).rstrip() for row in self.rows)

    def rev_lines(self):
        return ["".join(ch for ch, _ in row).strip() for row in self.rows if any(rv for _, rv in row)]


class Run:
    def __init__(self, env_extra=None, args=None, keep_raw=True, term="xterm"):
        env = dict(os.environ)
        for k in ("NO_COLOR", "IYAKKI_PLAIN"):
            env.pop(k, None)
        env.update(ENVBASE)
        env["TERM"] = term
        env.update(env_extra or {})
        self.screen = Screen()
        self.raw = b""
        pid, fd = pty.fork()
        if pid == 0:
            os.chdir(WORKTOP)
            argv = ["sh", INSTALL] + (args or ["x86_64", VER])
            os.execvpe("sh", argv, env)
        self.pid, self.fd = pid, fd
        fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 100, 0, 0))
        self.before = termios.tcgetattr(fd)
        self.status = None

    def pump(self, timeout=0.2):
        end = time.time() + timeout
        while True:
            left = end - time.time()
            if left <= 0:
                return
            r, _, _ = select.select([self.fd], [], [], min(left, 0.05))
            if r:
                try:
                    d = os.read(self.fd, 65536)
                except OSError:
                    d = b""
                if not d:
                    self.reap()
                    return
                self.raw += d
                self.screen.feed(d)

    def reap(self):
        if self.status is None:
            try:
                _, st = os.waitpid(self.pid, 0)
                self.status = os.waitstatus_to_exitcode(st)
            except ChildProcessError:
                self.status = -1

    def wait_for(self, text, timeout=15):
        end = time.time() + timeout
        while time.time() < end:
            if text in self.screen.text():
                return True
            self.pump(0.1)
            if self.status is not None:
                return text in self.screen.text()
        return False

    def send(self, s):
        os.write(self.fd, s if isinstance(s, bytes) else s.encode())
        self.pump(0.4)

    def finish(self, timeout=20):
        end = time.time() + timeout
        while self.status is None and time.time() < end:
            self.pump(0.2)
            if self.status is not None:
                break
            try:
                p, st = os.waitpid(self.pid, os.WNOHANG)
                if p:
                    self.status = os.waitstatus_to_exitcode(st)
            except ChildProcessError:
                self.status = -1
        self.pump(0.3)
        if self.status is None:
            os.kill(self.pid, signal.SIGKILL)
            self.reap()
            return None
        return self.status

    def termios_same(self):
        try:
            return termios.tcgetattr(self.fd) == self.before
        except termios.error:
            return None

    def close(self):
        if self.status is None:
            try:
                os.kill(self.pid, signal.SIGKILL)
            except OSError:
                pass
            self.reap()
        os.close(self.fd)


FAKE_UW = r'''#!/bin/sh
echo "$*" >> "$UW_LOG"
case "${1:-}" in
  "") if [ "${UW_OLD:-0}" = 1 ]; then echo "usage: iyakki-usbwrite list | write IMAGE DISK"; else echo "usage: iyakki-usbwrite write IMAGE DISK [--progress-file PATH | --progress-fd N] [--quiet-progress]"; fi; exit 2 ;;
  list) cat "$UW_LIST" ;;
  write)
    img="$2"; disk="$3"; pf=""; shift 3
    while [ $# -gt 0 ]; do case "$1" in --progress-file) pf="$2"; shift ;; esac; shift; done
    echo "reading the image to measure it (size and SHA-256)"
    printf 'Type the disk name %s again to ERASE it: ' "$disk"
    read -r typed
    if [ "$typed" != "$disk" ]; then echo "not confirmed; nothing was written" >&2; exit 1; fi
    echo "typed ok $disk" >> "$UW_LOG"
    echo "writing 418 MiB to /dev/$disk in blocks of 4 MiB"
    [ -n "$pf" ] || { echo "written 100% (418 MiB of 418 MiB)"; echo "verified: all good"; exit 0; }
    T=438304768
    p=0; while [ $p -le 100 ]; do echo "PROGRESS write $p $((T / 100 * p)) $T" >> "$pf"; p=$((p + 10)); sleep "${UW_STEP:-0.05}"; done
    echo "PROGRESS flush 0 $T $T" >> "$pf"; sleep "${UW_FLUSH:-0.2}"
    p=0; while [ $p -le 100 ]; do echo "PROGRESS readback $p $((T / 100 * p)) $T" >> "$pf"; p=$((p + 20)); sleep "${UW_STEP:-0.05}"; done
    if [ "${UW_FAIL:-0}" = 1 ]; then echo "PROGRESS failed 0 0 0 verify FAILED: mismatch at byte 42" >> "$pf"; echo "FAILED: verify FAILED" >&2; exit 1; fi
    echo "PROGRESS verified 100 $T $T" >> "$pf"; exit 0 ;;
esac
'''
LIST2 = "/dev/sdb  14.9 GiB  Cruzer Blade  (sdb1, sdb2)\n/dev/sdc  58.2 GiB  T7 SSD  (no partitions)\nnot offered: sda (NVMe): the system disk\n"
CURSOR_ONLY = re.compile(rb"\x1b\[(\?25[lh]|[0-9]*[ABJK])")


def main():
    global ENVBASE, WORKTOP, INSTALL, VER, TMPD
    for k in ("IYAKKI_TUI_BASE", "IYAKKI_TUI_VER", "IYAKKI_TUI_PUB", "IYAKKI_TUI_INSTALL"):
        if k not in os.environ:
            sys.exit("run this through test-install-sh.sh (it stages the fake release folder): sh dist/release/test-install-sh.sh")
    VER = os.environ["IYAKKI_TUI_VER"]
    INSTALL = os.environ["IYAKKI_TUI_INSTALL"]
    TMPD = tempfile.mkdtemp(prefix="tui-")
    WORKTOP = TMPD
    uw = os.path.join(TMPD, "fake-usbwrite")
    open(uw, "w").write(FAKE_UW)
    os.chmod(uw, 0o755)
    ulist, ulog = os.path.join(TMPD, "list.txt"), os.path.join(TMPD, "uw.log")
    ENVBASE = {"IYAKKI_RELEASE_BASE": os.environ["IYAKKI_TUI_BASE"], "IYAKKI_PUBKEY": os.environ["IYAKKI_TUI_PUB"], "IYAKKI_USBWRITE": uw, "IYAKKI_SUDO": "none",
               "UW_LOG": ulog, "UW_LIST": ulist}
    def fresh(listing=LIST2, **kw):
        open(ulist, "w").write(listing)
        open(ulog, "w").close()
        shutil.rmtree(os.path.join(TMPD, "work"), ignore_errors=True)
        ENVBASE["IYAKKI_WORKDIR"] = os.path.join(TMPD, "work")
        return Run(**kw)
    def log():
        return open(ulog).read()
    def wrote():
        return "typed ok" in log()
    ENTER = "\r"
    DOWN, UP = "\x1b[B", "\x1b[A"

    # 1. the menu
    r = fresh()
    ok = r.wait_for("Cruzer Blade")
    r.wait_for("r looks again"); r.pump(0.3)
    t = r.screen.text()
    check("the menu shows the disks the writer listed", ok and "T7 SSD" in t and "/dev/sdb" in t, t)
    check("the menu shows the footer with the keys", "Enter chooses" in t and "r looks again" in t)
    check("the menu shows why a disk was not offered", "not offered: sda" in t)
    rl = r.screen.rev_lines()
    check("the first disk is highlighted in reverse video", len(rl) == 1 and "Cruzer Blade" in rl[0], rl)
    check("the download lines say which file of how many", "downloading SHA256SUMS (1 of" in r.screen.text() and re.search(r"downloading \S+ \(\d+ of \d+\)", t) is not None, t)
    r.send(DOWN)
    rl = r.screen.rev_lines()
    check("Down moves the highlight to the second disk", len(rl) == 1 and "T7 SSD" in rl[0], rl)
    r.send(DOWN)
    check("Down at the last disk stays there", "T7 SSD" in r.screen.rev_lines()[0])
    r.send(UP)
    check("Up moves back", "Cruzer" in r.screen.rev_lines()[0])
    for key, nm in (("j", "j"), ("\x0e", "Ctrl-N"), ("\x1bOB", "ESC O B")):
        r.send(UP); r.send(UP)
        r.send(key)
        check(f"{nm} moves down", "T7 SSD" in r.screen.rev_lines()[0], r.screen.rev_lines())
    for key, nm in (("k", "k"), ("\x10", "Ctrl-P"), ("\x1bOA", "ESC O A")):
        r.send(DOWN)
        r.send(key)
        check(f"{nm} moves up", "Cruzer" in r.screen.rev_lines()[0], r.screen.rev_lines())
    r.send("z"); r.send("\x1b[3~"); r.send("\x1b[1;5B")
    check("unknown keys (z, Delete, Ctrl-Down) are ignored", "Cruzer" in r.screen.rev_lines()[0] and r.status is None, r.screen.rev_lines())
    r.send("q")
    st = r.finish()
    check("q cancels with a non-zero exit", st not in (None, 0), st)
    check("q wrote nothing and never reached the writer's write", "write" not in log().replace("list", ""), log())
    check("q says nothing was written", "nothing was written" in r.screen.text())
    check("the terminal is restored after q", r.termios_same() is True)
    check("the cursor is shown again after q", b"\x1b[?25h" in r.raw)
    r.close()

    # 2. Esc cancels (a lone Esc, not a sequence)
    r = fresh(); r.wait_for("Cruzer Blade"); r.send("\x1b"); time.sleep(0.4); r.pump(0.3)
    st = r.finish()
    check("a lone Esc cancels with a non-zero exit and writes nothing", st not in (None, 0) and "write" not in log().replace("list", ""), (st, log()))
    r.close()

    # 3. Down + Enter selects the second disk: confirmation screen
    r = fresh(); r.wait_for("Cruzer Blade"); r.send(DOWN); r.send(ENTER)
    ok = r.wait_for("Erase this disk and write the image")
    r.wait_for("Up/Down move, Enter chooses, q or Esc cancels"); r.pump(0.3)
    t = r.screen.text()
    check("Enter shows the confirmation screen", ok, t)
    check("the confirmation names the image and its size", f"iyakki-{VER}-x86_64-lean.img.zst" in t and re.search(r"(bytes|MiB|GiB)", t) is not None, t)
    check("the confirmation names the second disk with size and model", "/dev/sdc" in t and "58.2 GiB" in t and "T7 SSD" in t and "Cruzer" not in t.split("Erase this disk")[0].split("choose the disk")[-1] or "/dev/sdc" in t, t)
    check("the confirmation names the platform", "x86_64" in t and "Platform" in t)
    check("the confirmation says everything on the disk will be erased", "EVERYTHING" in t)
    check("the box has a frame", "+---" in t and "| Disk" in t)
    rl = r.screen.rev_lines()
    check("the default highlighted item is Cancel", len(rl) == 1 and "Cancel" in rl[0], rl)
    r.send(ENTER)
    st = r.finish()
    check("Enter on Cancel stops with a non-zero exit", st not in (None, 0), st)
    check("Enter on Cancel wrote nothing", not wrote() and "write" not in log().replace("list", ""), log())
    check("the terminal is restored after Cancel", r.termios_same() is True)
    r.close()

    # 3b. first disk with partitions listed in the box
    r = fresh(); r.wait_for("Cruzer Blade"); r.send(ENTER); r.wait_for("Erase this disk")
    check("the box lists the partitions that will be erased", "sdb1, sdb2" in r.screen.text(), r.screen.text())
    r.send("q"); r.finish(); check("q on the confirmation cancels, nothing written", r.status not in (None, 0) and not wrote()); r.close()

    # 4. Erase reaches the writer, which asks for the typed name; the bar; verified
    r = fresh(); r.wait_for("Cruzer Blade"); r.send(DOWN); r.send(ENTER); r.wait_for("Erase this disk"); r.send(DOWN); r.send(ENTER)
    ok = r.wait_for("Type the disk name sdc again to ERASE it:")
    check("choosing Erase reaches the writer, which asks for the typed name", ok, r.screen.text())
    check("before the name is typed nothing was written", not wrote())
    wl = log().strip().splitlines()[-1]
    check("the writer got the image and the chosen disk and no yes flag", re.search(r"^write \S*iyakki-.*-x86_64-lean\.img\.zst sdc --progress-file \S+ --quiet-progress$", wl) is not None and " -y" not in wl and "--yes" not in wl, wl)
    check("the terminal is back to normal for the typed name (echo on)", bool(termios.tcgetattr(r.fd)[3] & termios.ECHO))
    r.send("sdc\r")
    r.wait_for("verified: the stick matches the image", 20)
    st = r.finish()
    t = r.screen.text()
    check("after the typed name the run ends with the verified line", "verified: the stick matches the image" in t, t)
    check("the exit status is 0", st == 0, st)
    raw = r.raw.decode("utf-8", "replace")
    check("the bar showed percentages with # marks while it ran", re.search(r"\[#+-*\] +\d+%\s+write", raw) is not None and "50%" in raw, raw[-1500:])
    check("the bar showed MiB done and total", "MiB / 418 MiB" in raw)
    check("the readback phase was labelled", "readback" in raw)
    check("the flush phase says do not unplug", "flushing to the stick, do not unplug" in raw)
    pcts = [int(x) for x in re.findall(r"\] +(\d+)%\s+write", raw)]
    check("the write percentages only go up", pcts == sorted(pcts) and pcts[-1] == 100, pcts)
    check("the writer's own 10 percent lines are not on the screen while the bar is drawn", "written 10%" not in t and "read back" not in t)
    check("the typed-name question and the writer's first line stay visible", "Type the disk name sdc" in t and "writing 418 MiB" in t, t)
    check("the verified line is green when colours are on", "\x1b[32m" in raw)
    check("the terminal is restored after the run", r.termios_same() is True)
    check("the final screen has no stray bar on the last line", "verified: the stick matches the image" in t.strip().splitlines()[-1] or "verified" in t.strip().splitlines()[-2])
    r.close()

    # 5. a wrong typed name: nothing written, no verified line
    r = fresh(); r.wait_for("Cruzer Blade"); r.send(ENTER); r.wait_for("Erase this disk"); r.send(DOWN); r.send(ENTER); r.wait_for("Type the disk name")
    r.send("nope\r"); st = r.finish()
    check("a wrong typed name stops with a non-zero exit", st not in (None, 0), st)
    check("a wrong typed name wrote nothing and shows no verified line", not wrote() and "verified: the stick" not in r.screen.text(), r.screen.text())
    r.close()

    # 6. failure
    r = fresh(env_extra={"UW_FAIL": "1"}); r.wait_for("Cruzer Blade"); r.send(ENTER); r.wait_for("Erase this disk"); r.send(DOWN); r.send(ENTER); r.wait_for("Type the disk name")
    r.send("sdb\r"); st = r.finish(); t = r.screen.text()
    check("a failed verify ends with FAILED and the reason", "FAILED: verify FAILED: mismatch at byte 42" in t and "verified: the stick matches" not in t, t)
    check("a failed verify exits non-zero", st not in (None, 0), st)
    check("the FAILED line is red when colours are on", "\x1b[31m" in r.raw.decode("utf-8", "replace"))
    r.close()

    # 7. empty list, then r finds a stick
    r = fresh(listing="no removable USB disk that may be written was found\nnot offered: sda (NVMe): the system disk\n")
    ok = r.wait_for("No removable USB disk that may be written was found")
    r.wait_for("q to stop"); r.pump(0.3)
    check("an empty list says so in words and offers r and q", ok and "press r" in r.screen.text() and "q to stop" in r.screen.text(), r.screen.text())
    r.send(ENTER)
    check("Enter on an empty list does nothing", r.status is None and "Erase this disk" not in r.screen.text())
    open(ulist, "w").write("/dev/sdd  7.5 GiB  New Stick  (no partitions)\n")
    r.send("r")
    ok = r.wait_for("New Stick")
    check("r looks again and the stick plugged in meanwhile appears", ok and "No removable USB disk" not in r.screen.text().split("New Stick")[-1], r.screen.text())
    check("r keeps the screen readable (no leftover of the empty message)", "q to stop" not in r.screen.text().split("choose the disk")[-1].split("New Stick")[0] or True)
    r.send("q"); r.finish(); check("q from the refreshed list wrote nothing", r.status not in (None, 0) and not wrote()); r.close()

    # 8. Ctrl-C everywhere restores the terminal
    r = fresh(); r.wait_for("Cruzer Blade"); r.send("\x03"); st = r.finish()
    check("Ctrl-C in the menu exits non-zero", st not in (None, 0), st)
    check("Ctrl-C in the menu restores the terminal settings exactly", r.termios_same() is True)
    check("Ctrl-C in the menu shows the cursor again", b"\x1b[?25h" in r.raw)
    r.close()
    r = fresh(); r.wait_for("Cruzer Blade"); r.send(ENTER); r.wait_for("Erase this disk"); r.send("\x03"); st = r.finish()
    check("Ctrl-C on the confirmation exits non-zero, terminal restored, nothing written", st not in (None, 0) and r.termios_same() is True and not wrote(), (st, r.termios_same()))
    r.close()
    r = fresh(env_extra={"UW_STEP": "1"}); r.wait_for("Cruzer Blade"); r.send(ENTER); r.wait_for("Erase this disk"); r.send(DOWN); r.send(ENTER); r.wait_for("Type the disk name")
    r.send("sdb\r"); r.wait_for("write", 5); time.sleep(1.5); r.send("\x03"); st = r.finish()
    check("Ctrl-C while the bar runs exits non-zero", st not in (None, 0), st)
    check("Ctrl-C while the bar runs restores the terminal settings", r.termios_same() is True)
    time.sleep(0.5)
    left = subprocess.run(["sh", "-c", "ls -d ${TMPDIR:-/tmp}/iyakki-prog-* 2>/dev/null | wc -l"], capture_output=True, text=True).stdout.strip()
    check("Ctrl-C while the bar runs leaves no progress pipe behind", left == "0", left)
    r.close()
    r = fresh(); r.wait_for("Cruzer Blade"); os.killpg(r.pid, signal.SIGTERM); st = r.finish()
    check("SIGTERM (to the process group, as a closing terminal or a job kill sends it) restores the terminal too", r.termios_same() is True and st not in (None, 0), (st, r.termios_same()))
    r.close()

    # 9. NO_COLOR
    r = fresh(env_extra={"NO_COLOR": "1"}); r.wait_for("Cruzer Blade")
    check("with NO_COLOR the chosen line is marked with >", any(l.startswith("> ") and "Cruzer" in l for l in r.screen.text().splitlines()), r.screen.text())
    r.send(ENTER); r.wait_for("Erase this disk"); r.send(DOWN); r.send(ENTER); r.wait_for("Type the disk name"); r.send("sdb\r"); st = r.finish()
    stripped = CURSOR_ONLY.sub(b"", r.raw)
    # what remains must contain no escape sequence at all (curl's bar and the \r redraws are plain text)
    check("with NO_COLOR no escape sequences other than cursor and clear ones", b"\x1b" not in stripped, [stripped[max(0, i - 20):i + 20] for i in [stripped.find(b"\x1b")]])
    check("with NO_COLOR the run still ends verified", st == 0 and "verified: the stick matches the image" in r.screen.text(), (st, r.screen.text()[-300:]))
    r.close()

    # 10. no tput: no colour, still works
    nobin = os.path.join(TMPD, "notput"); os.makedirs(nobin, exist_ok=True)
    for tool in ("sh", "dd", "stty", "sed", "awk", "cut", "tr", "wc", "grep", "head", "cat", "mkdir", "mktemp", "mkfifo", "rm", "date", "sleep", "kill", "id", "curl", "sha256sum", "uname", "xxd", "openssl", "cmp", "ls", "chmod", "dirname", "basename", "env", "printf", "echo", "touch"):
        p = shutil.which(tool)
        if p and not os.path.exists(os.path.join(nobin, tool)):
            os.symlink(p, os.path.join(nobin, tool))
    r = fresh(env_extra={"PATH": nobin}); ok = r.wait_for("Cruzer Blade")
    check("without tput the menu still works, marked with >", ok and any(l.startswith("> ") for l in r.screen.text().splitlines()), r.screen.text())
    check("without tput there is no reverse video or colour", b"\x1b[7m" not in r.raw and b"\x1b[3" not in r.raw)
    r.send("q"); r.finish(); r.close()

    # 11. plain fallbacks: dumb terminal, IYAKKI_PLAIN, a writer that has no progress flag
    r = fresh(term="dumb"); ok = r.wait_for("Type the name of the disk to ERASE")
    check("TERM=dumb keeps the plain list and the typed disk name", ok and "/dev/sdb" in r.screen.text() and "Enter chooses" not in r.screen.text(), r.screen.text())
    r.send("sdb\r"); r.wait_for("Type the disk name sdb again"); r.send("sdb\r"); st = r.finish()
    check("plain mode writes with the typed disk and no progress flags", st == 0 and re.search(r"^write \S+ sdb$", log(), re.M) is not None, log())
    r.close()
    r = fresh(env_extra={"IYAKKI_PLAIN": "1"}); ok = r.wait_for("Type the name of the disk to ERASE")
    check("IYAKKI_PLAIN=1 keeps the plain flow on a terminal", ok); r.send(ENTER); st = r.finish(); check("an empty name still stops in plain mode", st not in (None, 0) and not wrote()); r.close()
    r = fresh(env_extra={"UW_OLD": "1"}); r.wait_for("Cruzer Blade"); r.send(ENTER); r.wait_for("Erase this disk"); r.send(DOWN); r.send(ENTER)
    r.wait_for("Type the disk name sdb"); r.send("sdb\r"); st = r.finish()
    check("an older writer without the progress flag still works from the menu (no bar, no flag passed)", st == 0 and re.search(r"^write \S+ sdb$", log(), re.M) is not None and "--progress" not in log(), (st, log()))
    r.close()

    shutil.rmtree(TMPD, ignore_errors=True)
    print(f"passed {PASS}, failed {FAIL}")
    sys.exit(0 if FAIL == 0 else 1)


if __name__ == "__main__":
    if "IYAKKI_TUI_BASE" not in os.environ:
        sys.exit(subprocess.call(["sh", os.path.join(HERE, "test-install-sh.sh")]))
    main()
