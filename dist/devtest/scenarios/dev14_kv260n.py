"""Scenarios of lane dev14 (2026-12-16, AMD Kria KV260 `kv260n`, aarch64, image 0.1.0-beta.1 kv260-aarch64 built 2026-12-15, 1920x1080 over DisplayPort, Ethernet only, no touch).

Read only: pages are opened and read whole (`dev state` text dump), nothing is saved or changed. Run:

    python3 dist/devtest/run.py --device kv260n --client PATH_TO_CLIENT_WITH_HOME --scenarios dev14-kv260n-board-facts,... --out DIR
"""
import re
import time

import devui
from devui import Skip, scenario


def _page(t, label):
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


@scenario("dev14-kv260n-board-facts", devices=("real",), restore="the Settings search box is cleared; Home; nothing is changed (read only)",
          proves=("F-KV260-04", "F-BOOT-36"),
          doc="KV260: what `dev info` says about the board (variant, zynqmp-dpsub on DP-1, eth0 with an address, one SD disk, no Wi-Fi, no touch) agrees with the screen: 1920x1080 on DisplayPort "
              "(the screenshot is that size), Settings Network (Ethernet eth0, cable, 1000 Mb/s, address, no Wi-Fi adapter), Displays (DP-1 at 1920x1080), Sound (a DisplayPort card with its boost row), "
              "Startup (no Wi-Fi row on a board without a Wi-Fi adapter), Store Hardware (unknown model line, no graphics card with a render node, no missing firmware).")
def board_facts(t):
    info = t.dev.run(["info"])
    t.for_rows("F-KV260-04")
    t.check("info: the image variant is kv260-aarch64", "variant kv260-aarch64" in info, [l for l in info.splitlines() if "image" in l][:1])
    t.check("info: the display driver is zynqmp-dpsub with the output card0-DP-1", re.search(r"gpu\s+card0 driver zynqmp-dpsub .*card0-DP-1", info) is not None, [l for l in info.splitlines() if l.strip().startswith("gpu")][:1])
    t.check("info: eth0 has a private address", re.search(r"eth0\s+192\.168\.\d+\.\d+", info) is not None, [l for l in info.splitlines() if "eth0" in l][:1])
    t.check("info: the data disk is the SD card (mmcblk1)", re.search(r"disk\s+mmcblk1", info) is not None, "")
    t.check("info: the sound card is the DisplayPort one (zynqmp_dpsub)", "zynqmp_dpsub" in info, [l for l in info.splitlines() if l.strip().startswith("sound")][:1])
    t.check("info: no Wi-Fi interface is listed (the board has none)", not re.search(r"\bwlan\d", info), "")
    st = t.dev.state()
    t.check("the shell draws at 1920x1080 (KI-7963 asked: 640x480 was drawn while 1920x1080 was shown)", (st.width, st.height) == (1920, 1080), (st.width, st.height))
    shot = t.shot("home", st)
    try:
        w, h = shot.size()
        t.check("the screenshot of the DisplayPort output is 1920x1080 too", (w, h) == (1920, 1080), (w, h))
    except Exception as e:  # noqa: BLE001 - Pillow may be missing: say so
        t.skipped_check("the screenshot size", "no picture library: %s" % e)
    t.assert_not_blank(shot)
    # --- Network
    st = _page(t, "Network")
    t.shot("network", st)
    t.check("Network: Ethernet eth0 is a card with a switch (on)", st.widget("Ethernet eth0", "switch") is not None or _has(st, r"^Ethernet eth0"), "")
    t.check("Network: the state is in words: Cable connected, 1000 Mb/s and the address", _has(st, r"Cable connected . 1000 Mb/s . 192\.168\.\d+\.\d+"), [d for d in st.dump if "Cable" in d][:1])
    t.check("Network: no Wi-Fi adapter card (a board without Wi-Fi shows none)", not _has(st, r"(?i)^Wi-?Fi wlan\d") and not _has(st, r"Look for Wi-?Fi"), "")
    t.assert_no_overflow(st, "Network: nothing runs off the side")
    # --- Displays
    st = _page(t, "Displays")
    t.shot("displays", st)
    t.check("Displays: one group for the one monitor, Display 1: DP-1", _has(st, r"^Display 1: DP-1"), [d for d in st.dump if d.startswith("Display")][:2])
    t.check("Displays: its size is 1920x1080 (KI-7963)", _has(st, r"^1920x1080$"), "")
    t.assert_no_overflow(st, "Displays: nothing runs off the side")
    # --- Sound
    st = _page(t, "Sound")
    t.shot("sound", st)
    t.check("Sound: the DisplayPort card has its own boost row (a sound output is found, KI-7962)", _has(st, r"^Boost: DisplayPort$"), "")
    t.check("Sound: the volume row shows 70 % or another value with minus and plus", _has(st, r"^\d+ %$") and any(b.label.startswith("Decrease IYAKKI volume") for b in st.buttons), "")
    if _has(st, r"(?i)^no sound output"):
        t.note("Sound: the page still says `no sound output: connect a monitor with speakers over HDMI/DP ...` while the card list has the DisplayPort card (KI-7962, seen again 2026-12-16)")
    t.assert_no_overflow(st, "Sound: nothing runs off the side")
    # --- Startup (F-BOOT-36: the Wi-Fi row exists only while a cable has the default route and an adapter is not up)
    st = _page(t, "Startup")
    t.shot("startup", st)
    t.for_rows("F-BOOT-36")
    t.check("Startup: the page opened and lists the services", _has(st, r"(?i)^Network") or _has(st, r"(?i)Firewall"), [d for d in st.dump[:40] if d][-6:])
    wifi = [i for i, d in enumerate(st.dump) if d.strip() == "Wi-Fi"]
    near = " ".join(st.dump[wifi[0]:wifi[0] + 4]) if wifi else ""
    t.check("Startup: with no Wi-Fi adapter the Wi-Fi row says `not on this machine` and never `starting in the background`", (not wifi or "not on this machine" in near) and not _has(st, r"starting in the background"), near)
    t.assert_no_overflow(st, "Startup: nothing runs off the side")
    # --- Store, Hardware page
    t.dev.go_home()
    t.dev.click("group Devices & System")
    time.sleep(1.2)
    t.dev.click("STORE")
    t.dev.wait_for(app="Store", timeout=20)
    time.sleep(2.0)
    t.dev.click("Setup")
    time.sleep(3.0)
    t.dev.click("Hardware")
    time.sleep(2.5)
    st = t.dev.state()
    t.shot("store-hardware", st)
    t.for_rows("F-KV260-04")
    t.check("Store, Hardware: the page shows THIS MACHINE, GRAPHICS and FIRMWARE", _has(st, r"^THIS MACHINE$") and _has(st, r"^GRAPHICS$") and _has(st, r"^FIRMWARE$"), "")
    t.check("Store, Hardware: the board has no graphics card with a render node (the DisplayPort output is a frame buffer)", _has(st, r"No graphics card with a render node was found"), "")
    t.check("Store, Hardware: no missing firmware file is named", _has(st, r"No missing firmware file was found"), "")
    t.check("Store, Hardware: the machine line gives the memory (4 GB)", _has(st, r"4 GB of memory"), [d for d in st.dump if "memory" in d][:1])
    t.dev.go_home()


