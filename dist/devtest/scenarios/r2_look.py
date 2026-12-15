"""Round 2 device scenarios for the Look of the SDK Settings (mbp-14-1 lane): KI-10601 (the saved theme Light must reach the screen).
Loaded by builtin_scenarios.load_python_scenarios. The theme read at the start is chosen again at the end, whatever the checks said."""
import re
import time

import devui
from devui import Skip, scenario

THEMES = ("Dark", "Light", "High contrast")


def open_display(t):
    t.dev.go_home()
    t.dev.key("s")
    t.dev.wait_for(app="Settings", timeout=15)
    time.sleep(1.5)
    if not t.dev.state().button("Display"):
        raise Skip("no Display page in this build")
    t.dev.click_sidebar("Display")
    time.sleep(1.5)
    return t.dev.state()


def current_theme(st):
    row = st.line(r"^Theme$")
    if not row:
        return None
    vals = [txt for x, y, txt in st.lines if abs(y - row[1]) <= 14 and x > 1500 and txt in THEMES]
    return vals[0] if vals else None


def choose_theme(t, name):
    t.dev.click("Theme")
    time.sleep(0.8)
    t.dev.tap_text(name)
    time.sleep(2.5)
    return current_theme(t.dev.state())


@scenario("settings-theme-light-reaches-screen", devices=("real",), restore="the theme read at the start is chosen again through the Theme menu (finally)",
          doc="KI-10601: Settings, Display, Theme Light: the value says Light AND the screen is light (mean luminance above 120); back to the first theme the screen is dark again and no stale `Theme: Light.` line stays.")
def theme_light(t):
    st = open_display(t)
    original = current_theme(st)
    if original is None:
        raise Skip("no Theme row on the Display page in this build")
    t.note("original theme: %s" % original)
    if original != "Dark":
        raise Skip("the scenario starts from Dark (found %s)" % original)
    t.on_restore(lambda: choose_theme(t, original), "theme " + original)
    got = choose_theme(t, "Light")
    t.check("the Theme row says Light", got == "Light", "row says %s" % got)
    s = t.shot("light", t.dev.state())
    if devui.HAVE_PIL:
        mean = devui.blank_stats(devui.image_pixels(s.image))[0]
        t.check("the screen is light (mean luminance above 120)", mean > 120, "mean luminance %.0f" % mean)
    else:
        t.skipped_check("the screen is light", "no PIL")
    back = choose_theme(t, "Dark")
    t.check("the Theme row says Dark again", back == "Dark", "row says %s" % back)
    s2 = t.shot("dark-again", t.dev.state())
    if devui.HAVE_PIL:
        mean = devui.blank_stats(devui.image_pixels(s2.image))[0]
        t.check("the screen is dark again (mean luminance below 80)", mean < 80, "mean luminance %.0f" % mean)
    t.check("no stale `Theme: Light.` line after going back to Dark", t.dev.state().line(r"^Theme: Light\.$") is None, "a stale line stays")


@scenario("settings-swipe-on-switch-row-scrolls", devices=("real",), restore="a switch the swipe pressed by mistake is tapped back (finally); runs only with IYAKKI_R2_PATCHED=1 (the UI program that carries KI-10603)",
          doc="KI-10603: Settings, Keyboard (a tall page, harmless switches): a swipe that starts on the Smooth scrolling row moves the page and does not press the switch (no `Smooth scrolling: on/off.` line appears).")
def swipe_on_switch_row(t):
    import os
    if os.environ.get("IYAKKI_R2_PATCHED") != "1":
        raise Skip("set IYAKKI_R2_PATCHED=1 once the UI program with the KI-10603 fix is on the device (on the old one the swipe presses the switch)")
    t.dev.go_home()
    t.dev.key("s")
    t.dev.wait_for(app="Settings", timeout=15)
    time.sleep(1.5)
    if not t.dev.state().button("Keyboard"):
        raise Skip("no Keyboard page in this build")
    t.dev.click_sidebar("Keyboard")
    time.sleep(1.5)
    st = t.dev.state()
    row = st.line(r"^Smooth scrolling$")
    if not row:
        raise Skip("no Smooth scrolling row on this Keyboard page")
    before_y = row[1]
    t.shot("before", st)
    pressed = []

    def put_back():
        now = t.dev.state()
        if now.line(r"^Smooth scrolling: (on|off)\.$"):
            r = now.line(r"^Smooth scrolling$")
            if r:
                t.dev.tap(2500, r[1] + 12, label="switch back")
    t.on_restore(put_back, "tap the Smooth scrolling switch back if it was pressed")
    t.dev.run(["input", "swipe", "1200", str(before_y + 10), "1200", str(max(120, before_y - 420)), "300"], retries=0)
    time.sleep(1.5)
    st2 = t.dev.state()
    t.shot("after", st2)
    t.check("the switch was not pressed (no `Smooth scrolling: on/off.` line)", st2.line(r"^Smooth scrolling: (on|off)\.$") is None, "a line says the switch changed")
    row2 = st2.line(r"^Smooth scrolling$")
    moved = row2 is None or abs(row2[1] - before_y) > 30
    t.check("the page scrolled (the row moved by more than 30 px: one wheel step)", moved, "row at %s then %s" % (before_y, row2[1] if row2 else None))
