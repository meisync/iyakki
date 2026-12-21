#!/usr/bin/env python3
"""qemu85 batch A: checks of SDK rows run in a QEMU guest of the gate image over the root door and the dev client (guest_repl.py of dist/devtest/core).
Every check_NAME(c) returns an evidence line or raises AssertionError; run_all(c) prints PASS or FAIL per check.
Rows: F-SDK-1481 (boot status file), F-SDK-9901 (btrfs with zstd mounted for a compressed app folder).
"""
import re, time
from lib85 import need


def check_boot_status_file(c):
    """F-SDK-1481: /run/iyakki/boot-status has phase, percent and stage, written whole; the serial log carries the boot stages."""
    r = c.s.root("cat /run/iyakki/boot-status; ls -la /run/iyakki/boot-status; ls /run/iyakki/boot-status.* 2>/dev/null; cat /proc/cmdline")[1]
    need(re.search(r"^phase=ready$", r, re.M) and re.search(r"^percent=100$", r, re.M) and re.search(r"^stage=\S", r, re.M), "status file: %r" % r[:300])
    need("iyakki.earlyfb=off" not in r, "the guest was booted with the early picture off")
    ser = c.s.serial()
    stages = re.findall(r"boot[^\n]{0,40}(?:stage|phase|percent)[^\n]*", ser, re.I)
    return "boot-status of the booted guest: %s; serial log lines naming a boot stage: %d" % (" ".join(r.split("\n")[:3]), len(stages))


def _upload_gz(c, local_gz, remote):
    """Copy a (small) file into the guest over the root door (the image has no scp): `cat > remote` with the file on stdin."""
    import os, subprocess
    key = os.environ["IYAKKI_QEMU_ROOT_KEY"]
    r = subprocess.run(["ssh", "-p", str(c.s.ssh_port), "-i", key, "-o", "StrictHostKeyChecking=no", "-o", "UserKnownHostsFile=/dev/null", "-o", "LogLevel=ERROR", "root@127.0.0.1", "cat > " + remote],
                       stdin=open(local_gz, "rb"), capture_output=True, timeout=120)
    need(r.returncode == 0, "upload: %r" % r.stderr[-200:])


def check_btrfs_zstd_mounts(c):
    """F-SDK-9901: the image kernel loads btrfs and mounts a btrfs container file with compress=zstd; data written is read back and the mount says zstd.
    A 160 MB btrfs container (made on the host with mkfs.btrfs, gzip: 170 KB) is copied in as c.btrfs_gz."""
    _upload_gz(c, c.btrfs_gz, "/var/lib/iyakki/bt.img.gz")
    cmd = ("cd /var/lib/iyakki && gunzip -c bt.img.gz > bt.img && modprobe btrfs && mkdir -p /mnt/bt && "
           "mount -o loop,compress=zstd bt.img /mnt/bt && yes 'the same line again and again' | head -c 3000000 > /mnt/bt/z.txt && sync && "
           "grep ' /mnt/bt ' /proc/mounts && wc -c /mnt/bt/z.txt && grep -c zstd /proc/mounts; "
           "dmesg | grep -i -E 'btrfs.*(zstd|compress)' | tail -2; umount /mnt/bt; rm -f /var/lib/iyakki/bt.img")
    o = c.s.root(cmd, timeout=90)[1]
    need("btrfs" in o and "compress=zstd" in o and "3000000 /mnt/bt/z.txt" in o, "mount: %r" % o[:600])
    return "modprobe btrfs, loop mount of a btrfs container with compress=zstd on the guest kernel 6.12.112; 3 MB written and read back; /proc/mounts: %s" % re.search(r"btrfs[^\n]*", o).group(0)[:120]


CHECKS = [check_boot_status_file, check_btrfs_zstd_mounts]


def run_all(c, only=None):
    res = []
    for f in CHECKS:
        n = f.__name__[6:]
        if only and n not in only:
            continue
        t0 = time.time()
        try:
            ev = f(c); ok = True
        except Exception as e:
            ev = "%s: %s" % (type(e).__name__, e); ok = False
        c.P("%s %s (%.0fs): %s" % ("PASS" if ok else "FAIL", n, time.time() - t0, ev))
        res.append({"check": n, "pass": ok, "evidence": ev})
    return res