@scenario("dev14-kv260n-typing-reaches-chat", devices=("real",), restore="the typed text is rubbed out with BackSpace, nothing is sent; Home",
          proves=("F-KV260-04",),
          doc="KV260: CHAT opens, a text field has the focus, a typed word arrives in it (the keyboard path through the shell), and is rubbed out with BackSpace; nothing is sent.")
def typing_reaches_chat(t):
    t.dev.go_home()
    t.dev.click("group Ask & Create")
    time.sleep(1.2)
    t.dev.click("CHAT")
    t.dev.wait_for(app="Chat", timeout=20)
    time.sleep(2.0)
    st = t.dev.state()
    t.check("Chat: the app is in front", st.app.lower() == "chat", st.app)
    typed_n = [0]

    def rub():
        if typed_n[0] and t.dev.state().app == "Chat":
            for _ in range(typed_n[0]):
                t.dev.key("BackSpace")
            typed_n[0] = 0
    t.on_restore(rub, "the typed word is rubbed out with BackSpace (Ctrl+a and Delete do not clear the message line)")
    # the field that has the focus when Chat opens (the message line) takes the typed word
    time.sleep(0.5)
    before = t.shot("before", t.dev.state())
    t.dev.text("kv260")
    typed_n[0] = 5
    time.sleep(1.0)
    typed = t.shot("typed", t.dev.state())
    rub()
    time.sleep(0.8)
    after = t.shot("deleted", t.dev.state())

    def crop_diff(a, b):
        if not devui.HAVE_PIL:
            return None
        from PIL import ImageChops, ImageStat
        box = (380, 985, 1750, 1035)   # the message line of Chat at 1920x1080
        d = ImageChops.difference(a.image.convert("RGB").crop(box), b.image.convert("RGB").crop(box))
        return sum(ImageStat.Stat(d).mean) / 3.0
    d1, d2 = crop_diff(before, typed), crop_diff(before, after)
    if d1 is None:
        t.skipped_check("Chat: the message line changes when a word is typed", "no picture library")
    else:
        t.check("Chat: the message line changes when `kv260` is typed (picture of the line, mean difference %.2f)" % d1, d1 > 1.0, d1)
        t.check("Chat: after five BackSpace the line is as before (difference %.2f)" % d2, d2 < 0.3, d2)
    t.dev.go_home()
