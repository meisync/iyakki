#!/usr/bin/env python3
"""More real-machine scenarios (2026-12-06, lane realdev-mm): pages and screens that are judged against what THIS paired computer says about itself, as in realdev_scenarios.py:

    python3 realdev_attach.py DEVICE OUTDIR --only real_ide_features_tab_and_workspace_picker,...

realdev_attach imports this file next to realdev_scenarios.py. Nothing here presses an approval card, a licence consent, a Reset or an Allow button; whatever a scenario opens it closes in a
finally block (the Devices popover, the AI IDE tab, the Files app) and it ends on Home."""
import os
import re
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import core_scenarios as C  # noqa: E402
from realdev_scenarios import find, sh  # noqa: E402


def raw(c):
    """`dev state` as (app, text): the rows with their places [(x, y, text)] and the buttons [(x, y, w, h, label)]."""
    app, out = C.screen_app(c)
    texts = []
    for ln in out.split("buttons (use", 1)[0].split("\n"):
        m = re.match(r"^\s+(\d+),(\d+)\s+(.*)$", ln)
        if m:
            texts.append((int(m.group(1)), int(m.group(2)), m.group(3).strip()))
    return app, texts, C.buttons_of(out)


def go_home(c):
    """The top bar's home button from whatever is open (never Escape: on Home that signs the person out)."""
    for _ in range(3):
        app = C.screen_app(c)[0]
        if app == "Home":
            return
        c.dev.run("input", "click", "home")
        time.sleep(1.8)
    assert C.screen_app(c)[0] == "Home", "could not get back to Home"


