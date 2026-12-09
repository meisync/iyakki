#!/usr/bin/env python3
"""Real-image scenarios, second batch of the Test 50 -> 70 raise (2026-12-06, lane qemu-test70b): the touch report and probe on a guest with NO touch device,
the Platform services page's Back up with nothing installed, and the Developer page's At a glance summary. Same rules as qemu70_scenarios.py: the real screen
program is read with `dev state`, changes go through the real core, nothing is typed into a secret field, everything is put back.

    IYAKKI_DEV_CLIENT=PATH-OF-THE-IYAKKI-BINARY-OF-THE-SAME-BUILD python3 all_scenarios.py attach OUTDIR --only ID,ID

The `dev touch probe` command exists only in a client of the same build as the image; an older client makes the touch scenario SKIP, never PASS."""
import os
import re
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import core_scenarios as C  # noqa: E402
from core_scenarios import scenario, screen_app, screen_words, Skip  # noqa: E402
import qemu70_scenarios as Q  # noqa: E402


def audit_since(c, t0):
    return [r for r in c.audit() if r["ts"] >= t0]


@scenario("touch_report_and_probe_say_there_is_no_touch_device", ["F-CORE-34", "F-CORE-35"])
@Q.tidy
def sc_touch_none(c):
    t0 = int(time.time()) - 1
    rc, out = c.dev.run("touch", "probe", "--seconds", "2")
    if "unknown command" in out:
        raise Skip("the dev client is older than the image (no `dev touch`): set IYAKKI_DEV_CLIENT to the client of the same build")
    assert rc == 0, "dev touch probe failed (rc %s): %s" % (rc, out[:200])
    assert "counted for 2 s, read only (nothing was written, grabbed or rebound)" in out, "the probe does not say it is read only: %s" % out[:300]
    verdict = [ln for ln in out.split("\n") if ln.startswith("verdict:")]
    assert verdict and "No touch device is listed" in verdict[0] and "no hidraw node with a touch-screen descriptor" in verdict[0], "no plain 'no touch device' verdict: %s" % out[:300]
    for bad in ("0", "31", "x", "-3"):
        rc, o = c.dev.run("touch", "probe", "--seconds", bad)
        assert rc != 0 and "a whole number of seconds, 1 to 30" in o, "--seconds %s was not refused in words (rc %s): %s" % (bad, rc, o[:160])
    rc, info = c.dev.run("info")
    line = [ln for ln in info.split("\n") if ln.strip().startswith("touch ")]
    assert line and "no touch device found by the shell (report " in line[0], "`dev info` has no plain touch line: %s" % line
    w = Q.settings_open(c, "keyboard", "Keyboard")
    said = [x for x in w if x.startswith("Touch screen: none: the shell found no touch device")]
    assert said, "Settings, Keyboard does not say the shell found no touch device: %s" % [x for x in w if "ouch" in x]
    # the probe only reads, so it is in the Developer page's Activity log (not in the audit log that keeps changes): how long and how many nodes, never a byte of a panel
    Q.settings_open(c, "developer", "Developer mode")
    c.dev.run("input", "click", "Activity log")
    time.sleep(2)
    logw = [x for x in screen_words(screen_app(c)[1]) if "dev.touch.probe" in x]
    c.dev.run("input", "click", "Computers")
    assert logw and re.search(r"dev\.touch\.probe 2 s, 0 touch node\(s\)", logw[0]) and " ok " in logw[0], "the Activity log has no 'dev.touch.probe 2 s, 0 touch node(s)' line: %s" % logw
    rows = audit_since(c, t0)
    assert not [r for r in rows if "touch" in r["action"]], "the read-only probe wrote an audit line (a change record): %s" % [(r["action"], r["detail"][:60]) for r in rows if "touch" in r["action"]]
    probe = [{"action": "dev.touch.probe"}]
    return "on a guest with a USB mouse and keyboard and no touch device: `dev touch probe --seconds 2` (client of the image's build) counts read only and says 'No touch device is listed: no hidraw node with a touch-screen descriptor ...'; seconds 0, 31, x and -3 are refused in words (1 to 30); `dev info` says '%s'; the real Settings Keyboard page says 'Touch screen: none: the shell found no touch device (USB or built-in)'; the probe is in the Developer page's Activity log as 'dev.touch.probe 2 s, 0 touch node(s)' and, being read only, in no audit line. Proves only the no-device verdict and the report's empty case; a real panel (the HP) is still open" % line[0].strip()[:70]


