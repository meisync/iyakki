"""Round 14 device scenario (lane dev8, HP Pavilion 16, 1920x1200): one Back button on every tile (F-SHELL-67).
Opens each tile of every Home group in turn, reads the Back button from `dev state`, presses it and checks that Home is back; nothing is
typed, saved, started or changed. LINUX WINDOW is left out (it starts a window program). Loaded by builtin_scenarios.load_python_scenarios."""
import time

import devui
from devui import Skip, scenario

TILES = [
    ("Ask & Create", ["CHAT", "RAG", "SKILLS", "CALENDAR", "TALES", "VOICE", "LAB", "LEARN"]),
    ("Build", ["MCP", "CLI", "EDIT", "RUNS", "AI IDE", "FLOWS", "K8S", "GIT", "DEV TOOLS", "SAMPLE", "MARKDOWN", "FILES"]),
    ("Media", ["BROWSER", "RADIO", "MEDIA", "CAMERA", "CAMERAS", "PDF"]),
    ("Data", ["USAGE", "DATA", "DASH"]),
    ("Devices & System", ["USERS", "NET SCAN", "MESH", "SYSTEM", "STORE", "DISKS", "DOCTOR", "REMOTE FILES", "AUTH", "FIREWALL", "HOST FILES", "CHECK-UP"]),
]


@scenario("hp-back-every-tile", devices=("real",), restore="none (read-only); every tile is left with its Back button and the run ends on Home",
          proves=("F-SHELL-67",),
          doc="Every tile of the five Home groups (41 of 42, not LINUX WINDOW) shows a Back button named Back, all at the same place of the top bar, and pressing it returns to Home.")
def back_every_tile(t):
    places = {}
    missing = []
    for group, tiles in TILES:
        for tile in tiles:
            t.dev.go_home()
            if t.dev.state().button("group " + group):
                t.dev.click("group " + group)
                time.sleep(1.0)
            if not devui.wait_button(t.dev, tile):
                missing.append(tile)
                continue
            t.dev.click(tile)
            time.sleep(2.5)
            st = t.dev.state()
            if st.app.lower() == "home":
                t.check("%s opened an app" % tile, False, "still on Home")
                continue
            b = st.button("Back")
            t.check("%s (%s) has a Back button" % (tile, st.app), b is not None, "buttons: %r" % [x.label for x in st.buttons][:8])
            if b is None:
                continue
            places[tile] = (b.x, b.y, b.w, b.h)
            t.dev.click("Back")
            time.sleep(1.5)
            now = t.dev.state()
            t.check("%s: Back returns to Home" % tile, now.app.lower() == "home" or bool(now.button("group " + group)), "now in %s" % now.app)
    if missing:
        raise Skip("tiles not on this Home: %s" % ", ".join(missing))
    t.check("one place for Back on every tile", len(set(places.values())) == 1, "places seen: %s" % sorted(set(places.values())))
    t.dev.go_home()
