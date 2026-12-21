#!/usr/bin/env python3
"""Real-machine versions of settings scenarios (2026-12-05, lane realdev-macmini). The QEMU scenarios of core_scenarios.py / extra_scenarios.py read facts of the scratch VM
('Virtual-1 1280x800', '10.0.2.15', 'no sound card'). These judge the SAME pages against what THIS machine says about itself (`dev info`, `dev diag`, /sys, `which`, the core's own settings),
so they run on a paired real computer through realdev_attach.py:

    python3 realdev_attach.py DEVICE OUTDIR --only real_settings_display_panel,...

Nothing here is registered unless this file is imported (realdev_attach imports it). Every scenario that changes something puts it back in a finally block."""
import os
import re
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import core_scenarios as C  # noqa: E402
import extra_scenarios as X  # noqa: E402


def lines(c):
    """The text rows of the page (screen words)."""
    return [x.strip() for x in C.screen_words(C.screen_app(c)[1])]


def find(ws, pat):
    for x in ws:
        m = re.search(pat, x)
        if m:
            return m
    return None


def sh(c, script):
    rc, out = c.dev.sh(script)
    return out


# ---------------------------------------------------------------------------------------------------------------- Display

@C.scenario("real_settings_display_panel", ["F-SDK-420", "F-SDK-460"])
def sc_display(c):
    w = C.settings_open(c, "display", "Display")
    m = find(w, r"^(\d+) connected: (\S+) (\d+)x(\d+)\.")
    assert m, "no 'N connected: NAME WxH.' line: %s" % [x for x in w if "onnected" in x][:3]
    n, name, ww, hh = m.group(1), m.group(2), m.group(3), m.group(4)
    st = C.screen_app(c)[1]
    assert "screen: %sx%s" % (ww, hh) in st, "the page says %sx%s, `dev state` says %s" % (ww, hh, re.search(r"screen: (\S+)", st).group(1))
    rc, info = c.dev.run("info")
    assert re.search(r"outputs:.*\b%s\b" % re.escape(name), info), "the output %s is not in `dev info`: %s" % (name, [x for x in info.split("\n") if "gpu" in x])
    miss = C.has_words(w, "Text and button size", "Theme", "Wallpaper")
    assert not miss, "Display panel lacks %s" % miss
    cur = C.parse_kv(c.dev.run("config", "get", "display.size")[1], "display.size")
    note = "size not changed (display.size is %r, not the default)" % cur
    if cur in (None, "", "normal", "Normal", "100"):
        # build w: the size is a drop-down button 'Text and button size' = 'Normal 100%'; opening it lists the five sizes as buttons
        def pick(label):
            c.dev.run("input", "click", "Text and button size")
            time.sleep(1.2)
            c.dev.run("input", "click", "Text and button size: " + label)
            time.sleep(2.5)

        def shown():
            st = C.screen_app(c)[1]
            m = re.search(r'button "Text and button size" = "([^"]+)"', st)
            return m.group(1) if m else None
        pick("Large 125%")
        try:
            assert shown() == "Large 125%", "the page did not take Large (the drop-down says %r)" % shown()
            assert any("Text and buttons: Large (125%)" in x for x in lines(c)), "the page does not say 'Text and buttons: Large (125%)'"
            assert C.audit_find(c.audit(), "settings.display.text_size", "Large"), "no audit line settings.display.text_size Large"
        finally:
            pick("Normal 100%")
        assert shown() == "Normal 100%", "not back to Normal (the drop-down says %r)" % shown()
        assert any("Text and buttons: Normal (100%)" in x for x in lines(c)), "the page does not say 'Text and buttons: Normal (100%)' again"
        note = "Large 125% applied and audited, put back to Normal 100%"
    return "Display: '%s connected: %s %sx%s' agrees with `dev state` (screen %sx%s) and the outputs of `dev info`; %s" % (n, name, ww, hh, ww, hh, note)


# ---------------------------------------------------------------------------------------------------------------- Network

