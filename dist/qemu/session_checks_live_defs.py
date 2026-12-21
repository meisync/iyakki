"""Session checks of the hot push (F-SPLIT-02, F-SPLIT-06, docs/development/LIVE-RESTART.md "Hot push"): `iyakki dev push-apps` applies the core program and the UI
program WITHOUT a device restart. Same contract as session_checks_ui_defs.py. They run in this order in ONE guest (the profile `ui_live`, the image runs the UI program
by default) and each depends on the one before:

  live_hot_stock_first_push     a program without the route: the first push is stored for the next start (the old way; run on the stock image, not shown: that it runs after a restart)
  live_hot_three_pushes         the flag by patch, then three pushes in a row: same process id 1, the guest's uptime unbroken, no second boot in the serial log,
                                the program and the build note changed, the shell back (time from the push to the first frame is in the evidence)
  live_hot_ui_only              a change of the UI program only: the core keeps its process and its program, only `iyakki-ui` is a new process
  live_hot_refusals             a program that cannot be started (the old one keeps running); a request without the flag; a delta against a program nobody runs
  live_hot_rollback             a new core that never reports healthy: the watchdog starts the old program again, the block asks for a restart of the device

The builds come from $IYAKKI_LIVE_BUILDS: stock-core and stock-ui (what the image holds), core-A .. core-D (the same build with a different build note: the text
`iyakki-build-note=default-0000000000` edited in the file) and ui-new (the stock UI program with bytes appended). Nothing here builds anything."""
import os, re, time, hashlib

import devui
import live_checks_pure as LP
import session_ui as U
from session_ui import need, state


def _builds():
    d = os.environ.get("IYAKKI_LIVE_BUILDS")
    if not d or not os.path.isdir(d):
        raise devui.Skip("set IYAKKI_LIVE_BUILDS to the folder with stock-core, stock-ui, core-A..D and ui-new")
    return d


