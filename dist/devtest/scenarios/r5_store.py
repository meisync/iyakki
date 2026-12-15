"""Round 5 device scenarios for the STORE app, Setup page (lane hp-t7). They read the screen through `dev state` and press cards by their names.
Nothing is installed, removed, started or stopped: a card is opened for its popup and the popup is closed with Esc (the popup's own Close). The switch
`Show all AI tools` is put back the way it was found. Loaded by builtin_scenarios.load_python_scenarios."""
import re
import time

import devui
from devui import Skip, scenario

CARD = re.compile(r"^(.+), (Not installed|Running|Installed|Guide|Failed|Stopped|Update available|Installing|Needs a restart|[A-Z][A-Za-z ,]*)(, recommended|, not recommended)?$")


def open_setup(t):
    st = t.dev.go_home()
    if not st.button("group Devices & System"):
        raise Skip("no Devices & System group on Home")
    t.dev.click("group Devices & System")
    time.sleep(1.0)
    if not t.dev.state().button("STORE"):
        raise Skip("no STORE tile in this build")
    t.dev.click("STORE")
    t.dev.wait_for(app="Store", timeout=20)
    time.sleep(1.5)
    t.dev.click("Setup")
    t.dev.wait_for(app="Store", text="This machine", timeout=20)
    time.sleep(1.0)


def cards_here(t):
    """The Setup cards on the screen now: buttons about 360 wide and 90+ high below the filter chips, named `Title, State`."""
    out = []
    for b in t.dev.state().buttons:
        if b.w >= 300 and b.h >= 90 and b.y > 250 and b.x < 1800 and "," in b.label:
            out.append(b)
    return out


def scroll_top(t):
    for _ in range(4):
        t.dev.scroll(900, 400, down=False, distance=700)
    time.sleep(0.5)


def all_cards(t, max_swipes=10):
    """Every card of the page: the visible ones, then swipe down and look again until nothing new shows."""
    scroll_top(t)
    seen = {}
    stale = 0
    for _ in range(max_swipes):
        before = len(seen)
        for b in cards_here(t):
            seen.setdefault(b.label, b)
        stale = stale + 1 if len(seen) == before else 0
        if stale >= 2:
            break
        t.dev.scroll(900, 900, down=True, distance=500)
        time.sleep(0.6)
    return list(seen)


def show_all_state(t):
    st = t.dev.state()
    return st.has_text(r"AI tools are hidden")


@scenario("r5-store-setup-every-card-opens", devices=("real",), restore="Show all AI tools put back; nothing installed",
          doc="F-SETUP-17, F-SDK-1083, F-SDK-3405: STORE, Setup, every card of the page (also those after the 32nd, and the AI tools shown by Show all AI tools) opens its popup with its state, Size and time, Licence and its buttons; Esc closes only the popup. Nothing is installed.")
def every_card(t):
    open_setup(t)
    st = t.dev.state()
    t.shot("setup-top", st)
    t.check("the This machine line is drawn", st.has_text(r"This machine:"), "")
    t.check("the Install all recommended button is drawn", st.has_text(r"Install all recommended"), "")
    hidden_was = show_all_state(t)
    if hidden_was:
        t.on_restore(lambda: _show_all_off(t), "Show all AI tools off")
        t.dev.click("Show all AI tools")
        t.dev.wait_for(app="Store", text=r"Show all AI tools: on", timeout=10)
        t.shot("show-all-on", t.dev.state())
    labels = all_cards(t)
    t.note("%d cards: %s" % (len(labels), "; ".join(labels)))
    t.check("the page lists at least 20 cards", len(labels) >= 20, "%d cards" % len(labels))
    ok_popup, bad = 0, []
    for lab in labels:
        scroll_top(t)
        found = None
        for _ in range(10):
            b = next((x for x in cards_here(t) if x.label == lab), None)
            if b is not None:
                found = b
                break
            t.dev.scroll(900, 900, down=True, distance=400)
            time.sleep(0.5)
        if found is None:
            bad.append(lab + " (not reachable)")
            continue
        t.dev.tap(*found.centre, label=lab)
        time.sleep(1.2)
        st = t.dev.state()
        if st.button("Close (Esc)") is not None and st.has_text(r"Licence|Size and time|Where it goes|About"):
            ok_popup += 1
            name = lab.split(",")[0]
            if not st.has_text(re.escape(name[:20])):
                bad.append(lab + " (popup does not name the card)")
        else:
            bad.append(lab + " (no popup)")
        t.dev.key("esc")
        time.sleep(0.6)
        after = t.dev.state()
        if after.app.lower() != "store":
            bad.append(lab + " (Esc left the Store: %s)" % after.app)
            open_setup(t)
    t.check("every card opened its popup (%d of %d)" % (ok_popup, len(labels)), ok_popup == len(labels), "; ".join(bad)[:400])
    t.check("no card failed", not bad, "; ".join(bad)[:400])
    scroll_top(t)
    t.shot("setup-after", t.dev.state())


def _show_all_off(t):
    """Put the switch back off where it lives: Settings, Cloud mode, `Show all AI tools` (the Store line has no button once it is on)."""
    t.dev.go_home()
    t.dev.key("s")
    t.dev.wait_for(app="Settings", timeout=15)
    t.dev.click_sidebar("Cloud mode")
    time.sleep(1.0)
    st = t.dev.state()
    if st.has_text(r"Show all AI tools: on") or not st.has_text(r"Show all AI tools: off"):
        t.dev.click("Show all AI tools")
        time.sleep(1.0)
    t.dev.wait_for(app="Settings", text=r"Show all AI tools: off", timeout=10)
    t.dev.settings_clear_search()