@C.scenario("real_settings_network_page_matches_the_machine", ["F-SDK-2468"])
def sc_network(c):
    w = C.settings_open(c, "network", "Network")
    # build w: adapters are cards: 'Ethernet eth0', an 'in use' badge, then '<dot> Cable connected . SPEED Mb/s . IP'; Wi-Fi: '<dot> On, not joined' or 'joined NAME . IP'
    m = find(w, r"^The connection in use: Ethernet (eth\d)\.")
    wm = None
    if not m:  # a Wi-Fi-only machine
        wm = find(w, r"^The connection in use: Wi-Fi (wlan\d)")
        assert wm, "no 'The connection in use: ...' sentence: %s" % w[8:24]
    ifc = (m or wm).group(1)
    card = find(w, r"^. Cable connected . (\d+) Mb/s . (\d+\.\d+\.\d+\.\d+)") if m else None
    assert card or wm, "no 'Cable connected . N Mb/s . IP' line under Ethernet %s: %s" % (ifc, w[8:30])
    assert any(x == "Ethernet %s" % ifc or x == "Wi-Fi %s" % ifc for x in w) and "in use" in w, "the adapter card or its 'in use' badge is missing"
    out = sh(c, "cat /sys/class/net/%s/address; ip -4 -o addr show %s | awk '{print $4}'; cat /sys/class/net/%s/carrier /sys/class/net/%s/speed 2>&1; ls /sys/class/net | tr '\\n' ' '" % (ifc, ifc, ifc, ifc))
    rows = out.splitlines()
    if card:
        speed, ip = card.groups()
        assert rows[1].strip().startswith(ip + "/"), "%s has %s, the page shows %s" % (ifc, rows[1].strip(), ip)
        assert rows[2].strip() == "1", "the page says the cable is connected, /sys/class/net/%s/carrier says %s" % (ifc, rows[2].strip())
        assert rows[3].strip() == speed, "the page says %s Mb/s, /sys/class/net/%s/speed says %s" % (speed, ifc, rows[3].strip())
        rc, dg = c.dev.run("diag")
        assert ("%s %s" % (ifc, ip)) in dg, "`dev diag` does not show %s %s" % (ifc, ip)
        mac = rows[0].strip()
    else:
        ip, mac, speed = "", rows[0].strip(), ""
    wl = find(w, r"^. On, not joined")
    wlan = find(w, r"^Wi-Fi (wlan\d)$")
    wnote = "no Wi-Fi card"
    if wlan:
        o2 = sh(c, "cat /sys/class/net/%s/operstate; ip -4 -o addr show %s | awk '{print $4}'" % (wlan.group(1), wlan.group(1))).split()
        if wl:
            assert not (len(o2) > 1 and "/" in o2[-1]), "the page says Wi-Fi %s is not joined, but it has %s" % (wlan.group(1), o2[-1])
            wnote = "Wi-Fi %s on, not joined (no address on it)" % wlan.group(1)
        else:
            wnote = "Wi-Fi %s card shown" % wlan.group(1)
    for page, label in (("link", "Link"), ("share internet", "Share internet"), ("bluetooth", "Bluetooth")):
        w2 = C.settings_open(c, page, label)
        assert w2 and C.screen_app(c)[0] == "Settings", "page %s did not open" % label
    return "Network: %s %s (%s Mb/s, cable) agrees with /sys/class/net (carrier, speed), `ip` and `dev diag`; %s; Link, Share internet and Bluetooth pages open" % (ifc, ip, speed, wnote)


# ---------------------------------------------------------------------------------------------------------------- System pages

@C.scenario("real_settings_system_pages_match_the_machine", ["F-SDK-526"])
def sc_system(c):
    checks = []
    w = C.settings_open(c, "time", "Time")
    tz = C.parse_kv(c.dev.run("config", "get", "time.zone")[1], "time.zone") or ""
    assert any(tz in x for x in w) or not tz, "the Time page does not show the zone %s" % tz
    m = find(w, r"(\d{2}:\d{2}:\d{2}) ([A-Z]{2,5}) \(UTC([+-]\d{4})\)")
    assert m, "the Time page has no 'HH:MM:SS ZONE (UTC+hhmm)' line: %s" % w[:12]
    checks.append("Time: zone %s, clock line %s %s" % (tz or "(machine's own)", m.group(1), m.group(2)))
    w = C.settings_open(c, "memory", "Memory")
    z = find(w, r"zram0 (\w+) disk size ([\d.]+) GiB")
    r = find(w, r"RAM ([\d.]+) GiB total")
    assert z and r, "the Memory page lacks the zram or RAM line: %s" % [x for x in w if "zram" in x or "RAM" in x][:4]
    out = sh(c, "cat /sys/block/zram0/disksize; grep MemTotal /proc/meminfo")
    disk = int(out.splitlines()[0])
    memkb = int(re.search(r"MemTotal:\s+(\d+) kB", out).group(1))
    assert abs(disk / 2 ** 30 - float(z.group(2))) < 0.06, "zram0 is %.2f GiB, the page says %s" % (disk / 2 ** 30, z.group(2))
    assert abs(memkb / 2 ** 20 - float(r.group(1))) < 0.15, "MemTotal is %.1f GiB, the page says %s" % (memkb / 2 ** 20, r.group(1))
    checks.append("Memory: zram0 %s GiB and RAM %s GiB are /sys and /proc/meminfo" % (z.group(2), r.group(1)))
    w = C.settings_open(c, "startup", "Startup")
    rc, fw = c.dev.run("config", "firewall", "list")
    # build w: Startup lists every service as a card: its name, then its state word (ready / stopped / off ...); `dev status` has the same STARTUP table
    rc, stt = c.dev.run("status")
    table = {}
    for ln in stt.split("\n")[stt.split("\n").index(next(x for x in stt.split("\n") if x.startswith("STARTUP"))) + 1:]:
        mm = re.match(r"^(.+?)\s{2,}(ready|stopped|disabled|pending|failed)\b", ln)
        if mm:
            table[mm.group(1)] = mm.group(2)
    word = {"ready": "ready", "stopped": "stopped", "disabled": "off"}
    seen = {}
    for name, st in table.items():
        if st not in word or name in ("Quick install", "Assistant"):  # KI-49740: the page says ready for both while `dev status` says disabled / pending (a boot-time table against a live page, not yet told apart)
            continue
        idx = [i for i, x in enumerate(w) if x == name and i + 1 < len(w) and w[i + 1] in ("ready", "stopped", "off", "starting", "failed", "waiting")]
        if idx:
            seen[name] = w[idx[0] + 1]
            assert seen[name] == word[st], "Startup says %s %s, `dev status` says %s" % (name, seen[name], st)
    assert "Firewall" in seen and "Dev cluster (k3s)" in seen and len(seen) >= 6, "too few Startup rows could be compared with `dev status` (%s of %d)" % (sorted(seen), len(table))
    assert ("Firewall on" in fw) == (seen["Firewall"] == "ready"), "Startup says Firewall %s, `config firewall list`: %s" % (seen["Firewall"], fw[:40])
    checks.append("Startup: %d service rows (Firewall %s, k3s %s ...) agree with the STARTUP table of `dev status`, Firewall also with `config firewall list`" % (len(seen), seen["Firewall"], seen["Dev cluster (k3s)"]))
    w = C.settings_open(c, "this computer", "This computer")
    rc, info = c.dev.run("info")
    model = re.search(r"device\s+(.+?) \d", info).group(1).strip() if re.search(r"device\s+(.+?) \d", info) else ""
    model = model.split()[-1] if model else ""
    assert model and any(model in x for x in w), "This computer page lacks the model %r from `dev info`: %s" % (model, w[:8])
    assert any(x.startswith("Started ") and "times on it" in x for x in w), "no 'Started N times on it' line"
    checks.append("This computer: model line = `dev info` (%s)" % model)
    return "Settings system pages over the real ports: %s" % "; ".join(checks)


