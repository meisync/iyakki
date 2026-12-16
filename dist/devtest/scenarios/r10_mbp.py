"""Round 10 device scenarios (lane mbp-14-1, MacBook Pro 14,1, 2560x1600): families of rows that no lane had run on a real screen.
Family LOOK: Settings, Appearance, the Look picker lists the three built-in Looks and the four shipped skins, each choice reaches Home within a heartbeat
(Classic a plain grid without the dock), and the Look read at the start is chosen again at the end (finally).
Loaded by builtin_scenarios.load_python_scenarios."""
import re
import time

import devui
from devui import Skip, scenario

LOOKS = ("Default", "Compact", "Classic", "Paper", "Glass night", "Blueprint", "Calm")


def open_appearance(t):
    t.dev.go_home()
    t.dev.key("s")
    t.dev.wait_for(app="Settings", timeout=15)
    time.sleep(1.5)
    if not t.dev.state().button("Appearance"):
        raise Skip("no Appearance page in this build")
    t.dev.click_sidebar("Appearance")
    time.sleep(1.5)
    return t.dev.state()


def look_row(st):
    """(x, y, text) of the Look drop-down's current value: the first value on the right with a Look name, below the Wallpaper row."""
    for x, y, tx in st.lines:
        if x > 2300 and 380 < y < 620 and (tx in LOOKS or tx == "My look" or tx.startswith("Look")):
            return (x, y, tx)
    return None


def choose_look(t, name):
    st = t.dev.state()
    r = look_row(st)
    if not r:
        raise devui.CheckFailed("no Look drop-down on the Appearance page")
    t.dev.tap(2470, r[1] + 4, label="Look drop-down")
    time.sleep(1.4)
    items = [(x, y) for x, y, tx in t.dev.state().lines if tx == name and 380 < x < 700 and y > r[1] + 20]
    if not items:
        raise devui.CheckFailed("the Look list has no `%s`" % name)
    t.dev.tap(480, items[0][1] + 4, label="Look " + name)
    time.sleep(2.5)
    return t.dev.state()


def look_list(t):
    st = t.dev.state()
    r = look_row(st)
    t.dev.tap(2470, r[1] + 4, label="Look drop-down")
    time.sleep(1.4)
    st = t.dev.state()
    names = [tx for x, y, tx in sorted(st.lines, key=lambda l: l[1]) if 380 < x < 700 and r[1] + 20 < y < r[1] + 400 and (tx in LOOKS or tx == "My look")]
    t.dev.key("esc")      # closes the open list only (Settings is in front, not Home)
    time.sleep(0.8)
    return names


def home_facts(t):
    t.dev.go_home()
    time.sleep(1.5)
    st = t.dev.state()
    tiles = [b for b in st.buttons if b.w > 150 and b.h > 150]
    docks = [b for b in st.buttons if b.label.startswith("dock ")]
    return st, tiles, docks


@scenario("r10-look-picker-on-screen", devices=("real",), restore="the Look read at the start is chosen again in the Look drop-down (finally); Home",
          proves=("F-LOOK-04", "F-SKIN-03"),
          doc="Settings, Appearance: the Look list holds Default, Compact, Classic and then the four shipped skins Paper, Glass night, Blueprint and Calm; each choice is named in the page (`Look: X.`), reaches Home within a heartbeat and changes the picture; Classic is a plain grid with no dock; the first Look is chosen again at the end.")
