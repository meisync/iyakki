"""Round 3 device scenarios for sound and Bluetooth on a laptop (mbp-14-1 lane): the Sound page's volume and mute reach the machine's settings and the
softvol plan, a test chime reaches the sound card (the PCM runs), and the Bluetooth page writes its outcome lines to the audit log.
Loaded by builtin_scenarios.load_python_scenarios. Every setting changed is put back (finally)."""
import re
import subprocess
import time

import devui
from devui import Skip, scenario


def open_settings_page(t, name):
    t.dev.go_home()
    t.dev.key("s")
    t.dev.wait_for(app="Settings", timeout=15)
    time.sleep(1.5)
    if not devui.wait_button(t.dev, name):
        raise Skip("no %s page in this build" % name)
    t.dev.click_sidebar(name)
    time.sleep(1.5)
    return t.dev.state()


def row_buttons(st, label):
    """The `-` and `+` buttons (x, y) of the settings row whose title is LABEL: the buttons on the value's line, right of x 2200."""
    title = st.line("^" + re.escape(label) + "$")
    if not title:
        return None
    ys = [y for x, y, txt in st.lines if x > 2150 and title[1] - 8 <= y <= title[1] + 40 and re.match(r"^-?\d+ ?(%|ms|dB)$", txt)]
    if not ys:
        return None
    y = ys[0]
    minus = [x for x, yy, txt in st.lines if txt == "−" and abs(yy - y) <= 14 and x > 2200]
    plus = [x for x, yy, txt in st.lines if txt == "+" and abs(yy - y) <= 14 and x > 2400]
    if not minus or not plus:
        return None
    return (minus[0] + 8, y + 12), (plus[0] + 8, y + 12)


def audit_lines(t):
    out = t.dev.run(["diag"], timeout=60)
    i = out.find("== audit log")
    return out[i:] if i >= 0 else ""


@scenario("settings-sound-volume-mute-chime", devices=("real",), restore="sound.volume and sound.muted are set back to the values read at the start (finally)",
          doc="F-SND-04, F-SND-22, F-DRIVERS-27: Settings, Sound: the volume buttons and the mute switch change the machine's sound.volume and sound.muted; the softvol plan is in /etc/asound.conf; Play a test chime makes a PCM of the sound card RUN.")