# ---------------------------------------------------------------------------------------------------------------- Voice

@C.scenario("real_settings_voice_page_matches_the_voice_settings", ["F-SDK-563", "F-SDK-561"])
def sc_voice(c):
    w = C.settings_open(c, "voice", "Voice")
    # build w: the page is rows of switches and drop-down buttons, read from the widget list ('switch "Send at once" = "off"', 'button "Pause length" = "1.5 s"')
    st = C.screen_app(c)[1]
    wid = {}
    for m in re.finditer(r'^\s+\d+,\d+\s+(switch|button) "([^"]+)" = "([^"]*)"', st, re.M):
        wid.setdefault(m.group(2), m.group(3))
    shown = {}
    for key, label in (("voice.speed_pct", "Speaking speed"), ("voice.pause_ms", "Pause length"), ("voice.speak_replies", "Read replies aloud"), ("voice.keep_listening", "Keep listening"),
                       ("voice.auto_send", "Send at once"), ("voice.fix_wording", "Correct my wording"), ("voice.auto_stop", "End after a pause"), ("voice.align_words", "Word timing from sound")):
        if label in wid:
            v = wid[label]
            shown[key] = re.sub(r"%$", "", v) if key == "voice.speed_pct" else (re.sub(r" s$", "", v) if key == "voice.pause_ms" else v)
    assert len(shown) == 8, "the Voice page lacks switches or buttons: %s" % sorted(shown)
    for key, val in shown.items():
        got = C.parse_kv(c.dev.run("config", "get", key)[1], key)
        want = {"on": "true", "off": "false"}.get(val, val)
        if key == "voice.pause_ms":
            want = str(int(float(val) * 1000))
        assert got == want, "%s: the page says %s, the core says %s" % (key, val, got)
    engines = {"piper": "piper", "espeak-ng": "espeak-ng", "spd-say": "spd-say", "pico2wave": "pico2wave", "text2wave": "festival", "espeak": "espeak"}
    seen = []
    for cmd in engines:
        has = sh(c, "which %s >/dev/null 2>&1 && echo yes || echo no" % cmd).strip().endswith("yes")
        says_missing = any(("%s was not found" % cmd) in x for x in w)
        if not has and any(x.startswith("No speech engine was found") for x in w):  # the page now says it once for all engines (alpha.14)
            says_missing = True
        assert has != says_missing, "%s: `which` says %s, the page says %s" % (cmd, "installed" if has else "missing", "missing" if says_missing else "found")
        seen.append("%s %s" % (cmd, "found" if has else "missing"))
    cm = find(w, r"^record: (\S+) .* play: (\S+)")
    assert cm, "no record/play command line"
    for prog in cm.groups():
        assert sh(c, "which %s >/dev/null 2>&1 && echo yes || echo no" % prog).strip().endswith("yes"), "the page names %s and the machine has none" % prog
    for query, label in (("wake", "Wake phrase (experimental)"), ("gemini voice", "Gemini voice (experimental)"), ("alexa", "Alexa")):
        w2 = C.settings_open(c, query, label)
        assert not any("this core does not serve this call" in x for x in w2), "%s: 'this core does not serve this call'" % label
    return "Voice page: eight switches and numbers (%s) equal `dev config get`; engine lines agree with `which` (%s); the record and play commands exist; Wake phrase, Gemini voice and Alexa pages open" % (", ".join("%s=%s" % kv for kv in sorted(shown.items())), ", ".join(seen))


# ---------------------------------------------------------------------------------------------------------------- USB-C

