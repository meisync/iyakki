"""Device UI scenarios for the Settings written on the UI SDK (F-SDK-461, F-SDK-524, F-SDK-560 and the area crates). They run on a real device and
in a QEMU guest (docs/development/DEVICE-UI-TESTS.md). Loaded by builtin_scenarios.load_python_scenarios (a scenarios/*.py module).

The choice "SETTINGS version (experimental)" (Settings, Appearance, key U) is the person's own and is put back at the end whatever the checks said:
the scenario reads the screen first, registers the restore BEFORE it changes the choice, and the restore goes through the classic Settings page
(the SDK host's `Host name` page is the one page only the classic Settings has, docs/development/SETTINGS-CLASSIC-ONLY-PAGES.md; it shows the button `Open this page`),
because the SDK host itself has no such key. Since 2026-12-03 (F-SDK-7503) the SDK Settings is the default screen: a person who has not chosen sees it at once.

Safety (the guard in devui.py): no power, sign-out, lock or approval is touched; text goes only into the host's search box; the one setting that is
changed besides the choice is the 12/24-hour clock face of the person (Time page), which is read first and tapped back.
"""
import re
import time

import devui
from devui import Skip, scenario

# the first page of each of the 16 areas of the registry, by the title its panel (or classic line) shows; found through the search box, because the
# tree of the host stops scrolling after its 31st row (KI-1057) and the areas below `Models` cannot be reached by the wheel
AREAS = [("account", "Account"), ("data", "Backup and restore"), ("people", "Cloud mode"), ("system", "Time"), ("models", "Models"), ("voice", "Voice"),
         ("agents", "Agents"), ("browser", "Browser"), ("network", "Network"), ("netservices", "SSH tunnels"), ("firewall-shares", "Firewall"),
         ("screen", "Display"), ("look", "Appearance"), ("sound-keys", "Sound"), ("developer", "Developer mode"), ("cluster", "Clusters")]
# a page id shown as its raw name (the fault of KI-1055): run together words with a capital first letter
RAW_IDS = {"Aihw", "Cloudroles", "Modelopts", "Sessionlog", "Modelhost", "Modelrouter", "Ragorder", "Hostaccess", "Appaccess", "Appevents", "Systemsounds",
           "Voicewake", "Geminivoice", "Homelayout", "Internetshare", "Secretproviders", "Enchome", "Vaultstate", "Sshtunnels", "Devcluster", "Gitkeys", "Usbc"}
# a line that reports a failed page (not an ordinary sentence that happens to say "cannot")
ERROR_LINE = re.compile(r"^(error\b|failed\b|could not\b)|panicked|\bos error \d+|not implemented|\bunwrap\b", re.I)
TOP_BAR = 44  # the top bar's buttons end at y 34; a page heading must start below this
# the nine headings of the left list (registry.rs GROUPS, the UX pass of 2026-12-03); the old area ids ("Account", "Data", "People", "System") are gone
GROUPS = ("Start", "Account and people", "This computer and storage", "Look and screen", "Sound and devices", "Network and sharing", "Models and agents", "Apps and voice", "Developer")
# the page that only the classic Settings has, and the words the SDK host shows for it
CLASSIC_PAGE = "Host name"
CLASSIC_LINE = "is not in this version yet"
CLASSIC_BUTTON = "Open this page"


# ---- reading the screen ------------------------------------------------------------------------------------------------------

def side_button(st, label):
    r = [b for b in st.buttons if b.x < 340 and b.y > 40 and b.label == label]
    return r[0] if r else None


def is_sdk_host(st):
    """The SDK host: the search box and the area list on the left, no page name in the state."""
    return st.app.lower() == "settings" and st.page == "" and side_button(st, "Search") is not None


def pane_lines(st):
    return [(x, y, txt) for x, y, txt in st.lines if x >= 340 and y > TOP_BAR]


def sdk_choice(st):
    """The value of the row `SETTINGS version (experimental)` on the classic Appearance page: True when it says the SDK version."""
    row = st.line(r"^SETTINGS version \(experimental\)$")
    if not row:
        return None
    vals = [t for x, y, t in st.lines if abs(y - row[1]) <= 4 and t in ("the SDK version", "the usual screen")]
    return None if not vals else vals[0] == "the SDK version"


def dismiss_card(t):
    """QEMU only: the scratch guest shows the time-zone card over the lower right; `Not now` closes it for this session."""
    if t.dev.kind != "qemu":
        return
    try:
        st = t.dev.state()
        if st.button("Not now"):
            t.dev.click("Not now")
            time.sleep(0.5)
    except (devui.DevError, devui.Refused):
        pass


def open_settings_from_home(t):
    t.dev.go_home()
    t.dev.key("s")
    st = t.dev.wait_for(app="Settings", timeout=15)
    time.sleep(1.5)
    return t.dev.state()


