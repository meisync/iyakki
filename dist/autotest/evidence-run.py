#!/usr/bin/env python3
"""evidence-run.py RESULTS_DIR --device NAME [--client PATH] [--no-doctor] [--no-panes] [--probes]
       evidence-run.py RESULTS_DIR --device NAME --dry-run [--probes]   (prints the steps; no device call, no client needed)
       evidence-run.py --device NAME --client PATH --dump-state DIR   (clicks through the Widgets bench and writes the whole `dev state` text of
           every pane to DIR/<pane id>.txt; no result files, no keys sent, only clicks on buttons the state lists)

--probes (off by default) runs the behaviour probes of dist/autotest/probes.py after the open check of each pane that has one: the probe presses
keys (Down, Up, Left, Right, Space, Enter, Esc, Tab) or clicks a button of the pane and compares `dev state` texts before and after each step; the
result is probe_<pane>.json (check probe:<pane>). Never types text, never sends q. Lead's command: python3 dist/autotest/evidence-run.py RESULTS_DIR
--device NAME --client PATH --probes (IYAKKI_CLIENT may replace --client).

Bulk evidence run against a paired IYAKKI computer through `iyakki dev` (the client path comes from --client or the env IYAKKI_CLIENT): runs the DOCTOR
report and visits every pane of the widget app (the SAMPLE tile), and writes one JSON result per check under RESULTS_DIR. Read-only: it opens panes by
clicking buttons that `dev state` lists, changes no setting. The runner types and presses no key today; if a step ever does, it goes through
evidencerun.Device, which reads `dev state` first and refuses on the Power menu, an approval card, the wrong app, Esc or q on Home, or typing with no
focused field. A refusal stops the run: exit code 3, the message on stderr, the results written so far stay in RESULTS_DIR.
The widget panes are reached by swiping the bench's list down (at most 8 swipes per button, until the screen stops changing)." A check is `pass` only with a real observation;
what could not be run is `could-not-run` with the reason. The widget app must already be open (open the SAMPLE tile from Home; the SAMPLE tile opens the Widgets app only when Settings, Appearance, "WIDGETS test bench (experimental)" is on, otherwise it is the plain SAMPLE app and every pane is could-not-run); if it is not, the
panes are written as could-not-run. See evidencerun.py and docs/development/EVIDENCE-SURVEY.md."""
import os
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import evidencerun as E  # noqa: E402


def main(argv):
    args = list(argv)
    opt = {"--device": "", "--client": os.environ.get("IYAKKI_CLIENT", ""), "--dump-state": ""}
    for k in list(opt):
        if k in args:
            i = args.index(k)
            opt[k] = args[i + 1]
            del args[i:i + 2]
    flags = {a for a in args if a.startswith("--")}
    pos = [a for a in args if not a.startswith("--")]
    dry = "--dry-run" in flags
    probes = "--probes" in flags
    dump = opt["--dump-state"]
    if (len(pos) != 1 and not dump) or not opt["--device"] or (not dry and not opt["--client"]):
        print(__doc__)
        return 2
    results = pos[0] if pos else dump
    if dump:
        # --dump-state DIR: the whole text of every pane of the bench, one file per pane (no result files, no probes, nothing typed)
        dev = E.dev_runner(opt["--client"], opt["--device"])
        r = E.Runner(dev, opt["--device"], dump)
        err = r.open_widgets()
        if err:
            print("dump-state: %s" % err, file=sys.stderr)
            return 4
        try:
            out = r.dump_panes(dump)
        except E.Refused as e:
            print("stopped: %s (files so far are in %s)" % (e, dump), file=sys.stderr)
            return 3
        bad = {k: v for k, v in out.items() if v != "ok"}
        for k in sorted(out):
            print("%s: %s" % (k, out[k]))
        print("dump-state: %d panes written, %d not written (files in %s)" % (len(out) - len(bad), len(bad), dump))
        return 0 if not bad else 1
    if dry:
        # the plan only: nothing is sent to the device and no result file is written
        print("dry run on %s: the steps of this run (nothing is sent to the device):" % opt["--device"])
        for step in E.plan_steps(opt["--device"], probes=probes):
            print("  - " + step)
        return 0
    dev = E.dev_runner(opt["--client"], opt["--device"])
    r = E.Runner(dev, opt["--device"], results, probes=probes)
    try:
        if "--no-doctor" not in flags:
            r.run_doctor()
        if "--no-panes" not in flags:
            err = r.open_widgets()
            if err:
                when = r.now()
                names = [("pane:group-" + g, g) for g in E.WIDGET_GROUPS] + [("pane:" + c, t) for c, _g, t in E.WIDGET_COMPONENTS]
                for check, _t in names:
                    r._put(E.make_result(check, opt["--device"], "could-not-run", err, "looked at `dev state`", when))
            else:
                r.run_panes()
    except E.Refused as e:
        # the guard said no: nothing more is sent; the results written so far stay in place
        print("stopped: %s (results so far are in %s)" % (e, results), file=sys.stderr)
        return 3
    err = E.push_checkups(dev, results, E.checkups_document(r.all, opt["--device"], int(time.time())))
    if err:
        print(err)
    s = r.summary
    print("checks run %d: pass %d, fail %d, could-not-run %d (results in %s)" % (sum(s.values()), s["pass"], s["fail"], s["could-not-run"], results))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