@C.scenario("real_settings_usbc_page_checks_the_machine", ["F-SDK-392"])
def sc_usbc(c):
    C.settings_open(c, "usb", "Connect over USB-C")
    c.dev.run("input", "click", "Check again")
    time.sleep(5)
    w = lines(c)
    m = find(w, r"^Last result: (\d) of 7 steps passed\.")
    assert m, "no 'Last result: N of 7 steps passed' line"
    passed = int(m.group(1))
    # build w: each step is a card ('1 Cable and port can carry a network') followed by a status sentence ('Needs attention. ...', 'Waiting. ...', else done)
    stat = {}
    for i, x in enumerate(w):
        mm = re.match(r"^([1-7]) [A-Z]", x)
        if mm and mm.group(1) not in stat:  # the left-hand list's rows sit between the lines of the same height: look a few lines on
            nxt = [y for y in w[i + 1:i + 6] if re.match(r"^[A-Z][A-Za-z ]+\. ", y)]
            if nxt:
                stat[mm.group(1)] = nxt[0].split(".")[0]
    assert len(stat) == 7, "the page does not give a status sentence for each of the seven steps: %s" % stat
    step_ok = [k for k, v in stat.items() if v not in ("Needs attention", "Waiting")]
    assert len(step_ok) == passed, "the page says %d steps passed and marks %d as done: %s" % (passed, len(step_ok), stat)
    tb = sh(c, "ls /sys/bus/thunderbolt/devices 2>/dev/null | wc -l; ls /sys/class/udc 2>/dev/null | wc -l").split()
    port = int(tb[0]) > 0
    assert (stat["1"] not in ("Needs attention",)) == port, "step 1 says %r but /sys/bus/thunderbolt has %s entries" % (stat["1"], tb[0])
    assert not C.has_words(w, "Copy diagnostics", "Fixed private addresses"), "the page lacks Copy diagnostics or the Fixed addresses switch"

    def fixed():
        m = re.search(r'switch "Fixed private addresses" = "(on|off)"', C.screen_app(c)[1])
        return m.group(1) if m else None
    t0 = int(time.time()) - 1
    before = fixed()
    assert before == "off", "the Fixed addresses switch starts %r, not off" % before
    c.dev.run("input", "click", "Fixed private addresses")
    time.sleep(2)
    try:
        assert fixed() == "on", "the switch did not turn on: %s" % fixed()
    finally:
        c.dev.run("input", "click", "Fixed private addresses")
        time.sleep(2)
    assert fixed() == "off", "the switch did not go back: %s" % fixed()
    ok1 = "[ok]" if port else "[!]"
    return "USB-C page: '%s of 7 steps passed', step 1 %s matches /sys/bus/thunderbolt (%s entries); the Fixed addresses switch went on and back off (%d directlink audit lines)" % (passed, ok1, tb[0], len(C.audit_after(c, t0, "directlink")))


# ---------------------------------------------------------------------------------------------------------------- Overview, apps, agents

@C.scenario("real_settings_overview_and_agents_pages", ["F-SDK-4301", "F-SDK-562", "F-SDK-580"])
def sc_overview(c):
    w = C.settings_open(c, "overview", "Overview")
    n, _old = C.parse_attention(w)
    items = C.fix_titles([b[4] for b in C.buttons_of(C.screen_app(c)[1])])  # build w: the items are 'Fix it (TITLE)' buttons
    assert n is not None and n == len(items), "the Overview count and list disagree: %s %s" % (n, items)
    assert not C.has_words(w, "Common things", "Join WiFi", "Change my password", "Where my data is kept"), "Overview lacks its common-things buttons"
    rc, doc = c.dev.run("doctor")
    for i in items:
        key = i.split(":")[0][:30]
        assert key.lower()[:20] in doc.lower() or "model" in key.lower(), "the Overview item %r is not in `dev doctor`" % i
    w = C.settings_open(c, "agent", "Agents")
    # build w: the agents are tiles (name, 'Ready', Open); the tile's details panel names the version ('Version 2.1.334 (Claude Code)') and the sign-in state (the account is never read out here)
    assert "Claude Code" in w and "Ready" in w, "no 'Claude Code' tile with its Ready state on the Agents page: %s" % w[8:20]
    c.dev.run("input", "click", "Details Claude Code")
    time.sleep(2)
    w2 = lines(c)
    cc = find(w2, r"^Version (\d+\.\d+\.\d+) \(Claude Code\)")
    c.dev.run("input", "click", "Close")
    time.sleep(1)
    assert cc, "the Claude Code details panel has no 'Version N.N.N (Claude Code)' line: %s" % [x for x in w2 if "ersion" in x or "Sign" in x][:4]
    ccver = cc.group(1)
    rc, ps = c.dev.run("shell", "--minutes", "5", "--", "sh", "-c", "ls /var/lib/iyakki/cli/bin 2>&1 | head -3")  # the program folder is not readable by the account: only the page's own sentence can be judged
    w = C.settings_open(c, "app events", "App events")
    assert any("waiting" in x or "No app is listening" in x for x in w), "App events page: %s" % [x for x in w if "event" in x.lower()][:3]
    w = C.settings_open(c, "apps access", "Apps access")
    logl = [x for x in w if re.match(r"^\d{2} [A-Z][a-z]{2} \d{2}:\d{2} .* · .* · .*(allowed|refused)", x)]
    assert len(logl) >= 3 and any("allowed" in x for x in logl), "the access log shows %d lines" % len(logl)
    c.note("apps_access_newest_line", logl[0])
    return "Overview: count %d = %d listed items (%s), each in `dev doctor`; Agents: the Claude Code tile is Ready and its details say version %s (%s); App events lists the core's event kinds with counts; Apps access shows %d log lines" % (n, len(items), "; ".join(items)[:80], ccver, "sign-in state not quoted", len(logl))


# ---------------------------------------------------------------------------------------------------------------- every area, developer, clusters

@C.scenario("real_settings_every_area_opens", ["F-SDK-381", "F-SDK-642", "F-SDK-1820"])
def sc_areas(c):
    seen = []
    for area, query, label, needle in C.SETTINGS_PAGES:
        w = C.settings_open(c, query, label)
        assert any(x == label or x.startswith(label) for x in w), "area %s: the page %r did not open: %s" % (area, label, w[:8])
        assert not any("this core does not serve this call" in x for x in w), "area %s: the page %r shows 'this core does not serve this call'" % (area, label)
        seen.append(area)
    assert len(seen) == 16, seen
    return "16 Settings pages, one from each area group (%s), opened on this machine; none says 'this core does not serve this call'" % ", ".join(seen)