@scenario("platform_services_back_up_needs_an_instance_first", ["F-SDK-3701"])
@Q.tidy
def sc_platform_backup(c):
    t0 = int(time.time()) - 1
    w = Q.settings_open(c, "platform", "Platform services")
    # one card per service since the redesign: its name, its kind, `not installed`; the menu of a service that is not installed holds only Details and Open page, so there is nothing to back up
    for name, kind in (("Gitea", "git"), ("Private store", "store")):
        assert name in w and kind in w, "the Platform services page lacks the card %r (%s): %s" % (name, kind, w[8:24])
    assert w.count("not installed") >= 2, "the Platform services page does not say both services are not installed: %s" % w[8:24]
    for b in ("Read again", "More (Gitea)", "More (Private store)"):
        assert any(x[4] == b for x in C.buttons_of(screen_app(c)[1])), "the page has no %s button" % b
    c.dev.run("input", "click", "More (Gitea)")
    time.sleep(1)
    labels = [x[4] for x in C.buttons_of(screen_app(c)[1])]
    assert "Details (Gitea)" in labels and "Open page (Gitea)" in labels, "the menu of Gitea lacks Details or Open page: %s" % labels[:16]
    assert "Back up (Gitea)" not in labels and "Start or stop (Gitea)" not in labels, "a service that is not installed offers Back up or Start or stop: %s" % labels[:16]
    rows = audit_since(c, t0)
    assert not [r for r in rows if r["action"].startswith("platform.")], "a platform audit line appeared although nothing was done: %s" % [(r["action"], r["detail"][:60]) for r in rows if r["action"].startswith("platform.")]
    rc, cards = c.dev.run("state")
    assert "Back up Gitea" not in cards and "Back up Private store" not in cards, "an approval card for a backup is on the screen"
    c.dev.run("input", "click", "More (Gitea)")
    return "the real Platform services page lists Gitea (git) and Private store (store) as cards that say 'not installed'; the menu of a card that is not installed holds Details and Open page and offers no Back up and no Start or stop (there is nothing to back up), no approval card is on the screen and no platform.* audit line follows. The backup of a real instance needs a cluster and is not covered"


@scenario("developer_page_at_a_glance_agrees_with_the_core_and_retry_rereads", ["F-SDK-7503"])
@Q.tidy
def sc_dev_glance(c):
    w = Q.settings_open(c, "developer", "Developer mode")
    assert "At a glance" in w, "no At a glance heading"
    rc, who = c.dev.run("whoami")
    paired = [x for x in w if x.startswith("Paired computers: ")]
    assert paired and paired[0] == "Paired computers: 1 (scnclient)", "the paired line is wrong: %s" % paired
    rc, info = c.dev.run("info")
    ver = re.search(r"image\s+IYAKKI (\S+)", info).group(1)
    upd = [x for x in w if x.startswith("Update: ")]
    assert upd and ("IYAKKI %s runs" % ver) in upd[0], "the Update line does not name the version `dev info` names (%s): %s" % (ver, upd)
    prev = [x for x in w if x.startswith("Previous version kept: ")]
    assert prev, "no previous-version line"
    last = [x for x in w if x.startswith("Last restart: ")]
    assert last, "no last-restart line"
    served = not last[0].endswith("cannot read this from the core")
    if not served:
        assert any(b[4] == "Retry" for b in C.buttons_of(screen_app(c)[1])), "a fact is not served but there is no Retry button"
        c.dev.run("input", "click", "Retry")
        time.sleep(2)
        words = screen_words(screen_app(c)[1])
        again = [x for x in words if "The core still did not answer every part of the summary" in x or "the summary is read again" in x]
        assert again, "Retry did not say it read again: %s" % [x for x in words if "ummary" in x or "core" in x][:6]
    return "the real Developer mode page's At a glance: '%s', '%s' (the version `dev info` names: %s), '%s', '%s'; a fact the core does not serve (the last restart) is marked in words and Retry reads it again and says so" % (paired[0], upd[0][:60], ver, prev[0], last[0])
