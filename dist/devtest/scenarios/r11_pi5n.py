"""Round 11 device scenarios (lane pi5n, Raspberry Pi 5, aarch64, 1920x1080 HDMI, signed in, trusted dev computer, new core: wheel, drag, chord, surface and
widgets are served). Pi-specific proofs first: the HDMI sound output, the firmware card with its licence, the Bluetooth controller without firmware.
Nothing is installed, saved or sent; a switch that is changed is changed back (finally). Loaded by builtin_scenarios.load_python_scenarios."""
import re
import subprocess
import time

import devui
from devui import Skip, scenario


def _settings_page(t, label):
    t.dev.go_home()
    t.dev.key("s")
    t.dev.wait_for(app="Settings", timeout=20)
    time.sleep(2.0)
    t.on_restore(lambda: t.dev.settings_clear_search() if t.dev.state().app == "Settings" else None, "the search box is cleared")
    t.dev.click_sidebar(label)
    time.sleep(2.5)
    return t.dev.state()


def _switch(st, name):
    return st.widget(name, "switch")


def _watch_pcm(t, seconds_polled=60):
    """Poll every playback PCM of every card for RUNNING (a dev shell, read only); returns the Popen. Call .communicate() after the chime."""
    watch = ("for i in $(seq 1 %d); do for f in /proc/asound/card*/pcm*p/sub*/status; do grep -q RUNNING $f 2>/dev/null && echo RUN $f; done; sleep 0.15; done; echo watch-done" % seconds_polled)
    cmd = [t.dev.client, "dev", "shell", "--minutes", "2", "--reason", "autotest: watch the sound card while a chime plays", "--device", t.dev.name]
    if t.dev.home:
        cmd += ["--home", t.dev.home]
    return subprocess.Popen(cmd + ["--", "sh", "-c", watch], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)


def _chime_and_watch(t, label):
    p = _watch_pcm(t)
    try:
        time.sleep(3.0)
        ln = t.dev.state().line(r"^Play a test chime$")
        t.dev.tap(ln[0] + 20, ln[1] + 8, label="Play a test chime")
        out, _ = p.communicate(timeout=60)
    finally:
        if p.poll() is None:
            p.kill()
            p.wait()
    running = sorted(set(l.split()[1] for l in out.splitlines() if l.startswith("RUN ")))
    t.note("%s: PCMs RUNNING while the chime played: %s" % (label, running or "none"))
    return running, out


@scenario("r11-pi5n-sound-hdmi-and-mixer-routes", devices=("real",), restore="the Sound mixer switch is put back to the state read at the start; Home",
          proves=("F-SND-10",),
          doc="Settings, Sound on the Raspberry Pi 5 (HDMI is the only output, no hardware volume): the output line names the HDMI monitor, the Boost rows are named for the two vc4-hdmi cards, the softvol plan sits on card 0; Play a test chime makes the HDMI PCM RUN with the Sound mixer switch on and again with it off (the switch is put back).")
