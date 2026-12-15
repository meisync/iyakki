#!/usr/bin/env python3
"""Run the named real-image scenarios (core_scenarios, rc4_scenarios, extra_scenarios, infra_scenarios) against a REAL paired device (2026-12-05, lane realdev-macmini).

    python3 realdev_attach.py DEVICE OUTDIR --only ID,ID [--list] [--account NAME] [--fake-host ADDR] [--net model,git,...]

Nothing is booted. The scenarios read the screen through `iyakki dev --device DEVICE state`, press through `dev input`, and use `dev shell`/`dev files` on the device, exactly as in
the QEMU `attach` mode; only the guest object differs (screenshots come from `dev screenshot`, no QEMU monitor, no serial console). This file only ADDS a way to run them; no scenario is changed.

What changes against the QEMU run:
  * the account name the scenarios expect (core_scenarios.ADMIN, default scnadmin) becomes --account (default: the account `dev whoami` reports);
  * the scratch client HOME is NOT used: the owner's own pairing for DEVICE is (the guest has no pairing of its own);
  * `--fake-host ADDR` (the PC's LAN address) replaces 10.0.2.2 in what the scenarios hand to the device, so the netfakes of dist/autotest can be reached;
  * refusals: a scenario is SKIPPED, never run, when it needs the QEMU guest (its monitor, serial console or restart), and the client refuses power, update, patch, forward and pairing calls.
The caller picks which scenarios are safe on the machine in hand; this file does not decide that.
"""
import json
import os
import re
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
sys.path.insert(0, os.path.join(HERE, "..", "devtest"))
import core_scenarios as C  # noqa: E402
import rc4_scenarios  # noqa: E402,F401
import extra_scenarios  # noqa: E402,F401
import realdev_scenarios  # noqa: E402,F401
import realdev2_scenarios  # noqa: E402,F401
import realdev3_scenarios  # noqa: E402,F401

try:
    import infra_scenarios  # noqa: E402,F401
except Exception:  # the infra scenarios need the netfakes; the others still run
    infra_scenarios = None

REFUSED = ("reboot", "poweroff", "update", "patch", "forward", "pair", "push-apps", "loop", "install", "uninstall")


class RealDev(C.Dev):
    """The paired `iyakki dev` client of THIS computer, pinned to one device. Same call surface as core_scenarios.Dev."""

    def __init__(self, device, log_dir, fake_host=None):
        self.home = os.path.expanduser("~")
        self.env = dict(os.environ)
        self.log = []
        self.device = device
        self.fake_host = fake_host
        self.log_dir = log_dir

    def run(self, *args, input=None, timeout=90):
        a = [str(x) for x in args]
        if a and a[0] in REFUSED:
            raise AssertionError("refused on a real device: dev %s" % " ".join(a[:3]))
        if self.fake_host:
            a = [x.replace("10.0.2.2", self.fake_host) for x in a]
        p = subprocess.run([C.DEV_CLIENT, "dev", "--device", self.device] + a, capture_output=True, text=True, env=self.env, input=input, timeout=timeout)
        out = (p.stdout + p.stderr).strip("\n")
        self.log.append({"cmd": "dev " + " ".join(a), "rc": p.returncode, "out": out[:1500]})
        return p.returncode, out


class RealGuest:
    """Stands in for core_scenarios.Guest: the screen from `dev screenshot`; nothing that needs QEMU."""

    def __init__(self, dev, out):
        self.dev, self.out = dev, out
        self.w = os.path.join(out, "w")
        os.makedirs(self.w, exist_ok=True)

    def shot(self, name):
        png = os.path.join(self.w, name + ".png")
        rc, o = self.dev.run("screenshot", "-o", png)
        assert rc == 0, "screenshot failed: %s" % o[:200]
        return png

    def ocr(self, png, psm=11):
        return subprocess.run(["tesseract", png, "-", "--psm", str(psm)], capture_output=True, text=True).stdout

    def words(self, png):
        return C.parse_tsv_words(subprocess.run(["tesseract", png, "-", "--psm", "11", "tsv"], capture_output=True, text=True).stdout)

    def serial(self):
        raise C.Skip("no serial console on a real device")

    def restart(self, *a, **k):
        raise C.Skip("the scenario restarts the QEMU guest (not done on a real device by this lane)")

    def click(self, *a, **k):
        raise C.Skip("the scenario clicks by QEMU mouse coordinates")

    def key(self, *a, **k):
        raise C.Skip("the scenario sends QEMU key names")

    type = key
    cmd = key