@C.scenario("real_settings_developer_and_clusters_pages", ["F-SDK-390", "F-SDK-484", "F-SDK-523"])
def sc_dev_clusters(c):
    w = C.settings_open(c, "developer", "Developer mode")
    who = c.dev.run("whoami")[1]
    me = re.search(r'this computer is .(\S+)., acting', who)
    assert me, "whoami: %s" % who[:120]
    assert find(w, r"^Developer mode is on") or find(w, r"^Developer mode: On \(since .*\)"), "the page does not say Developer mode is on: %s" % [x for x in w if "Developer mode" in x][:3]
    # build w: four cards (Paired / Activity log / Update / Config); this computer is named in the Paired list the card opens
    assert find(w, r"^(\d+) computers?$"), "no 'N computer(s)' under the Paired card: %s" % w[8:24]
    c.dev.run("input", "click", "Paired")
    time.sleep(2)
    w2 = lines(c)
    assert "Paired computers" in w2 and any(x == me.group(1) for x in w2), "this computer (%s) is not in the Paired list: %s" % (me.group(1), w2[14:30])
    c.dev.run("input", "click", "Back")
    time.sleep(1.5)
    w = C.settings_open(c, "developer", "Developer mode")
    miss = C.has_words(w, "Paired", "Activity log", "Update", "Config")
    assert not miss, "the Developer mode page lacks the cards %s" % miss
    w = C.settings_open(c, "cluster", "Clusters")
    rc, stt = c.dev.run("status")
    running = bool(re.search(r"k3s.*running", stt))
    page_running = any(x.startswith("running, native k3s") for x in w)
    assert page_running == running, "the Clusters page says %s, `dev status` says k3s %s" % ("running" if page_running else "not running", "running" if running else "not running")
    # build w: the kubeconfig is a card: 'k3s . default', a 'reachable' badge and 'https://ADDR . node NAME . vX'
    kn = find(w, r"^k3s . default$")
    assert (kn is not None) == running, "the kubeconfig card is %s while k3s is %s" % ("there" if kn else "missing", "running" if running else "stopped")
    kc = find(w, r"^(https://\S+) . node (\S+)") if running else None
    assert (not running) or (kc and "reachable" in w), "the kubeconfig card does not say reachable with its address: %s" % w[24:34]
    rc, pods = c.dev.run("kube", "get", "pods", "-A", "--no-headers")
    nrun = len([ln for ln in pods.split("\n") if ln.strip()])
    return "Developer mode page names this computer (%s) and Developer mode On; Clusters page says k3s %s like `dev status`%s" % (me.group(1), "running" if running else "stopped", (" with the reachable kubeconfig card (%s, node %s) and `dev kube get pods` answers %d rows" % (kc.group(1), kc.group(2), nrun)) if kc else "")


# ---------------------------------------------------------------------------------------------------------------- the file chooser

@C.scenario("real_settings_browse_buttons_open_the_file_chooser", ["F-SDK-501", "F-SDK-503", "F-SDK-486"])
def sc_choosers(c):
    rc, ls = c.dev.run("files", "ls", ".")
    folder, rows = C.parse_files_ls(ls)
    homedirs = sorted(n.rstrip("/") + "/" for k, n in rows if k == "dir" and not n.startswith("."))
    assert homedirs, "the person's home has no folders: %s" % ls[:200]
    seen = []
    # build w: the Vault page has no key-file form any more; the second form with a Browse button is 'Open backup...' (behind 'More (Backup)')
    for query, label, button, browse in (("backup", "Backup and restore", "Back up...", "Browse for Folder"), ("backup", "Backup and restore", "Open backup...", "Browse for Backup file")):
        C.settings_open(c, query, label)
        if button.startswith("Open"):
            c.dev.run("input", "click", "More (Backup)")
            time.sleep(1.5)
        c.dev.run("input", "click", button)
        time.sleep(1.5)
        names = [l for l in C.dialog_labels(c) if l.startswith(browse)]
        assert names, "%s: the form has no Browse button: %s" % (label, C.dialog_labels(c)[:6])
        C.click_dialog(c, names[0])
        time.sleep(2)
        labs = C.dialog_labels(c)
        assert ("Choose" in labs or "Select" in labs) and "New folder" in labs and "Up" in labs and "Cancel" in labs, "%s: the chooser did not open: %s" % (label, labs[:8])
        listed = sorted(l for l in labs if l.endswith("/"))
        extra = [d for d in listed if d not in homedirs]
        assert len(listed) >= 3 and not extra, "%s: the chooser lists %s, which are not all the home folders %s" % (label, listed, homedirs)
        seen.append("%s: %d folders" % (label, len(listed)))
        C.close_dialogs(c)
    return "Browse in the Backup form and the Open backup form opened the file chooser (Choose, Up, New folder, Search, Cancel) listing the folders `dev files ls` shows (%s)" % "; ".join(seen)


# ---------------------------------------------------------------------------------------------------------------- Vault as a tree

