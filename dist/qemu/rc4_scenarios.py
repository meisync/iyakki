#!/usr/bin/env python3
"""RC4 extra scenarios (2026-12-05): checks of the security review fixes in the real lean image, run through core_scenarios' harness against a guest that is already up
and paired:   python3 rc4_scenarios.py attach OUTDIR [--only ID,ID]
S-1/S-2 (KI-3980): `su -c id` as the restricted user must fail, no setuid file, no authorized_keys; S-8 (KI-3982): dmesg_restrict=1, a local user cannot read the kernel
log while the paired developer computer still can (`dev dmesg`)."""
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import core_scenarios as C  # noqa: E402


@C.scenario("rc4_su_as_nobody_fails", ["F-SYS-03"])
def sc_su(c):
    rc, out = c.dev.sh("id; su -c id </dev/null 2>&1; echo rc=$?")
    assert "uid=0" not in out, "su gave root to the restricted user: %s" % out
    assert "rc=0" not in out, "su -c id succeeded for the restricted user: %s" % out
    return "restricted user; `su -c id`: %s" % out.replace("\n", " | ")[:200]


@C.scenario("rc4_no_setuid_no_authorized_keys", ["F-SYS-03"])
def sc_files(c):
    out = c.shell_ok("find / -xdev -type f \\( -perm -4000 -o -perm -2000 \\) 2>/dev/null | head; echo ---; ls -l /etc/iyakki/authorized_keys 2>&1; ls -l /bin/busybox; echo ---; ls /etc/iyakki; ls -la /root/.ssh 2>&1 | head -3")
    first = out.split("---")[0].strip()
    assert first == "", "setuid or setgid files in the guest: %s" % first
    assert "No such file" in out.split("---")[1], "authorized_keys exists: %s" % out
    assert "-rwxr-xr-x" in out and "rws" not in out.split("---")[1], "busybox mode: %s" % out
    return out.replace("\n", " | ")[:300]


@C.scenario("rc4_dmesg_restricted_but_diagnostics_read_it", ["F-SYS-03"])
def sc_dmesg(c):
    out = c.shell_ok("cat /proc/sys/kernel/dmesg_restrict /proc/sys/kernel/kptr_restrict; dmesg </dev/null 2>&1 | head -2; echo rc=$?")
    lines = out.split("\n")
    assert lines[0].strip() == "1", "dmesg_restrict is %r" % lines[0]
    assert not any("Linux version" in l or "] " in l[:12] for l in lines[2:4]), "the restricted user could read the kernel log: %s" % out
    rc, kl = c.dev.run("dmesg", "--grep", "EXT4-fs")
    assert rc == 0 and kl.strip(), "dev dmesg gave nothing (rc %d): %s" % (rc, kl[:200])
    rc2, diag = c.dev.run("diag")
    assert rc2 == 0 and diag.strip(), "dev diag failed: %s" % diag[:200]
    return "dmesg_restrict=1, restricted dmesg: %s; dev dmesg lines: %d; dev diag %d bytes" % (lines[2:4], len(kl.splitlines()), len(diag))


@C.scenario("rc4_remote_access_stop_closes_the_boot_front_end", ["F-WEB-14"])
def sc_stop_with_screen(c):
    """KI-3964 on the image, WITH a screen: the boot front end answers on 8443; Settings, Remote access, Stop closes it at once (no card), the page says off, the port refuses."""
    web = C.Web(C.WEB_PORT, "")
    try:
        up = web.request("GET", "/healthz")[0] == 200
    except OSError:
        up = False
    if not up and C.screen_app(c)[0] != "":
        # the boot front end is already closed in this guest (remote_access_switch_rules_and_boot_flag stops it first and checks that the port refuses): nothing left to stop here
        raise C.Skip("the boot front end no longer answers on 8443 in this guest (an earlier scenario stopped it); run this scenario first on a fresh guest to see it")
    assert up, "the boot front end does not answer before Stop"
    w = C.settings_open(c, "remote", "Remote access")
    before = [C.row_value(w, "Status") or ""]
    t0 = max(r["ts"] for r in c.audit())
    btn = ["Use this desktop from a browser (the switch)"]
    rc, out = C.click_switch(c, "Use this desktop from a browser")  # the switch of the redesigned page replaces the old Stop button
    assert rc == 0, "the switch could not be pressed (%s): %s" % (out, w[:30])
    import time
    time.sleep(6)
    app, st = C.screen_app(c)
    words = C.screen_words(st)
    card = [x for x in words if "only way to reach this computer" in x]
    assert not card, "a card asked although this computer has a screen: %s" % card
    try:
        code = web.request("GET", "/healthz")[0]
    except OSError:
        code = 0
    assert code == 0, "https 8443 still answers (%s) after Stop" % code
    after = [C.row_value(words, "Status") or ""]
    assert after[0].startswith("off"), "the page after Stop: %s" % after
    rows = c.audit()
    assert C.audit_find(rows, "webaccess.stopped", after_ts=t0), "webaccess.stopped is not in the audit"
    return "before: %s; Stop clicked (%s); 8443 refuses connections; page: %s; audit webaccess.stopped" % (before, btn[0], after[:1])


if __name__ == "__main__":
    sys.exit(C.main(sys.argv))