def search(t, query):
    """Type into the host's search box (it raises no focus the state can see, so the text goes through the plain call; only while Settings is in front)."""
    st = t.dev.state()
    if st.app.lower() != "settings":
        raise devui.Refused("search text only goes into the Settings search box")
    clear = side_button(st, "Clear")
    if clear:
        t.dev.tap(*clear.centre, label="Clear")
        time.sleep(0.4)
        st = t.dev.state()
    box = side_button(st, "Search")
    if not box:
        raise Skip("the SDK Settings host is not in front")
    t.dev.tap(*box.centre, label="Search")
    t.dev.run(["input", "text", query], retries=0)
    time.sleep(1.0)
    return t.dev.state()


def clear_search(t):
    st = t.dev.state()
    clear = side_button(st, "Clear")
    if clear:
        t.dev.tap(*clear.centre, label="Clear")
        time.sleep(0.4)


def open_result(t, title):
    """Search for TITLE and press the result row of that title; returns the state of the page, or None when there is no such row."""
    st = search(t, title)
    rows = [b for b in st.buttons if b.x < 340 and b.y > 78 and b.label == title]
    if not rows:
        return None
    t.dev.tap(*rows[0].centre, label=title)
    time.sleep(1.6)
    return t.dev.state()


# ---- the choice ---------------------------------------------------------------------------------------------------------------

def classic_appearance(t):
    """Open the classic Settings on its Appearance page (from the SDK host through its classic-only `Host name` page, from the classic one directly)."""
    st = t.dev.state()
    if st.app.lower() != "settings":
        st = open_settings_from_home(t)
    if is_sdk_host(st):
        st = open_result(t, CLASSIC_PAGE)
        if st is None or not st.button(CLASSIC_BUTTON):
            raise RuntimeError("the host has no classic-only page (%s) to leave through" % CLASSIC_PAGE)
        t.dev.click(CLASSIC_BUTTON)
        time.sleep(2.0)
    st = t.dev.wait_for(app="Settings", timeout=12)
    if st.page.lower() != "appearance":
        b = st.button("Appearance")
        if not b or b.x > 320:
            t.dev.key("/"); t.dev.key("ctrl+a"); t.dev.key("Delete"); t.dev.text("Appearance")
        t.dev.click_sidebar("Appearance")
    return t.dev.wait_for(app="Settings", page="Appearance", timeout=12)


def set_sdk_choice(t, want):
    """Make the choice `want` (True: the SDK Settings) through the classic Appearance page and key U; returns the value read afterwards."""
    st = classic_appearance(t)
    now = sdk_choice(st)
    if now is None:
        raise Skip("the Appearance page has no `SETTINGS version` row in this build")
    if now != want:
        t.dev.key("U")
        end = time.time() + 8
        while time.time() < end:
            now = sdk_choice(t.dev.state())
            if now == want:
                break
            time.sleep(0.6)
    t.dev.go_home()
    return now


def start_sdk(t):
    """Leave the screen with the SDK Settings host open; returns its state. Registers the restore when it had to switch the choice on."""
    st = open_settings_from_home(t)
    if is_sdk_host(st):
        t.note("the SDK Settings choice was already on: left as it is")
        dismiss_card(t)
        return t.dev.state()
    if st.page == "":
        raise Skip("Settings opened in a form this scenario does not know (no page name, no search box)")
    # the classic Settings is open: read the choice, register the way back, switch it on
    classic_appearance(t)
    st = t.dev.state()
    original = sdk_choice(st)
    if original is None:
        raise Skip("the Appearance page has no `SETTINGS version` row in this build")
    if original:
        t.dev.go_home()
        st = open_settings_from_home(t)
        raise Skip("the choice says SDK but the classic Settings opened (the choice is not applied yet)")
    t.note("original choice: the usual screen (put back at the end)")
    t.on_restore(lambda: _restore_off(t), "SETTINGS version: the usual screen")
    if set_sdk_choice(t, True) is not True:
        raise devui.CheckFailed("key U did not switch the SDK Settings on")
    st = open_settings_from_home(t)
    if not is_sdk_host(st):
        raise devui.CheckFailed("the SDK choice is on but the host did not open (page %r)" % st.page)
    dismiss_card(t)
    return t.dev.state()


def _restore_off(t):
    t.dev.go_home()
    if set_sdk_choice(t, False) is not False:
        raise RuntimeError("the SETTINGS version choice is not the usual screen again")


# ---- scenarios ----------------------------------------------------------------------------------------------------------------

@scenario("settings-sdk-open", devices=("real", "qemu"), restore="the SETTINGS version choice read at the start is put back through the classic Appearance page and key U (finally)",
          doc="Settings written on the UI SDK: the areas tree with proper page names, search finds firewall and time, the first page of every area opens with its heading below the top bar and no error line.")