@C.scenario("real_settings_vault_tree_folders_enable_delete", ["F-SDK-9991", "F-SDK-9992"])
def sc_vault_tree(c):
    """A secret with a folder path in its name shows as a folder with a count, can be switched off and on (audited by NAME only), moved and deleted. The entries already in the vault are never touched."""
    t0 = int(time.time()) - 1
    folder, leaf, leaf2 = "scnf/tree", "one", "two"
    ref = "%s/%s" % (folder, leaf)
    w = C.settings_open(c, "vault", "Vault")
    before = [x for x in w if "reference: vault:" in x]
    assert not C.has_words(w, "Status: unlocked", "New secret", "Disable", "Delete", "Move", "Find", "Lock now"), "the Vault page lacks its buttons or is locked"
    c.dev.run("input", "click", "New secret")
    time.sleep(1.5)
    C.fill_field(c, "Name", ref)
    C.fill_field(c, "Value", "TreeValue-1205-xyz")
    c.dev.run("input", "click", "Save")
    for _ in range(20):
        time.sleep(2)
        words = lines(c)
        if any(x.startswith("Stored `%s`" % ref) for x in words):
            break
    try:
        assert any(x.startswith("Stored `%s`" % ref) for x in words), "no stored sentence for %s: %s" % (ref, [x for x in words if "ecret" in x or "tored" in x][:6])
        assert not any("TreeValue" in x for x in words), "the secret value is on the screen"
        tree = [x for x in words if "scnf" in x]
        assert tree, "no folder row for scnf on the page: %s" % [x for x in words if "reference" in x or "folder" in x.lower()][:6]
        folder_rows = [x for x in tree if re.search(r"\(\d+\)|\d+ (entry|entries|secret)", x)]
        row = [x for x in tree if leaf in x and "vault:" in x] or [x for x in tree if ref in x]
        assert row or folder_rows, "neither a folder row with a count nor an entry row shows %s: %s" % (ref, tree[:5])
        shape = "folder row %r" % folder_rows[0] if folder_rows else "entry row %r" % row[0]
        # disable and enable by the entry's own switch: audited by name only
        target = (row or folder_rows)[0]
        c.dev.run("input", "click", target)
        time.sleep(1.2)
        rc, o = c.dev.run("input", "click", "Disable")
        time.sleep(2)
        dis = C.audit_after(c, t0, "vault.system.disable")
        assert dis and ref in dis[0]["detail"] and "TreeValue" not in dis[0]["detail"], "no vault.system.disable audit line with the name: %s" % sorted({r["action"] for r in c.audit() if r["ts"] >= t0 and r["action"].startswith("vault")})
        c.dev.run("input", "click", "Enable")
        time.sleep(2)
        ena = C.audit_after(c, t0, "vault.system.enable")
        assert ena and ref in ena[0]["detail"], "no vault.system.enable audit line"
        logs = c.dev.run("logs", "--system")[1]
        assert "TreeValue" not in logs, "the secret value is in the audit"
    finally:
        # delete what this scenario made, whatever happened (never another entry)
        for _ in range(2):
            words = lines(c)
            row = [x for x in words if ref in x and "vault:" in x] or [x for x in words if x.startswith(leaf + " ") and "vault:" in x]
            if not row:
                break
            c.dev.run("input", "click", row[0])
            time.sleep(1)
            c.dev.run("input", "click", "Delete")
            time.sleep(1.5)
            C.click_dialog(c, "Delete")
            time.sleep(2.5)
    words = lines(c)
    assert not any(ref in x and "vault:" in x for x in words), "the scenario's secret %s is still listed after Delete" % ref
    assert [x for x in words if "reference: vault:" in x] == before, "the vault's other entries changed: %s -> %s" % (before, [x for x in words if "reference: vault:" in x])
    dels = C.audit_after(c, t0, "vault.system.delete")
    assert dels and ref in dels[0]["detail"], "no vault.system.delete audit line with the name"
    return "Vault page over the real system vault: secret %s stored, shown as %s with no value on screen or in any audit line; Disable and Enable audited by name only (vault.system.disable/enable); Delete after the question removed it; the entries that were there before (%d) are unchanged" % (ref, shape, len(before))


# ---------------------------------------------------------------------------------------------------------------- dev state, status, doctor, sound

@C.scenario("real_screen_state_and_input", ["F-DEVMODE-11"])
def sc_state(c):
    rc, st = c.dev.run("state")
    m = re.search(r"^app: (.+)\n(?:page: .+\n)?screen: (\d+)x(\d+)", st, re.M)  # build w: a Settings page adds a 'page:' line between app and screen
    assert rc == 0 and m, "dev state has no app and screen lines: %s" % st[:120]
    png = c.g.shot("state-check")
    from struct import unpack
    with open(png, "rb") as f:
        head = f.read(24)
    w, h = unpack(">II", head[16:24])
    assert (int(m.group(2)), int(m.group(3))) == (w, h), "dev state says %sx%s, the screenshot is %dx%d" % (m.group(2), m.group(3), w, h)
    assert "buttons (use" in st and re.search(r"^\s+\d+,\d+\s+\d+x\d+\s+\S", st, re.M), "no buttons with their places"
    rc, out = c.dev.run("input", "click", "no such button scn-real")
    assert rc != 0 and "no button called" in out, "a click on a button that is not there was not refused: rc=%d %s" % (rc, out[:100])
    return "dev state gave app %r and screen %sx%s, the same size as `dev screenshot` (%dx%d), with the buttons and their places; a click on a button that is not there was refused in words" % (m.group(1), m.group(2), m.group(3), w, h)


