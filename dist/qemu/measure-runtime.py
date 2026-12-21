#!/usr/bin/env python3
"""Measure how an IYAKKI image behaves while it runs, in QEMU (F-PERF-01; docs/development/PERFORMANCE.md).

    IYAKKI_QEMU_ROOT_KEY=KEY IYAKKI_CLIENT=BIN python3 dist/qemu/measure-runtime.py IMAGE_DIR [--out results.json] [--window 30] [--ram 4096]

Boots IMAGE_DIR (images/bzImage + images/rootfs.cpio.zst, built with the root door's public key) as the default image on a data volume, pairs through developer
mode, then measures through the dev client and the root door (dist/qemu/session_lib.py):

  boot_to_sign_in_s        kernel clock of the line "shell: first picture on screen" (the serial log)
  pid1_idle_cpu_pct        process 1 (the core), percent of one core over --window seconds at the Home screen, nobody touching anything
  pid1_top_thread_cpu_pct  the busiest thread of process 1 in the same window (the per-thread table is in `idle.pid1_threads`)
  ui_idle_cpu_pct          the UI program (comm iyakki-ui), same window
  idle_write_kib_s_total   KiB a second written to the disks (/proc/diskstats) in the window
  idle_write_kib_s_top_process  the busiest writer (/proc/PID/io write_bytes), KiB a second
  idle_ram_mib             MemTotal - MemAvailable at the end of the idle window
  app_open_ms_max          the slowest of five apps from the click on its tile to the first state that shows it (includes one dev round trip, see `apps`)
  ui_cpu_pointer_pct       the UI program while the pointer moves over three open apps
  ui_event_max_ms          the longest `slow tick|event in APP: N ms` line in the guest log while the pointer moves (0 when there is none, which is a measurement)
  ui_event_p95_ms          the p95 of the host's own "event stats" line (only an image that prints it; otherwise the metric is left out: unmeasured)

A metric that could not be read is left OUT of `metrics` and named in `unmeasured` with the reason; the checker (dist/release/check-runtime-budgets.py) then
reports it as unmeasured, never as passed. Exit 0 when the guest was measured (even partly), 2 when it could not be booted.
"""
import argparse, json, os, re, statistics, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
sys.path.insert(0, os.path.join(HERE, "..", "devtest"))

# One snapshot of the guest: every process (pid, name, utime+stime ticks, bytes written), every thread of process 1 and of the UI program, the disks' written
# sectors, uptime and memory. Plain sh, no tools beyond the image's own.
SNAP = r'''
snap() {
  echo "U $(cut -d' ' -f1 /proc/uptime)"
  for p in /proc/[0-9]*; do
    pid=${p#/proc/}; [ -r $p/stat ] || continue
    s=$(cat $p/stat 2>/dev/null) || continue; rest=${s##*) }; set -- $rest
    w=0; [ -r $p/io ] && w=$(sed -n 's/^write_bytes: //p' $p/io 2>/dev/null)
    echo "P $pid $(cat $p/comm 2>/dev/null | tr ' ' '_') $(( ${12:-0} + ${13:-0} )) ${w:-0}"
    case "$(cat $p/comm 2>/dev/null)" in iyakki-ui|iyakki-core|iyakki) ;; *) [ "$pid" = 1 ] || continue ;; esac
    for t in $p/task/[0-9]*; do
      ts=$(cat $t/stat 2>/dev/null) || continue; tr=${ts##*) }; set -- $tr
      echo "T $pid ${t##*/} $(cat $t/comm 2>/dev/null | tr ' ' '_') $(( ${12:-0} + ${13:-0} ))"
    done
  done
  echo "D $(awk '$3 ~ /^(vd[a-z]|sd[a-z]|nvme[0-9]+n[0-9]+|mmcblk[0-9]+)$/ {s+=$10} END {print s+0}' /proc/diskstats)"
  echo "M $(awk '/^MemTotal:/ {t=$2} /^MemAvailable:/ {a=$2} END {print t, a}' /proc/meminfo)"
}
'''


def parse_snap(text):
    d = {"procs": {}, "threads": {}, "up": None, "sectors": 0, "mem": (0, 0)}
    for line in text.splitlines():
        f = line.split()
        if not f:
            continue
        try:
            if f[0] == "U":
                d["up"] = float(f[1])
            elif f[0] == "P":
                d["procs"][int(f[1])] = (f[2], int(f[3]), int(f[4] or 0))
            elif f[0] == "T":
                d["threads"][(int(f[1]), int(f[2]))] = (f[3], int(f[4]))
            elif f[0] == "D":
                d["sectors"] = int(f[1])
            elif f[0] == "M":
                d["mem"] = (int(f[1]), int(f[2]))
        except (ValueError, IndexError):
            continue
    return d