def settings_sdk_open(t):
    st = start_sdk(t)
    s = t.shot("host", st)
    t.assert_not_blank(s)
    heads = [x for x in GROUPS if st.line(r"^%s$" % x)]
    t.check("the tree lists its groups (at least four of the nine headings are on the first screen)", len(heads) >= 4, ", ".join(heads))
    leaves = [txt for x, y, txt in st.lines if 55 <= x <= 70 and y > 80]
    t.check("the tree has page rows", len(leaves) >= 10, "%d rows on the first screen" % len(leaves))
    raw = sorted(set(leaves) & RAW_IDS)
    t.check("no page is listed under a raw page id (KI-1055)", not raw, ", ".join(raw) or "all %d names are titles" % len(leaves))
    for want in ("Time", "This computer", "Last session log", "Backup and restore"):
        t.check("the tree shows the page %r" % want, want in leaves, "")
    t.check("the count line is there (`N of N`)", st.line(r"^\d+ of \d+") is not None, str(st.line(r"^\d+ of \d+")))
    t.assert_no_overflow(st)

    # search: firewall and time
    for q, title in (("firewall", "Firewall"), ("time", "Time")):
        st = search(t, q)
        t.shot("search-" + q, st)
        rows = [b.label for b in st.buttons if b.x < 340 and b.y > 78]
        t.check("search %r finds the page %r" % (q, title), title in rows, "rows: %s" % ", ".join(rows[:8]))
    clear_search(t)

    # the first page of every area
    panels, classics, missing, opened = 0, [], [], []
    for area, title in AREAS:
        st = open_result(t, title)
        if st is None:
            missing.append(area)
            t.skipped_check("area %s: first page %r opens" % (area, title), "no result row of that title (the account may not see it)")
            continue
        s = t.shot("area-" + area, st)
        pane = pane_lines(st)
        if any(CLASSIC_LINE in txt for _, _, txt in pane):
            classics.append(area)
            t.check("area %s: %r is a classic page with its button" % (area, title), st.button(CLASSIC_BUTTON) is not None, "")
            continue
        panels += 1
        opened.append(area)
        head = [(x, y) for x, y, txt in pane if txt == title and y < 120]
        t.check("area %s: %r opens, its heading is below the top bar" % (area, title), bool(head) and head[0][1] >= TOP_BAR, "heading at %s" % (head[:1],))
        errs = [txt for _, _, txt in pane if ERROR_LINE.search(txt)]
        t.check("area %s: %r shows no error line" % (area, title), not errs, "; ".join(e[:80] for e in errs[:2]))
        t.assert_not_blank(s, "area %s: page not blank" % area)
    t.note("areas that opened a panel: %d (%s); classic pages: %s; not found: %s" % (panels, ", ".join(opened), ", ".join(classics) or "none", ", ".join(missing) or "none"))
    t.check("at least 13 areas open a panel as their first page", panels >= 13, "%d of %d areas" % (panels, len(AREAS)))


@scenario("settings-sdk-touch-write", devices=("real", "qemu"), restore="the 12/24-hour clock face read at the start is tapped back; the SETTINGS version choice is put back (finally)",
          doc="SDK Settings, Time: a touch tap on 12/24 hour changes the clock face, a second tap at the SAME place changes it back (KI-1056: the button must not move).")