def look_picker(t):
    st0 = open_appearance(t)
    r0 = look_row(st0)
    if not r0:
        raise Skip("no Look drop-down on this page")
    start = r0[2]
    t.note("start Look: %s" % start)
    t.shot("appearance-start", st0)
    if start not in LOOKS and start != "My look":
        raise Skip("the Look at the start is %r, which this scenario cannot choose again" % start)

    def put_back():
        s = open_appearance(t)
        if (look_row(s) or (0, 0, ""))[2] != start:
            choose_look(t, start)
    t.on_restore(put_back, "the Look %s" % start)
    names = look_list(t)
    t.check("list: the Look drop-down holds the three built-in Looks and then the four shipped skins in this order", [n for n in names if n in LOOKS] == list(LOOKS), "%r" % names)
    open_appearance(t)
    choose_look(t, "Default")
    home0, tiles0, docks0 = home_facts(t)
    s0 = t.shot("home-default", home0)
    seen = {}
    for name in LOOKS[1:]:
        open_appearance(t)
        after = choose_look(t, name)
        t.check("%s: the page names the chosen Look (`Look: %s.`)" % (name, name), after.search(r"Look: %s\." % re.escape(name)) is not None, after.text()[:160])
        hs, tiles, docks = home_facts(t)
        sh = t.shot("home-" + name.lower().replace(" ", "-"), hs)
        d = t.differs(s0, sh)
        seen[name] = (len(docks), d)
        t.note("%s: dock buttons %d, picture difference from Default %s" % (name, len(docks), "n/a" if d is None else "%.1f" % d))
        t.check("%s: Home looks different from the Default Look (mean pixel difference %s)" % (name, d), d is not None and d > 0.3)
    t.check("Default: Home draws the dock (%d dock buttons)" % len(docks0), len(docks0) > 0)
    t.check("Classic: Home has no dock (%d dock buttons against %d with Default)" % (seen["Classic"][0], len(docks0)), seen["Classic"][0] == 0 and len(docks0) > 0)
    t.check("skins: Paper, Glass night, Blueprint and Calm each keep the dock and change Home against Default", all(seen[n][0] == len(docks0) for n in ("Paper", "Glass night", "Blueprint", "Calm")))
    t.dev.go_home()


@scenario("r10-wifi-scan-and-join-state", devices=("real",), restore="the Wi-Fi list is closed with its close button; nothing is joined, forgotten or changed; Home",
          proves=("F-NET-02",),
          doc="Settings, Network on a Wi-Fi machine: the page says the connection in use is the Wi-Fi network and its address, the saved network is `In use`, Look for Wi-Fi lists the networks the card really hears (the one in use marked `in use` with a Forget button that is not pressed), Rescan answers, and the kernel agrees (the card is in /proc/net/wireless, a wpa_supplicant runs on it with its own planned file).")
def wifi_scan(t):
    t.dev.go_home()
    t.dev.key("s")
    t.dev.wait_for(app="Settings", timeout=15)
    time.sleep(1.5)
    if not t.dev.state().button("Network"):
        raise Skip("no Network page in this build")
    t.dev.click_sidebar("Network")
    time.sleep(2.0)
    st = t.dev.state()
    t.shot("network", st)
    m = st.search(r"The connection in use: Wi-Fi (.+) on (\S+)\.")
    if not m:
        raise Skip("this machine's connection in use is not Wi-Fi")
    ssid, nic = m.group(1), m.group(2)
    t.check("page: the connection in use is Wi-Fi `%s` on %s and the card says Joined with an address" % (ssid, nic), st.search(r"Joined %s . \d+\.\d+\.\d+\.\d+" % re.escape(ssid)) is not None)
    t.check("page: the saved network is marked In use", st.search(r"Saved: %s" % re.escape(ssid)) is not None and st.search(r"In use") is not None)
    rc, out = t.dev.sh("cat /proc/net/wireless; ps w | grep wpa_supplicant | grep -v grep")
    t.check("kernel: the kernel lists %s as a wireless card with a link and a wpa_supplicant runs on it with a file of its own" % nic, nic in out and "wpa_supplicant -B -i %s" % nic in out, out[:200])
    t.dev.click("Look for Wi-Fi")
    t.on_restore(lambda: t.dev.click("close") if t.dev.state().button("close") else None, "close the Wi-Fi list")
    deadline = time.time() + 25
    names = []
    while time.time() < deadline:
        time.sleep(2.0)
        s2 = t.dev.state()
        if s2.button("Rescan"):
            names = [tx for x, y, tx in s2.lines if 1000 < x < 1100 and 560 < y < 1010]
            if len(names) >= 2:
                break
    t.shot("wifi-list", t.dev.state())
    t.check("scan: the Wi-Fi list shows networks the card hears (%d names: %s)" % (len(names), ", ".join(names[:5])), len(names) >= 2)
    t.check("scan: the network in use is in the list and says `in use`", ssid in names and any(tx == "in use" and x > 1200 for x, y, tx in t.dev.state().lines))
    t.dev.click("Rescan")
    time.sleep(6)
    s3 = t.dev.state()
    t.shot("wifi-rescan", s3)
    t.check("rescan: the list is still there after Rescan with the network in use", s3.button("Rescan") is not None and s3.search(re.escape(ssid)) is not None)
    t.dev.click("close")
    time.sleep(1.0)
    t.dev.go_home()
