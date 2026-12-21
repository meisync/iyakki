"""pairtest guest: boots the gate image, pairs, then serves exec snippets from cmd/N.py (output cmd/N.out). Host ports 28000-25999 only."""
import os, sys, time, subprocess, traceback, io, contextlib
W = os.path.expanduser("~/iyakki-work/imgpack/qemu")
R = os.path.expanduser("~/iyakki-work/lane-merge-m3")
sys.path.insert(0, R + "/dist/qemu"); sys.path.insert(0, R + "/dist/devtest")
import session_lib
os.environ["TMPDIR"] = W + "/tmp"; os.environ["IYAKKI_DEVTEST_KEEP"] = "1"
os.environ["IYAKKI_QEMU_ROOT_KEY"] = os.path.expanduser("~/.ssh/iyakki_diag")
client = os.path.expanduser("~/iyakki-work/imgpack/progs/client-iyakki")
image = sys.argv[1] if len(sys.argv) > 1 else os.path.expanduser("~/iyakki-work/imgpack/out")
out = W + "/logs"
s = session_lib.Session(image, client, out, ui_default=True)
s.guest.port = 28000; s.guest.web_port = 28500
log = open(out + "/guest.log", "a")
def P(*a):
    t = time.strftime("%H:%M:%S ") + " ".join(str(x) for x in a); print(t, flush=True); log.write(t + "\n"); log.flush()
def put(src, dst):
    key = os.environ["IYAKKI_QEMU_ROOT_KEY"]
    with open(src, "rb") as f:
        r = subprocess.run(["ssh", "-p", str(s.ssh_port), "-i", key, "-o", "BatchMode=yes", "-o", "StrictHostKeyChecking=no", "-o", "UserKnownHostsFile=/dev/null", "-o", "LogLevel=ERROR", "root@127.0.0.1", "cat > %s && chmod 755 %s" % (dst, dst)], stdin=f, capture_output=True, text=True, timeout=600)
    return r.returncode, r.stderr
try:
    s.boot(); P("booted home", s.home, "port", s.guest.port, "ssh", s.ssh_port)
    open(W + "/home.txt", "w").write(s.home)
    open(W + "/READY", "w").write("ok")
    n = 0
    while not os.path.exists(W + "/STOP"):
        f = "%s/cmd/%d.py" % (W, n)
        if os.path.exists(f) and os.path.exists(f + ".go"):
            buf = io.StringIO()
            with contextlib.redirect_stdout(buf):
                try: exec(compile(open(f).read(), f, "exec"), globals())
                except BaseException: traceback.print_exc(file=buf)
            open("%s/cmd/%d.out" % (W, n), "w").write(buf.getvalue()); n += 1
        else: time.sleep(1)
finally:
    open(out + "/serial.log", "w").write(s.serial())
    s.stop(); P("stopped")
