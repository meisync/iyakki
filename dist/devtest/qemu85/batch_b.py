#!/usr/bin/env python3
"""qemu85 batch B: screen checks of SDK rows in a QEMU guest of the gate image (guest_repl.py of dist/devtest/core; the guest carries a qemu-xhci controller, IYAKKI_QEMU_EXTRA).
Every check_NAME(c) returns an evidence line or raises AssertionError. Checks marked EXPECTED FAIL pin a bug found in this lane (KNOWN-ISSUES KI-376xx): a failed check is the finding.
Rows: F-SDK-7496 and F-SDK-8303 (a message that cannot be sent is kept as pending), F-SDK-3706 (the header rules as a table), F-SDK-2500 and F-SDK-9581 (the USB attach card),
F-SDK-924 (a second drive: mount, unmount, eject).
"""
import os, re, time
import lib85 as L
from lib85 import need


def check_chat_without_a_model_keeps_the_message_pending(c):
    """EXPECTED FAIL (KI-37600): no model is answering on the guest; the message must stay as PENDING ('Not sent: 1', buttons Edit 1 and Drop 1), not become one red Problem line."""
    c.open("CHAT", 3)
    c.click("New chat", 1.5)
    c.click("Ask the assistant", 0.6)
    c.text("a message nobody can answer yet", 0.6)
    c.click("Send", 2.5)
    st = c.state()
    names = " | ".join(re.findall(r"^\s+\d+,\d+\s+\d+x\d+\s+(.*)$", st, re.M))
    need("Not sent" in st or "Edit 1" in names, "no pending message: the screen shows %r" % " ".join(re.findall(r"^\s+\d+,\d+\s+((?:Error|Problem)[^\n]*)$", st, re.M))[:200])
    need("Drop 1" in names, "no Drop 1 button")
    return "the message stayed pending with Edit 1 and Drop 1"


def check_header_rules_are_a_table(c):
    """EXPECTED FAIL (KI-37601): Settings, Browser, Custom headers with rules shows a table with the columns Name, Header, Value, Sites and State."""
    st = L.open_header_rules(c)
    if "On or off" not in st:
        for i in range(2):
            L.tap_button(c, "Add")
            for t in ["Rule %d" % i, "X-Key-%d" % i, "v%d" % i, "h%d.example.org" % i]:
                c.text(t, 0.3); c.key("Tab", 0.3)
            c.click("Save", 2.0)
        st = c.state()
    # the column titles are drawn as plain text lines (`x,y  Name`); the sortable ones also carry a `Sort by Name` button
    cols = [w for w in ("Name", "Header", "Value", "Sites", "State") if re.search(r"^\s+\d+,\d+\s+(?:\d+x\d+\s+)?%s$" % w, st, re.M)]
    need(len(cols) == 5, "no table: the rules are cards (%s); only the column words %s are on the screen; page says: %s" % ("Sort the rules" in st, cols, re.findall(r"Sort the rules", st)))
    return "the rules are a table with the columns " + ", ".join(cols)


def _mon(c, cmd, wait=1.0):
    """One monitor command and its reply text (the guest's Vm.cmd sends and does not read)."""
    import time as _t
    m = c.s.guest.vm.mon
    m.settimeout(0.3)
    try:
        while m.recv(65536):
            pass
    except OSError:
        pass
    m.send((cmd + "\n").encode()); _t.sleep(wait)
    try:
        return m.recv(65536).decode("latin1")
    except OSError:
        return ""


def _unplug_old_sticks(c):
    """A stick of an earlier run stays plugged in on the QEMU side after Eject (the guest only lets go of it), and a second plug of the same image file never raises an attach event:
    take every stk* device and its ud* drive away first (this was why the second run of the check failed with 'the attach card did not come up')."""
    for sid in sorted(set(re.findall(r"ID: (stk\w+)", _mon(c, "info usb")))):
        _mon(c, "device_del " + sid, 1.5)
    time.sleep(1.5)
    for did in sorted(set(re.findall(r"^(ud\w+) \(#block", _mon(c, "info block"), re.M))):
        _mon(c, "drive_del " + did, 0.5)


def check_usb_attach_card_and_second_drive(c, stick=os.path.expanduser("~/iyakki-work/qemu85-run/stick2.img")):
    """F-SDK-2500, F-SDK-9581, F-SDK-924: a USB stick with an MBR and a FAT32 partition is plugged into the guest's xhci controller while Disks is open: the attach card (Ignore, Mount only,
    Mount and open) comes up; Mount and open mounts it read only and opens Files at Home / media / STICK2P; then in Disks Unmount and Eject on the real core, the stick gone from /proc/partitions."""
    _unplug_old_sticks(c)
    c.open("DISKS", 3)
    g = c.s.guest
    tag = "%x" % int(time.time())
    r1 = _mon(c, "drive_add 0 if=none,id=ud%s,file=%s,format=raw" % (tag, stick), 1)
    r2 = _mon(c, "device_add usb-storage,bus=xhci85.0,drive=ud%s,id=stk%s" % (tag, tag), 3)
    need("rror" not in r1 and "rror" not in r2 and "uplicate" not in r1 + r2 and "ailed" not in r1 + r2, "the monitor refused the stick: %r %r" % (r1[-120:], r2[-120:]))
    time.sleep(6)
    st = c.state()
    need("Mount and open" in st and "Mount only" in st and "Ignore" in st, "the attach card did not come up: %s" % " ".join(re.findall(r"USB drive connected[^\n]*", st))[:150])
    out = ["the attach card came up as a dialog with Mount and open, Mount only, Ignore"]
    c.click("Mount and open", 4)
    st = c.state()
    need(st.startswith("app: Files") and re.search(r"Home / media / STICK", st), "Files did not open at the mounted folder: %s" % st[:120])
    mnt = c.s.root("grep ' /home/admin/media/' /proc/mounts")[1]
    need(" ro," in mnt, "the stick is not mounted read only: %s" % mnt[:120])
    out.append("Mount and open: mounted read only (%s), Files opened at Home / media / STICK2P" % mnt.split()[1])
    c.open("DISKS", 2)
    c.click("Open", 2)
    st = c.state()
    need("Unmount" in st, "no drive page with Unmount: %s" % st[:100])
    c.click("Unmount", 2.5)
    need(c.s.root("grep -c ' /home/admin/media/' /proc/mounts")[1].strip() == "0", "still mounted after Unmount")
    out.append("Unmount")
    c.click("Eject", 3)
    need(" sda" not in c.s.root("cat /proc/partitions")[1], "sda still listed after Eject")
    out.append("Eject: the stick is gone from /proc/partitions")
    return "; ".join(out)


CHECKS = [check_chat_without_a_model_keeps_the_message_pending, check_header_rules_are_a_table, check_usb_attach_card_and_second_drive]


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