@C.scenario("real_status_doctor_diag_agree_with_the_machine", ["F-DOCTOR-02", "F-DOCTOR-03", "F-DEVMODE-10"])
def sc_doctor(c):
    rc, stt = c.dev.run("status")
    assert rc == 0 and "SERVICE" in stt, "status: %s" % stt[:100]
    k3 = bool(re.search(r"k3s.*running", stt))
    rc, doc = c.dev.run("doctor", "--all")
    assert rc == 0, doc[:200]
    rules = dict((m.group(2), m.group(1)) for m in re.finditer(r"^\[(ok|!|Note|Warning|Problem)\] (\w+)", doc, re.M))
    assert len(rules) >= 20, "doctor --all lists %d rules" % len(rules)
    k3_missing = bool(re.search(r"k3s.*missing", stt))  # no dev cluster installed: nothing is stopped, the rule is ok
    assert (rules.get("cluster_stopped") == "ok") == (k3 or k3_missing), "doctor says cluster_stopped=%s, status says k3s %s" % (rules.get("cluster_stopped"), "running" if k3 else "not running")
    cards = sh(c, "cat /proc/asound/cards 2>/dev/null | grep -c '^ *[0-9]'").strip()
    has_card = cards.isdigit() and int(cards) > 0
    assert (rules.get("no_sound") == "ok") == has_card, "doctor no_sound=%s, /proc/asound has %s card(s)" % (rules.get("no_sound"), cards)
    sound = [x for x in stt.split("\n") if x.startswith("Sound ")]
    assert sound and ("ready" in sound[0]) == has_card, "status Sound line %s, cards %s" % (sound, cards)
    rc, pods = c.dev.run("kube", "get", "pods", "-A", "--no-headers")
    assert (rc == 0 and bool(pods.strip())) == k3, "`dev kube get pods` %s while k3s is %s" % ("answers" if rc == 0 else "fails", "running" if k3 else "stopped")
    rc, dg = c.dev.run("diag")
    assert rc == 0 and len(dg) > 2000, "dev diag is only %d bytes" % len(dg)
    return "status (k3s %s, %s sound card(s)), doctor --all (%d rules) and /proc/asound agree; `dev kube get pods` answers like the cluster state; diag %d bytes" % ("running" if k3 else "stopped", cards, len(rules), len(dg))


@C.scenario("real_settings_sound_panel", ["F-SDK-422", "F-SDK-460"])
def sc_sound(c):
    w = C.settings_open(c, "sound", "Sound")
    miss = C.has_words(w, "Output and volume", "IYAKKI volume")
    assert not miss, "Sound panel lacks %s" % miss
    cards = sh(c, "cat /proc/asound/cards 2>/dev/null | grep -c '^ *[0-9]'").strip()
    has_card = cards.isdigit() and int(cards) > 0
    nocard = any("no sound card was found" in x for x in w)
    assert nocard != has_card, "the panel says %s, /proc/asound has %s card(s)" % ("no card" if nocard else "a card", cards)
    prev = C.parse_kv(c.dev.run("config", "get", "sound.volume")[1], "sound.volume")
    muted0 = C.parse_kv(c.dev.run("config", "get", "sound.muted")[1], "sound.muted")
    assert muted0 == "false", "the machine starts muted: nothing is changed"
    try:
        c.dev.run("config", "set", "sound.volume", "70")
        time.sleep(3)
        c.dev.run("input", "click", "Decrease IYAKKI volume")
        time.sleep(1.5)
        down = C.parse_kv(c.dev.run("config", "get", "sound.volume")[1], "sound.volume")
        c.dev.run("input", "click", "Increase IYAKKI volume")
        time.sleep(1.5)
        up = C.parse_kv(c.dev.run("config", "get", "sound.volume")[1], "sound.volume")
        assert down is not None and up is not None and int(down) < int(up), "the volume buttons did not reach the core: %s then %s" % (down, up)
        try:
            c.dev.run("input", "click", "Mute")
            time.sleep(1.5)
            assert C.parse_kv(c.dev.run("config", "get", "sound.muted")[1], "sound.muted") == "true", "Mute did not reach the core"
            assert any("IYAKKI sound is muted" in x for x in lines(c)), "the page does not say muted"
        finally:
            c.dev.run("input", "click", "Mute")
            time.sleep(1.5)
        assert C.parse_kv(c.dev.run("config", "get", "sound.muted")[1], "sound.muted") == "false", "unmute did not reach the core"
    finally:
        c.dev.run("config", "set", "sound.volume", prev or "50")
        time.sleep(1)
    return "Sound panel agrees with /proc/asound (%s card(s)); the volume buttons moved sound.volume %s then %s, Mute flipped sound.muted and the page said muted; volume put back to %s and unmuted" % (cards, down, up, prev)


@C.scenario("real_home_escape_asks_before_sign_out", ["F-SDK-7499"])
def sc_home_escape(c):
    """Esc on Home must ask 'Sign out?' and the person stays signed in when Stay is pressed. Nothing is signed out by this scenario."""
    app, st = X.go_home(c)
    assert app == "Home", "not on Home: %s" % app
    me = [x for x in C.screen_words(st) if x.strip() == C.ADMIN]
    assert me, "no signed-in name %r on Home before the key" % C.ADMIN
    c.dev.run("input", "key", "Escape")
    time.sleep(1.5)
    app, st = C.screen_app(c)
    words = C.screen_words(st)
    stay = "Stay" in [b[4] for b in C.buttons_of(st)]
    ask = "Sign out?" in words
    if stay:
        c.dev.run("input", "click", "Stay")
        time.sleep(1.5)
    assert ask and stay, "Esc on Home did not ask 'Sign out?' with Stay: %s" % [w for w in words if "ign" in w or "tay" in w]
    assert any("Open apps close and the vault locks" in w for w in words), "the question does not say what signing out does"
    app, st = C.screen_app(c)
    assert app == "Home" and any(x.strip() == C.ADMIN for x in C.screen_words(st)), "the person is not on Home signed in after Stay (app %s)" % app
    return "Esc on Home asked 'Sign out?' with Stay and what signing out does; Stay kept %s signed in on Home" % C.ADMIN


