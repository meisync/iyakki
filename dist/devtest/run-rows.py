#!/usr/bin/env python3
"""Run the step files named in dist/devtest/row-map.json against one paired device and write the result file raise-from-run.py reads.

  python3 dist/devtest/run-rows.py DEVICE ENTRY... --target real|qemu --image VERSION [--home HOME] [--machine NAME] [--has cap,cap]
                                   [--out DIR] [--client PATH] [--dry-run]

ENTRY is a key of the map (dist/devtest/steps/m-NAME.json), or its file name, or its name without .json.
For each entry: `iyakki dev state --json` first (refuses when nobody is signed in, a Power menu or an approval card is open, a password field has the
focus, or the app is Home and the file has a sign-out key); then `iyakki dev steps FILE -o OUT/NAME`. Text is typed only after an `expect-focus` that names a plain field (the lint of rowmap.py
and the client both refuse Home, a card and any secret field), no key but a movement key is sent, no secret is read or written. Result: OUT/run-result.json (schema in dist/features/raise-from-run.py).
Exit: 0 all PASS, 1 a step failed, 2 refused or not runnable. Nothing is raised here: `python3 dist/features/raise-from-run.py OUT/run-result.json --dry-run`.
"""
import argparse
import datetime
import json
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))
sys.path.insert(0, HERE)
import devui  # noqa: E402
import extsteps  # noqa: E402
import rowmap  # noqa: E402

DEFAULT_CLIENT = os.path.expanduser("~/iyakki-work/r8-out/iyakki")
APPROVAL_BUTTON = re.compile(r"^(approve|allow|allow once|always allow|deny|decline)$", re.I)
SHUTDOWN = re.compile(r"shut.?down|power off", re.I)
RESTART = re.compile(r"restart|reboot", re.I)


def resolve_entry(data, name):
    ents = data["entries"]
    if name in ents:
        return name
    for k in ents:
        base = os.path.basename(k)
        if name in (base, base[:-5] if base.endswith(".json") else base):
            return k
    return None


def state_refusal(st, steps):
    """Why the steps must not start on this screen, or None. `st` is the parsed `dev state --json` object (a dict) or None."""
    if not isinstance(st, dict):
        return "the screen state could not be read: nothing is sent blind"
    state = devui.State(st)
    labels = [b.label for b in state.buttons]
    texts = [t for _, _, t in state.lines]
    if devui.SIGNED_OUT_APPS.search(state.app) and state.app.lower() != "settings":
        return "the screen shows %r: nobody is signed in (this runner never signs in)" % state.app
    if any(SHUTDOWN.search(l) for l in labels) and any(RESTART.search(l) for l in labels) or any(re.search(r"power menu", t, re.I) for t in texts):
        return "a Power menu is open (Shut down / Restart): close it by hand first"
    if any(APPROVAL_BUTTON.match(l.strip()) for l in labels) or any(re.search(r"approval (needed|request)", t, re.I) for t in texts):
        return "an approval card is open: answer it by hand first (this runner never answers one)"
    if state.focused_secret:
        return "a password field has the focus"
    on_home = state.app.strip().lower() in ("home", "")
    if not on_home and any(isinstance(s, dict) and str(s.get("key", "")).strip().lower() == "s" for s in steps or []):
        return "the file starts with the Home key `s` and the app is %r, not Home: it would type an s" % state.app
    if on_home:
        # only a key sent while the screen is still Home signs out: the keys before the first tap that opens an app (a `group ...` tap stays on Home)
        for s in steps or []:
            if not isinstance(s, dict):
                continue
            if "tap" in s and not str(s["tap"]).strip().lower().startswith("group "):
                break
            if "key" in s and str(s["key"]).strip().lower() in devui.SIGN_OUT_KEYS:
                return "the app is Home and the file sends %r, which signs the person out" % s["key"]
    return None


def parse_report(stdout, code):
    """(PASS|FAIL, steps, failed) from the printed list of `dev steps`; a non-zero exit or an empty list is FAIL."""
    items = re.findall(r"^\s*\d+\. (PASS|FAIL) ", stdout or "", re.M)
    failed = items.count("FAIL")
    ok = code == 0 and bool(items) and failed == 0 and re.search(r"^PASS: \d+ steps", stdout, re.M) is not None
    return ("PASS" if ok else "FAIL"), len(items), failed


def make_call(client, home, device):
    def call(args, timeout=300):
        cmd = [client, "dev"] + (["--home", home] if home else []) + ["--device", device] + list(args)
        try:
            r = subprocess.run(cmd, capture_output=True, text=True, timeout=timeout)
        except subprocess.TimeoutExpired:
            return 124, "", "timeout after %ss" % timeout
        return r.returncode, r.stdout, r.stderr
    return call