def sound_volume(t):
    st = open_settings_page(t, "Sound")
    vol0 = int(t.dev.config_get("sound.volume").split()[-1])
    mute0 = t.dev.config_get("sound.muted").split()[-1]
    t.note("start: volume %s, muted %s" % (vol0, mute0))
    t.on_restore(lambda: t.dev.config_set("sound.muted", mute0), "sound.muted " + mute0)
    t.on_restore(lambda: t.dev.config_set("sound.volume", str(vol0)), "sound.volume %d" % vol0)
    t.shot("sound-start", st)
    btn = row_buttons(st, "IYAKKI volume")
    if not btn:
        raise Skip("no IYAKKI volume row with buttons on this Sound page")
    (mx, my), (px, py) = btn
    t.dev.tap(mx, my, label="volume down")
    time.sleep(1.2)
    v1 = int(t.dev.config_get("sound.volume").split()[-1])
    t.check("the volume button lowers sound.volume by a step", v1 < vol0, "%d then %d" % (vol0, v1))
    t.check("the page shows the same number", re.search(r"(^|\s)%d %%" % v1, t.dev.state().text(), re.M) is not None, "page does not say %d %%" % v1)
    btn = row_buttons(t.dev.state(), "IYAKKI volume")  # a line of words moved the rows down: look again
    if not btn:
        raise devui.CheckFailed("the IYAKKI volume row was lost after the first press")
    (mx, my), (px, py) = btn
    t.dev.tap(px, py, label="volume up")
    time.sleep(1.2)
    v2 = int(t.dev.config_get("sound.volume").split()[-1])
    t.check("the + button puts it back", v2 == vol0, "%d then %d" % (vol0, v2))
    # mute: the switch is the row `Mute`
    st = t.dev.state()
    row = st.line(r"^Mute$")
    if row:
        t.dev.tap(2500, row[1] + 6, label="mute switch")
        time.sleep(1.2)
        m1 = t.dev.config_get("sound.muted").split()[-1]
        t.check("the Mute switch changes sound.muted", m1 != mute0, "%s then %s" % (mute0, m1))
        t.shot("muted", t.dev.state())
        row = t.dev.state().line(r"^Mute$") or row
        t.dev.tap(2500, row[1] + 6, label="mute switch back")
        time.sleep(1.2)
        m2 = t.dev.config_get("sound.muted").split()[-1]
        t.check("and back", m2 == mute0, "%s then %s" % (mute0, m2))
    else:
        t.skipped_check("mute switch", "no Mute row")
    # the softvol plan of the one master volume
    rc, plan = t.dev.sh("cat /etc/asound.conf")
    t.check("the master volume is a softvol named IYAKKI in /etc/asound.conf", rc == 0 and "softvol" in plan and "IYAKKI" in plan, plan[:200].replace("\n", " | "))
    # a test chime reaches the card: watch every playback PCM while it plays
    if not t.dev.state().button("Play a test chime") and not t.dev.state().line(r"^Play a test chime$"):
        t.skipped_check("test chime reaches the card", "no chime row")
        return
    watch = ("for i in $(seq 1 60); do grep -l RUNNING /proc/asound/card*/pcm*p/sub*/status 2>/dev/null; sleep 0.15; done; echo watch-done")
    cmd = [t.dev.client, "dev", "shell", "--minutes", "2", "--reason", "autotest: watch the sound card while the test chime plays", "--device", t.dev.name]
    if t.dev.home:
        cmd += ["--home", t.dev.home]
    p = subprocess.Popen(cmd + ["--", "sh", "-c", watch], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    try:
        time.sleep(3.0)
        t.dev.tap(2500, t.dev.state().line(r"^Play a test chime$")[1] + 6, label="Play a test chime")
        out, _ = p.communicate(timeout=60)
    finally:
        if p.poll() is None:
            p.kill()
            p.wait()
    t.shot("chime", t.dev.state())
    running = [l for l in out.splitlines() if l.startswith("/proc/asound")]
    t.note("PCMs running while the chime played: %s" % (sorted(set(running)) or "none"))
    t.check("the test chime made a playback PCM of the card RUN", bool(running), "no PCM was RUNNING in 9 s (output: %s)" % out[-200:].replace("\n", " | "))
    t.check("the page says the chime started", t.dev.state().has_text(r"Started: playing a test sound|test sound"), "no `Started` line")


@scenario("settings-bluetooth-audit-lines", devices=("real",), restore="the Bluetooth switch is put back to the state read at the start (finally)",
          doc="F-SDK-2474, F-SDK-700, F-NET-12: Settings, Bluetooth: switching it on, a scan and switching it off each leave a settings.bluetooth line in the audit log, and no line holds a passkey or PIN.")
def bt_audit(t):
    st = open_settings_page(t, "Bluetooth")
    on0 = st.has_text(r"powered on") and not st.has_text(r"powered off")
    t.note("page words: %s" % re.findall(r"powered \w+|Bluetooth is \w+", st.text()))
    t.note("Bluetooth on at the start: %s" % on0)

    def put_back():
        s = t.dev.state()
        now_on = s.has_text(r"powered on") and not s.has_text(r"powered off")
        if now_on != on0 and s.button("Bluetooth switch"):
            t.dev.click("Bluetooth switch")
    t.on_restore(put_back, "Bluetooth switch")
    if not st.button("Bluetooth switch"):
        raise Skip("the switch has no name of its own in this build (KI-9831)")
    def flip(now_on):
        """Press the switch; wait for the page to say the new state; the audit log must carry the matching line."""
        t.dev.click("Bluetooth switch")
        want = "Bluetooth is off" if now_on else "Bluetooth is on"
        t.dev.wait_for(app="Settings", text=want, timeout=25)
        a = audit_lines(t)
        word = "switch off" if now_on else "switch on"
        t.check("audit: `settings.bluetooth ... %s`" % word, re.search(r"settings\.bluetooth.*" + word, a) is not None, a[-300:].replace("\n", " | "))
        t.shot(word.replace(" ", "-"), t.dev.state())

    def scan_once():
        scans = [b for b in t.dev.state().buttons if b.label in ("Scan", "Scan for devices") and b.x > 320 and not b.secret]
        if not scans:
            t.skipped_check("scan line", "no Scan button")
            return
        scans.sort(key=lambda b: -b.h)  # the heading is a 26 px line, the row is the taller button
        t.dev.tap(*scans[0].centre, label="Scan")
        a = ""
        for _ in range(4):  # the audit tail is 25 lines of mostly noise: read it a few times while the scan runs
            time.sleep(2.5)
            a += audit_lines(t)
        t.check("audit: `settings.bluetooth ... scan`", re.search(r"settings\.bluetooth.*scan", a) is not None, a[-300:].replace("\n", " | "))
        t.shot("scanned", t.dev.state())
        if t.dev.state().button("OK"):
            t.dev.click("OK")
            time.sleep(0.8)

    if on0:
        scan_once()
        flip(True)   # on -> off
        flip(False)  # off -> on again (the start state)
    else:
        flip(False)  # off -> on
        scan_once()
        flip(True)   # on -> off (the start state)
    a = audit_lines(t)
    bt = [l for l in a.splitlines() if "settings.bluetooth" in l]
    t.check("no Bluetooth audit line holds a passkey or PIN", not any(re.search(r"passkey|PIN|\b\d{6}\b", l) for l in bt), "; ".join(bt)[:200])
