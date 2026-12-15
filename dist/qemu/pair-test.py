#!/usr/bin/env python3
"""The `pair` profile: two or three QEMU guests of ONE signed lean pack, paired as a fleet and driven through the Machines switcher (F-FLEET-19 to 22).

    python3 dist/qemu/pair-test.py PACK_DIR [--guests 2|3] [--out DIR] [--dry-run] [--only-boot]
    ./run.sh autotest --profile pair --image PACK_DIR [--rows F-FLEET-19,...]        (the runner calls this script through `host-script:`)

PACK_DIR is a pack folder as `iyakki dev update-pack` writes it (`boot/bzImage`, `boot/INITRD`, `boot/ROOT.SFS`, `update.json`). The pack is never written to:
* one shared base disk (the pack's `boot/ROOT.SFS` on a FAT volume labelled IYAKKI-BOOT) is made once under ~/iyakki-work/autotest/pair-base/ and only read;
* every guest gets a qcow2 overlay over it, an empty IYAKKI-DATA ext4 disk, its own dev-client pairing port (forwarded to a distinct host port) and its own name
  (qemu-a is the master, qemu-b and qemu-c are hosts);
* the guests are joined by a QEMU multicast socket network: eth1 of each guest is 192.168.77.11, .12, .13 (set with the harness's root door, `iyakki.ssh=1` and the
  diagnostics key `$IYAKKI_QEMU_ROOT_KEY`, the same door dist/qemu/session_lib.py uses);
* the sign-in and the dev-client pairing are the runner's existing ones (dist/qemu/session_lib.py: a scratch administrator made by typing at the first-start screen,
  developer mode from Settings, the code read off the guest's screen). Nothing here types a password into a real device or goes around a refusal.
Evidence (screenshots, serial logs, the fleet pages as text, step.json) goes to OUT (default ~/iyakki-work/autotest/<time>/pair). Guard: at least 60 GB free on the home disk.
Exit: 0 every step passed, 1 a step failed, 2 could not run (a guard, a missing tool).
"""
import json
import os
import re
import shutil
import socket
import subprocess
import sys
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))
for p in (os.path.join(ROOT, "dist", "autotest"), os.path.join(ROOT, "dist", "devtest"), HERE):
    sys.path.insert(0, p)
import pairlib as PL  # noqa: E402
import results as R  # noqa: E402

WORK = os.path.join(os.path.expanduser("~"), "iyakki-work")
BASE = os.path.join(WORK, "autotest", "pair-base")
ROWS = ("F-FLEET-19", "F-FLEET-20", "F-FLEET-21", "F-FLEET-22")


def arg(name, default=None):
    return sys.argv[sys.argv.index(name) + 1] if name in sys.argv else default


def free_port():
    s = socket.socket()
    s.bind(("127.0.0.1", 0))
    p = s.getsockname()[1]
    s.close()
    return p


def sh(cmd, **kw):
    return subprocess.run(cmd, capture_output=True, text=True, **kw)


def plan_text(guests, pack, out):
    lines = ["pair profile: %d guests of %s" % (len(guests), pack), "evidence: %s" % out]
    for g in guests:
        lines.append("  %-7s %-6s dev port %s, web %s, ssh %s, link %s %s, overlay %s" % (g.name, g.role, g.dev_port, g.web_port, g.ssh_port, g.link_ip, g.link_mac, g.overlay))
    lines.append("steps: boot+sign-in+dev-pair, link, firewall, fleet create/join/approve, host role, approve viewer, switch (Ctrl+Alt+S), type, back, unpair, cut link")
    return "\n".join(lines)


def main():
    pack = os.path.abspath(next((a for a in sys.argv[1:] if not a.startswith("--") and os.path.isdir(a)), os.path.join(WORK, "pack-1208g")))
    n = int(arg("--guests", "2"))
    out = os.path.abspath(arg("--out", os.path.join(WORK, "autotest", time.strftime("%Y%m%d-%H%M%S"))))
    work = os.path.join(out, "pair")
    guests = PL.plan(n, work, ports=[(free_port(), free_port(), free_port()) for _ in range(n)])
    if "--dry-run" in sys.argv:
        print(plan_text(guests, pack, out))
        return 0
    if not PL.disk_ok(WORK):
        print("pair: needs 60 GB free on the home disk (the pair profile's own guard)", file=sys.stderr)
        return 2
    for tool in ("qemu-system-x86_64", "qemu-img", "mkfs.vfat", "mcopy", "unsquashfs", "tesseract", "mkfs.ext4"):
        if not shutil.which(tool):
            print("pair: needs %s" % tool, file=sys.stderr)
            return 2
    import pairdrive
    return pairdrive.run(pack, guests, out, work, n)


if __name__ == "__main__":
    sys.exit(main())
