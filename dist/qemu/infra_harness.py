#!/usr/bin/env python3
"""F-QA-19, F-QA-20, F-QA-21: run the infra scenarios (dist/qemu/infra_scenarios.py) in the real lean image in QEMU with the autotest infrastructure around the guest:

  * `--net model,web,git,registry,matrix`  host-side fakes (dist/autotest/netfakes.py) shown to the guest at 10.0.2.2:PORT (slirp's alias of the host loopback, PORT fixed per fake; `--guestfwd` adds QEMU forwards 10.0.2.101.. too);
  * the seeds (dist/autotest/seeds.py) are applied by a scenario through `seed(c, "dashboard ...")`, using only the paired `dev` client;
  * `--cluster` boots the guest with the cluster profile's RAM and CPUs (dist/autotest/cluster.py) and adds the stub Kubernetes API server (a fake `kubeapi` at 10.0.2.106:8009).

    infra_harness.py run   OUTDIR [--image IMG] [--net NAMES] [--cluster] [--only ID,ID] [--keep] [--hold SECONDS]   boot a private copy of the image, set up, run, power off
    infra_harness.py resume OUTDIR [--net NAMES] [--cluster] [--only ID,ID]    restart the kept guest of an earlier run with these forwards (its data, account and pairing stay), then run
    infra_harness.py fakes  OUTDIR --net NAMES      only start the fakes on their fixed ports (for looking at a live kept guest by hand); live request logs in OUTDIR/fakes-live/, ends when OUTDIR/release exists
    infra_harness.py attach OUTDIR [--net NAMES] [--only ID,ID]                                       a guest that is already up (it must have been booted with the same --net)
    infra_harness.py list

Set SCN_PORT_SHIFT=20000 when another lane runs QEMU on this PC (the harness refuses to start on the default ports when something already listens there).
The fakes run for the whole run; each scenario clears their request logs first and the logs are written to OUTDIR/fake-NAME-<scenario>.json afterwards."""
import os
import socket
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
sys.path.insert(0, os.path.join(HERE, "..", "autotest"))
import core_scenarios as C  # noqa: E402
import netfakes  # noqa: E402
import cluster  # noqa: E402
import infra_scenarios as S  # noqa: E402


def arg_after(argv, flag, default=None):
    return argv[argv.index(flag) + 1] if flag in argv else default


def ports_free():
    busy = []
    for p in (C.WEB_PORT, C.DEV_PORT) + tuple(C.EXTRA_FWD):
        s = socket.socket()
        s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)   # a port in TIME-WAIT is free for QEMU
        try:
            s.bind(("127.0.0.1", p))
        except OSError:
            busy.append(p)
        finally:
            s.close()
    return busy


def main(argv):
    if len(argv) < 2 or argv[1] not in ("run", "attach", "resume", "fakes", "list"):
        print(__doc__)
        return 2
    if argv[1] == "list":
        for sid, rows, needs in S.INFRA:
            print("%-44s %-30s needs: %s" % (sid, " ".join(rows), " ".join(needs) or "-"))
        return 0
    out = os.path.abspath(argv[2])
    cl = "--cluster" in argv
    names = [n for n in (arg_after(argv, "--net", "") or "").split(",") if n]
    only = set(arg_after(argv, "--only", "").split(",")) - {""}
    wanted = [s for s in S.INFRA if not only or s[0] in only]
    for sid, rows, needs in wanted:
        names += [n for n in needs if n in netfakes.FAKES and n not in names]
        cl = cl or "cluster" in needs
    if argv[1] == "run":
        busy = ports_free()
        if busy:
            print("host ports in use %s: another guest is running; set SCN_PORT_SHIFT" % busy, file=sys.stderr)
            return 3
    if cl and "kubeapi" not in names:
        names.append("kubeapi")
    prof = netfakes.NetProfile(names, base_port=30000 + C.PORT_SHIFT).start() if names else None
    stub = prof["kubeapi"] if prof and "kubeapi" in prof else None
    if cl:
        C.Guest.mem_mb, C.Guest.smp = cluster.PROFILE["mem_mb"], cluster.PROFILE["smp"]
    if argv[1] == "fakes":
        import time
        while prof and not os.path.exists(os.path.join(out, "release")):
            prof.dump(os.path.join(out, "fakes-live"))
            time.sleep(1)
        if prof:
            prof.stop()
        return 0
    if prof and "--guestfwd" in argv:   # opt-in: one connection at a time (see NetProfile.guest_url)
        C.Guest.extra_netdev = prof.netdev_option()
    S.NET, S.STUB = prof, stub
    C.KNOWN.update(S.CANDIDATES)   # a failing scenario that records a found bug is KNOWN-FAIL, not a failure of the harness
    os.makedirs(out, exist_ok=True)
    av = [argv[0], argv[1], out, "--only", ",".join(s[0] for s in wanted)] + [a for a in argv[3:] if a in ("--keep",)]
    if "--image" in argv:
        av += ["--image", arg_after(argv, "--image")]
    try:
        if argv[1] == "resume":
            import time
            g = C.Guest(out)
            try:
                g.connect()
                g.quit()
            except OSError:
                pass
            g.restart()
            dev = C.Dev(os.path.join(out, "devhome"))
            class _Ctx:  # noqa: E306  only .dev is read by wait_dev_ready
                pass
            _c = _Ctx()
            _c.dev = dev
            C.sign_in_by_keys(g, out)
            C.wait_dev_ready(_c)
            time.sleep(5)
            av[1] = "attach"
        return C.main(av)
    finally:
        hold = arg_after(argv, "--hold")
        if hold and prof:   # keep the fakes up for looking at the live guest by hand; ends when the file OUTDIR/release exists or after HOLD seconds
            import time
            end = time.time() + float(hold)
            while time.time() < end and not os.path.exists(os.path.join(out, "release")):
                time.sleep(2)
        if prof:
            prof.dump(os.path.join(out, "fakes"))
            prof.stop()


if __name__ == "__main__":
    sys.exit(main(sys.argv))
