"""Round 7 device scenario (lane lenovo-105): Settings, Connect a client, the `New signed offer` row (F-MOB-07, F-MOB-07a, KI-16302). Client connections are switched on
(restore: switched off again in a finally), the row must be there beside `New one-time link`, and its dialog is opened and READ. Nothing is published or paired.
On a core older than the screen the press answers `has no call mobile_offer`: the scenario records that as a finding and fails (KI-18101), it does not hide it.
Loaded by builtin_scenarios.load_python_scenarios."""
import re
import time

import devui
from devui import Skip, scenario

HEAD = "Connect a client (EXPERIMENTAL)"


def _switch(t):
    bs = [b for b in t.dev.state().buttons if b.label == HEAD and b.w < 120]
    return bs[0] if bs else None


def _is_on(t):
    return any("Client connections: on" in line[2] for line in t.dev.state().lines)


@scenario("r7-settings-signed-offer-row", devices=("real",), restore="Client connections are switched off again if the scenario switched them on",
          doc="F-MOB-07, F-MOB-07a: Settings, Connect a client: with client connections on, `New signed offer` is drawn beside `New one-time link`; its dialog opens and says what it is (or the core's refusal is shown in words).")
def offer_row(t):
    t.dev.go_home()
    t.dev.key("s")
    t.dev.wait_for(app="Settings", timeout=15)
    time.sleep(1.0)
    t.dev.settings_clear_search()
    t.dev.click("Search")
    t.dev.text("Connect a client")
    time.sleep(1.0)
    if not any(b.label == "Connect a client" for b in t.dev.state().buttons):
        raise Skip("no Connect a client page in this build")
    t.dev.click("Connect a client")
    time.sleep(1.5)
    was_on = _is_on(t)
    sw = _switch(t)
    if sw is None:
        raise Skip("no client connections switch in this build")
    if not was_on:
        t.on_restore(lambda: _set(t, False), "switch client connections off again")
        t.dev.tap(*sw.centre, label=HEAD)
        time.sleep(3)
    st = t.dev.state()
    t.shot("page-on", st)
    t.check("client connections are on", _is_on(t))
    t.check("New one-time link is drawn", any(b.label == "New one-time link" for b in st.buttons))
    has_row = any(b.label == "New signed offer" for b in st.buttons)
    t.check("New signed offer is drawn (administrator, core can offer)", has_row)
    if not has_row:
        return
    t.dev.click("New signed offer")
    time.sleep(3)
    st = t.dev.state()
    s = t.shot("offer-dialog", st)
    text = "\n".join(l[2] for l in st.lines)
    t.check("the press did not end in the core's raw error", not re.search(r"has no call", text), "screen says: " + ";".join(l[2] for l in st.lines if "no call" in l[2]))
    t.check("the dialog or a refusal in words is on screen", bool(re.search(r"offer|signed|key|Switch|refus|admin", text, re.I)))


def _set(t, on):
    t.dev.go_home()
    t.dev.key("s")
    t.dev.wait_for(app="Settings", timeout=15)
    time.sleep(1.0)
    t.dev.settings_clear_search()
    t.dev.click("Search")
    t.dev.text("Connect a client")
    time.sleep(1.0)
    t.dev.click("Connect a client")
    time.sleep(1.5)
    if _is_on(t) != on:
        sw = _switch(t)
        if sw is not None:
            t.dev.tap(*sw.centre, label=HEAD)
            time.sleep(2)