def settings_sdk_touch_write(t):
    start_sdk(t)
    st = open_result(t, "Time")
    if st is None:
        raise Skip("no Time page in this build or for this account")

    def face(s):
        row = s.line(r"^Your clock$")
        if not row:
            return None
        below = [txt for x, y, txt in s.lines if x == row[0] and row[1] < y <= row[1] + 30]
        return below[0] if below else None

    def bar_clock(s):
        for x, y, txt in s.lines:
            if y < 40 and re.match(r"^\d{1,2}:\d\d( ?[AP]M)?$", txt):
                return txt
        return None

    btn = st.button("12/24 hour")
    if not btn:
        raise Skip("the Time page has no `12/24 hour` button")
    original = face(st)
    t.check("the clock face is read (12-hour or 24-hour)", original in ("12-hour", "24-hour"), repr(original))
    base = t.shot("time-before", st)
    x, y = btn.centre
    t.note("button at (%d, %d), face %s, top bar %s" % (x, y, original, bar_clock(st)))

    def put_back():
        s = t.dev.state()
        if s.app.lower() != "settings" or not s.button("12/24 hour"):
            r = open_result(t, "Time")
            s = r if r is not None else s
        if face(s) != original:
            b = s.button("12/24 hour")
            t.dev.tap(*b.centre, label="12/24 hour")
            time.sleep(1.5)
        if face(t.dev.state()) != original:
            raise RuntimeError("the clock face is not %s again" % original)
    t.on_restore(put_back, "clock face " + str(original))

    t.dev.tap(x, y, label="12/24 hour")
    time.sleep(1.8)
    st1 = t.dev.state()
    b1 = st1.button("12/24 hour")
    t.shot("time-after-first-tap", st1)
    t.check("the first tap changed the clock face", face(st1) is not None and face(st1) != original, "%s -> %s" % (original, face(st1)))
    t.check("the top bar clock changed its form with it", bar_clock(st1) != bar_clock(st), "%s -> %s" % (bar_clock(st), bar_clock(st1)))
    t.check("the button did not move after the change (KI-1056)", b1 is not None and abs(b1.y - btn.y) <= 2 and abs(b1.x - btn.x) <= 2,
            "before (%d, %d), after %s" % (btn.x, btn.y, (b1.x, b1.y) if b1 else None))

    t.dev.tap(x, y, label="12/24 hour")  # the SAME place
    time.sleep(1.8)
    st2 = t.dev.state()
    s2 = t.shot("time-after-second-tap", st2)
    t.check("the second tap at the same place changed it back", face(st2) == original, "%s -> %s" % (face(st1), face(st2)))
    t.check("the top bar clock is back in its first form", bar_clock(st2) == bar_clock(st), "%s" % bar_clock(st2))
    if devui.HAVE_PIL:
        d = t.differs(base, s2)
        t.check("the page looks as it did before the two taps", d is not None and d < 3.0, "difference %.2f" % (d or 0))


@scenario("settings-sdk-search-deeplink", devices=("real", "qemu"), restore="the SETTINGS version choice read at the start is put back (finally); nothing else is changed",
          doc="SDK Settings: search 'wifi' finds Network, the one classic-only page says so with its button, a result opens a panel (VPN), the deep links of the shell (F7 clock, the DEV badge) open Time and Developer mode.")
def settings_sdk_search_deeplink(t):
    start_sdk(t)
    # search: 'wifi' finds the Network page (it has its panel since the network area was ported), and the page that only the classic Settings has is found by
    # its name and says so when it is opened (no "classic" tag is drawn in the result rows any more: the words are on the page)
    st = search(t, "wifi")
    t.shot("search-wifi", st)
    rows = [b.label for b in st.buttons if b.x < 340 and b.y > 78]
    t.check("search 'wifi' finds the Network page", "Network" in rows, "rows: %s" % (", ".join(rows[:8]) or "none"))
    st = open_result(t, CLASSIC_PAGE)
    if st is None:
        t.skipped_check("the classic-only page %r opens with its button" % CLASSIC_PAGE, "no result row of that title (not in this build)")
    else:
        t.shot("classic-only-page", st)
        t.check("the classic-only page says it is not in this version and has the button %r" % CLASSIC_BUTTON, any(CLASSIC_LINE in txt for _, _, txt in pane_lines(st)) and st.button(CLASSIC_BUTTON) is not None, "")
    # a result opens its panel: VPN (the panel of the deep link tab:vpn)
    st = open_result(t, "VPN")
    if st is None:
        t.skipped_check("the VPN result opens the VPN panel", "no VPN row (administrators only, or not in this build)")
    else:
        t.shot("vpn", st)
        pane = pane_lines(st)
        head = [(x, y) for x, y, txt in pane if txt == "VPN" and y < 120]
        t.check("the VPN result opens the VPN panel, heading below the top bar", bool(head) and head[0][1] >= TOP_BAR and not any(CLASSIC_LINE in tx for _, _, tx in pane), str(head[:1]))
    t.skipped_check("deep link tab:vpn itself", "`dev input` cannot send an item to an app; the shell's own deep links below are the ones a person can trigger")
    # the shell's deep links while Settings is open: F7 (the clock) -> Time, the DEV badge -> Developer mode
    t.dev.key("F7")
    time.sleep(2.0)
    st = t.dev.state()
    t.shot("deeplink-f7", st)
    pane = pane_lines(st)
    t.check("F7 (deep link tab:time) opens the Time panel", is_sdk_host(st) and any(txt == "Time" and y < 120 for _, y, txt in pane) and st.button("12/24 hour") is not None, "app %s" % st.app)
    badge = st.button("developer mode on")
    if not badge:
        t.skipped_check("the DEV badge (deep link tab:developer) opens Developer mode", "this device has no DEV badge (developer mode is off)")
    else:
        t.dev.tap(*badge.centre, label="developer mode on")
        time.sleep(2.0)
        st = t.dev.state()
        t.shot("deeplink-dev-badge", st)
        pane = pane_lines(st)
        t.check("the DEV badge (deep link tab:developer) opens Developer mode", is_sdk_host(st) and any(txt == "Developer mode" and y < 120 for _, y, txt in pane), "app %s" % st.app)