def window(a, b, hz=100):
    """The change between two snapshots as percentages of one core and bytes a second."""
    dt = max(b["up"] - a["up"], 0.001)
    out = {"seconds": round(dt, 1), "procs": [], "pid1_threads": [], "ui_threads": []}
    for pid, (name, ticks, wr) in b["procs"].items():
        if pid in a["procs"]:
            out["procs"].append({"pid": pid, "name": name, "cpu_pct": round((ticks - a["procs"][pid][1]) / hz / dt * 100, 2), "write_bytes_s": round(max(wr - a["procs"][pid][2], 0) / dt, 1)})
    for (pid, tid), (name, ticks) in b["threads"].items():
        if (pid, tid) in a["threads"]:
            row = {"tid": tid, "name": name, "cpu_pct": round((ticks - a["threads"][(pid, tid)][1]) / hz / dt * 100, 2)}
            (out["pid1_threads"] if pid == 1 else out["ui_threads"]).append(row)
    for k in ("pid1_threads", "ui_threads"):
        out[k].sort(key=lambda r: -r["cpu_pct"])
    out["disk_write_bytes_s"] = round(max(b["sectors"] - a["sectors"], 0) * 512 / dt, 1)
    out["ram_used_mib"] = round((b["mem"][0] - b["mem"][1]) / 1024, 1)
    return out


def sample(s, secs):
    """Two snapshots `secs` apart in ONE root command (the clock of the guest measures the window, not this script)."""
    rc, out = s.root(SNAP + 'snap; sleep %d; echo ---; snap' % secs, timeout=secs + 60)
    if rc != 0 or "---" not in out:
        raise RuntimeError("the snapshot command failed (%s): %s" % (rc, out[-200:]))
    first, second = out.split("---", 1)
    return window(parse_snap(first), parse_snap(second))


SLOW = re.compile(r"slow (tick|event) in ([\w\- ]+): (\d+) ms")
STATS = re.compile(r"event stats: app=(\S+) events=(\d+) p50=([\d.]+) p95=([\d.]+) max=([\d.]+)")