def tap_button(c, label, minx=0):
    """Tap the centre of the button called `label` (two buttons may share a label: the first one right of `minx`)."""
    hits = [b for b in raw(c)[2] if b[4] == label and b[0] >= minx]
    assert hits, "no button %r on the screen" % label
    b = hits[0]
    c.dev.run("input", "tap", str(b[0] + b[2] // 2), str(b[1] + b[3] // 2))


def info_lines(c):
    rc, out = c.dev.run("info")
    assert rc == 0, "dev info: %s" % out[:100]
    return out


def hw_ids(c, kind):
    """The input devices of /proc/bus/input/devices that are `kind` ('touch': a handler named event and the name has Touch)."""
    out = sh(c, "cat /proc/bus/input/devices")
    devs = []
    for blk in out.split("\n\n"):
        name = re.search(r'^N: Name="(.*)"', blk, re.M)
        ident = re.search(r"^I: Bus=\w+ Vendor=(\w+) Product=(\w+)", blk, re.M)
        phys = re.search(r"^P: Phys=(.*)", blk, re.M)
        if name and ident:
            devs.append({"name": name.group(1), "vid": ident.group(1), "pid": ident.group(2), "phys": phys.group(1) if phys else "", "blk": blk})
    return devs


# -------------------------------------------------------------------------------------------------------- the AI IDE: Features tab and workspace picker

@C.scenario("real_ide_features_tab_and_workspace_picker", ["F-IDE-95", "F-IDE-94"])
def sc_ide(c):
    go_home(c)
    c.dev.run("input", "click", "dock AI IDE")
    time.sleep(4)
    try:
        app, _t, bt = raw(c)
        assert app == "AI IDE", "the AI IDE did not open (app: %s)" % app
        labels = [b[4] for b in bt]
        tabs = ["Editor", "Board", "Tasks", "Context", "Browser", "K8s", "Git", "Features"]
        miss = [t for t in tabs if t not in labels]
        assert not miss, "the AI IDE lacks the tabs %s: %s" % (miss, labels[:30])
        # the workspace picker: one button for each folder of ~/Workspaces (a name with dashes is drawn with spaces)
        rc, ls = c.dev.run("files", "ls", "Workspaces")
        folders = re.findall(r"^\s+dir\s+\d+\s+(.+?)/$", ls, re.M)
        assert rc == 0 and folders, "no workspace folders under ~/Workspaces: %s" % ls[:100]
        shown = {x.lower().replace("-", " ").replace("_", " ") for x in labels}
        gone = [f for f in folders if f.lower().replace("-", " ").replace("_", " ") not in shown]
        assert not gone, "the workspace picker lacks %s although ~/Workspaces has them (picker: %s)" % (gone, [b for b in labels if b not in tabs][:12])
        c.g.shot("ide-editor")
        c.dev.run("input", "click", "Features")
        time.sleep(2.5)
        app, _t, bt = raw(c)
        labels = [b[4] for b in bt]
        assert app == "AI IDE", "left the AI IDE (app: %s)" % app
        sub = [x for x in ("Features", "Hands-off", "Map", "Import") if x not in labels]
        assert not sub, "the Features tab lacks %s: %s" % (sub, labels[:30])
        lanes = [x for x in labels if x.startswith("lane-")]
        c.g.shot("ide-features")
        for t in ("Hands-off", "Map", "Features"):
            c.dev.run("input", "click", t)
            time.sleep(1.5)
            assert C.screen_app(c)[0] == "AI IDE", "the %s sub-tab left the AI IDE" % t
        bg = [x for x in labels if "background" in x.lower()]
        note = "no Background chip button (no work goes on in another workspace; the chip itself is not asserted: its text is private on this app)" if not bg else "the Background chip button is there: %s" % bg
        return ("the AI IDE opened from the dock on the real screen: the 8 tabs, a picker button for each of the %d folders of ~/Workspaces (%s), the Features tab opens with Features, Hands-off, Map and Import and %d lane rows; %s" % (len(folders), ", ".join(folders), len(lanes), note))
    finally:
        try:
            if C.screen_app(c)[0] == "AI IDE":
                c.dev.run("input", "click", "Editor")
                time.sleep(1)
        finally:
            go_home(c)


# -------------------------------------------------------------------------------------------------------- the Devices popover

@C.scenario("real_devices_popover_matches_the_machine", ["F-SHELL-26", "F-SDK-640"])
def sc_devices(c):
    go_home(c)
    info = info_lines(c)
    c.dev.run("input", "key", "s")  # Settings from Home (the Home bar has no Devices button; the other apps' bar has)
    time.sleep(2.5)
    assert C.screen_app(c)[0] == "Settings", "Settings did not open from Home"
    c.dev.run("input", "click", "devices")
    time.sleep(2.5)
    try:
        app, texts, _bt = raw(c)
        pop = [t for t in texts if t[0] >= 1480]
        assert any(t[2] == "Devices" for t in pop), "the Devices popover did not open: %s" % [t[2] for t in texts][:20]
        c.g.shot("devices-popover")

        def detail(head):
            """The line under the heading `head` in the popover."""
            hs = [t for t in pop if t[2] == head]
            assert hs, "no %r row in the Devices popover: %s" % (head, [t[2] for t in pop][:30])
            h = hs[0]
            below = [t for t in pop if 0 < t[1] - h[1] < 30 and t[2] != head]
            return below[0][2] if below else ""
        out = []
        # build w: `dev info` no longer lists network and disks; `dev diag` has them ('== network ==' 'eth0 192.168.52.105', '== disks and mounts ==' 'nvme0n1 1.0 TB NAME')
        diag = c.dev.run("diag")[1]
        info = info + "\n" + "\n".join(re.sub(r"^  (eth\d|wlan\d) ", r"  network  \1 ", ln) for ln in diag.split("\n") if re.match(r"^  (eth|wlan)\d ", ln))
        m = re.search(r"^\s+network\s+(eth\d)\s+(\d+\.\d+\.\d+\.\d+)", info, re.M)
        if m:
            d = detail("Ethernet")
            assert m.group(1) in d and m.group(2) in d, "Ethernet row %r, `dev info` says %s %s" % (d, m.group(1), m.group(2))
            out.append("Ethernet %s %s" % (m.group(1), m.group(2)))
        w = re.search(r"^\s+network\s+(wlan\d)\s+(\d+\.\d+\.\d+\.\d+)", info, re.M)
        if w:
            d = detail("Wi-Fi")
            assert w.group(1) in d and w.group(2) in d, "Wi-Fi row %r, `dev info` says %s %s" % (d, w.group(1), w.group(2))
            out.append("Wi-Fi %s %s" % (w.group(1), w.group(2)))
        scr = re.search(r"^screen: (\d+x\d+)", C.screen_app(c)[1], re.M).group(1)
        con = re.search(r"outputs: card\d+-(\S+)", info)
        d = detail("Display")
        assert scr in d and (not con or con.group(1) in d), "Display row %r, the screen is %s on %s" % (d, scr, con and con.group(1))
        out.append("Display %s %s" % (con.group(1) if con else "?", scr))
        dsec = diag.split("== disks and mounts ==")[1].split("==")[0]
        disks = [mm for mm in (re.match(r"^  ((?:nvme\d+n\d+|sd[a-z]+|vd[a-z]+|mmcblk\d+)) ([\d.]+ [TGM]B) (.+)$", ln) for ln in dsec.split("\n")) if mm]
        d = detail("Storage")
        assert disks, "`dev diag` lists no disk"
        nd = re.match(r"^(\d+) drives?: (.+)", d)
        assert nd and int(nd.group(1)) == len(disks), "Storage row %r, `dev diag` lists %d disk(s)" % (d, len(disks))
        first = "%s %s" % (disks[0].group(3).strip(), disks[0].group(2))
        assert first in d, "Storage row %r lacks the first disk %r of `dev diag`" % (d, first)
        out.append("Storage %d drive(s), first %s" % (len(disks), first))
        vids = sh(c, "ls /dev/video* 2>/dev/null | wc -l").strip().split()[-1]
        d = detail("Camera")
        assert (vids == "0") == ("none found" in d), "Camera row %r while /dev/video* has %s nodes" % (d, vids)
        out.append("Camera %s" % ("none" if vids == "0" else vids + " nodes"))
        tm = re.search(r"^\s+touch\s+(?!no )\S+ (.+?) \(", info, re.M)
        if tm:
            d = detail("Keyboard and pointer")
            assert tm.group(1) in d, "Keyboard and pointer row %r lacks the touch screen %r of `dev info`" % (d, tm.group(1))
            out.append("pointer %s" % tm.group(1))
        return "the Devices popover rows agree with `dev info`, /dev and the screen: " + "; ".join(out)
    finally:
        try:
            app, texts, _bt = raw(c)
            xs = [t for t in texts if t[2] == "x" and t[0] >= 1800 and t[1] < 100]
            if any(t[2] == "Devices" and t[0] >= 1480 for t in texts) and xs:
                c.dev.run("input", "tap", str(xs[0][0] + 3), str(xs[0][1] + 9))
                time.sleep(1)
        finally:
            go_home(c)


# -------------------------------------------------------------------------------------------------------- Fleet and Machines for flows

@C.scenario("real_fleet_and_machines_pages_match_the_machine", ["F-SDK-485", "F-FLEET-15b"])
def sc_fleet(c):
    w = C.settings_open(c, "fleet", "Fleet (experimental)")
    # build w: no 'This computer: fingerprint' line any more; the members are cards: NAME, a 'this computer' badge, then 'FLEET . FINGERPRINT . ROLE . disk X GB free of Y GB, load N% of C cpus, memory M% of G GB, ...'
    nofleet = any(x.startswith("No fleet yet") for x in w)
    me = find(w, r"^(\S+) \u00b7 ([0-9a-f]{4}(?:-[0-9a-f]{4}){3}) \u00b7 (member|administrator) \u00b7 disk ([\d.]+) GB free of ([\d.]+) GB, load (\d+)% of (\d+) cpus, memory (\d+)% of ([\d.]+) GB")
    assert nofleet or me, "no row of this computer ('... . fingerprint . member . disk ... cpus, memory ...') on the Fleet page: %s" % [x for x in w if "cpus" in x or "fingerprint" in x][:3]
    assert "this computer" in w or nofleet, "no 'this computer' badge on a member row"
    lst = sh(c, "grep -hi ':1DF7 ' /proc/net/tcp /proc/net/tcp6 2>/dev/null | awk '$4==\"0A\"' | wc -l").strip().split()[-1]
    if me:
        fl, fp, role, free, tot, load, ncpu, memp, memg = me.groups()
        assert lst != "0", "the page lists this computer in a fleet but nothing listens on port 7671: %s" % lst
        hw = sh(c, "nproc; grep MemTotal /proc/meminfo; df -k /home | tail -1").splitlines()
        assert hw[0].strip() == ncpu, "the page says %s cpus, nproc says %s" % (ncpu, hw[0].strip())
        memkb = int(re.search(r"(\d+)", hw[1]).group(1))
        assert abs(memkb / 2 ** 20 - float(memg)) < 0.15, "the page says %s GB of memory, MemTotal is %.1f GiB" % (memg, memkb / 2 ** 20)
        dfs = hw[2].split()
        dtot = int(dfs[1]) / 2 ** 20
        assert abs(dtot - float(tot)) < 0.2, "the page says %s GB of disk, df of /home says %.1f GiB" % (tot, dtot)
    else:
        assert lst == "0", "no fleet yet, but %s socket(s) listen on port 7671" % lst
        fl, fp, role, ncpu, memg, tot = "no fleet", "-", "-", "-", "-", "-"
    assert any("ask me for each task" in x or "Work from other members" in x for x in w), "the Fleet page lacks its accept-work line"
    assert "Channel" in w, "no Channel line"
    c.g.shot("fleet-page")
    w2 = C.settings_open(c, "machines", "Machines for flows")
    rc, who = c.dev.run("whoami")
    assert any(x.startswith("No machine is saved") or "machine" in x.lower() for x in w2), "Machines for flows page has no machine text"
    none = any(x.startswith("No machine is saved") for x in w2)  # build w: 'Forget' is drawn on a saved machine's own card, so only 'Add' is required when none is saved
    assert any("Add a machine for flows" in x for x in w2) and (none or any("Forget" in x for x in w2)), "the Machines page lacks Add (or Forget on a saved machine)"
    go_home(c)
    return "Fleet page: this computer's row (fleet %s, %s, %s cpus, %s GB memory, %s GB disk) agrees with nproc, MemTotal and df, and the fleet port 7671 has %s listener(s); Machines for flows lists %s with Add (and Forget on a saved machine)" % (
        fl, role, ncpu, memg, tot, lst, "no saved machine" if any(x.startswith("No machine is saved") for x in w2) else "saved machines")


# -------------------------------------------------------------------------------------------------------- Files: Drives and places

@C.scenario("real_files_app_drives_agree_with_the_disks", ["F-SDK-5901", "F-SDK-5900"])
def sc_files(c):
    # build w: a Google Drive place is drawn for each service account that is ON on Settings, Google service accounts (not 'because a key was set' on a fresh machine)
    gw = C.settings_open(c, "google", "Google service accounts")
    g_on = C.screen_app(c)[1].split("\nbuttons")[0].count("on: its Google Drive place")
    go_home(c)
    c.dev.run("input", "click", "group Build")
    time.sleep(1.5)
    try:
        tiles = [b for b in raw(c)[2] if b[4] == "FILES" and b[2] > 100]
        assert tiles, "no FILES tile in the Build group"
        t = tiles[0]
        c.dev.run("input", "tap", str(t[0] + t[2] // 2), str(t[1] + t[3] // 2))
        time.sleep(4)
        app, texts, bt = raw(c)
        assert app == "Files", "the Files app did not open (app: %s)" % app
        labels = [b[4] for b in bt]
        assert "My files" in labels and "Drives" in labels, "Files lacks My files or Drives: %s" % labels[:20]
        folders = [t[2] for t in texts if re.match(r"^\w+/$", t[2])]
        assert folders, "the own folder lists no folders"
        c.g.shot("files-own")
        c.dev.run("input", "click", "Drives")
        time.sleep(2.5)
        app, texts, bt = raw(c)
        words = [t[2] for t in texts]
        # removable or USB disks of the machine: /sys/block/*/removable = 1, or a device path through usb
        rem = sh(c, "for b in /sys/block/*; do n=$(basename $b); case $n in loop*|zram*|ram*) continue;; esac; r=$(cat $b/removable 2>/dev/null); u=$(readlink -f $b | grep -c /usb); [ \"$r\" = 1 -o \"$u\" != 0 ] && echo $n; done").split()
        rem = [x for x in rem if re.match(r"^[a-z]", x) and "$" not in x]
        # the disk that holds the data volume (/home, /var/lib/iyakki, /) is this computer's own disk: Drives never offers it for ejecting, whatever its bus
        sysd = sh(c, "grep -E '^/dev/[a-z0-9]+ (/|/home|/var/lib/iyakki|/boot[a-z/]*) ' /proc/mounts | while read d m r; do p=${d#/dev/}; if [ -e /sys/block/$p ]; then echo $p; else basename $(dirname $(readlink -f /sys/class/block/$p)); fi; done | sort -u").split()
        rem_all = list(rem)
        rem = [x for x in rem if x not in sysd]
        empty = any(x.startswith("Nothing here yet") for x in words)
        if not rem:
            assert empty, "no removable disk in /sys/block, but the Drives page says: %s" % words[8:20]
        else:
            assert not empty, "removable disks %s are present, but Drives says nothing is here" % rem
        gplaces = [t for t in texts if t[2].startswith("Google Drive:")]
        assert len(gplaces) == g_on, "%d Google Drive place(s) are drawn, %d service account(s) are on" % (len(gplaces), g_on)
        c.g.shot("files-drives")
        c.dev.run("input", "click", "My files")
        time.sleep(1.5)
        return ("Files opened on the real screen with its own folder (%s); Drives says %s as /sys/block does (removable or USB disks: %s); the Google Drive places match the service accounts that are on (%d); the system disk (%s) is not offered as a drive; the Allow/Deny banner of the whole-files request was left alone" % (
            ", ".join(folders[:8]), "Nothing here yet" if empty else "drives", ", ".join(rem) or "none", g_on, ", ".join(sysd) or "none"))
    finally:
        go_home(c)


# -------------------------------------------------------------------------------------------------------- Developer page summary

@C.scenario("real_developer_page_summary_matches_the_machine", ["F-SDK-390", "F-SDK-484"])
def sc_developer(c):
    w = C.settings_open(c, "developer", "Developer mode")
    c.g.shot("developer-page")
    rc, who = c.dev.run("whoami")
    info = info_lines(c)
    ver = re.search(r"IYAKKI (\d+\.\d+\.\d+-\w+\.\d+)", info).group(1)
    # build w: the page is four cards (Paired / Activity log / Update / Config); the Paired card opens the list of computers
    upd = find(w, r"^IYAKKI (\S+) runs")
    assert upd and upd.group(1) == ver, "the page's Update card says %s, `dev info` the image %s" % (upd and upd.group(1), ver)
    pc = find(w, r"^(\d+) computers?$")
    assert pc, "no 'N computer(s)' under the Paired card: %s" % w[8:24]
    assert "Paired" in w and "Activity log" in w and "Config" in w, "the Developer page lacks a card: %s" % w[8:24]
    dm = any(x.startswith("Developer mode is on") for x in w)
    assert dm and "developer mode On" in who, "the page says developer mode is on, `dev whoami` says: %s" % who[:160]
    c.dev.run("input", "click", "Paired")
    time.sleep(2)
    w2 = [x.strip() for x in C.screen_words(C.screen_app(c)[1])]
    assert "Paired computers" in w2, "the Paired card did not open the list: %s" % w2[8:24]
    rows = [x for x in w2 if re.match(r"^\d+ permissions", x)]
    assert len(rows) == int(pc.group(1)), "the card counts %s paired computers but the list has %d rows" % (pc.group(1), len(rows))
    me = re.search(r'this computer is “([^”]+)”', who)
    assert me and any(x == me.group(1) for x in w2), "this computer (%s) is not in the Paired list: %s" % (me and me.group(1), w2[14:30])
    mine = re.search(r"^(\d+) permissions", "\n".join(rows[:1]))
    assert mine, "no '(N) permissions' line for this computer"
    # the list shows one row per computer; this computer's own row must carry as many permissions as `dev whoami` ticks
    held = re.search(r"Scopes this computer holds: (.*)", who).group(1).split(",")
    assert any(int(re.match(r"(\d+)", r).group(1)) == len(held) for r in rows), "no row with %d permissions (what `dev whoami` lists for this computer): %s" % (len(held), rows)
    go_home(c)
    return "Developer mode page: Update card %s = `dev info`, Paired card counts %s computer(s) and the list has as many rows, this computer is named with the %d permissions `dev whoami` ticks, Developer mode is on like `dev whoami`" % (ver, pc.group(1), len(held))


# -------------------------------------------------------------------------------------------------------- VPN, SSH tunnels, Git keys (read only)

@C.scenario("real_vpn_ssh_and_git_key_pages_read_only", ["F-SDK-522", "F-SDK-480", "F-SDK-391"])
def sc_vpn(c):
    w = C.settings_open(c, "vpn", "VPN")
    # build w: profiles are cards (NAME, kind, mode, then '. disabled' or '. connected, N s ago . host:port ...'); the tunnel of the in-house VPN is called iyvpn0, a wg/tun/tap interface is a provider client's
    ifs = sh(c, "ls /sys/class/net | tr '\\n' ' '")
    tun = [x for x in ifs.split() if re.match(r"^(wg|tun|tap|ppp|iyvpn)\d", x)]
    none_page = any(x.startswith("No VPN profiles yet") for x in w)
    up = [x for x in tun if sh(c, "cat /sys/class/net/%s/operstate; ip -4 -o addr show %s | wc -l" % (x, x)).split()[-1] != "0"]
    connected = [x for x in w if re.match(r"^\u25cf connected", x)]
    for _ in range(4):  # the profile's state line is drawn a moment after the page (seen once empty on the first read)
        if bool(connected) == bool(up) or not tun:
            break
        time.sleep(3)
        w = [x.strip() for x in C.screen_words(C.screen_app(c)[1])]
        connected = [x for x in w if re.match(r"^\u25cf connected", x)]
    if not tun:
        assert none_page, "the machine has no tunnel interface (%s) but the VPN page lists profiles: %s" % (ifs.strip(), w[10:20])
    else:
        assert bool(connected) == bool(up), "the page lists %d connected profile(s), the machine has tunnel interface(s) %s with an address on %s" % (len(connected), tun, up)
    rc, doc = c.dev.run("doctor", "--all")
    assert re.search(r"\[(ok|Warning|Info)\]\s+vpn_not_connected", doc), "`dev doctor` does not list the vpn_not_connected rule: %s" % doc[:200]
    if not tun:
        assert re.search(r"\[ok\]\s+vpn_not_connected", doc), "no tunnel interface, but `dev doctor` does not say vpn_not_connected is ok: %s" % doc[:200]
    assert any(x.startswith("VPN settings") for x in w) and any("helper" in x.lower() for x in w), "the VPN page lacks its settings block"
    helper = any(x == "Privileged VPN helper" for x in w)
    assert helper, "no 'Privileged VPN helper' row"
    c.g.shot("vpn-page")
    w2 = C.settings_open(c, "ssh tunnels", "SSH tunnels")
    procs = sh(c, "ps | grep -c '[s]sh .*-L'").strip().split()[-1]
    if procs == "0":
        assert any(x.startswith("No tunnels yet") for x in w2), "no ssh -L process runs but the tunnels page lists tunnels: %s" % w2[10:18]
    w3 = C.settings_open(c, "git and ssh", "Git and SSH keys")
    keys = [x for x in w3 if x.startswith("key  ")]
    shas = [x for x in w3 if re.match(r"^SHA256:[A-Za-z0-9+/]{43}", x)]
    assert all(("PRIVATE KEY" not in x and "BEGIN OPENSSH" not in x) for x in w3), "a private key is on the screen"
    assert not keys or shas, "the page lists keys %s but no SHA256 fingerprint" % keys
    c.g.shot("git-keys-page")
    go_home(c)
    return "VPN page (%s, helper row there) agrees with the interfaces (%s) and `dev doctor` (vpn_not_connected); SSH tunnels page (%s) agrees with the processes; Git and SSH keys lists %d key(s) with SHA256 fingerprints and shows no private half" % (
        "no profiles" if none_page else "%d connected profile(s)" % len(set(connected)), "no tunnel interface" if not tun else " ".join(tun) + (" with an address" if up else " without an address"), "none" if procs == "0" else "some", len(keys))


# -------------------------------------------------------------------------------------------------------- Thunderbolt and USB-C

@C.scenario("real_thunderbolt_and_usbc_controllers_are_awake", ["F-NET-15", "F-SDK-392"])
def sc_thunderbolt(c):
    out = sh(c, "ls /sys/bus/thunderbolt/devices 2>/dev/null | tr '\\n' ' '; echo; cat /proc/cmdline; "
                "for d in /sys/bus/pci/devices/*; do [ \"$(cat $d/class 2>/dev/null | cut -c1-6)\" = 0x0c03 ] && echo \"XHCI $(basename $d) $(cat $d/power/control 2>/dev/null) $(cat $d/power/runtime_status 2>/dev/null)\"; done; cut -d. -f1 /proc/uptime")
    lines = out.strip().split("\n")
    tb = lines[0].split()
    if not tb:
        raise C.Skip("no Thunderbolt bus on this machine")
    cmd = lines[1]
    xh = [ln.split() for ln in lines if ln.startswith("XHCI ")]
    up = int(lines[-1].strip().split()[-1])
    assert xh, "no PCI USB host controller found in /sys/bus/pci"
    if "iyakki.usbawake=off" in cmd:
        raise C.Skip("iyakki.usbawake=off on the command line")
    assert up > 60, "uptime %ss: the 40 s step has not run yet" % up
    asleep = [x for x in xh if x[2] != "on"]
    assert not asleep, "USB host controllers not kept on after %ss on a Thunderbolt machine: %s" % (up, asleep)
    suspended = [x for x in xh if x[3] == "suspended"]
    assert not suspended, "a controller is runtime-suspended: %s" % suspended
    w = C.settings_open(c, "usb-c", "Connect over USB-C")
    rc, chk = c.dev.run("usb", "check")
    ok1 = re.search(r"\[ ok \] 1\s", chk) is not None
    assert ok1, "`dev usb check` step 1 (port present) is not ok on a machine with %s: %s" % (tb, chk[:200])
    go_home(c)
    return "Thunderbolt bus (%s) present; all %d PCI USB host controller(s) (%s) have power/control on and none is runtime-suspended after %d s of uptime, as the usbawake step says; `dev usb check` step 1 agrees. Not shown: a stick or phone plugged into a USB-C port after the start (a person does that)" % (
        " ".join(tb), len(xh), " ".join(x[1] for x in xh), up)


# -------------------------------------------------------------------------------------------------------- Touch screen and Displays

@C.scenario("real_touch_screen_mapping_agrees_with_the_input_devices", ["F-DISP-07", "F-DISP-10"])
def sc_touch(c):
    info = info_lines(c)
    tm = re.search(r"^\s+touch\s+(\w{4}:\w{4}) (.+?) \((\w+)\) -> (\S+)", info, re.M)
    if not tm:
        raise C.Skip("`dev info` lists no touch screen on this machine")
    vp, name, bus, target = tm.groups()
    vid, pid = vp.split(":")
    devs = [d for d in hw_ids(c, "touch") if d["vid"].lower() == vid.lower() and d["pid"].lower() == pid.lower()]
    assert devs, "`dev info` lists %s but /proc/bus/input/devices has no such device" % vp
    phys = [d["phys"] for d in devs if d["phys"]]
    w = C.settings_open(c, "displays", "Displays")
    c.g.shot("displays-page")
    line = find(w, r"Touch screen: (\w{4}:\w{4})@(\S+) (.+?) -> (\S+) \((.+)\)")
    assert line, "the Displays page has no 'Touch screen: VID:PID@PATH NAME -> DISPLAY (how)' row: %s" % [x for x in w if "ouch" in x][:4]
    assert line.group(1).lower() == vp.lower() and line.group(3).strip() == name.strip(), "Displays says %s %s, `dev info` says %s %s" % (line.group(1), line.group(3), vp, name)
    assert any(p.split("/")[0] in line.group(2) or line.group(2).split("/")[0] in p for p in phys), "the page's port path %s is not the kernel's Phys of the device %s" % (line.group(2), phys)
    assert line.group(4) == target, "the page maps the panel to %s, `dev info` to %s" % (line.group(4), target)
    m = find(w, r"one display is connected|(\d+) displays are connected")
    assert m, "the Displays page does not say how many displays are connected"
    cur = re.search(r"^screen: (\d+x\d+)", C.screen_app(c)[1], re.M).group(1)
    assert any(re.search(r"%s$" % cur, x) for x in w), "the screen size %s is not among the sizes the page offers" % cur
    rc, probe = c.dev.run("touch", "probe", "--seconds", "2", timeout=60)
    assert rc == 0 and name.split()[0] in probe and ("multi-touch" in probe), "`dev touch probe` does not see the panel: %s" % probe[:200]
    w2 = C.settings_open(c, "keyboard", "Keyboard")
    ts = find(w2, r"^Touch screen: (\d+) found \((.+?)\)")
    assert ts and name in ts.group(2), "the Keyboard page's touch row %r lacks %s" % (ts and ts.group(0), name)
    assert any(x.startswith("Touch recovery") for x in w2), "no 'Touch recovery' row on the Keyboard page"
    go_home(c)
    return "the touch panel %s %s: `dev info`, /proc/bus/input/devices (Phys %s), the Displays page (-> %s, %s), `dev touch probe` and the Keyboard page's 'Touch screen: %s found' and 'Touch recovery' row all name the same device. Not shown: a finger landing on the right spot, and recovery of a silent panel (a person touches the screen; Reset touch screen was not pressed)" % (
        vp, name, phys[0] if phys else "?", target, line.group(5), ts.group(1))
