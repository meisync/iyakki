#!/usr/bin/env python3
"""A long-lived QEMU guest for writing scenarios: boots the DEFAULT image once (data volume, paired, root door), then runs every file CMD_DIR/N.py it finds
(with `s` the Session and the helpers of session_ui in scope) and writes CMD_DIR/N.out. Stop it by creating CMD_DIR/stop. Used while the scenarios of
dist/qemu/sdk100_scenarios.py are written; the scenarios themselves boot their own guest.

    TMPDIR=~/iyakki-work/qemu-sdk100/tmp IYAKKI_QEMU_ROOT_KEY=KEY python3 dist/qemu/sdk100_repl.py IMAGE_DIR CMD_DIR [--append WORDS]
"""
import os, sys, time, traceback, io, contextlib
HERE = os.path.dirname(os.path.abspath(__file__)); sys.path.insert(0, HERE)
import session_lib, session_ui, devui  # noqa: E402

def main():
    build, cmd = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
    append = sys.argv[sys.argv.index("--append") + 1] if "--append" in sys.argv else ""
    client = os.environ.get("IYAKKI_CLIENT") or os.path.join(HERE, "..", "..", "target", "debug", "iyakki")
    os.makedirs(cmd, exist_ok=True)
    s = session_lib.Session(build, client, cmd, ui_default=True, append=append)
    s.boot()
    open(os.path.join(cmd, "ready"), "w").write("guest %s ssh %s\n" % (s.guest.port, s.ssh_port))
    done = set()
    g = {k: getattr(session_ui, k) for k in dir(session_ui) if not k.startswith("_")}
    g.update(s=s, session_ui=session_ui, devui=devui, time=time, os=os)
    while not os.path.exists(os.path.join(cmd, "stop")):
        for f in sorted(os.listdir(cmd)):
            if f.endswith(".py") and f not in done:
                done.add(f)
                buf = io.StringIO()
                with contextlib.redirect_stdout(buf):
                    try:
                        exec(compile(open(os.path.join(cmd, f)).read(), f, "exec"), g)
                    except BaseException:  # noqa: BLE001
                        traceback.print_exc(file=buf)
                open(os.path.join(cmd, f[:-3] + ".out"), "w").write(buf.getvalue())
        time.sleep(0.5)
    s.stop()

if __name__ == "__main__":
    main()