def slow_lines(s):
    """The slow lines of the UI program from the serial log and from the system log (both, deduplicated)."""
    text = s.serial()
    rc, more = s.dev("logs", "--system", "-n", "3000")
    if rc == 0:
        text += "\n" + more
    return sorted(set(l.strip() for l in text.splitlines() if SLOW.search(l) or STATS.search(l)))


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[1])
    ap.add_argument("build")
    ap.add_argument("--out")
    ap.add_argument("--window", type=int, default=30)
    ap.add_argument("--ram", type=int, default=4096)
    a = ap.parse_args()
    client = os.environ.get("IYAKKI_CLIENT")
    if not client or not os.access(client, os.X_OK):
        print("measure-runtime: set IYAKKI_CLIENT to a built `iyakki`"); return 2
    if not os.environ.get("IYAKKI_QEMU_ROOT_KEY"):
        print("measure-runtime: set IYAKKI_QEMU_ROOT_KEY (the private key of the image's root door)"); return 2
    import session_lib, session_ui, devui
    work = os.path.join(os.path.expanduser("~"), "iyakki-work", "measure-runtime-run")
    os.makedirs(work, exist_ok=True)
    res = {"date": time.strftime("%Y-%m-%d %H:%M:%S"), "image": os.path.abspath(a.build), "qemu_ram_mib": a.ram, "window_s": a.window, "metrics": {}, "unmeasured": {}}
    m, un = res["metrics"], res["unmeasured"]
    s = None
    for attempt in (1, 2, 3):   # pairing reads a code off the screen by OCR and the UI program may not be up yet: a fresh guest each time, as session-checks.py does
        s = session_lib.Session(os.path.abspath(a.build), client, work, ui_default=True, ram=a.ram)
        try:
            s.boot()
            err = None
            break
        except Exception as e:  # noqa: BLE001
            err = e
            print("measure-runtime: boot attempt %d failed: %s" % (attempt, e), file=sys.stderr)
            s.stop()
    if err:
        print("measure-runtime: the guest could not be booted and paired: %s" % err); return 2
    try:
        # boot to the sign-in picture: the kernel's own clock on the line the shell prints when it first draws
        ser = s.serial()
        k = re.search(r"\[\s*(\d+\.\d+)\][^\n]*shell: first picture on screen", ser)
        if k:
            m["boot_to_sign_in_s"] = float(k.group(1))
        else:
            un["boot_to_sign_in_s"] = "no 'shell: first picture on screen' line with a kernel clock in the serial log"
        # idle: the Home screen, nothing touched
        session_ui.home(s)
        time.sleep(5)
        idle = sample(s, a.window)
        res["idle"] = idle
        p1 = next((p for p in idle["procs"] if p["pid"] == 1), None)
        ui = max((p for p in idle["procs"] if p["name"].startswith("iyakki-ui")), key=lambda p: p["cpu_pct"], default=None)
        if p1:
            m["pid1_idle_cpu_pct"] = p1["cpu_pct"]
        if idle["pid1_threads"]:
            m["pid1_top_thread_cpu_pct"] = idle["pid1_threads"][0]["cpu_pct"]
        if ui:
            m["ui_idle_cpu_pct"] = ui["cpu_pct"]
        else:
            un["ui_idle_cpu_pct"] = "no process named iyakki-ui (the image runs the UI inside the core?)"
        m["idle_write_kib_s_total"] = round(idle["disk_write_bytes_s"] / 1024, 2)
        w = max(idle["procs"], key=lambda p: p["write_bytes_s"], default=None)
        if w:
            m["idle_write_kib_s_top_process"] = round(w["write_bytes_s"] / 1024, 2)
            res["idle"]["top_writers"] = sorted(idle["procs"], key=lambda p: -p["write_bytes_s"])[:5]
        m["idle_ram_mib"] = idle["ram_used_mib"]
        # five apps: click on the tile, then ask for the state until the app is the one on screen
        opens, tiles = {}, [("Devices & System", "SYSTEM"), ("Devices & System", "STORE"), ("Build", "EDIT"), ("Media", "MEDIA"), ("Devices & System", "DOCTOR")]
        for group, tile in tiles:
            try:
                session_ui.home(s)
                session_ui.click(s, "group " + group, 0.5)
                t0 = time.monotonic()
                session_ui.raw(s, "click", tile)
                end = t0 + 20
                while time.monotonic() < end:
                    # the app is open when the screen is no longer Home (a tile's window title is not always its tile name, DOCTOR for one)
                    if session_ui.state(s).app.lower() != "home":
                        opens[tile] = round((time.monotonic() - t0) * 1000)
                        break
                if tile not in opens:
                    opens[tile] = None
            except Exception as e:  # noqa: BLE001
                opens[tile] = None
                print("measure-runtime: opening %s failed: %s" % (tile, e), file=sys.stderr)
        res["apps"] = opens
        got = [v for v in opens.values() if v is not None]
        if len(got) == len(tiles):
            m["app_open_ms_max"] = max(got)
        elif got:
            un["app_open_ms_max"] = "only %d of %d apps opened (%s)" % (len(got), len(tiles), ", ".join(k for k, v in opens.items() if v is None))
        else:
            un["app_open_ms_max"] = "no app opened"
        # pointer moving with three apps open (each app stays open: the shell keeps them in the dock; the last one is on screen)
        before = set(slow_lines(s))
        a0 = None
        try:
            a0 = sample(s, 1)
        except RuntimeError:
            pass
        moves = 0
        start = time.monotonic()
        g = s.guest
        import threading
        out = {}
        t = threading.Thread(target=lambda: out.update(w=sample(s, a.window)))
        t.start()
        while t.is_alive():
            for dx, dy in ((40, 0), (0, 30), (-40, 0), (0, -30)):
                g._cmd("mouse_move %d %d" % (dx, dy), 0.02)
                moves += 1
        t.join()
        res["pointer"] = {"moves": moves, "seconds": round(time.monotonic() - start, 1)}
        mv = out.get("w")
        if mv:
            ui2 = max((p for p in mv["procs"] if p["name"].startswith("iyakki-ui")), key=lambda p: p["cpu_pct"], default=None)
            if ui2:
                m["ui_cpu_pointer_pct"] = ui2["cpu_pct"]
                res["pointer"]["ui_threads"] = mv["ui_threads"][:6]
                res["pointer"]["pid1_cpu_pct"] = next((p["cpu_pct"] for p in mv["procs"] if p["pid"] == 1), None)
            else:
                un["ui_cpu_pointer_pct"] = "no process named iyakki-ui"
        new = [l for l in slow_lines(s) if l not in before]
        res["pointer"]["slow_lines"] = new[-20:]
        slows = [int(x.group(3)) for l in new for x in [SLOW.search(l)] if x]
        m["ui_event_max_ms"] = max(slows) if slows else 0
        stats = [STATS.search(l) for l in new]
        stats = [x for x in stats if x]
        if stats:
            m["ui_event_p95_ms"] = max(float(x.group(4)) for x in stats)
        else:
            un["ui_event_p95_ms"] = "this image prints no 'event stats' line (the host's histogram, F-PERF-04, is not in it)"
        res["metrics_note"] = "ui_event_max_ms comes from the 50 ms slow lines only: 0 means no event took 50 ms or more"
    finally:
        s.stop()
    if a.out:
        json.dump(res, open(a.out, "w"), indent=1)
    print(json.dumps(res, indent=1))
    return 0


if __name__ == "__main__":
    sys.exit(main())
