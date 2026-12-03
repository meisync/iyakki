#!/usr/bin/env python3
"""Run the device-ui scenarios (dist/devtest/scenarios, builtin) on a guest that is paired the way session-checks.py pairs it.

    python3 dist/qemu/device-scenarios-session.py BUILD_DIR --out DIR [--thread] [--scenarios a,b,c]

`dist/devtest/run.py --qemu` pairs through its own script and skips every scenario when that fails ("guest not paired"); this runner uses the Session of the session
checks (pairing with retries), so the scenarios run. Default: the image's own way (the program `iyakki-ui` when the image holds it); --thread boots the same image with
`iyakki.ui=thread` on the kernel command line (the control run). Writes DIR/results.json and the scenarios' pictures under DIR/scenarios/.
Exit 0 when every scenario that ran passed (a skip is not a failure), 1 when one failed or errored, 2 no guest.
"""
import argparse, json, os, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))
sys.path[:0] = [HERE, os.path.join(ROOT, "dist", "devtest")]


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[1])
    ap.add_argument("build")
    ap.add_argument("--out", required=True)
    ap.add_argument("--thread", action="store_true")
    ap.add_argument("--scenarios", default="all")
    a = ap.parse_args()
    import session_lib, builtin_scenarios  # noqa: F401  (registers the scenarios)
    import devui as D
    build, out = os.path.abspath(a.build), os.path.abspath(a.out)
    os.makedirs(out, exist_ok=True)
    s = None
    for attempt in (1, 2, 3):
        s = session_lib.Session(build, os.path.join(build, "iyakki"), out, **({"append": "iyakki.ui=thread"} if a.thread else {"ui_default": True}))
        try:
            s.boot(); break
        except Exception as e:  # noqa: BLE001
            print("boot attempt %d failed: %s" % (attempt, e), flush=True); s.stop(); s = None
    if s is None:
        return 2
    names = list(D.SCENARIOS) if a.scenarios == "all" else a.scenarios.split(",")
    res, bad = [], 0
    try:
        dev = s.ui()
        root = os.path.join(out, "scenarios"); os.makedirs(root, exist_ok=True)
        for n in names:
            t0 = time.time()
            r = D.run_scenario(dev, D.SCENARIOS[n], root)
            line = "%s: %s %s (%d checks, %d shots, %.0f s)" % (n, r["status"].upper(), r.get("reason", "")[:200], len(r.get("checks", [])), len(r.get("shots", [])), time.time() - t0)
            print(line, flush=True)
            res.append({"name": n, "status": r["status"], "reason": r.get("reason", ""), "checks": len(r.get("checks", [])), "shots": len(r.get("shots", []))})
            bad += r["status"] in ("fail", "error")
    finally:
        json.dump({"build": build, "mode": "thread" if a.thread else "default", "date": time.strftime("%Y-%m-%d %H:%M:%S"), "results": res}, open(os.path.join(out, "results.json"), "w"), indent=1)
        s.stop()
    print("%d passed, %d failed or errored, %d skipped" % (sum(r["status"] == "pass" for r in res), bad, sum(r["status"] == "skip" for r in res)))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
