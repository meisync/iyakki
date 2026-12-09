#!/usr/bin/env python3
"""replay.py: dry-check a hwcheck recipe against the state dumps saved by an earlier real run (no device, no input).

    dist/hwtest/replay.py SRC_DIR ID [ID...]     SRC_DIR = ~/iyakki-work/hwtest/<date>/<device>
    dist/hwtest/replay.py --states DIR_WITH_state-NN.txt ID

`dev state` calls return the saved state-NN files in order (the last one repeats); `dev ...` commands saved by Ctx.run come from their
saved files; input commands succeed and change nothing. A recipe whose flow changed since the run drifts, so a replay shows whether the
expected text is on the saved page, not that the whole flow works on a device. Evidence goes to a scratch folder, never over the real one.
"""
import glob, os, re, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
os.environ["HWTEST_OUT"] = tempfile.mkdtemp(prefix="hwreplay-")
import hwcheck  # noqa: E402


def replay(src, rid, quiet=False):
    """Run recipe `rid` against the saved evidence in `src`; returns (kind, reason)."""
    hwcheck.from_recipes()
    folder = os.path.join(src, rid)
    states = sorted(glob.glob(os.path.join(folder, "state-*.txt")))
    if not states:
        return ("NO-EVIDENCE", folder)
    texts = [open(s).read() for s in states]
    pos = [0]

    def fake_dev(*args, timeout=60, check=False):
        if args and args[0] == "state":
            t = texts[min(pos[0], len(texts) - 1)]
            pos[0] += 1
            return 0, t
        if args and args[0] == "shell" and "date" in args:
            return 0, "2026-12-07"
        saved = os.path.join(folder, "-".join(map(str, args[:2])).replace("/", "_") + ".txt")
        if os.path.exists(saved):
            return 0, open(saved).read()
        return 0, "ok"

    def fake_run(self, *args, name=None, timeout=60):
        fn = os.path.join(folder, (name or "-".join(map(str, args[:2]))).replace("/", "_") + ".txt")
        out = open(fn).read() if os.path.exists(fn) else ""
        self.log("REPLAY iyakki dev %s" % " ".join(map(str, args)))
        return 0, out

    def fake_shell(c, script, name, timeout=60):
        fn = os.path.join(folder, name + ".txt")
        if not os.path.exists(fn):
            raise hwcheck.Verdict("NEEDS-HUMAN", "no saved output for the shell call %s" % name)
        ev = open(os.path.join(folder, "evidence.txt")).read()
        m = re.search(r"saved %s\.txt \(rc=(\d+)\)" % re.escape(name), ev)
        c.log("REPLAY shell %s" % name)
        return int(m.group(1)) if m else 0, open(fn).read()

    old = (hwcheck.dev, hwcheck.Ctx.run, hwcheck.time.sleep)
    mods = [m for n, m in sys.modules.items() if (n.startswith("recipes") or n == "hwcheck") and getattr(m, "dev", None) is old[0]]
    shells = [m for n, m in sys.modules.items() if n.startswith("recipes") and hasattr(m, "_shell")]
    shell_old = [m._shell for m in shells]
    for m in shells:
        m._shell = fake_shell
    for m in mods:   # recipes did `from hwcheck import dev`: patch their copy too
        m.dev = fake_dev
    hwcheck.Ctx.run, hwcheck.time.sleep = fake_run, lambda s: None
    try:
        title, f = hwcheck.RECIPES[rid]
        c = hwcheck.Ctx(rid)
        try:
            f(c)
            v = ("PASS", "replayed")
        except hwcheck.Verdict as e:
            v = (e.kind, e.reason)
        except Exception as e:
            if os.environ.get("REPLAY_TRACE"):
                import traceback; traceback.print_exc()
            v = ("ERROR", repr(e))
    finally:
        for m, f0 in zip(shells, shell_old):
            m._shell = f0
        for m in mods:
            m.dev = old[0]
        hwcheck.Ctx.run, hwcheck.time.sleep = old[1], old[2]
    return v


if __name__ == "__main__":
    a = sys.argv[1:]
    if len(a) < 2:
        print(__doc__); sys.exit(2)
    for rid in a[1:]:
        k, r = replay(a[0], rid)
        print("%-12s %-16s %s" % (k, rid, r[:160]))
