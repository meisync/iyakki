#!/usr/bin/env python3
"""Run two map scenarios of a QEMU guest with one disturbance between them (F-DEV-37, QEMU lane 2, 2026-12-16).

  python3 dist/devtest/run-cycle.py DEVICE BEFORE AFTER --action core-live-restart --map MAP --image VERSION --home HOME --out DIR
                                    --ssh-port PORT --key KEY [--program PATH] [--client PATH]

BEFORE and AFTER are entries of the map (run-rows.py names). BEFORE runs, the action is done in the guest over its root ssh door
(the guest is disposable and was started by the test lane; this tool never touches a paired real machine), the guest is waited for, then AFTER runs.
The result file has ONE run, the AFTER scenario, with status PASS only when BEFORE passed, the action did what it says and AFTER passed;
the report lists all three. raise-from-run.py raises the rows of the AFTER entry from it.
Actions: core-live-restart (the running core program is handed to `iyakki live-restart` again: the same signed-in screen must come back healthy).
"""
import argparse
import json
import os
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
RUN_ROWS = os.path.join(HERE, "run-rows.py")


def merge(before, action_ok, action_report, after, after_key):
    """One run from the three parts: PASS only when all of them passed."""
    ok = before.get("status") == "PASS" and action_ok and after.get("status") == "PASS"
    report = "BEFORE %s: %s\n--- ACTION ---\n%s\n--- AFTER %s: %s\n%s" % (before.get("scenario"), before.get("status"), action_report, after.get("scenario"), after.get("status"), after.get("report", ""))
    run = dict(after)
    run.update(status="PASS" if ok else "FAIL", steps=int(before.get("steps", 0)) + int(after.get("steps", 0)), failed=int(before.get("failed", 0)) + int(after.get("failed", 0)) + (0 if action_ok else 1),
               report=(before.get("report", "") + "\n" + report)[-4000:])
    run["scenario"] = after_key
    return run


def ssh(a, command, timeout=60):
    cmd = ["ssh", "-p", str(a.ssh_port), "-i", a.key, "-o", "BatchMode=yes", "-o", "StrictHostKeyChecking=no", "-o", "UserKnownHostsFile=/dev/null", "-o", "LogLevel=ERROR", "-o", "ConnectTimeout=8", "root@127.0.0.1", command]
    try:
        r = subprocess.run(cmd, capture_output=True, text=True, timeout=timeout, stdin=subprocess.DEVNULL)
    except subprocess.TimeoutExpired:
        return 124, "timed out"
    return r.returncode, r.stdout + r.stderr


def rows_run(a, entry, sub):
    out = os.path.join(a.out, sub)
    cmd = [sys.executable, RUN_ROWS, a.device, entry, "--target", "qemu", "--image", a.image, "--home", a.home, "--map", a.map, "--out", out, "--machine", a.machine]
    if a.client:
        cmd += ["--client", a.client]
    subprocess.run(cmd, capture_output=True, text=True, timeout=1200)
    try:
        data = json.load(open(os.path.join(out, "run-result.json"), encoding="utf-8"))
    except (OSError, ValueError):
        return {"scenario": entry, "status": "FAIL", "steps": 0, "failed": 1, "report": "no result file"}, {}
    return data["runs"][0], data


def action_core_live_restart(a):
    rc, before = ssh(a, "cat /run/iyakki/live-restart/state.json 2>/dev/null | head -c 300; echo; date +%s")
    stamp = int(time.time())
    rc, o = ssh(a, "cp %s /run/q2-core && chmod 755 /run/q2-core && /usr/bin/iyakki live-restart /run/q2-core 2>&1" % "/proc/1/exe", 120)
    if rc != 0:
        return False, "live-restart refused: %s" % o[-300:]
    healthy = ""
    for _ in range(24):
        time.sleep(5)
        rc, st = ssh(a, "cat /run/iyakki/live-restart/state.json 2>/dev/null; echo; ls /run/iyakki/live-restart/ | tr '\\n' ' '", 20)
        if rc == 0 and '"phase":"healthy"' in st.replace(" ", ""):
            try:
                created = int(st.replace(" ", "").split('"created_unix":')[1].split(",")[0])
            except (IndexError, ValueError):
                created = 0
            if created >= stamp - 2:
                healthy = st[:400]
                break
    if not healthy:
        return False, "the restarted core did not report healthy (or the record is older than the request)"
    time.sleep(8)
    return True, "live restart done and healthy; before: %s | after: %s" % (before.strip()[:200].replace("\n", " "), healthy.strip().replace("\n", " ")[:300])


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("device")
    ap.add_argument("before")
    ap.add_argument("after")
    ap.add_argument("--action", required=True, choices=["core-live-restart"])
    ap.add_argument("--map", required=True)
    ap.add_argument("--image", required=True)
    ap.add_argument("--home", required=True)
    ap.add_argument("--machine", default="QEMU guest of the gate image")
    ap.add_argument("--out", required=True)
    ap.add_argument("--ssh-port", type=int, required=True)
    ap.add_argument("--key", required=True)
    ap.add_argument("--client")
    a = ap.parse_args(argv)
    os.makedirs(a.out, exist_ok=True)
    before, _ = rows_run(a, a.before, "before")
    if before.get("status") != "PASS":
        print("BEFORE did not pass: %s" % before.get("status"))
    ok, report = action_core_live_restart(a) if a.action == "core-live-restart" else (False, "unknown action")
    print("action: %s %s" % ("ok" if ok else "FAILED", report))
    after, data = rows_run(a, a.after, "after")
    run = merge(before, ok, report, after, after.get("scenario"))
    result = {k: v for k, v in data.items() if k != "runs"} or {"schema": 1, "tool": "dist/devtest/run-cycle.py", "machine": a.machine, "device": a.device, "target": "qemu", "image": a.image, "capabilities": ["desktop"]}
    result["tool"] = "dist/devtest/run-cycle.py"
    result["runs"] = [run]
    json.dump(result, open(os.path.join(a.out, "run-result.json"), "w"), indent=1)
    print("%s %s (%d steps, %d failed)\nresult: %s" % (run["status"], run["scenario"], run["steps"], run["failed"], os.path.join(a.out, "run-result.json")))
    return 0 if run["status"] == "PASS" else 1


if __name__ == "__main__":
    sys.exit(main())
