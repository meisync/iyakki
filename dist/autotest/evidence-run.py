#!/usr/bin/env python3
"""evidence-run.py RESULTS_DIR --device NAME [--client PATH] [--no-doctor] [--no-panes]

Bulk evidence run against a paired IYAKKI computer through `iyakki dev` (the client path comes from --client or the env IYAKKI_CLIENT): runs the DOCTOR
report and visits every pane of the widget app (the SAMPLE tile), and writes one JSON result per check under RESULTS_DIR. Read-only: it opens panes by
clicking buttons that `dev state` lists, never types, never presses Esc or q, changes no setting. A check is `pass` only with a real observation;
what could not be run is `could-not-run` with the reason. The widget app must already be open (open the SAMPLE tile from Home; the SAMPLE tile opens the Widgets app only when Settings, Appearance, "WIDGETS test bench (experimental)" is on, otherwise it is the plain SAMPLE app and every pane is could-not-run); if it is not, the
panes are written as could-not-run. See evidencerun.py and docs/development/EVIDENCE-SURVEY.md."""
import os
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import evidencerun as E  # noqa: E402


def main(argv):
    args = list(argv)
    opt = {"--device": "", "--client": os.environ.get("IYAKKI_CLIENT", "")}
    for k in list(opt):
        if k in args:
            i = args.index(k)
            opt[k] = args[i + 1]
            del args[i:i + 2]
    flags = {a for a in args if a.startswith("--")}
    pos = [a for a in args if not a.startswith("--")]
    if len(pos) != 1 or not opt["--client"] or not opt["--device"]:
        print(__doc__)
        return 2
    results = pos[0]
    dev = E.dev_runner(opt["--client"], opt["--device"])
    r = E.Runner(dev, opt["--device"], results)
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
    s = r.summary
    err = E.push_checkups(dev, results, E.checkups_document(r.all, opt["--device"], int(time.time())))
    if err:
        print(err)
    s = r.summary
    print("checks run %d: pass %d, fail %d, could-not-run %d (results in %s)" % (sum(s.values()), s["pass"], s["fail"], s["could-not-run"], results))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
