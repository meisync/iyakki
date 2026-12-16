"""Round 13 device scenarios (lane hp-t7, HP Pavilion 16, 1920x1200): families of the not-yet-tried list that this screen can show.
Nothing is installed, saved, sent or changed; the test surface is always given back. Loaded by builtin_scenarios.load_python_scenarios."""
import time

import devui
from devui import Skip, scenario


def group_tile(t, group, tile):
    t.dev.go_home()
    if t.dev.state().button("group " + group):
        t.dev.click("group " + group)
        time.sleep(1.2)
    if not devui.wait_button(t.dev, tile):
        raise Skip("no %s tile in the group %s" % (tile, group))
    t.dev.click(tile)
    time.sleep(2.5)


@scenario("r13-toolbar-wraps-and-stays-inside", devices=("real",), restore="the test surface is given back; Home; no connection is made",
          proves=("F-SDK-927",),
          doc="REMOTE FILES, Transfers page (a tool bar of four buttons made by `button_flow_more`): at the real size, 360x500 and 240x300 every button is named, lies inside the surface and none is cut; at 240x300 the bar wraps to a second row and shows no More button because all four fit. The More menu itself needs a bar that does not fit in its share of the height: not reachable on a surface of 240x240 or more (see the Notes of F-SDK-927).")
def toolbar_wraps(t):
    group_tile(t, "Devices & System", "REMOTE FILES")
    t.dev.wait_for(app="Remote files", timeout=15)
    t.dev.click("Transfers")
    time.sleep(1.5)
    t.on_restore(t.dev.reset_size, "dev surface reset")
    names = ("Cancel", "Resume", "Replace", "Clear finished")
    for sz in [None, (360, 500), (240, 300)]:
        if sz:
            t.dev.set_size(sz[0], sz[1], seconds=300)
        else:
            t.dev.reset_size()
        time.sleep(1.5)
        st = t.dev.state()
        tag = "%dx%d" % sz if sz else "real"
        t.shot("transfers-" + tag, st)
        t.check("%s: the four tool bar buttons are named" % tag, all(st.button(n) is not None for n in names), "%r" % [b.label for b in st.buttons][:10])
        t.assert_no_overflow(st, "%s: nothing is drawn outside the screen" % tag)
        bs = [st.button(n) for n in names]
        t.check("%s: every button lies inside the surface" % tag, all(b is not None and b.x >= 0 and b.y >= 0 and b.x + b.w <= st.width and b.y + b.h <= st.height for b in bs))
        t.check("%s: all four fit, so there is no More button" % tag, st.button("More") is None)
        if sz == (240, 300):
            t.check("%s: the bar wraps to a second row (Clear finished lies below Cancel)" % tag, bs[3] is not None and bs[0] is not None and bs[3].y > bs[0].y)
    t.dev.reset_size()
    t.dev.go_home()