class LanProxy:
    """A TCP relay from LAN_IP:PORT to the fake's own 127.0.0.1:PORT, so a real device on the LAN can reach a host-side fake (dist/autotest/netfakes.py binds the loopback only and
    must keep doing so). One relay per fake, started only for the run and closed at the end; nothing but the fake's own port is reachable through it."""

    def __init__(self, lan_ip, target_port):
        import socket
        import threading
        self.port = target_port
        self.srv = socket.socket()
        self.srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        self.srv.bind((lan_ip, 0))
        self.srv.listen(16)
        self.lan_port = self.srv.getsockname()[1]
        self.alive = True
        threading.Thread(target=self._accept, daemon=True).start()

    def _accept(self):
        import socket
        import threading
        while self.alive:
            try:
                a, _ = self.srv.accept()
            except OSError:
                return
            try:
                b = socket.create_connection(("127.0.0.1", self.port), timeout=10)
            except OSError:
                a.close()
                continue
            for src, dst in ((a, b), (b, a)):
                threading.Thread(target=self._pipe, args=(src, dst), daemon=True).start()

    @staticmethod
    def _pipe(src, dst):
        try:
            while True:
                d = src.recv(65536)
                if not d:
                    break
                dst.sendall(d)
        except OSError:
            pass
        finally:
            for x in (src, dst):
                try:
                    x.shutdown(2)
                except OSError:
                    pass

    def stop(self):
        self.alive = False
        self.srv.close()


def lan_address(device_addr):
    """The address of THIS computer that the device sees (the source address of a route to it)."""
    import socket
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    s.connect((device_addr, 7979))
    ip = s.getsockname()[0]
    s.close()
    return ip


def main(argv):
    if len(argv) < 3:
        print(__doc__)
        return 2
    device, out = argv[1], os.path.abspath(argv[2])
    os.makedirs(out, exist_ok=True)
    only = None
    account = None
    fake = None
    for i, a in enumerate(argv):
        if a == "--only":
            only = [x for x in argv[i + 1].split(",") if x]
        if a == "--account":
            account = argv[i + 1]
        if a == "--fake-host":
            fake = argv[i + 1]
    if "--list" in argv:
        for sid, rows, _f in C.SCENARIOS:
            print("%-60s %s" % (sid, " ".join(rows)))
        return 0
    dev = RealDev(device, out, fake)
    rc, who = dev.run("whoami")
    assert rc == 0, "whoami failed: %s" % who[:200]
    m = re.search(r"acting as (\S+)", who)
    C.ADMIN = account or (m.group(1) if m else C.ADMIN)
    missing = C.judge_scopes(who, ["debug", "files", "config", "shell", "kube"])
    assert not missing, "this computer lacks scopes on %s: %s" % (device, missing)
    if only:
        known = {s[0] for s in C.SCENARIOS}
        bad = [x for x in only if x not in known]
        assert not bad, "unknown scenarios: %s" % bad
    net_names = [n for n in (argv[argv.index("--net") + 1] if "--net" in argv else "").split(",") if n]
    prof, proxies = None, []
    if net_names:
        sys.path.insert(0, os.path.join(HERE, "..", "autotest"))
        import netfakes
        import infra_scenarios as S
        dev_addr = re.search(r"\((\d+\.\d+\.\d+\.\d+):\d+\)", who).group(1)
        lan = lan_address(dev_addr)
        prof = netfakes.NetProfile(net_names, base_port=30000 + C.PORT_SHIFT).start()
        for n in net_names:
            proxies.append((n, LanProxy(lan, prof[n].port)))
        ports = {n: p.lan_port for n, p in proxies}
        prof.alias_url = lambda name: "http://%s:%d" % (lan, ports[name])
        S.NET, S.STUB = prof, None
        C.KNOWN.update(S.CANDIDATES)
    guest = RealGuest(dev, out)
    state = {"real_device": device}
    ctx = C.Ctx(guest, dev, C.Web(0, ""), out, state)
    try:
        results = C.run_scenarios(ctx, set(only) if only else None)
    finally:
        for _n, p in proxies:
            p.stop()
        if prof:
            prof.dump(os.path.join(out, "fakes"))
            prof.stop()
    summary = {"date": time.strftime("%Y-%m-%d %H:%M:%S"), "device": device, "account": C.ADMIN, "results": [{k: r[k] for k in ("id", "status", "detail", "rows", "seconds")} for r in results]}
    with open(os.path.join(out, "summary.json"), "w") as f:
        json.dump(summary, f, indent=1)
    fails = [r for r in results if r["status"] == "FAIL"]
    print("%d scenarios: %d PASS, %d FAIL, %d SKIP" % (len(results), sum(r["status"] == "PASS" for r in results), len(fails), sum(r["status"] == "SKIP" for r in results)))
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