def _sha(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def _dev(s, *args, timeout=900):
    """`iyakki dev ...` that answers the approval card on the guest's own screen (the person at the device), the way session_lib.approve_shell does:
    a mouse click on the card's "Approve" button until the command ends."""
    import subprocess
    p = subprocess.Popen([s.client, "dev"] + list(args) + ["--home", s.home], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    s.answer_card(p, "Approve", timeout)
    if p.poll() is None:
        p.kill()
        return 124, "timed out"
    return p.returncode, p.stdout.read()


def _grant_update(s):
    """The update scope of the paired computer. The Developer mode page that grants it is not served to the UI program yet (F-SDK-720), so the test
    sets it the way the page would: in the guest's keys file, as root through the test's own SSH door (a test set-up step, not a path a computer has)."""
    rc, out = s.dev("patch", "list", timeout=30)
    if rc == 0:
        return
    rc, path = s.root("find /var/lib/iyakki /mnt -name keys.json -path '*devmode*' 2>/dev/null | head -1")
    path = path.strip().splitlines()[-1] if path.strip() else ""
    need(rc == 0 and path, "no devmode/keys.json in the guest: %r" % path)
    rc, o = s.root("sed -i 's/\"scopes\": *\\[/\"scopes\":[\"update\",/' %s && grep -c update %s" % (path, path))
    need(rc == 0, "could not add the update scope: %s" % o[-100:])
    for _ in range(5):
        rc, out = s.dev("patch", "list", timeout=30)
        if rc == 0:
            return
        time.sleep(2)
    raise AssertionError("the update scope is not held after the keys file was edited: %s" % out[-200:])


def _status(s):
    """`iyakki dev patch live-status` parsed: flag, pid, uptime, build note, program sha prefix, ui sha prefix, ui pid."""
    rc, out = s.dev("patch", "live-status", timeout=30)
    if rc != 0:
        return None, out
    m1 = re.search(r"flag: (\w+)   blocked: (.*?)   busy: (.*)", out)
    m2 = re.search(r"process id (\d+)   up ([\d.]+) s   (\S+)", out)
    m3 = re.search(r"core program (\w+)   ui program (\w+) \(pid (\w+)\)", out)
    need(m1 and m2 and m3, "live-status printed something else: %r" % out[:300])
    return {"flag": m1.group(1), "blocked": m1.group(2), "busy": m1.group(3), "pid": int(m2.group(1)), "up": float(m2.group(2)), "note": m2.group(3), "core": m3.group(1), "ui": m3.group(2), "ui_pid": m3.group(3)}, out


def _pid1(s):
    rc, out = s.root("cat /proc/1/stat; readlink /proc/1/exe; cut -d' ' -f1 /proc/uptime; ls /run/iyakki/live 2>/dev/null; true")
    need(rc == 0, "no root shell: %s" % out[-120:])
    lines = out.splitlines()
    stat = lines[0].rsplit(")", 1)[1].split()
    return {"start_ticks": stat[19], "exe": lines[1], "uptime": float(lines[2]), "live_dir": lines[3:]}


def _boots(s):
    return s.serial().count("Linux version ")


def _restart_keep_door(s):
    """A hard restart of the guest on the same data volume, then the root door again."""
    import qemu_guest
    need(s.restart_guest(qemu_guest.SCRATCH_PASSWORD), "the guest did not come back with developer mode on")
    g = s.guest
    g._cmd("sendkey n", 1.0); g._cmd("sendkey slash", 1.0); g._cmd("sendkey ctrl-a", 0.5); g._cmd("sendkey delete", 1.0); g._cmd("sendkey esc", 0.5)
    for _ in range(3):
        g._cmd("sendkey f11", 1.0)
    s.shell_ok = True
    g._cmd("hostfwd_add tcp:127.0.0.1:%d-:22" % s.ssh_port, 0.5)
    end = time.time() + 120
    while time.time() < end and s.root("true")[0] != 0:
        time.sleep(3)
    need(s.root("true")[0] == 0, "no root door after the restart")


def _first_frame(s, t0, secs=120):
    """Seconds from t0 until `dev state` answers with a screen again (the UI program is connected and has drawn)."""
    end = time.time() + secs
    last = ""
    while time.time() < end:
        try:
            st = state(s)
            if st.app:
                return time.time() - t0, st.app
        except Exception as e:  # noqa: BLE001
            last = str(e)[:80]
        time.sleep(0.3)
    raise AssertionError("no screen %d s after the push (%s)" % (secs, last))


def check_live_hot_stock_first_push(s):
    b = _builds()
    _grant_update(s)
    st, out = _status(s)
    need(st is None and "without live restart" in out, "the stock program should not know the live status route: %s" % out[:200])
    ev = ["stock program: live-status says: %s" % out.strip()[:140]]
    t0 = time.time()
    rc, out = _dev(s, "push-apps", "--shell", "--bin", os.path.join(b, "core-A"), "--against", os.path.join(b, "stock-core"), timeout=900)
    need(rc == 0, "push-apps exited %s: %s" % (rc, out[-300:]))
    need("Stored for the next start" in out, "the stock program should store it for the next start: %s" % out[-300:])
    ev.append("first push (%.1f s): %s" % (time.time() - t0, [l for l in out.splitlines() if "Not applied" in l or "Stored" in l][0][:160]))
    rc, plist = s.dev("patch", "list")
    line = [l for l in plist.splitlines() if "push-apps" in l]
    need(line and "next start" in line[0], "the pushed program is not stored for the next start: %s" % plist[-300:])
    ev.append("dev patch list: %s" % line[0].strip()[:120])
    ev.append("not shown here: that the stored program RUNS after the restart. This image is a RAM-disk root without the first stage that lays stored layers over the root; the layered images of the Lenovo do (owner, 2026-11-27). The next checks start from an image that already carries the program (what the device runs after that restart).")
    return "\n".join(ev)


def check_live_hot_three_pushes(s):
    b = _builds()
    _grant_update(s)
    ev = []
    t0 = time.time()
    rc, out = _dev(s, "patch", "live-enable", timeout=120)
    need(rc == 0 and "Live restart is on" in out, "live-enable: %s" % out[-300:])
    st, _ = _status(s)
    need(st["flag"] == "on", "the flag is not on after the patch: %s" % st)
    ev.append("flag by patch live-restart-flag (no restart), %.1f s" % (time.time() - t0))
    first = _pid1(s)
    ev.append("before: pid 1 start tick %s exe %s uptime %.0f s" % (first["start_ticks"], first["exe"], first["uptime"]))
    boots0 = _boots(s)
    prev = st
    rows = []
    for name in ("B", "C", "D"):
        f = os.path.join(b, "core-" + name)
        before = _pid1(s)
        tp = time.time()
        rc, out = _dev(s, "push-apps", "--shell", "--bin", f, "--layer", "live-core", *(("--against", os.path.join(b, "core-A")) if name == "B" else ()), timeout=900)
        t_cmd = time.time() - tp
        need(rc == 0, "push %s exited %s: %s" % (name, rc, out[-400:]))
        need("Live: the core answers with the new program" in out, "push %s was not live: %s" % (name, out[-400:]))
        live_line = [l for l in out.splitlines() if l.startswith("Live:")][0]
        t_frame, app = _first_frame(s, tp)
        after = _pid1(s)
        cur, _ = _status(s)
        need(cur["pid"] == 1 and prev["pid"] == 1, "the core is not process 1: %s" % cur)
        need(after["start_ticks"] == first["start_ticks"], "process 1 is a new process after push %s (start tick %s -> %s)" % (name, first["start_ticks"], after["start_ticks"]))
        need(after["uptime"] > before["uptime"], "the guest's uptime went back: %.0f -> %.0f" % (before["uptime"], after["uptime"]))
        need(_boots(s) == boots0, "the serial log shows a second boot after push %s" % name)
        need(cur["core"] == _sha(f)[:12], "the device runs %s, not core-%s" % (cur["core"], name))
        need(cur["note"] != prev["note"], "the build note did not change: %s" % cur["note"])
        rows.append("push %s: command %.1f s, first frame %.1f s after the push began (screen: %s); %s; pid 1 start tick unchanged (%s), uptime %.0f -> %.0f s, serial boots %d, note %s -> %s" % (name, t_cmd, t_frame, app, live_line, after["start_ticks"], before["uptime"], after["uptime"], _boots(s), prev["note"], cur["note"]))
        prev = cur
        try:
            key = U.state(s)
            need(key.app, "no app name on the screen")
        except Exception as e:  # noqa: BLE001
            raise AssertionError("the shell is not back after push %s: %s" % (name, e))
    ev += rows
    rc, out = s.dev("patch", "list")
    ev.append("patches: " + " | ".join(l.strip()[:90] for l in out.splitlines() if "push-apps" in l or "live-restart" in l))
    need(sum("push-apps-core" in l for l in out.splitlines()) <= 2, "more than two core layers are kept: %s" % out)
    return "\n".join(ev)


def check_live_hot_ui_only(s):
    b = _builds()
    before, _ = _status(s)
    p1 = _pid1(s)
    need(before["ui"] != "none" and before["ui_pid"] not in ("None", "null"), "the UI program is not running: %s" % before)
    tp = time.time()
    rc, out = _dev(s, "push-apps", "--shell", "--bin", os.path.join(b, "ui-new"), "--target", "/usr/bin/iyakki-ui", "--against", os.path.join(b, "ui-built"), timeout=600)
    need(rc == 0 and "Live: the UI program answers with the new program" in out, "UI push: %s" % out[-400:])
    t_frame, app = _first_frame(s, tp)
    after, _ = _status(s)
    p2 = _pid1(s)
    need(after["ui"] == _sha(os.path.join(b, "ui-new"))[:12], "the UI program is %s, not ui-new" % after["ui"])
    need(after["ui_pid"] != before["ui_pid"], "the UI program kept its process id")
    need(after["core"] == before["core"] and after["pid"] == before["pid"] and p2["start_ticks"] == p1["start_ticks"], "the core was touched: %s -> %s" % (before, after))
    need(p2["uptime"] > p1["uptime"], "uptime went back")
    return "UI push: %s\nfirst frame %.1f s after the push began (screen: %s); UI process %s -> %s; the core keeps process 1 (start tick %s), its program %s and its note %s" % ([l for l in out.splitlines() if l.startswith("Live:")][0], t_frame, app, before["ui_pid"], after["ui_pid"], p2["start_ticks"], after["core"], after["note"])


def check_live_core_keeps_ui_program(s):
    """F-SDK-1372 (KI-1602) and, as far as a guest without k3s can, F-SDK-1371 (KI-1601): a UI program pushed live is the one a NEW core process starts after a
    live core push. Read from the live folder file `/run/iyakki/live/ui-program` and from the running process (sha256 of /proc/PID/exe), not from a log line.
    The guest has no k3s (the lean image carries none), so the dev cluster alert cannot appear here; the check only shows that none was audited and says so."""
    b = _builds()
    _grant_update(s)
    ev = []
    rc, out = _dev(s, "patch", "live-enable", timeout=120)
    need(rc == 0, "live-enable: %s" % out[-300:])
    cur, _ = _status(s)
    new_ui = _sha(os.path.join(b, "ui-new"))[:12]
    if cur["ui"] != new_ui:
        rc, out = _dev(s, "push-apps", "--shell", "--bin", os.path.join(b, "ui-new"), "--target", "/usr/bin/iyakki-ui", "--against", os.path.join(b, "ui-built"), timeout=600)
        need(rc == 0 and "Live: the UI program answers with the new program" in out, "UI push: %s" % out[-400:])
        _first_frame(s, time.time())
        cur, _ = _status(s)
    need(cur["ui"] == new_ui, "the UI program is %s, not ui-new %s" % (cur["ui"], new_ui))
    rc, f1 = s.root("cat /run/iyakki/live/ui-program 2>&1")
    need(rc == 0 and f1.strip().startswith("/run/iyakki/live/"), "no /run/iyakki/live/ui-program naming the pushed UI program after the UI push: %r" % f1[:160])
    ev.append("after the UI push: /run/iyakki/live/ui-program = %s; running UI sha %s" % (f1.strip(), cur["ui"]))
    pid_before = cur["pid"]
    ui_pid_before = cur["ui_pid"]
    cand = [n for n in ("core-B", "core-C", "core-D", "core-A") if os.path.exists(os.path.join(b, n)) and _sha(os.path.join(b, n))[:12] != cur["core"]]
    need(cand, "no core build that differs from the running one")
    core = os.path.join(b, cand[0])
    against = ["--against", os.path.join(b, "stock-core")] if cur["core"] == _sha(os.path.join(b, "stock-core"))[:12] else []
    tp = time.time()
    rc, out = _dev(s, "push-apps", "--shell", "--bin", core, "--layer", "live-core", *against, timeout=900)
    need(rc == 0 and "Live: the core answers with the new program" in out, "core push: %s" % out[-400:])
    t_frame, app = _first_frame(s, tp)
    after, _ = _status(s)
    need(after["core"] == _sha(core)[:12], "the core is %s, not the pushed %s" % (after["core"], cand[0]))
    need(after["pid"] == 1, "the core is not process 1")
    ev.append("live core push of %s: %.1f s to the first frame (screen: %s); core %s -> %s, pid 1" % (cand[0], t_frame, app, cur["core"], after["core"]))
    rc, f2 = s.root("cat /run/iyakki/live/ui-program 2>&1")
    need(rc == 0 and f2.strip() == f1.strip(), "the record of the pushed UI program is %r after the core push (was %r)" % (f2[:120], f1[:120]))
    need(after["ui"] == new_ui, "after the core push the UI program is %s, not the pushed %s (the image's file again: KI-1602 not fixed)" % (after["ui"], new_ui))
    rc, o = s.root("p=$(ps -o pid,args | awk '/iyakki-ui --socket/ && !/awk/ {print $1; exit}'); echo pid=$p; readlink /proc/$p/exe; sha256sum /proc/$p/exe | cut -c1-12")
    lines = o.strip().splitlines()
    need(rc == 0 and len(lines) >= 3 and lines[2] == new_ui, "the running iyakki-ui process is not the pushed program: %r" % o[:240])
    ev.append("after the core push: ui-program file unchanged, running iyakki-ui = %s (exe %s, %s, was pid %s), the new core started the pushed program, not the image's" % (lines[2], lines[1], lines[0], ui_pid_before))
    aud = [l for l in s.serial().splitlines() if "devcluster.alert" in l or "stopped and was restarted" in l]
    need(not aud, "a dev cluster alert was audited: %s" % (aud[-1][-200:] if aud else ""))
    k3s = s.root("ps | grep -q '[k]3s server' && echo yes || echo no")[1].strip()
    ev.append("no devcluster.alert in the serial log; guest runs k3s: %s (%s)" % (k3s, "so the adoption path was NOT exercised, F-SDK-1371 stays unproven here" if k3s != "yes" else "adoption exercised"))
    return "\n".join(ev)


def _running_build(b, cur):
    """The build file whose bytes are the running core program (the checks before this one pushed several; which one runs depends on the order)."""
    shas = {n: _sha(os.path.join(b, n))[:12] for n in ("stock-core", "core-A", "core-B", "core-C", "core-D") if os.path.exists(os.path.join(b, n))}
    name = LP.running_build(shas, cur["core"])
    need(name, "the running core %s is none of the check builds %s: a delta against it cannot be made" % (cur["core"], shas))
    return os.path.join(b, name), name


def _variant(src, note, tag):
    """A program that was never pushed or run: `src` with another build note, written to the test's temp folder."""
    out = os.path.join(os.environ.get("TMPDIR", "/tmp"), "live-hot-" + tag)
    with open(src, "rb") as f:
        data = f.read()
    with open(out, "wb") as f:
        f.write(LP.with_note(data, note))
    os.chmod(out, 0o755)
    return out


def check_live_hot_refusals(s):
    b = _builds()
    ev = []
    cur, _ = _status(s)
    run_path, run_name = _running_build(b, cur)
    # a file that is not a program: the pack is fine, the exec cannot happen, the old program keeps running
    bad = os.path.join(os.environ.get("TMPDIR", "/tmp"), "live-hot-notelf")
    with open(run_path, "rb") as f:
        data = bytearray(f.read(4096))
    data[0:4] = b"\x7fELF"
    data[18:20] = b"\x00\x00"          # the wrong machine: the kernel refuses it before it replaces anything
    with open(bad, "wb") as f:
        f.write(bytes(data) + b"\0" * 8192)
    rc, out = _dev(s, "push-apps", "--shell", "--bin", bad, "--against", run_path, timeout=300)
    after, _ = _status(s)
    ev.append("a broken program (delta against the running %s): exit %s: %s" % (run_name, rc, out.strip().splitlines()[-1][:200] if out.strip() else ""))
    need(after is not None and after["core"] == cur["core"] and after["pid"] == cur["pid"] and after["blocked"] in ("no", "None"), "the old program is not running after a refused push: %s" % after)
    need(rc != 0 or "answers with the new program" not in out, "the broken program was reported as running")
    # a delta against a program that neither the system nor the core holds is refused by the device before anything is stored. The stranger is made
    # here from the running program with a note nobody ever pushed, so it cannot be the running one, the image's one or one an earlier check pushed.
    stranger = _variant(run_path, "stranger-1-0000000", "stranger-1")
    newer = _variant(run_path, "stranger-2-0000000", "stranger-2")
    need(_sha(stranger)[:12] != cur["core"] and _sha(newer)[:12] != cur["core"], "a made stranger equals the running program")
    rc, out = _dev(s, "push-apps", "--shell", "--bin", newer, "--against", stranger, timeout=300)
    need(rc != 0 and ("not the version this delta was made against" in out or "different program" in out), "a delta against a stranger was not refused: %s" % out[-300:])
    ev.append("a delta against a program nobody runs (made for this check, never pushed): refused (%s)" % out.strip().splitlines()[0][:160])
    rc, plist = s.dev("patch", "list")
    need("stranger" not in plist, "something of the refused pushes was stored: %s" % plist[-200:])
    after2, _ = _status(s)
    need(after2["core"] == cur["core"], "the program changed after refused pushes")
    ev.append("the program is still %s (%s), process id %s" % (after2["core"], after2["note"], after2["pid"]))
    return "\n".join(ev)


def check_live_hot_rollback(s):
    """F-SPLIT-06: a new core that never reports healthy. The guest-side watcher (live_checks_pure.watcher_script) writes down every phase of the live
    restart state file and, when it reads `starting`, makes the health report impossible. The check needs the phases exec, starting and rolled-back in
    that order, the old program running again, and a further live push held back. The new core is made from the program that RUNS now (a delta against
    anything else is refused before an exec, which is why an earlier version of this check never saw a start)."""
    b = _builds()
    cur, _ = _status(s)
    run_path, run_name = _running_build(b, cur)
    import subprocess
    e = _variant(run_path, "pushed-E-000000000", "core-E")
    need(_sha(e)[:12] != cur["core"], "the new core equals the running one")
    w = subprocess.Popen(["ssh", "-p", str(s.ssh_port), "-i", os.environ["IYAKKI_QEMU_ROOT_KEY"], "-o", "BatchMode=yes", "-o", "StrictHostKeyChecking=no", "-o", "UserKnownHostsFile=/dev/null", "-o", "LogLevel=ERROR", "root@127.0.0.1", LP.watcher_script()], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    tp = time.time()
    try:
        rc, out = _dev(s, "push-apps", "--shell", "--bin", e, "--against", run_path, timeout=600)
        try:
            wout = w.communicate(timeout=120)[0]
        except subprocess.TimeoutExpired:
            w.kill()
            wout = w.communicate()[0]
    finally:
        if w.poll() is None:
            w.kill()
    trace = LP.parse_trace(wout)
    ev = ["new core made from the running %s, pushed as a delta: exit %s after %.1f s: %s" % (run_name, rc, time.time() - tp, out.strip().splitlines()[-1][:220] if out.strip() else "")]
    ev.append("state file phases seen by the guest watcher: %s; health report blocked: %s" % (" -> ".join(trace["phases"]), trace["linked"]))
    need(trace["linked"] and "starting" in trace["phases"], "the watcher did not see the new program start (phases %s; push output: %s)" % (trace["phases"], out[-300:]))
    need(rc != 0, "the push was reported as done although the new program never reported healthy")
    need(LP.rollback_seen(trace), "the phases do not show a roll back after the start: %s" % trace["phases"])
    end = time.time() + 90
    st = None
    while time.time() < end:
        st, _ = _status(s)
        if st and st["core"] == cur["core"] and st["blocked"] not in ("no", "None"):
            break
        time.sleep(1.0)
    need(st and st["core"] == cur["core"], "the old program did not come back: %s" % st)
    need(st["pid"] == 1, "not process 1")
    ev.append("the old program runs again (sha %s, note %s), blocked: %s" % (st["core"], st["note"], st["blocked"]))
    f = _variant(run_path, "pushed-F-000000000", "core-F")
    rc, out = _dev(s, "push-apps", "--shell", "--bin", f, "--against", run_path, "--layer", "live-core", timeout=300)
    need("Not applied without a restart" in out or rc != 0, "another live push after a rollback was not held back: %s" % out[-300:])
    ev.append("a new live push after the rollback is held back: %s" % [l for l in out.splitlines() if "restart" in l][:1])
    rc, plist = s.dev("patch", "list")
    ev.append("patch list after the rollback: " + " | ".join(l.strip()[:80] for l in plist.splitlines() if "push-apps" in l))
    need("pushed-E" not in plist, "the rolled back program is listed as stored: %s" % plist[-200:])
    return "\n".join(ev)


def _on_sign_in_screen(st):
    """The screen is the sign-in screen: no top-bar home button and a password field in its words (what `dev state` of the program shows there)."""
    t = st.text().lower()
    return st.app.lower() in ("login", "sign in", "signin") or (not st.button("home") and "password" in t)


def _other_core(s, b, cur):
    """A core build that differs from the running one, and the `--against` for it when the guest still runs the stock one."""
    cand = [n for n in ("core-B", "core-C", "core-D", "core-A") if os.path.exists(os.path.join(b, n)) and _sha(os.path.join(b, n))[:12] != cur["core"]]
    need(cand, "no core build that differs from the running one")
    against = ["--against", os.path.join(b, "stock-core")] if cur["core"] == _sha(os.path.join(b, "stock-core"))[:12] else []
    return os.path.join(b, cand[0]), against


def check_live_hot_stays_signed_in(s):
    """F-SDK-760 (KI-1082): the person who is signed in when the core is pushed live is still signed in after it, with the UI program as the new core
    started it: no sign-in screen. The guest is signed in with the password by the session set-up (the vault key is in the core); the check reads the
    screen before and after, the core's own hand-over window in the data folder and the new core's audit line. Does not cover a person with no vault open."""
    b = _builds()
    _grant_update(s)
    ev = []
    rc, out = _dev(s, "patch", "live-enable", timeout=120)
    need(rc == 0, "live-enable: %s" % out[-300:])
    before = state(s)
    need(not _on_sign_in_screen(before), "the guest is on the sign-in screen before the push: sign the person in first (app %r)" % before.app)
    cur, _ = _status(s)
    core, against = _other_core(s, b, cur)
    ui_before = cur["ui_pid"]
    tp = time.time()
    rc, out = _dev(s, "push-apps", "--shell", "--bin", core, "--layer", "live-core", *against, timeout=900)
    need(rc == 0 and "Live: the core answers with the new program" in out, "core push: %s" % out[-400:])
    t_frame, app = _first_frame(s, tp)
    after_state = state(s)
    need(not _on_sign_in_screen(after_state), "after the live restart the screen is the sign-in screen (app %r): the person was signed out (KI-1082)" % after_state.app)
    after, _ = _status(s)
    need(after["pid"] == 1 and after["core"] == _sha(core)[:12], "the core is not the pushed program in process 1: %s" % after)
    need(after["ui_pid"] != ui_before, "the UI program kept its process id: the new core did not start its own")
    rc, w = s.root("find /var/lib/iyakki /mnt -name live-handover.json 2>/dev/null | head -1 | xargs -r cat")
    need(rc == 0 and '"until"' in w and "password" not in w and "key" not in w, "no hand-over window (or a secret in it): %r" % w[:160])
    log = [l for l in s.serial().splitlines() if "stays signed in" in l]
    need(log, "the new core did not say who stays signed in")
    ev.append("core push: first frame %.1f s after the push began, screen %s (not the sign-in screen); UI process %s -> %s" % (t_frame, app, ui_before, after["ui_pid"]))
    ev.append("hand-over window file: %s" % w.strip()[:120])
    ev.append("new core: %s" % log[-1][-160:])
    ev.append("NOT covered: apps stay open only with the resume switch on (F-SHELL-65); a second signed-in person; a locked vault")
    return "\n".join(ev)


def check_live_hot_children_once(s):
    """F-SDK-761 (KI-1083): the children of the core that are not the UI program (the fan service and the VPN helper when their settings are on, k3s, the
    audio and tile helpers) are the same count after a live core push, and no helper runs twice. Counted from `ps` (children of process 1, by their
    arguments) before and after. Skipped when the guest runs none of them; the evidence names which kinds were present."""
    b = _builds()
    _grant_update(s)
    rc, out = _dev(s, "patch", "live-enable", timeout=120)
    need(rc == 0, "live-enable: %s" % out[-300:])
    count = "ps -o ppid=,args= | awk '$1==1 && ($2 ~ /iyakki$/ && ($3==\"fan-service\" || $3==\"vpn-helper\") || /k3s|pipewire|wireplumber|iyakki-tile-/) && !/awk/' | sed 's/^ *1 //' | sort | uniq -c"
    rc, before = s.root(count)
    need(rc == 0, "ps: %s" % before[-120:])
    rows0 = [l.strip() for l in before.splitlines() if l.strip()]
    if not rows0:
        raise devui.Skip("the guest runs no helper, k3s or tile helper: nothing to adopt (turn the fan service or a VPN helper on, or use a guest with k3s)")
    cur, _ = _status(s)
    core, against = _other_core(s, b, cur)
    tp = time.time()
    rc, out = _dev(s, "push-apps", "--shell", "--bin", core, "--layer", "live-core", *against, timeout=900)
    need(rc == 0 and "Live: the core answers with the new program" in out, "core push: %s" % out[-400:])
    _first_frame(s, tp)
    time.sleep(12)   # the helper supervisor looks every few seconds
    rc, after = s.root(count)
    rows1 = [l.strip() for l in after.splitlines() if l.strip()]
    strip = lambda rows: sorted(r.split(None, 1)[1] if r.split(None, 1)[0].isdigit() else r for r in rows)
    need(strip(rows0) == strip(rows1), "the children of process 1 are not the same kinds after the push:\nbefore %s\nafter %s" % (rows0, rows1))
    need(all(r.split(None, 1)[0] == "1" for r in rows1 if r.split(None, 1)[1].find("k3s") < 0 and "pipewire" not in r and "wireplumber" not in r), "a helper runs twice after the push: %s" % rows1)
    return "children of process 1 before: %s\nafter the live core push (%.1f s): %s" % (rows0, time.time() - tp, rows1)


def check_live_hot_kept_for_next_start(s):
    """F-SDK-763 (KI-1085): the pushed core program is kept for the next start and runs there. Needs a guest that lays stored patch layers over its root
    (the layered image with the first stage, like the Lenovo): after two live pushes (the two layer names, A then B) and a restart of the guest, the program
    that runs is the last one pushed, and `dev patch list` names the layer in use. Skipped on a RAM-disk root, which does not lay layers."""
    b = _builds()
    _grant_update(s)
    # a layered image (stage 1 mounts an overlay as the root); a RAM-disk root is "rootfs" or "tmpfs"
    rc, out = s.root("awk '$2==\"/\" && $3==\"overlay\" {f=1} END {print f ? \"yes\" : \"no\"}' /proc/mounts")
    if "yes" not in out:
        raise devui.Skip("this guest does not lay stored patch layers over its root (a RAM-disk root without the first stage): run it on the layered image")
    rc, out = _dev(s, "patch", "live-enable", timeout=120)
    need(rc == 0, "live-enable: %s" % out[-300:])
    ev = []
    cur, _ = _status(s)
    pushed = None
    for name in ("B", "C"):
        f = os.path.join(b, "core-" + name)
        if _sha(f)[:12] == cur["core"]:
            continue
        against = ["--against", os.path.join(b, "stock-core")] if cur["core"] == _sha(os.path.join(b, "stock-core"))[:12] else []
        tp = time.time()
        rc, out = _dev(s, "push-apps", "--shell", "--bin", f, "--layer", "live-core", *against, timeout=900)
        need(rc == 0 and "Live: the core answers with the new program" in out, "push %s: %s" % (name, out[-400:]))
        _first_frame(s, tp)
        cur, _ = _status(s)
        pushed = f
        rc, plist = s.dev("patch", "list")
        ev.append("push %s kept as: %s" % (name, " | ".join(l.strip()[:80] for l in plist.splitlines() if "push-apps-core" in l)))
    need(pushed, "no pushed build to test with")
    time.sleep(35)   # the new program commits its copy after the health report
    _restart_keep_door(s)
    _first_frame(s, time.time(), 180)
    after, _ = _status(s)
    need(after is not None and after["core"] == _sha(pushed)[:12], "after the restart the core is %s, not the last pushed program %s (the stored layer was not laid over the root)" % (after and after["core"], _sha(pushed)[:12]))
    ev.append("after a restart of the guest the core runs the last pushed program %s (note %s)" % (after["core"], after["note"]))
    return "\n".join(ev)


def check_live_tile_walk_record(s):
    """F-SDK-724: walk every launcher tile of this guest (open, draw, leave) and write the record `tilewalk-WAY.json` next to the evidence. Run the profile twice on
    the same image, once as it boots (the UI program) and once with `iyakki.ui=thread` on the kernel command line (the old way), then
    `python3 dist/qemu/tilewalk.py compare tilewalk-program.json tilewalk-thread.json`: a tile that differs fails. A virtual camera in the guest
    (`IYAKKI_QEMU_CAMERA=1`, set up by the person who runs it) makes the CAMERA tile part of the comparison; without one it is reported as not compared."""
    import json
    import tilewalk
    rc, cmdline = s.root("cat /proc/cmdline")
    need(rc == 0, "no root shell: %s" % cmdline[-120:])
    way = "thread" if "iyakki.ui=thread" in cmdline else "program"
    # F-SDK-4904: with IYAKKI_QEMU_CAMERA=1 the guest is given a v4l2 loopback camera fed with a test frame (virtualcam.py); the walk then asks the guest whether a video
    # device is really there, never trusts the flag (a guest kernel without the module stays "camera not compared")
    import virtualcam
    if os.environ.get("IYAKKI_QEMU_CAMERA") == "1":
        frame = "/tmp/iyakki-virtual-frame.yuyv"
        import base64
        # a small frame (64x48, 8 KB as text) so the command line of the root door stays short; the loopback format taking it is proven only by a run (Manual)
        enc = base64.b64encode(virtualcam.frame_yuyv(0, 64, 48)).decode()
        s.root("echo %s | base64 -d > %s" % (enc, frame), timeout=120)
        for c in virtualcam.camera_plan(frame):
            s.root(c)
    cam = virtualcam.camera_present(s)
    rec = tilewalk.walk(s, way, has_camera=cam)
    need(rec["tiles"], "no tile was walked: Home showed no group buttons")
    path = os.path.join(s.log_dir, "tilewalk-%s.json" % way)
    with open(path, "w") as f:
        json.dump(rec, f, indent=1)
    opened = sum(1 for t in rec["tiles"] if t["opened"])
    bad = ["%s / %s" % (t["group"], t["tile"]) for t in rec["tiles"] if not (t["opened"] and t["drew"] and t["left"]) and not (t["tile"].upper() == "CAMERA" and not cam)]
    ev = "way %s: %d tiles walked, %d opened, record %s" % (way, len(rec["tiles"]), opened, path)
    need(not bad, "%s; tiles that did not open, draw or let the person leave: %s" % (ev, bad))
    return ev + "\ncompare with: python3 dist/qemu/tilewalk.py compare tilewalk-program.json tilewalk-thread.json (the other way's record)"
