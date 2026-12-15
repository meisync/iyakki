#!/usr/bin/env python3
"""The host half of the mode-3 QEMU check (F-SDK-9969): a key pressed on the `iyakki-connect window` canvas reaches the guest, and when the UI program in
the guest is killed the window says in words that the session ended. It drives dist/qemu/cdp_window_drive.js with KEY and END_MS, kills the UI program
with a command YOU give it, asks the guest with another command whether the key arrived, and judges the four clauses. It boots nothing and kills
nothing by itself: the guest, `iyakki-connect window` with a headless Chrome on --cdp-port, the kill command and the guest check are the person's.

  python3 dist/qemu/window_mode3_proof.py --cdp-port 9222 --out DIR --user NAME --password-file FILE --name LABEL \\
      --kill-cmd 'ssh ... pkill -9 iyakki-ui' --guest-check-cmd 'ssh ... grep -q KEY /run/iyakki/...' [--key x] [--kill-after 60] [--end-ms 90000]

--password-file is a file of mode 600 holding the SCRATCH account's password (one line); the password is passed to the driver and is never written to
the result. --key is one letter or digit that is not `q` or `e` (Esc and q on the Home screen sign the person out). Exit 0 only when all four clauses
PASS, 1 when one fails, 2 on a wrong use. Result: OUT/mode3-result.json. Tests: cd dist/qemu && python3 -m unittest tests.test_window_mode3_proof.
This is a run recipe: a PASS here is a QEMU level run (Test 70 needs two such runs on the image commit through ./run.sh autotest, never more)."""
import argparse
import json
import os
import re
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ENDED_WORDS = re.compile(r"try again", re.I)


def key_problem(key):
    if not re.fullmatch(r"[A-Za-z0-9]", key or ""):
        return "the key is one letter or digit"
    if key.lower() in ("q", "e"):
        return "q and e on the Home screen sign the person out or switch things: choose another key"
    return None


def judge(facts, guest_saw_key, killed):
    """The four clauses of the check, each PASS or FAIL with the reason."""
    canvas = facts.get("canvas") or {}
    clauses = []

    def add(name, ok, why):
        clauses.append({"name": name, "status": "PASS" if ok else "FAIL", "why": why})

    colours = canvas.get("colours", 0) if isinstance(canvas, dict) else 0
    add("the picture reaches the page", colours > 8, f"{canvas.get('w')}x{canvas.get('h')}, {colours} colours" if canvas else "no canvas")
    add("a key is pressed on the canvas", bool(facts.get("key_sent")), "key_sent" if facts.get("key_sent") else "the page sent no key")
    seen = bool(facts.get("key_sent")) and bool(guest_saw_key)
    add("key reached the guest", seen, "the guest check found the key" if seen else ("the guest check did not find the key" if facts.get("key_sent") else "no key was sent"))
    text = facts.get("ended_text") or ""
    ended = bool(killed) and bool(facts.get("ended")) and bool(ENDED_WORDS.search(text))
    why = "the window says: " + text if ended else ("the UI program was not killed (the kill command failed)" if not killed else "the window did not say in words that the session ended: " + (text or "nothing"))
    add("the window says the session ended after the UI program was killed", ended, why)
    return {"clauses": clauses, "pass": all(c["status"] == "PASS" for c in clauses)}


def sh(cmd, timeout):
    try:
        return subprocess.run(cmd, shell=True, capture_output=True, timeout=timeout).returncode
    except subprocess.TimeoutExpired:
        return 124


def main(argv):
    ap = argparse.ArgumentParser(prog="window_mode3_proof.py", description="host half of the mode-3 QEMU check (F-SDK-9969)")
    ap.add_argument("--cdp-port", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--user", required=True)
    ap.add_argument("--password-file", required=True)
    ap.add_argument("--name", required=True)
    ap.add_argument("--kill-cmd", required=True)
    ap.add_argument("--guest-check-cmd", required=True)
    ap.add_argument("--key", default="x")
    ap.add_argument("--kill-after", type=float, default=60.0)
    ap.add_argument("--end-ms", type=int, default=90000)
    ap.add_argument("--driver", default=os.path.join(HERE, "cdp_window_drive.js"))
    try:
        a = ap.parse_args(argv)
    except SystemExit:
        return 2
    why = key_problem(a.key)
    if why:
        print(f"window_mode3_proof: {why}", file=sys.stderr)
        return 2
    try:
        st = os.stat(a.password_file)
    except OSError as e:
        print(f"window_mode3_proof: the password file cannot be read: {e}", file=sys.stderr)
        return 2
    if st.st_mode & 0o077:
        print("window_mode3_proof: the password file must not be readable by others (chmod 600): nothing was run", file=sys.stderr)
        return 2
    pw = open(a.password_file).read().strip()
    os.makedirs(a.out, exist_ok=True)
    cmd = [a.driver, a.cdp_port, a.out, a.user, pw, a.name, a.key, str(a.end_ms)]
    if a.driver.endswith(".js"):
        cmd = ["node"] + cmd
    drv = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    time.sleep(a.kill_after)
    killed = sh(a.kill_cmd, 60) == 0
    try:
        out, _ = drv.communicate(timeout=a.end_ms / 1000 + 120)
    except subprocess.TimeoutExpired:
        drv.kill()
        out, _ = drv.communicate()
    facts = None
    for line in reversed((out or "").splitlines()):
        try:
            facts = json.loads(line)
            break
        except ValueError:
            continue
    if facts is None:
        res = {"pass": False, "clauses": [], "problem": "the driver printed no facts (is Chrome up on the debugging port, is node 22 or newer installed?)", "killed": killed}
    else:
        saw = sh(a.guest_check_cmd, 60) == 0
        res = judge(facts, saw, killed)
        res["killed"] = killed
        res["facts"] = {k: v for k, v in facts.items() if k not in ("problem_text",)}
    res["name"] = a.name
    open(os.path.join(a.out, "mode3-result.json"), "w").write(json.dumps(res, indent=1))
    for c in res.get("clauses", []):
        print(f"{c['status']:4} {c['name']}: {c['why']}")
    if res.get("problem"):
        print("FAIL " + res["problem"])
    return 0 if res["pass"] else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
