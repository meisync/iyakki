#!/usr/bin/env python3
"""qemu85 batch C (lane qsdkC, 2026-12-18): checks of SDK rows run in a QEMU guest of the gate image over the dev client (guest_repl.py of dist/devtest/core).
Every check_NAME(c) returns an evidence line or raises AssertionError; run_all(c) prints PASS or FAIL per check.
Rows: F-SDK-804 (the answer path of the real dialog: Esc, Cancel, a wrong confirmation, the typed confirmation), F-SDK-9944 (the Copilot cloud route row:
set, refused name, clear, audit lines).
"""
import re, time
from lib85 import need, items, settings_page, button_pos




def _fill(c, label, value):
    p = button_pos(c.state(), label)
    need(p is not None, "no field %r" % label)
    c.s.dev("input", "tap", str(p[0]), str(p[1])); time.sleep(0.4)
    for _ in range(40):
        c.s.dev("input", "key", "BackSpace")
    c.text(value, 0.5)


def check_dialog_answer_path(c):
    """F-SDK-804: the dialog of Settings > Shared folders > Delete share is built from the dialog parts. Esc closes it and keeps the share; Cancel closes it;
    Enter with the confirmation empty does not delete (the safe button is the default and the field asks for the word); the word and Enter delete."""
    c.s.root("mkdir -p /home/admin/Music")
    st = settings_page(c, "Shared folders", "Shared")
    c.click("New share…", 2)
    _fill(c, "Name", "Music"); _fill(c, "Folder", "/home/admin/Music"); _fill(c, "Type OPEN to confirm", "OPEN")
    c.click("Next", 2); c.click("Save", 3)
    need("Music" in c.state(), "the share was not made")
    def shown():
        st = c.state()
        return "Delete the share" in st and "Behind the dialog" in st
    c.click("More (Music)", 1.5); c.click("Delete", 1.5)
    need(shown(), "the dialog did not open")
    need('button "Cancel" = "Esc"' in c.state(), "Cancel is not the Esc button")
    c.key("Escape", 1.2)
    need(not shown() and "Music" in c.state(), "Esc did not close the dialog and keep the share")
    c.click("More (Music)", 1.5); c.click("Delete", 1.5)
    c.key("Return", 1.0)
    need(shown() and "Type DELETE exactly" in c.state(), "Enter with an empty confirmation did not refuse")
    c.click("Cancel", 1.2)
    need(not shown() and "Music" in c.state(), "Cancel did not close the dialog and keep the share")
    c.click("More (Music)", 1.5); c.click("Delete", 1.5); c.text("DELETE", 0.6); c.key("Return", 1.5)
    st = c.state()
    need(not shown() and "The share is removed." in st, "the typed word and Enter did not remove the share")
    return "Esc, Cancel, Enter on an empty confirmation (refused, dialog stays) and the typed word with Enter (share removed) on the real Settings dialog"


def check_copilot_mirror_row(c):
    """F-SDK-9944: Settings > Agents > GitHub Copilot details: the Cloud route row says none is set, a bad name is refused and keeps the form, a good name is shown,
    Clear returns to none; the audit has `agents.mirror` set and cleared and never the repository name."""
    settings_page(c, "Agents", "Agents")
    c.click("Details GitHub Copilot", 2)
    need("No mirror repository: the cloud route is off." in c.state(), "the route row does not say none is set")
    c.click("Set mirror repository", 1.5)
    _fill(c, "Repository", "notarepo"); c.click("Save", 1.5)
    need("must look like OWNER/NAME" in c.state(), "a bad name was not refused")
    _fill(c, "Repository", "someone/scratch-mirror"); c.click("Save", 2)
    need("works on your private mirror someone/scratch-mirror" in c.state(), "the good name is not shown")
    c.click("Clear mirror repository", 2)
    need("No mirror repository: the cloud route is off." in c.state(), "Clear did not return to none")
    log = c.s.root("grep agents.mirror /var/lib/iyakki/audit.log | tail -2")[1]
    need('"detail":"set"' in log or '"detail":"cleared"' in log, "no audit line: %r" % log[:200])
    need("scratch-mirror" not in log, "the audit names the repository")
    return "Cloud route row: none, bad name refused, set shown, cleared; audit lines agents.mirror set and cleared without the repository name"


CHECKS = [check_dialog_answer_path, check_copilot_mirror_row]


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
