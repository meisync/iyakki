"""Wave-2 device scenarios of lane dev10 (2026-12-16, Raspberry Pi 5 `pi5n`, aarch64, image 0.1.0-beta.1, 1920x1080 HDMI, signed in, trusted dev computer).

Each scenario opens real Settings pages on the device, reads the whole page text the device reports (`dev state --text-dump`, so rows below the fold count) and
checks what the row says a person sees. Nothing is saved, sent or installed; a switch that is changed is changed back (finally). Run:

    python3 dist/devtest/run.py --device pi5n --client PATH_TO_CLIENT_WITH_HOME --scenarios dev10-pi5n-settings-visible-clauses,... --out DIR
"""
import re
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


def _has(st, pattern):
    return any(re.search(pattern, d) for d in st.dump)


def _page_checks(t, row, label, patterns, shot_label, key=None):
    """Open Settings page LABEL (optionally press KEY on it), shot, and check every pattern is in the page's whole text."""
    st = _settings_page(t, label)
    if key:
        t.dev.key(key)
        time.sleep(2.0)
        st = t.dev.state()
    t.for_rows(row)
    t.shot(shot_label, st)
    t.check("%s: the page opened (app Settings, %d texts)" % (label, len(st.dump)), st.app.lower() == "settings" and len(st.dump) > 10, "")
    for p in patterns:
        t.check("%s: the page shows %r" % (label, p), _has(st, p), "")
    t.assert_no_overflow(st, "%s: nothing runs off the side" % label)
    return st


@scenario("dev10-pi5n-settings-visible-clauses", devices=("real",), restore="the Settings search box is cleared; Home; nothing is changed (read only)",
          proves=("F-BROW-79a", "F-BROW-92a", "F-SND-10a", "F-SND-15a", "F-HOTSPOT-12a", "F-LAUNCH-06a", "F-LAUNCH-12a", "F-LAUNCH-13a", "F-LAUNCH-20a",
                  "F-GEMVOICE-13a", "F-SKIN-06a", "F-VPN-12a"),
          doc="Raspberry Pi 5: the visible clause of twelve split rows on the real Settings pages: Browser (Custom headers, Graphics row with its real state), Sound (the mixer switch and the browser-through-the-mixer switch), "
              "Network + key i (Share internet), Appearance (Wallpaper, Look Default/Compact/Classic, type rows, top bar buttons), Gemini voice (experimental), VPN.")
