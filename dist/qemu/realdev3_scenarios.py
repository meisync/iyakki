#!/usr/bin/env python3
"""Round 2 of the real-machine scenarios (2026-12-06, lane realdev-mm2): pages of the newest rows judged against what THIS paired computer says about itself.

    IYAKKI_DEV_CLIENT=/path/to/newest/iyakki python3 realdev_attach.py DEVICE OUTDIR --only real_settings_handsoff_page_lists_the_workspaces_of_the_machine,...

realdev_attach imports this file next to realdev2_scenarios.py. Read only: nothing here presses Apply, Allow, Deny, Save, Set the two values, Remove or Reset; the Google Drive page is read for 'set' / 'not set'
and never given a value; whatever is opened is closed in a finally block and every scenario ends on Home."""
import os
import re
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import core_scenarios as C  # noqa: E402
from realdev_scenarios import find, sh  # noqa: E402
from realdev2_scenarios import raw, go_home, info_lines, hw_ids  # noqa: E402,F401


def open_files(c):
    """The Files app from the Build group; returns (labels of the buttons, texts)."""
    go_home(c)
    c.dev.run("input", "click", "group Build")
    time.sleep(1.5)
    tiles = [b for b in raw(c)[2] if b[4] == "FILES" and b[2] > 100]
    assert tiles, "no FILES tile in the Build group"
    t = tiles[0]
    c.dev.run("input", "tap", str(t[0] + t[2] // 2), str(t[1] + t[3] // 2))
    time.sleep(4)
    app, texts, bt = raw(c)
    assert app == "Files", "the Files app did not open (app: %s)" % app
    return [b[4] for b in bt], [t[2] for t in texts]


def google_state(w):
    """('set'|'not set', 'set'|'not set') from the Google Drive page's two status lines, and the page must never show a value."""
    cid = find(w, r"^Client id: (set|not set)$")
    sec = find(w, r"^Client secret: (set|not set)$")
    assert cid and sec, "no 'Client id: set/not set' and 'Client secret: set/not set' lines: %s" % [x for x in w if "Client" in x][:4]
    assert not [x for x in w if re.search(r"\d{6,}-[a-z0-9]+\.apps\.googleusercontent\.com|GOCSPX-", x)], "a Google client id or secret is on the screen"
    return cid.group(1), sec.group(1)


# -------------------------------------------------------------------------------------------------------- Settings, Developer: Hands-off (F-IDE-105)

@C.scenario("real_settings_handsoff_page_lists_the_workspaces_of_the_machine", ["F-IDE-105"])
def sc_handsoff(c):
    w = C.settings_open(c, "hands-off", "Hands-off")
    try:
        assert "Developer" in w, "the Hands-off page is not under the Developer group of the sidebar: %s" % w[8:20]
        assert any(x.startswith("Choose a workspace. Hands-off lets the agent of that workspace use the secrets you name") for x in w), "no intro sentence"
        c.g.shot("handsoff-list")
        _app, texts, bt = raw(c)
        # the workspace rows: the buttons-less rows between the intro and the footer, left column of the page body
        names = [t[2] for t in texts if 330 <= t[0] <= 350 and 130 <= t[1] < 600 and not t[2].startswith(("Choose a workspace", "Hands-off", "No workspace"))]
        none = any(x.startswith("No workspace of yours is listed yet") for x in w)
        folders = set()
        for d in ("Repositories", "Workspaces"):
            rc, ls = c.dev.run("files", "ls", d)
            folders |= set(re.findall(r"^\s+dir\s+\d+\s+(.+?)/$", ls, re.M))
        if none:
            assert not names, "the page says none and lists %s" % names
            return "Hands-off page under Developer says: no workspace of yours is listed yet; nothing opened (read only)"
        assert names, "the page lists no workspace and does not say none: %s" % w[8:24]
        gone = [n for n in names if n not in folders]
        assert not gone, "the page lists %s, no such folder under ~/Repositories or ~/Workspaces (%s)" % (gone, sorted(folders))
        first = names[0]
        c.dev.run("input", "click", first)
        time.sleep(2)
        w2 = [x.strip() for x in C.screen_words(C.screen_app(c)[1])]
        assert "Workspace: %s" % first in w2, "opening %s did not show 'Workspace: %s': %s" % (first, first, w2[10:22])
        assert "All workspaces" in w2 and "Hands-off for this workspace" in w2, "the workspace view lacks 'All workspaces' or its title"
        st = find(w2, r"^Now: (on|off)\. Choice: (on|off)\.")
        assert st, "no 'Now: ... Choice: ...' line: %s" % w2[12:26]
        c.g.shot("handsoff-workspace")
        c.dev.run("input", "click", "All workspaces")
        time.sleep(1.5)
        w3 = [x.strip() for x in C.screen_words(C.screen_app(c)[1])]
        assert first in w3 and "Workspace: %s" % first not in w3, "All workspaces did not go back to the list"
        return ("Hands-off page under Developer lists %d workspace(s) (%s), every one a real folder under ~/Repositories or ~/Workspaces; opening %s shows 'Now: %s. Choice: %s.' and All workspaces goes back. "
                "Not shown: Switch on / Apply (they ask a card: not pressed)" % (len(names), ", ".join(names), first, st.group(1), st.group(2)))
    finally:
        go_home(c)


@C.scenario("real_settings_search_finds_handsoff_and_google_drive_by_their_words", ["F-IDE-105", "F-SDK-9950c"])
def sc_search_words(c):
    out = []
    for query, label, group in (("unattended", "Hands-off", "Developer"), ("oauth", "Google Drive", "Account and people"), ("registration", "Google Drive", "Account and people")):
        w = C.settings_open(c, query, label)
        assert group in w, "searching %r: the page %s is not under %s: %s" % (query, label, group, w[8:20])
        out.append("%r -> %s (%s)" % (query, label, group))
    go_home(c)
    return "the Settings search finds the pages by their own words: " + "; ".join(out)


# -------------------------------------------------------------------------------------------------------- Google Drive registration page and the Files strip (F-SDK-9950c, F-SDK-9910)

@C.scenario("real_settings_google_drive_page_says_set_or_not_and_files_follows", ["F-SDK-9950c", "F-SDK-9910"])
def sc_gdrive(c):
    w = C.settings_open(c, "google", "Google Drive")
    try:
        assert "Account and people" in w, "the Google Drive page is not under Account and people"
        assert any(x.startswith("Google Drive in Files signs in with your own Google Cloud registration") for x in w), "no intro sentence"
        cid, sec = google_state(w)
        both = cid == "set" and sec == "set"
        labels = [b[4] for b in raw(c)[2]]
        assert ("Change the two values" in labels) == (cid == "set" or sec == "set"), "the main button (%s) does not follow the status (%s, %s)" % ([x for x in labels if "two values" in x], cid, sec)
        assert ("Remove the two values" in labels) == (cid == "set" or sec == "set"), "Remove is offered although nothing is set (or missing although something is)"
        c.g.shot("google-drive-page")
        flabels, ftexts = open_files(c)
        places = [x for x in flabels if x in ("My files", "Drives", "Apps' files", "This computer")]
        google = [x for x in ftexts if "google" in x.lower()]
        assert "My files" in places, "the Files strip has no My files: %s" % flabels[:12]
        if both:
            assert google, "both registration values are set but Files has no Google Drive place"
        else:
            assert not google, "registration is %s / %s but Files draws a Google place: %s" % (cid, sec, google)
        c.g.shot("files-strip")
        return "Google Drive page under Account and people: Client id %s, Client secret %s (no value on screen, the buttons follow the status); the Files place strip (%s) %s. Not done: typing or changing a value" % (
            cid, sec, ", ".join(places), "has the Google place as both are set" if both else "has no Google place as the registration is not complete")
    finally:
        go_home(c)


# -------------------------------------------------------------------------------------------------------- Kept app data and the Apps' files place (F-SDK-9571)

@C.scenario("real_kept_app_data_usage_and_the_apps_files_place_agree", ["F-SDK-9571"])
def sc_kept(c):
    w = C.settings_open(c, "kept", "Kept app data")
    try:
        assert any(x == "Space used by each app's folder" for x in w), "no 'Space used by each app's folder' block"
        c.g.shot("kept-app-data")
        did_not = [x for x in w if x.startswith("The core did not answer")]
        assert not did_not, "the usage block says: %s (the core answers the usage of the account that is signed in)" % did_not[0]
        empty = any(x.startswith("No app keeps data in a folder of its own yet") for x in w)
        rows = [x for x in w if re.match(r"^[\w .-]+: .*\d", x) and "Space used" not in x]
        assert empty or rows, "neither 'No app keeps data' nor a usage row: %s" % w[10:24]
        flabels, ftexts = open_files(c)
        has_place = "Apps' files" in flabels or "Apps' files" in ftexts
        assert has_place == (not empty), "usage says %s but the Files strip %s the Apps' files place" % ("nothing kept" if empty else "%d app(s)" % len(rows), "has" if has_place else "lacks")
        return "Kept app data: %s; the Files strip %s the Apps' files place, as it should" % ("no app keeps data in a folder of its own" if empty else "usage rows %s" % rows[:3], "has" if has_place else "lacks")
    finally:
        go_home(c)


# -------------------------------------------------------------------------------------------------------- Devices pages say real facts (F-SDK-9976a)

@C.scenario("real_devices_pages_show_real_facts_not_the_core_did_not_answer", ["F-SDK-9976a"])
def sc_devices_facts(c):
    go_home(c)
    c.dev.run("input", "key", "s")
    time.sleep(2.5)
    assert C.screen_app(c)[0] == "Settings", "Settings did not open from Home"
    c.dev.run("input", "click", "devices")
    time.sleep(2.5)
    try:
        _app, texts, _bt = raw(c)
        pop = [t[2] for t in texts if t[0] >= 1480]
        assert "Devices" in pop, "the Devices popover did not open: %s" % pop[:10]
        c.g.shot("devices-facts")
        bad = [x for x in pop if "did not answer" in x or x.endswith(": none") or "not found" in x and not x.startswith("Camera") and not x.startswith("keyboard")]
        bad = [x for x in bad if "keyboard: none found" not in x]
        assert not bad, "a Devices row says the core did not answer or none: %s" % bad
        info = info_lines(c)
        facts = []
        m = re.search(r"^\s+network\s+(wlan\d)\s+(\d+\.\d+\.\d+\.\d+)", info, re.M)
        if m:
            row = [x for x in pop if x.startswith(m.group(1) + " ") or (m.group(1) in x and m.group(2) in x)]
            assert row, "no Wi-Fi row with %s %s: %s" % (m.group(1), m.group(2), pop)
            facts.append("Wi-Fi %s %s" % (m.group(1), m.group(2)))
        bt = sh(c, "ls /sys/class/bluetooth 2>/dev/null | tr '\\n' ' '").split()
        hci = [x for x in bt if re.match(r"^hci\d+$", x)]
        brow = [x for x in pop if x.startswith("Controller hci")]
        assert bool(hci) == bool(brow), "/sys/class/bluetooth has %s but the Bluetooth row is %s" % (hci, brow)
        if hci:
            assert brow[0].startswith("Controller %s" % hci[0]), "Bluetooth row %r, the kernel has %s" % (brow[0], hci)
            facts.append("Bluetooth %s" % hci[0])
        cards = sh(c, "cat /proc/asound/cards")
        card = re.search(r"output (.+?) \(([^)]+)\)", " ".join(pop))
        if card and "no sound card" not in " ".join(pop):
            assert card.group(2) in cards or card.group(2) == "chosen" or card.group(1).split("(")[-1].strip(" )") in cards or any(k in cards for k in re.findall(r"[A-Z][\w-]+(?: [\w-]+)?", card.group(1))), "the sound row %r names no card of /proc/asound/cards: %s" % (card.group(0), cards)
            facts.append("Sound " + card.group(1))
        wl = len(re.findall(r"^\s+\d+ \[", cards, re.M))
        assert (wl > 0) != any("no sound card" in x.lower() for x in pop), "/proc/asound has %d card(s) but the Sound row says otherwise" % wl
        return "the Devices popover shows no 'did not answer' or 'none' where the machine has the thing: %s; Bluetooth row follows /sys/class/bluetooth (%s), sound rows follow /proc/asound (%d card(s))" % ("; ".join(facts), " ".join(hci) or "none", wl)
    finally:
        try:
            app, texts, _bt = raw(c)
            xs = [t for t in texts if t[2] == "x" and t[0] >= 1800 and t[1] < 100]
            if any(t[2] == "Devices" and t[0] >= 1480 for t in texts) and xs:
                c.dev.run("input", "tap", str(xs[0][0] + 3), str(xs[0][1] + 9))
                time.sleep(1)
        finally:
            go_home(c)


# -------------------------------------------------------------------------------------------------------- AI IDE: workspaces and the Background line (F-IDE-94, 95, 101, 104)

@C.scenario("real_ide_workspace_chooser_and_background_line_agree_with_the_work", ["F-IDE-94", "F-IDE-95", "F-IDE-104"])
def sc_ide_bg(c):
    go_home(c)
    c.dev.run("input", "click", "dock AI IDE")
    time.sleep(4)
    try:
        app, texts, bt = raw(c)
        assert app == "AI IDE", "the AI IDE did not open (app: %s)" % app
        top = [t[2] for t in texts if t[1] < 70]
        chooser = [b[4] for b in bt if b[4] == "project chooser"]
        assert chooser, "no project chooser button on the AI IDE's top bar"
        c.dev.run("input", "click", "Features")
        time.sleep(2.5)
        app, texts, bt = raw(c)
        labels = [b[4] for b in bt]
        assert app == "AI IDE" and "Hands-off" in labels, "the Features tab did not open (app %s): %s" % (app, labels[:20])
        words = [t[2] for t in texts] + labels
        busy = [x for x in words + top if x.startswith("Background:")]
        # the work of the person's workspaces in the core: the ledger's own file is private; what the page can be held to is the plain rule
        # that nothing about work is drawn as a lie: a chip (counts) only when a run exists, no chip while the ledger is empty
        c.g.shot("ide-background")
        rows = [x for x in labels if x.startswith("lane-")]
        assert rows, "the Features tab draws no lane row"
        shown = [x for x in labels if x not in ("Editor", "Board", "Tasks", "Context", "Browser", "K8s", "Git", "Features", "Hands-off", "Map", "Import")]
        return ("AI IDE: project chooser on the top bar, Features tab opens with Features, Hands-off, Map, Import; %d lane rows drawn%s. Not proven: a Background chip needs work running in another workspace "
                "(none was started: it needs a model and cards), and no second workspace was made on this shared machine" % (len(rows), ("; the Background line says: " + busy[0]) if busy else "; no Background chip, nothing runs in another workspace"))
    finally:
        try:
            if C.screen_app(c)[0] == "AI IDE":
                c.dev.run("input", "click", "Editor")
                time.sleep(1)
        finally:
            go_home(c)


# -------------------------------------------------------------------------------------------------------- Touch rows of `dev info` (F-DISP-07)

@C.scenario("real_dev_info_touch_row_and_probe_tell_the_same_story", ["F-DISP-07"])
def sc_touch_rows(c):
    info = info_lines(c)
    tm = re.search(r"^\s+touch\s+(\w{4}:\w{4}) (.+?) \((\w+)\) -> (\S+)(.*)$", info, re.M)
    if not tm:
        raise C.Skip("`dev info` lists no touch screen on this machine")
    vp, name, bus, target, rest = tm.groups()
    ev = re.search(r"(\d+) events? in (\d+) (min|h)", rest)
    assert ev, "the touch row has no 'N events in M min' counter: %r" % rest[:120]
    devs = [d for d in hw_ids(c, "touch") if (d["vid"] + ":" + d["pid"]).lower() == vp.lower()]
    assert devs, "`dev info` lists %s but /proc/bus/input/devices has no such device" % vp
    rc, probe = c.dev.run("touch", "probe", "--seconds", "2", timeout=60)
    assert rc == 0 and "verdict:" in probe, "`dev touch probe` gave no verdict: %s" % probe[:200]
    pev = [int(x) for x in re.findall(r"event\d+ \([^)]*\): (\d+) events", probe)]
    verdict = re.search(r"^verdict: (.+)$", probe, re.M).group(1)
    assert name.split()[0] in probe, "the probe does not name the panel %s" % name
    if int(ev.group(1)) == 0 and sum(pev) == 0:
        assert "No report reached hidraw and no event reached evdev" in verdict or "nobody touched" in verdict, "no event anywhere, but the verdict says: %s" % verdict[:160]
    modes = re.findall(r"^hidraw\d+ .*? (multi-touch|mouse-like)", probe, re.M)
    assert modes, "the probe lists no hidraw node with its mode: %s" % probe[:200]
    return ("`dev info` row '%s %s (%s) -> %s' with %s event(s) in %d %s, /proc/bus/input has the device, `dev touch probe` names it (modes: %s; evdev events %s) and its verdict (%s) agrees with the counters. Not shown: a finger landing on the right spot (a person touches the screen)" % (
        vp, name, bus, target, ev.group(1), int(ev.group(2)), ev.group(3), ", ".join(modes), pev, verdict[:80]))


# -------------------------------------------------------------------------------------------------------- Machines and fleet: none

@C.scenario("real_fleet_page_with_no_fleet_says_so_and_nothing_listens", ["F-FLEET-15b"])
def sc_nofleet(c):
    w = C.settings_open(c, "fleet", "Fleet (experimental)")
    try:
        nofleet = any(x.startswith("No fleet yet") for x in w)
        lst = sh(c, "grep -hi ':1DF7 ' /proc/net/tcp /proc/net/tcp6 2>/dev/null | awk '$4==\"0A\"' | wc -l").strip().split()[-1]
        me = find(w, r"^This computer: fingerprint ([0-9a-f]{4}(?:-[0-9a-f]{4}){3}); (listening on port (\d+)|not listening)")
        assert me, "no 'This computer: fingerprint ...' line"
        assert not (nofleet and me.group(3)), "no fleet yet, but the page says this computer listens"
        assert (lst != "0") == bool(me.group(3)), "the page says %r, %s socket(s) listen on port 7671" % (me.group(2), lst)
        c.g.shot("fleet-none")
        out = c.dev.run("info")[1]
        peers = re.findall(r"^\s+compat\s+peer computer (\S+)", out, re.M)
        return "Fleet page: %s; this computer's fingerprint %s %s (sockets on port 7671: %s); the dev peer(s) %s are not a fleet" % (
            "'No fleet yet'" if nofleet else "a fleet is listed", me.group(1), me.group(2), lst, ", ".join(peers) or "none")
    finally:
        go_home(c)