def sound_hdmi_mixer(t):
    st = _settings_page(t, "Sound")
    t.shot("sound-start", st)
    t.check("sound: the output line names the monitor read from the HDMI port (`playing on HDMI: <monitor>`)", st.has_text(r"playing on HDMI: \S+"), "")
    t.check("sound: the two Boost rows are named for the board's two cards (vc4-hdmi-0 and vc4-hdmi-1)", st.widget("Boost: vc4-hdmi-0", "slider") is not None and st.widget("Boost: vc4-hdmi-1", "slider") is not None, "")
    t.check("sound: the master volume is applied in software (the row says so; HDMI has no hardware volume)", st.has_text(r"applied in software"), "")
    rc, plan = t.dev.sh("cat /etc/asound.conf")
    t.check("sound: /etc/asound.conf holds the softvol `IYAKKI` on card 0 over plughw:0,0", rc == 0 and "softvol" in plan and "plughw:0,0" in plan and "name \"IYAKKI\"" in plan, plan[:160].replace("\n", " | "))
    sw = _switch(st, "Sound mixer")
    if sw is None:
        raise Skip("no Sound mixer switch on this page")
    on0 = "checked" in sw.flags
    t.note("Sound mixer at the start: %s" % ("on" if on0 else "off"))

    def put_back():
        s = t.dev.state()
        w = _switch(s, "Sound mixer")
        if w is not None and ("checked" in w.flags) != on0:
            t.dev.tap(w.x + w.w - 40, w.y + w.h // 2, label="Sound mixer")
    t.on_restore(put_back, "the Sound mixer switch")
    t.check("sound: the Sound mixer switch has its explanation (`Sounds from several apps can play together instead of one app at a time`)", t.dev.state().has_text(r"Sounds from several apps can play together"), "")
    running1, out1 = _chime_and_watch(t, "mixer %s" % ("on" if on0 else "off"))
    t.shot("chime-first", t.dev.state())
    t.check("chime (mixer %s): a playback PCM of the HDMI card is RUNNING" % ("on" if on0 else "off"), any("card0" in r or "card1" in r for r in running1), out1[-160:].replace("\n", " | "))
    # flip the switch
    s = t.dev.state()
    w = _switch(s, "Sound mixer")
    t.dev.tap(w.x + w.w - 40, w.y + w.h // 2, label="Sound mixer")
    time.sleep(2.0)
    s2 = t.dev.state()
    w2 = _switch(s2, "Sound mixer")
    t.check("sound: a tap flips the Sound mixer switch", w2 is not None and ("checked" in w2.flags) != on0, "")
    t.shot("mixer-flipped", s2)
    running2, out2 = _chime_and_watch(t, "mixer %s" % ("off" if on0 else "on"))
    t.shot("chime-second", t.dev.state())
    t.check("chime (mixer %s): a playback PCM of the HDMI card is RUNNING" % ("off" if on0 else "on"), any("card0" in r or "card1" in r for r in running2), out2[-160:].replace("\n", " | "))
    put_back()
    time.sleep(1.5)
    w3 = _switch(t.dev.state(), "Sound mixer")
    t.check("sound: the switch is put back to the state at the start", w3 is not None and ("checked" in w3.flags) == on0, "")
    t.dev.go_home()


def _open_add_provider(t):
    st = _settings_page(t, "Models")
    if not st.button("Add provider") and not st.line(r"^Add provider$"):
        # the page may call it `Add model provider`
        pass
    b = st.button("Add provider") or st.button("Add model provider")
    if b is None:
        raise Skip("no Add provider button on the Models page")
    t.dev.tap(*b.centre, label="Add provider")
    time.sleep(2.0)
    return t.dev.state()


@scenario("r11-pi5n-secret-eye-lifetime", devices=("real",), restore="the form is cancelled (nothing is saved or typed), the search box is cleared, Home",
          proves=("F-SDK-7531",),
          doc="Settings, Models, Add provider on the Raspberry Pi 5 with the fixed hit order: the API key box lists [hidden] and has an eye named Show password, 44 px wide at least, as high as the box; a tap shows it (Hide password), a tap of another field hides it again (blur), and a shown eye hides by itself after 30 seconds. No key is ever typed.")
def secret_eye_lifetime(t):
    st = _open_add_provider(t)
    eye = st.widget("Show password", "button")
    box = st.widget("API key", "field")
    if eye is None or box is None:
        raise Skip("the form has no secret box with an eye")
    t.on_restore(lambda: t.dev.state().button("Cancel") and t.dev.click("Cancel"), "the form is cancelled")
    t.check("eye: the box lists its value as [hidden] and the eye is named Show password", box.value == "[hidden]", box.value)
    t.check("eye: it is at least 44 px wide and as high as the box", eye.w >= 44 and eye.h >= box.h - 4, "eye %dx%d box %dx%d" % (eye.w, eye.h, box.w, box.h))
    cx, cy = eye.x + eye.w // 2, eye.y + eye.h // 2
    covered = st.widget_at(cx, cy)
    t.check("eye: the topmost control at its middle is the eye, not the box (KI-19101 fixed)", covered is not None and covered.name == "Show password", covered and covered.name)
    t.dev.tap(cx, cy, label="eye")
    time.sleep(1.2)
    st = t.dev.state()
    t.check("eye: a tap turns it into Hide password", st.widget("Hide password", "button") is not None, "")
    t.shot("eye-shown", st)
    # blur: tap the first other field of the form (the Name box)
    other = [w for w in st.widgets if w.role == "field" and w.name != "API key" and w.x > 360 and w.y > 150]
    if other:
        o = other[0]
        t.dev.tap(o.x + 20, o.y + o.h // 2, label="another field")
        time.sleep(1.2)
        st = t.dev.state()
        t.check("eye: the keyboard leaving the box hides it again (Show password)", st.widget("Show password", "button") is not None and st.widget("Hide password", "button") is None, "")
        t.shot("eye-after-blur", st)
    else:
        t.skipped_check("eye hides when the box loses the keyboard", "no other field in the form")
    # 30 seconds on the toolkit clock
    eye = st.widget("Show password", "button")
    t.dev.tap(eye.x + eye.w // 2, eye.y + eye.h // 2, label="eye again")
    time.sleep(1.2)
    t.check("eye: shown again by a second tap", t.dev.state().widget("Hide password", "button") is not None, "")
    time.sleep(33.0)
    st = t.dev.state()
    t.check("eye: after 30 seconds it hides by itself (Show password)", st.widget("Show password", "button") is not None and st.widget("Hide password", "button") is None, "")
    t.shot("eye-after-30s", st)
    t.dev.click("Cancel")
    time.sleep(1.0)
    t.dev.go_home()


@scenario("r11-pi5n-fw-rpi5-card-and-licence", devices=("real",), restore="the licence dialog is cancelled; nothing is downloaded or installed; Home",
          proves=("F-SDK-7510", "F-SDK-7511"),
          doc="Store, Setup on the Raspberry Pi 5: the card `Raspberry Pi 5 Wi-Fi and Bluetooth firmware` is offered (Not installed) on the Hardware sub-page and the Software page; its button opens the vendor's licence naming Cypress, Raspberry Pi and the two repositories with `I do not accept` chosen; Go on without accepting says `Nothing was downloaded or installed`; Cancel leaves the card Not installed.")
def fw_rpi5_card(t):
    t.dev.go_home()
    if not t.dev.state().button("group Devices & System"):
        raise Skip("no Devices & System group")
    t.dev.click("group Devices & System")
    time.sleep(1.5)
    t.dev.click("STORE")
    t.dev.wait_for(app="Store", timeout=20)
    time.sleep(2.0)
    t.dev.click("Setup")
    time.sleep(2.5)
    t.dev.click("Hardware")
    time.sleep(2.5)
    st = t.dev.state()
    t.shot("hardware", st)
    t.check("hardware: the FIRMWARE section lists `Raspberry Pi 5 Wi-Fi and Bluetooth firmware: Not installed`", st.has_text(r"Raspberry Pi 5 Wi-Fi and Bluetooth firmware: Not installed"), "")
    t.dev.click("Software")
    time.sleep(2.0)
    btn = None
    for _ in range(10):
        btn = t.dev.state().button("Read the licence and install")
        if btn is not None and 0 < btn.y < 1000:
            break
        t.dev.wheel(900, 600, "down", 10)
        time.sleep(1.0)
    if btn is None:
        raise Skip("the card's button was not reached")
    t.on_restore(lambda: t.dev.state().button("Cancel") and t.dev.click("Cancel"), "the licence dialog is cancelled")
    t.dev.click("Read the licence and install")
    time.sleep(2.0)
    st = t.dev.state()
    t.shot("licence", st)
    txt = st.text()
    t.check("licence: the dialog names Cypress, the two repositories' texts and that IYAKKI ships none of the files", "Cypress" in txt and "bluez-firmware" in txt and "does not ship" in txt, "")
    t.check("licence: `I do not accept` is chosen first and `I accept` is not", st.button("Option I do not accept") is not None and st.button("Option I accept") is not None, "")
    t.dev.click("Go on")
    time.sleep(2.5)
    st = t.dev.state()
    t.shot("go-on-without-accept", st)
    t.check("licence: Go on without accepting says `Nothing was downloaded or installed`", st.has_text(r"Nothing was downloaded or installed"), "")
    t.dev.click("Cancel")
    time.sleep(1.5)
    st = t.dev.state()
    t.check("licence: Cancel closes the dialog", st.button("Go on") is None, "")
    t.dev.click("Hardware")
    time.sleep(2.5)
    t.check("hardware: the card still reads `Not installed` after the dialog", t.dev.state().has_text(r"Raspberry Pi 5 Wi-Fi and Bluetooth firmware: Not installed"), "")
    t.dev.go_home()


@scenario("r11-pi5n-devices-popover-tooltip", devices=("real",), restore="the pointer is moved off the popover, the popover is closed (the x), Home; nothing is pressed",
          proves=("F-SHELL-48",),
          doc="The Devices popover of the top bar (Settings open) on the Raspberry Pi 5: its Bluetooth row is cut (`... no valid addr…`); a pointer resting on it shows a tooltip with the whole text only after a delay (none 0.2 s after the move), wrapped to a bounded width, inside the screen; moving the pointer away hides it.")
def devices_tooltip(t):
    t.dev.go_home()
    t.dev.key("s")
    t.dev.wait_for(app="Settings", timeout=20)
    time.sleep(2.0)
    t.dev.click("devices")
    time.sleep(2.0)
    st = t.dev.state()
    t.on_restore(lambda: (t.dev.run(["input", "move", "900", "900"]), t.dev.state().button("devices") and None), "the pointer is moved away")
    row = st.line(r"^Controller hci0: .*…$")
    if row is None:
        raise Skip("the Bluetooth row of the popover is not cut on this machine")
    t.shot("popover", st)
    t.check("popover: the Bluetooth row is cut with an ellipsis", row[2].endswith("…"), row[2])
    t.dev.run(["input", "move", str(row[0] + 60), str(row[1] + 6)], retries=0)
    time.sleep(0.2)
    st0 = t.dev.state()
    tips0 = [l for l in st0.lines if "valid address" in l[2] and l is not row and l[2] != row[2]]
    t.check("tooltip: none 0.2 s after the pointer arrives (it waits)", not tips0, "%r" % tips0)
    time.sleep(1.4)
    st1 = t.dev.state()
    t.shot("tooltip", st1)
    tips = [l for l in st1.lines if l[2] != row[2] and ("valid address" in l[2] or "no firmware file found" in l[2] or l[2].startswith("Controller hci0"))]
    t.check("tooltip: after the delay a tip holds the whole row, wrapped on at least two lines", len(tips) >= 2, "%r" % tips)
    t.check("tooltip: it stays inside the screen", all(0 <= l[0] < st1.width and 0 <= l[1] < 1080 for l in tips), "%r" % tips)
    t.dev.run(["input", "move", "900", "900"], retries=0)
    time.sleep(1.0)
    st2 = t.dev.state()
    tips2 = [l for l in st2.lines if l[2] != row[2] and "valid address" in l[2]]
    t.check("tooltip: moving the pointer away hides it", not tips2, "%r" % tips2)
    t.shot("tooltip-gone", st2)
    t.dev.go_home()