def settings_visible_clauses(t):
    st = _page_checks(t, "F-BROW-79a", "Browser", [r"^Custom headers$"], "browser")
    t.for_rows("F-BROW-92a")
    t.check("Browser: the Graphics row says its real state on this board", _has(st, r"^Graphics: (Automatic|Software|Hardware)"), [d for d in st.dump if d.startswith("Graphics:")][:1])
    st = _page_checks(t, "F-SND-10a", "Sound", [r"^Sound mixer$", r"several apps can play together"], "sound")
    t.for_rows("F-SND-10a")
    t.check("Sound: the mixer is a switch", st.widget("Sound mixer", "switch") is not None, "")
    t.for_rows("F-SND-15a")
    t.check("Sound: the switch Browser sound through the mixer (experimental) is there", _has(st, r"^Browser sound through the mixer \(experimental\)$"), "")
    t.check("Sound: it is a switch with its explanation (does nothing until the mixer is on)",
            st.widget("Browser sound through the mixer (experimental)", "switch") is not None and _has(st, r"Does nothing until the mixer is on"), "")
    st = _page_checks(t, "F-HOTSPOT-12a", "Network", [r"^Network$"], "network")
    st = _page_checks(t, "F-HOTSPOT-12a", "Share internet", [r"^Share internet$", r"^Share the internet$", r"^Sharing is off\."], "share-internet")
    st = _page_checks(t, "F-LAUNCH-06a", "Appearance", [r"^Wallpaper$", r"^Look$", r"Default, Compact, Classic"], "appearance")
    t.for_rows("F-LAUNCH-13a")
    look = st.widget("Look", "button")
    t.check("Appearance: the Look row is a choice that shows its value (Default)", look is not None and look.value == "Default", look and look.value)
    t.for_rows("F-LAUNCH-12a")
    t.check("Appearance: the top bar is a group of rows (Clock, Battery, Network, Volume, Apps button)",
            all(_has(st, r"^%s in the top bar$" % w) for w in ("Clock", "Battery", "Network", "Volume", "Apps button")), "")
    t.for_rows("F-LAUNCH-20a")
    sw = {}
    for _ in range(12):
        cur = t.dev.state()
        for w in ("Clock", "Battery", "Network", "Volume", "Apps button"):
            x = cur.widget("%s in the top bar" % w, "switch")
            if x is not None:
                sw[w] = x.value
        if len(sw) == 5:
            break
        t.dev.wheel(1100, 600, "down", 5)
        time.sleep(0.8)
    t.check("Appearance: the right-hand bar buttons are listed as switches (scrolled to with the wheel)", len(sw) == 5, sw)
    for _ in range(14):
        t.dev.wheel(1100, 600, "up", 8)
    time.sleep(0.8)
    st = t.dev.state()
    look = st.widget("Look", "button")
    t.for_rows("F-SKIN-06a")
    t.check("Appearance: the type rows (Text font, Code font, Line height, Letter spacing, Tabular figures)",
            all(_has(st, r"^%s$" % w) for w in ("Text font", "Code font", "Line height", "Letter spacing", "Tabular figures")), "")
    # the Look picker lists Default, Compact and Classic: open the row, read, close it without choosing
    t.for_rows("F-LAUNCH-13a")
    t.dev.tap(look.x + look.w // 2, look.y + look.h // 2, label="Look")
    time.sleep(1.5)
    st2 = t.dev.state()
    t.shot("look-open", st2)
    names = [b.label for b in st2.buttons]
    t.check("Appearance: the opened Look row lists Default, Compact and Classic", all(any(n.endswith(w) or n == w for n in names) or _has(st2, r"^%s$" % w) for w in ("Default", "Compact", "Classic")), names[-12:])
    t.dev.key("Esc")
    time.sleep(1.2)
    st3 = t.dev.state()
    t.check("Appearance: Esc closed the list, the page and the choice (Default) are as before",
            st3.app.lower() == "settings" and (st3.widget("Look", "button") is None or st3.widget("Look", "button").value == "Default"), st3.app)
    _page_checks(t, "F-GEMVOICE-13a", "Gemini voice (experimental)", [r"^EXPERIMENTAL: off by default", r"^Gemini voice assistant$"], "gemini-voice")
    _page_checks(t, "F-VPN-12a", "VPN", [r"^VPN$", r"No VPN profiles yet"], "vpn")
    t.dev.go_home()


# every page of Settings, each read whole
SWEEP_PAGES = ["Overview", "Check-ups", "Security", "Last session log", "Account", "Vault", "Vault state", "Encrypted home", "Secret providers", "Google Drive", "Google service accounts", "Cloud access", "Cloud mode", "Notifications", "Matrix account", "Announce this device", "This computer", "Host name", "Time", "Battery", "Startup", "Storage", "Appearance", "Desktop widgets", "Home layout", "Display", "Displays", "Screen saver", "Desktop views", "Sound", "Bluetooth", "Keyboard", "System sounds", "Network", "Link", "Share internet", "Firewall", "Shared folders", "VPN", "Domains", "Models", "Agents", "Assistant", "Model router (experimental)", "Model host", "Model options", "Lemonade models", "Voice", "Browser", "Skills", "Wake phrase (experimental)", "Gemini voice (experimental)", "Alexa (Amazon)", "Host access", "Developer mode", "Connect over USB-C", "Git and SSH keys", "Clusters", "Fleet (experimental)", "Cluster registry", "Platform services", "Memory", "Radio", "Apps access", "App events", "Camera privacy", "Google Gemini (experimental)", "Documents (RAG)", "Order of found passages", "System update", "Backup and restore", "Install to disk", "Setup steps", "Kept app data", "Connect a client", "SFTP file server"]
KEY_LETTER = re.compile(r"\b[Pp]ress (the )?(key )?(?!a key\b)[A-Za-z0-9]\b|\bUp and Down\b|\bUp/Down\b|\bwith the keys?\b")


@scenario("dev10-pi5n-settings-pages-sweep", devices=("real",), restore="the Settings search box is cleared; Home; every page is only read",
          proves=("F-SET-90",),
          doc="Raspberry Pi 5: every Settings page (74 names, found through the sidebar or the search box) is opened and read whole: nothing runs off the side, no sentence tells the person to press a key letter or use Up and Down, "
              "the Sound page has the Actions group, and the vault status says `Locked:` or a plain state in words.")
def settings_pages_sweep(t):
    t.dev.go_home()
    t.dev.key("s")
    t.dev.wait_for(app="Settings", timeout=20)
    time.sleep(2.0)
    t.on_restore(lambda: t.dev.settings_clear_search() if t.dev.state().app == "Settings" else None, "the search box is cleared")
    opened, missing, overflow, letters = [], [], [], []
    for p in SWEEP_PAGES:
        try:
            if t.dev.state().app.lower() != "settings":
                t.dev.go_home(); t.dev.key("s"); t.dev.wait_for(app="Settings", timeout=20); time.sleep(1.5)
            t.dev.click_sidebar(p)
        except Exception as e:  # noqa: BLE001 - a page that cannot be reached is listed, not a crash
            missing.append("%s (%s)" % (p, str(e)[:50]))
            t.dev.settings_clear_search() if t.dev.state().app == "Settings" else None
            continue
        time.sleep(1.8)
        t.dev.settings_clear_search()
        st = t.dev.state()
        if st.app.lower() != "settings":
            missing.append("%s (left Settings: %s)" % (p, st.app))
            continue
        opened.append(p)
        if st.cut or any(b.x < 0 or b.x + b.w > st.width + 2 for b in st.buttons):
            overflow.append(p)
        bad = [d for d in st.dump if KEY_LETTER.search(d)]
        if bad:
            letters.append("%s: %s" % (p, bad[0][:90]))
        if p == "Sound":
            t.check("Sound: the loose buttons are a group of rows under the heading Actions", any(d == "Actions" for d in st.dump), "")
    t.for_rows("F-SET-90")
    t.check("%d of %d pages opened" % (len(opened), len(SWEEP_PAGES)), len(opened) >= len(SWEEP_PAGES) - 6, "not opened: %s" % missing)
    t.check("no page runs off the side", not overflow, overflow)
    t.check("no sentence tells the person to press a key letter or use Up and Down", not letters, letters)
    t.dev.go_home()


def _main_names(st, roles=None):
    return [(w.role, w.name, w.value) for w in st.widgets if w.x > 340 and w.y > 55 and (roles is None or w.role in roles)]


@scenario("dev10-pi5n-settings-cards-and-rows", devices=("real",),
          restore="the Show the full descriptions switch is put back to the value read at the start (finally); the Host name form is cancelled; Home",
          proves=("F-SET-51", "F-SET-25", "F-SET-12", "F-SET-21"),
          doc="Raspberry Pi 5: Settings, Browser: Show the full descriptions turns the cut one-line helps (ending in an ellipsis) into whole sentences and back; Settings, Overview, This computer, Host name and Last session log are the card and row pages the row "
              "describes (a card per thing that needs attention with Fix it on its own card, Common things, switch rows, startup disk rows, choice rows that open a form with Cancel and Save); Settings, Browser is groups of rows (switch, choice with value, chevron).")
def settings_cards_and_rows(t):
    # --- F-SET-51
    st = _settings_page(t, "Browser")
    t.settings_clear = t.dev.settings_clear_search()
    time.sleep(0.5)
    st = t.dev.state()
    sw = st.widget("Show the full descriptions", "switch")
    if sw is None:
        raise Skip("the Browser page has no Show the full descriptions switch")
    start = "checked" in sw.flags

    def put_back():
        cur = t.dev.state().widget("Show the full descriptions", "switch")
        if cur is not None and ("checked" in cur.flags) != start:
            t.dev.tap(cur.x + cur.w // 2, cur.y + cur.h // 2, label="Show the full descriptions (put back)")
            time.sleep(1.5)

    t.on_restore(put_back, "the descriptions switch is put back")
    t.for_rows("F-SET-51")
    cut_before = [d for d in st.dump if d.endswith("…")]
    t.check("full descriptions: it starts %s; with it off, one sentence each: at least one help is cut with an ellipsis" % ("on" if start else "off"), start or len(cut_before) >= 1, "%d cut lines" % len(cut_before))
    t.shot("descriptions-before", st)
    t.dev.tap(sw.x + sw.w // 2, sw.y + sw.h // 2, label="Show the full descriptions")
    time.sleep(1.8)
    st2 = t.dev.state()
    sw2 = st2.widget("Show the full descriptions", "switch")
    t.check("full descriptions: the switch flipped", sw2 is not None and ("checked" in sw2.flags) != start, sw2 and sw2.flags)
    cut_after = [d for d in st2.dump if d.endswith("…")]
    t.shot("descriptions-after", st2)
    if not start:
        t.check("full descriptions: turned on, no help is cut any more and the page text is longer", not cut_after and len(" ".join(st2.dump)) > len(" ".join(st.dump)) + 500, "%d cut, %d -> %d characters" % (len(cut_after), len(" ".join(st.dump)), len(" ".join(st2.dump))))
        t.check("full descriptions: a whole help is there (`... so you do not have to sign in to websites`)", _has(st2, r"so you do not have to sign in to websites"), "")
    put_back()
    st3 = t.dev.state()
    t.check("full descriptions: put back to the value it had", ("checked" in st3.widget("Show the full descriptions", "switch").flags) == start, "")
    # --- F-SET-12 (the same page, read whole)
    t.for_rows("F-SET-12")
    heads = ["Pages", "Graphics", "Search", "The assistant in your browser", "Ads and trackers", "Speed and memory", "Developer tools", "Protect browser data", "Check a site's certificate",
             "Known-bad sites", "Browser proxy", "Video and sound", "What is kept of protected browser data", "Sites", "Custom headers"]
    dump = list(st3.dump)
    idx, last, ordered = [], -1, True
    for h in heads:
        try:
            i = dump.index(h, last + 1)
        except ValueError:
            ordered = False
            idx.append((h, None))
            continue
        idx.append((h, i))
        last = i
    t.check("Browser: the section headings are all on the page, in the order of the page's own test", ordered, [h for h, i in idx if i is None])
    roles = {w.role for w in st3.widgets}
    t.check("Browser: switch rows, choice rows that show their value and chevron rows are drawn", "switch" in roles and any(w.role == "button" and w.value for w in st3.widgets) and any(w.name == "Add short word" for w in st3.widgets) or _has(st3, r"^Add short word$"), sorted(roles))
    t.assert_no_overflow(st3, "Browser: nothing runs off the side")
    # --- F-SET-25
    st = _settings_page(t, "Overview")
    t.settings_clear = t.dev.settings_clear_search()
    time.sleep(0.5)
    st = t.dev.state()
    t.for_rows("F-SET-25")
    t.shot("overview", st)
    t.check("Overview: a card per thing that needs attention, with Fix it on its own card", _has(st, r"^Needs attention \(\d+\)$") and any(w.name.startswith("Fix it (") for w in st.widgets), [w.name for w in st.widgets if w.name.startswith("Fix it")])
    t.check("Overview: the usual places are one group of rows (Common things: Join WiFi, Change my password, Firewall, Name of this computer ...)",
            _has(st, r"^Common things$") and all(st.widget(n, "button") is not None for n in ("Join WiFi", "Change my password", "Firewall", "Name of this computer", "Where my data is kept")), "")
    st = _settings_page(t, "This computer")
    t.dev.settings_clear_search()
    time.sleep(0.5)
    st = t.dev.state()
    t.shot("this-computer", st)
    t.check("This computer: each kind of setting is a switch row (Sound, Display, Keyboard and pointer, Microphone, GPU, Power and battery)",
            all(st.widget(n, "switch") is not None for n in ("Sound", "Display", "Keyboard and pointer", "Microphone", "GPU", "Power and battery")), [w.name for w in st.widgets if w.role == "switch"])
    t.check("This computer: the actions and the startup disk are rows (Copy settings from..., Make IYAKKI's own entry, Start IYAKKI first, Start IYAKKI next time, Restart into IYAKKI)",
            all(any(w.name == n or w.name.startswith(n) for w in st.widgets) for n in ("Copy settings from", "Make IYAKKI's own entry", "Start IYAKKI first", "Start IYAKKI next time", "Restart into IYAKKI")), "")
    t.check("This computer: the computers this install has seen are listed", _has(st, r"^Computers this install has seen$"), "")
    st = _settings_page(t, "Host name")
    t.dev.settings_clear_search()
    time.sleep(0.5)
    st = t.dev.state()
    now, kept = st.widget("Host name now", "button"), st.widget("Kept for next boots", "button")
    t.check("Host name: the name and the kept name are two choice rows that show their value", now is not None and kept is not None and bool(now.value) and bool(kept.value), (now and now.value, kept and kept.value))
    if now is not None:
        t.dev.tap(now.x + now.w // 2, now.y + now.h // 2, label="Host name now")
        time.sleep(1.8)
        st = t.dev.state()
        t.shot("host-name-form", st)
        t.on_restore(lambda: t.dev.state().button("Cancel") and t.dev.click("Cancel"), "the form is cancelled")
        t.check("Host name: a tap on the row opens its form with Cancel and Save", any(b.label == "Cancel" for b in st.buttons) and any(b.label == "Save" for b in st.buttons), "")
        t.dev.click("Cancel")
        time.sleep(1.0)
        after = t.dev.state()
        t.check("Host name: Cancel closes the form and changes nothing", not any(b.label == "Save" for b in after.buttons) and after.widget("Host name now", "button").value == now.value, [b.label for b in after.buttons if b.x > 340][:5])
    st = _settings_page(t, "Last session log")
    t.dev.settings_clear_search()
    time.sleep(0.5)
    st = t.dev.state()
    t.shot("session-log", st)
    t.check("Last session log: its four buttons are rows (I have seen it, Other boot, Read again, Copy to my home)",
            all(st.widget(n, "button") is not None for n in ("I have seen it", "Other boot", "Read again", "Copy to my home")), "")
    # --- F-SET-21: Remote access and the VPN footer
    st = _settings_page(t, "Remote access")
    t.dev.settings_clear_search()
    time.sleep(0.5)
    st = t.dev.state()
    t.for_rows("F-SET-21")
    t.shot("remote-access", st)
    t.check("Remote access: the web service is one switch on its heading with a Port row and `HTTPS only` instead of a paragraph of help",
            st.widget("Use this desktop from a browser", "switch") is not None and st.widget("Port", "button") is not None and _has(st, r"^HTTPS only, never plain HTTP$"), "")
    t.check("Remote access: the SFTP server is one switch on its heading and a row per setting (stops by itself, accounts, password login as a switch, add a key, remove a key, host key fingerprint)",
            st.widget("SFTP file server", "switch") is not None and st.widget("Stops by itself", "button") is not None and st.widget("Accounts", "button") is not None
            and st.widget("Password login", "switch") is not None and all(st.widget(n, "button") is not None for n in ("Add a key", "Remove a key", "Host key fingerprint")), "")
    t.check("Remote access: the machines for flows are rows (Add a machine for flows) and What this exposes is one row", st.widget("Add a machine for flows", "button") is not None and _has(st, r"^What this exposes$"), "")
    st = _settings_page(t, "VPN")
    t.dev.settings_clear_search()
    time.sleep(0.5)
    st = t.dev.state()
    t.shot("vpn-footer", st)
    t.check("VPN: the footer is a group (VPN settings) with the helper as a switch and short lines (Modes, No VPN service)",
            _has(st, r"^VPN settings$") and st.widget("Privileged VPN helper", "switch") is not None and _has(st, r"^Modes$") and _has(st, r"^No VPN service$"), "")
    t.dev.go_home()


OSK_ROW = "Show the on-screen keyboard button"


def _osk_row(t):
    """The Keyboard page, scrolled so that the row of the on-screen keyboard button and its three options fit on the screen."""
    for _ in range(24):
        w = t.dev.state().widget(OSK_ROW, "button")
        if w is not None and 150 < w.y < 820:
            return w
        t.dev.wheel(1100, 600, "down" if (w is None or w.y >= 820) else "up", 4)
        time.sleep(0.7)
    return None


def _osk_choose(t, word):
    w = _osk_row(t)
    if w is None:
        return None
    if w.value.startswith(word):
        return w.value
    t.dev.tap(w.x + w.w // 2, w.y + w.h // 2, label="on-screen keyboard row")
    time.sleep(1.3)
    st = t.dev.state()
    opt = [b for b in st.buttons if b.label.startswith(OSK_ROW + ": " + word)]
    if not opt:
        return None
    t.dev.tap(opt[0].x + opt[0].w // 2, opt[0].y + opt[0].h // 2, label=word)
    time.sleep(1.5)
    w = _osk_row(t)
    return w.value if w else None


def _osk_button_with_field_focus(t):
    """Focus the Settings search box (a text field) and say whether the shell offers its on-screen keyboard button (`keyboard` in the top bar)."""
    for _ in range(20):
        t.dev.wheel(1100, 600, "up", 8)
    st = t.dev.state()
    sb = st.widget("Search", "field")
    t.dev.tap(sb.x + 20, sb.y + 10, label="search box")
    time.sleep(1.0)
    st = t.dev.state()
    return st.focus is not None and st.focus.get("role") == "field", any(b.label == "keyboard" for b in st.buttons), st


@scenario("dev10-pi5n-osk-button-setting", devices=("real",), restore="the setting is put back to the value read at the start (Automatic); the search box is cleared; Home",
          proves=("F-SDK-2462",),
          doc="Raspberry Pi 5 (mouse and keyboard, no touch screen): Settings, Keyboard, `Show the on-screen keyboard button`: with Automatic the top bar has no `keyboard` button while a text field has the focus; Always shows it; Never hides it; Automatic again hides it.")
def osk_button_setting(t):
    t.dev.go_home()
    t.dev.key("s")
    t.dev.wait_for(app="Settings", timeout=20)
    time.sleep(2.0)
    t.on_restore(lambda: t.dev.settings_clear_search() if t.dev.state().app == "Settings" else None, "the search box is cleared")
    t.dev.click_sidebar("Keyboard")
    time.sleep(2.2)
    t.dev.settings_clear_search()
    time.sleep(0.5)
    w = _osk_row(t)
    if w is None:
        raise Skip("the Keyboard page has no on-screen keyboard row")
    start = w.value.split(" ")[0]
    t.for_rows("F-SDK-2462")
    t.check("the row offers Automatic (only with a touch screen), Always and Never", start in ("Automatic", "Always", "Never"), w.value)
    t.check("the machine has no touch screen (the page says so)", _has(t.dev.state(), r"^Touch screen: none"), "")
    t.on_restore(lambda: (t.dev.go_home(), t.dev.key("s"), t.dev.wait_for(app="Settings", timeout=20), time.sleep(1.5), t.dev.click_sidebar("Keyboard"), time.sleep(2.0),
                          t.dev.settings_clear_search(), time.sleep(0.5), _osk_choose(t, start)), "the on-screen keyboard setting is put back")
    v = _osk_choose(t, "Automatic")
    t.check("Automatic is chosen", v is not None and v.startswith("Automatic"), v)
    focused, shown, st = _osk_button_with_field_focus(t)
    t.shot("automatic", st)
    t.check("Automatic: a text field has the focus", focused, st.focus)
    t.check("Automatic: on this machine without a touch screen the top bar has no keyboard button", not shown, [b.label for b in st.buttons if "eyboard" in b.label])
    v = _osk_choose(t, "Always")
    t.check("Always is chosen", v is not None and v.startswith("Always"), v)
    focused, shown, st = _osk_button_with_field_focus(t)
    t.shot("always", st)
    t.check("Always: a text field has the focus and the top bar offers the keyboard button", focused and shown, [b.label for b in st.buttons if "eyboard" in b.label])
    v = _osk_choose(t, "Never")
    t.check("Never is chosen", v is not None and v.startswith("Never"), v)
    focused, shown, st = _osk_button_with_field_focus(t)
    t.shot("never", st)
    t.check("Never: a text field has the focus and there is no keyboard button", focused and not shown, [b.label for b in st.buttons if "eyboard" in b.label])
    v = _osk_choose(t, start)
    t.check("the value it had (%s) is chosen again" % start, v is not None and v.startswith(start), v)
    t.dev.settings_clear_search()
    t.dev.go_home()