def main(argv=None, call=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("device")
    ap.add_argument("entries", nargs="+", metavar="ENTRY")
    ap.add_argument("--target", required=True, choices=["real", "qemu"], help="a fake or in-memory target is not a choice: it cannot raise anything")
    ap.add_argument("--image", required=True, help="the image version the device runs (iyakki dev info)")
    ap.add_argument("--machine", help="the name written into Notes (default: DEVICE)")
    ap.add_argument("--home", help="the dev client home (its paired-device store)")
    ap.add_argument("--has", default="desktop", help="comma list of capabilities this machine has (desktop, k3s, camera, wifi, git-repo, battery ...)")
    ap.add_argument("--out", default=os.path.join(os.environ.get("TMPDIR", "/tmp"), "iyakki-rows-" + datetime.datetime.now().strftime("%Y%m%d-%H%M%S")))
    ap.add_argument("--client", default=os.environ.get("IYAKKI_CLIENT", DEFAULT_CLIENT))
    ap.add_argument("--map", default=rowmap.MAP_PATH)
    ap.add_argument("--dry-run", action="store_true", help="list what would run; contact nothing")
    a = ap.parse_args(argv)
    try:
        data = rowmap.load_map(a.map)
    except rowmap.MapError as e:
        print("refused: %s" % e, file=sys.stderr)
        return 2
    keys = []
    for name in a.entries:
        k = resolve_entry(data, name)
        if k is None:
            print("refused: %r is not in the map (%s)" % (name, os.path.relpath(a.map, ROOT)), file=sys.stderr)
            return 2
        keys.append(k)
    plans = []
    for k in keys:
        path = os.path.join(ROOT, k)
        try:
            obj = json.load(open(path, encoding="utf-8"))
        except (OSError, ValueError) as e:
            print("refused: %s: %s" % (k, e), file=sys.stderr)
            return 2
        problems = rowmap.lint_steps(obj)
        if problems:
            print("refused: %s fails the lint:\n  %s" % (k, "\n  ".join(problems)), file=sys.stderr)
            return 2
        plans.append((k, path, rowmap.steps_of(obj)))
    if a.dry_run:
        for k, _, steps in plans:
            print("would run %s (%d steps) on %s; rows: %s" % (k, len(steps), a.device, ", ".join(data["entries"][k]["rows"])))
        return 0
    call = call or make_call(a.client, a.home, a.device)
    os.makedirs(a.out, exist_ok=True)
    now = datetime.datetime.now().astimezone()
    result = {"schema": 1, "tool": "dist/devtest/run-rows.py", "machine": a.machine or a.device, "device": a.device, "target": a.target, "image": a.image,
              "date": now.strftime("%Y-%m-%d"), "finished": now.isoformat(timespec="seconds"),
              "capabilities": [c.strip() for c in a.has.split(",") if c.strip()], "runs": []}
    worst = 0
    for k, path, steps in plans:
        rows = list(data["entries"][k]["rows"])
        run = {"scenario": k, "rows": rows, "status": "FAIL", "steps": 0, "failed": 0}
        code, out, err = call(["state", "--json"], 60)
        st = None
        if code == 0:
            try:
                st = json.loads(out)
            except ValueError:
                st = None
        why = state_refusal(st, steps)
        if why:
            run.update(status="REFUSED", reason=why)
            print("REFUSED %s: %s" % (k, why), file=sys.stderr)
            worst = max(worst, 2)
        else:
            odir = os.path.join(a.out, os.path.splitext(os.path.basename(k))[0])
            # a client that lists the words (`dev steps --words`) runs the whole file itself; an older one gets the extra words from extsteps.py
            if extsteps.has_ext(steps) and not extsteps.client_has_words(call):
                code, out, err = extsteps.run_file(call, steps, odir)
            else:
                code, out, err = call(["steps", path, "-o", odir], 600)
            status, n, failed = parse_report(out, code)
            run.update(status=status, steps=n, failed=failed, report=out[-4000:])
            if err.strip():
                run["stderr"] = err.strip()[-500:]
            print("%s %s (%d steps, %d failed)" % (status, k, n, failed))
            if status != "PASS":
                print(out, file=sys.stderr)
                worst = max(worst, 1)
        result["runs"].append(run)
    result["finished"] = datetime.datetime.now().astimezone().isoformat(timespec="seconds")
    with open(os.path.join(a.out, "run-result.json"), "w", encoding="utf-8") as f:
        json.dump(result, f, indent=1)
    print("result: %s" % os.path.join(a.out, "run-result.json"))
    return worst


if __name__ == "__main__":
    sys.exit(main())
