#!/usr/bin/env python3
"""Boot ONE QEMU guest of the gate image (default UI program, root door, developer mode on, this computer paired) and keep it up.

Python snippets dropped as OUT/cmd.py are run with `s` (the Session of dist/qemu/session_lib.py), `P` (print and log) and the helpers of corecall.py;
their output lands in OUT/cmd.out and OUT/cmd.py is removed. `touch OUT/stop` ends the guest. Host ports 22000-22999 only (lane rule).
Usage: IYAKKI_CLIENT=... IYAKKI_QEMU_ROOT_KEY=... guest_repl.py OUT_DIR [BUILD_DIR]
"""
import io, os, random, socket, sys, time, traceback, contextlib
HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", "..", ".."))
sys.path.insert(0, os.path.join(ROOT, "dist", "qemu")); sys.path.insert(0, os.path.join(ROOT, "dist", "devtest")); sys.path.insert(0, HERE)
import qemu_guest, session_lib  # noqa: E402


def _port22():
    for _ in range(200):
        p = random.randint(22000, 22990)
        s = socket.socket()
        try:
            s.bind(("127.0.0.1", p)); s.bind  # noqa
            s2 = socket.socket()
            try:
                s2.bind(("127.0.0.1", p + 1))
            finally:
                s2.close()
            return p
        except OSError:
            continue
        finally:
            s.close()
    raise RuntimeError("no free port in 22000-22999")


qemu_guest.Guest._free_port = staticmethod(_port22)
out = os.path.abspath(sys.argv[1]); os.makedirs(out, exist_ok=True)
build = sys.argv[2] if len(sys.argv) > 2 else "/mnt/iyakki-build/target-main/buildroot-pc-push"
log = open(os.path.join(out, "driver.log"), "a")


def P(*a):
    t = " ".join(str(x) for x in a)
    print(t, flush=True); log.write(t + "\n"); log.flush()


# IYAKKI_QEMU_EXTRA: more QEMU arguments (space separated), for example a USB controller that a stick is plugged into later through the monitor
extra = os.environ.get("IYAKKI_QEMU_EXTRA", "").split() or None
s = session_lib.Session(build, os.environ["IYAKKI_CLIENT"], out, ui_default=True, extra_qemu=extra)
try:
    s.boot(); P("booted; shell_ok", s.shell_ok, "port", s.guest.port, "home", s.home)
    open(os.path.join(out, "ready"), "w").write("%d %s\n" % (s.guest.port, s.home))
    g = {"s": s, "P": P, "out": out, "time": time, "os": os, "sys": sys}
    while not os.path.exists(os.path.join(out, "stop")):
        c = os.path.join(out, "cmd.py")
        if os.path.exists(c):
            src = open(c).read(); os.remove(c)
            buf = io.StringIO()
            with contextlib.redirect_stdout(buf):
                try:
                    exec(compile(src, "cmd.py", "exec"), g)
                except BaseException:
                    traceback.print_exc(file=buf)
            open(os.path.join(out, "cmd.out"), "w").write(buf.getvalue()); open(os.path.join(out, "cmd.done"), "w").write("1")
        time.sleep(0.5)
finally:
    try:
        open(os.path.join(out, "serial.log"), "w").write(s.serial())
    finally:
        s.stop()