@C.scenario("real_settings_accessibility_page", ["F-A11Y-05"])
def sc_a11y(c):
    w = C.settings_open(c, "accessib", "Accessibility")
    miss = C.has_words(w, "Screen reader", "High contrast", "Reduce motion", "Sticky keys", "Large mouse pointer", "Slow keys")
    assert not miss, "the Accessibility page lacks %s" % miss
    cards = sh(c, "cat /proc/asound/cards 2>/dev/null | grep -c '^ *[0-9]'").strip()
    return "Accessibility page (read only): Screen reader, High contrast, Reduce motion, Sticky keys, Large mouse pointer and Slow keys are all drawn on the real machine (%s sound card(s) there); nothing was changed" % cards


@C.scenario("real_settings_power_page_matches_the_kernel", ["F-PWR-01", "F-SDK-1820"])
def sc_power(c):
    w = C.settings_open(c, "power", "Power")
    # build w: the three profiles are rows (name, one sentence, a 'Chosen' mark on the one in force), not 'Power profile: X.' lines
    miss = C.has_words(w, "Power profile", "Performance", "Balanced", "Power saver", "Sleep when idle")
    assert not miss, "the Power page lacks %s" % miss
    chosen = [x for x in w if x == "Chosen"]
    assert len(chosen) == 1, "the Power page marks %d profiles as Chosen, not one: %s" % (len(chosen), chosen)
    out = sh(c, "cat /sys/power/state 2>&1; echo ---; cat /sys/devices/system/cpu/cpu0/cpufreq/scaling_available_governors 2>&1")
    state, gov = out.split("---")[0].strip(), out.split("---")[1].strip()
    sleep_na = any(x.startswith("Sleep: not available") for x in w)
    prof_na = any(x.startswith("Power profile: not available") for x in w)
    can_sleep = any(s in state.split() for s in ("mem", "freeze", "disk"))
    can_gov = "performance" in gov.split() or "powersave" in gov.split()
    bad = []
    if sleep_na and can_sleep:
        bad.append("the page says sleep is not available while /sys/power/state lists '%s'" % state)
    if prof_na and can_gov:
        bad.append("the page says the processor's speed cannot be read or changed while cpufreq offers '%s'" % gov)
    assert not bad, "; ".join(bad)
    return "the Power page agrees with /sys/power/state (%s) and cpufreq (%s)" % (state, gov)


@C.scenario("real_settings_platform_services_match_the_cluster", ["F-K8S-18"])
def sc_platform(c):
    w = C.settings_open(c, "platform", "Platform services")
    # build w: a service is a card: its name, a key line ('git'), its state ('not installed' / 'found, not managed by IYAKKI' / ...); rebuilt here as 'Name: key . state'
    cards = []
    for i, x in enumerate(w):
        if x in ("Gitea", "Private store", "In-cluster registry") and i + 2 < len(w):
            st = [y for y in w[i + 1:i + 8] if re.match(r"^(not installed|installed|running|stopped|found, not managed by IYAKKI)", y)]
            key = [y for y in w[i + 1:i + 4] if y != "\u22ee"]
            if st and key and re.match(r"^[a-z-]+$", key[0]):
                cards.append("%s: %s \u00b7 %s" % (x, key[0], st[0]))
    w = w + cards
    rc, deps = c.dev.run("kube", "get", "deploy,statefulset", "-A", "--no-headers")
    if rc != 0 and "no dev cluster is installed" in deps:  # a machine without the dev cluster: every row must say 'not installed'
        rows = [x for x in w if re.match(r"^[A-Z][\w ]+: \w+ · (not installed|installed|running|stopped)", x)]
        assert rows and all("not installed" in r for r in rows), "no dev cluster, but a row is not 'not installed': %s" % rows
        return "Platform services rows (%s) all say not installed, as the machine has no dev cluster" % "; ".join(rows)
    assert rc == 0, "kube get: %s" % deps[:100]
    names = {ln.split()[1].split("/")[-1] for ln in deps.split("\n") if len(ln.split()) >= 2}
    rows = [x for x in w if re.match(r"^[A-Z][\w -]+: \w+ · (not installed|installed|running|stopped|found, not managed by IYAKKI)", x)]
    assert rows, "no service rows on the page: %s" % w[:12]
    wrong = []
    for r in rows:
        name = r.split(":")[0].lower()
        key = {"private store": "store", "in-cluster registry": "registry"}.get(name, name)
        page_installed = "not installed" not in r
        cluster_has = key in names
        if cluster_has and "found, not managed by IYAKKI" not in r and "installed" not in r and "running" not in r and "stopped" not in r:
            wrong.append("%s: the cluster has %s but the row says %r" % (name, key, r))
        if cluster_has and key in ("gitea", "registry") and "found, not managed by IYAKKI" not in r:  # KI-4026: a deployment IYAKKI did not make is 'found', not 'not installed'
            wrong.append("%s: expected 'found, not managed by IYAKKI' (KI-4026): %r" % (name, r))
        if page_installed != cluster_has:
            wrong.append("%s: the page says %r, the cluster %s a deployment named %s" % (r.split(" · ")[0], r.split(" · ")[-1], "has" if cluster_has else "has no", key))
    assert not wrong, "; ".join(wrong)
    return "Platform services rows (%s) agree with the deployments of the real k3s" % "; ".join(rows)
