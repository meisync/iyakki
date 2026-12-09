"""The harness of the `pair` profile: N QEMU guests of ONE signed lean pack, joined by a host-side link (docs/development/AUTOTEST.md, "The pair profile").

Pure parts only (plans, command lines, the disk guard, the step log); the driver that boots and drives the guests is dist/qemu/pair-test.py.

* Every guest has its own copy-on-write overlay (qcow2) over ONE shared read-only base disk (the pack's boot volume as a FAT image with `boot/ROOT.SFS`) and its own small
  IYAKKI-DATA ext4 disk, so the pack stays untouched and a guest needs a few MB of disk. The kernel and the first-stage initrd come from the pack too.
* A second network card of every guest is a QEMU `socket` netdev on one multicast group of the host: the guests reach each other on 192.168.77.1X (the first card
  is the usual user-mode network with the dev-client pairing port forwarded to its own host port).
* The `pair` profile has its OWN disk guard: at least 60 GB free on the home disk (the overlays need under 5 GB). The 85 percent rule of the other profiles is untouched.
"""
import os
import shutil

NAMES = ("qemu-a", "qemu-b", "qemu-c", "qemu-d")
MCAST = "230.0.77.1:17771"
NET = "192.168.77"
MAX_RAM = 2048
NEED_GB = 60


class Guest:
    def __init__(self, index, name, role, work, dev_port, web_port, ssh_port):
        self.index, self.name, self.role = index, name, role
        self.dev_port, self.web_port, self.ssh_port = dev_port, web_port, ssh_port
        self.link_mac = "52:54:00:77:00:%02x" % (index + 1)
        self.link_ip = "%s.%d" % (NET, 11 + index)
        d = os.path.join(work, name)
        self.dir = d
        self.overlay = os.path.join(d, "boot.qcow2")
        self.data = os.path.join(d, "data.img")
        self.serial = os.path.join(d, "ser.log")
        self.monitor = os.path.join(d, "mon.sock")
        self.home = os.path.join(d, "home")   # the dev client's own folder for this guest (its pairing keys)


def plan(n, work, ports):
    """The guests of one run: qemu-a is the master, the others are hosts. `ports` is a (dev, web, ssh) host port triple per guest."""
    if not 2 <= n <= len(NAMES):
        raise ValueError("the pair profile takes 2 to %d guests, not %d" % (len(NAMES), n))
    if len(ports) < n:
        raise ValueError("one port triple per guest")
    w = os.path.abspath(work)
    if w == "/tmp" or w.startswith("/tmp/"):
        raise ValueError("overlays and evidence stay outside /tmp (it is wiped on a reboot)")
    return [Guest(i, NAMES[i], "master" if i == 0 else "host", w, *ports[i]) for i in range(n)]


def qemu_cmd(g, base, ram=MAX_RAM):
    """The QEMU command line of one guest. `base` is the folder with bzImage and INITRD of the pack (the base disk is only the overlay's backing file)."""
    if ram > MAX_RAM:
        raise ValueError("a guest of the pair profile gets at most %d MB" % MAX_RAM)
    return ["qemu-system-x86_64", "-accel", "kvm", "-accel", "tcg", "-m", str(ram), "-smp", "2", "-display", "none", "-vga", "std", "-no-reboot",
            "-audiodev", "none,id=snd0", "-smbios", "type=1,manufacturer=Acme,product=Example Laptop 7,version=1.0,serial=SECRET-SERIAL-%d" % (g.index + 1),
            "-device", "virtio-keyboard-pci", "-device", "qemu-xhci,id=xh", "-device", "usb-mouse,bus=xh.0", "-device", "intel-hda", "-device", "hda-duplex,audiodev=snd0",
            "-kernel", os.path.join(base, "bzImage"), "-initrd", os.path.join(base, "INITRD"),
            "-append", "console=ttyS0 panic=-1 iyakki.ssh=1",
            "-drive", "file=%s,format=qcow2,if=virtio" % g.overlay, "-drive", "file=%s,format=raw,if=virtio" % g.data,
            "-netdev", "user,id=n0,hostfwd=tcp:127.0.0.1:%d-:7979,hostfwd=tcp:127.0.0.1:%d-:8443,hostfwd=tcp:127.0.0.1:%d-:22" % (g.dev_port, g.web_port, g.ssh_port),
            "-device", "e1000e,netdev=n0",
            "-netdev", "socket,id=link0,mcast=%s,localaddr=127.0.0.1" % MCAST, "-device", "e1000e,netdev=link0,mac=%s" % g.link_mac,
            "-serial", "file:" + g.serial, "-monitor", "unix:%s,server,nowait" % g.monitor]


def overlay_command(base_raw, overlay):
    return ["qemu-img", "create", "-q", "-f", "qcow2", "-F", "raw", "-b", base_raw, overlay]


def cut_link_command(g):
    """The QEMU monitor command that pulls the guest's cable of the host-side link (the guest sees the carrier go)."""
    return "set_link link0 off"


def restore_link_command(g):
    return "set_link link0 on"


def disk_ok(path, need_gb=NEED_GB):
    """The disk guard of the `pair` profile only: enough FREE space (default 60 GB), not a share of the disk. The other profiles keep the 85 percent rule of run.py."""
    p = path
    while not os.path.exists(p):
        parent = os.path.dirname(p)
        if parent == p:
            break
        p = parent
    return shutil.disk_usage(p).free >= need_gb * 2**30


class StepLog:
    """What each step of a run said; a row's result is made from the steps that name it."""

    def __init__(self):
        self.steps = []

    def add(self, name, status, detail="", rows=(), evidence=()):
        if status not in ("PASS", "FAIL", "BLOCKED", "NEEDS-HW"):
            raise ValueError(status)
        self.steps.append({"step": name, "status": status, "detail": detail, "rows": list(rows), "evidence": list(evidence)})

    def of_row(self, row):
        return [s for s in self.steps if row in s["rows"]]

    def row_status(self, row):
        """(status, reason): FAIL beats BLOCKED beats PASS; a row with no step is BLOCKED; a hardware step leaves the row to a person (NEEDS-HUMAN)."""
        st = self.of_row(row)
        if not st:
            return "BLOCKED", "no step of this run covers the row"
        for want, out in (("FAIL", "FAIL"), ("BLOCKED", "BLOCKED")):
            bad = [s for s in st if s["status"] == want]
            if bad:
                return out, "; ".join("%s: %s" % (s["step"], s["detail"]) for s in bad)[:300]
        if any(s["status"] == "NEEDS-HW" for s in st):
            return "NEEDS-HUMAN", "; ".join(s["step"] for s in st if s["status"] == "NEEDS-HW")
        return "PASS", ""
