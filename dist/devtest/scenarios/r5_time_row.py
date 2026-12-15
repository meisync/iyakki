"""r5 lenovo-105 (KI-12406): Settings > Time, the 12/24 hour row is a Choice row. A swipe that starts on it must not flip it; a plain tap does (and the scenario taps it back).
Real device only (the swipe is the dev client's `input swipe`, a quick drag: it does not scroll the page, so only the 'does not flip' half can be shown). Loaded by builtin_scenarios.load_python_scenarios."""
import re
import time

import devui
from devui import Skip, scenario


def _rows(st):
    return [l for l in st.lines if l[2] in ("12-hour", "24-hour")]


def value(st):
    m = re.search(r"^(12|24)-hour$", st.text(), re.M)
    return m.group(0) if m else None


@scenario("r5-time-12-24-row-swipe-and-tap", devices=("real",), restore="the row is tapped back to the value it had",
          doc="KI-12406, F-SDK-1281: Settings, Time: a swipe starting on the 12/24 hour row leaves the value; a tap flips it; a second tap puts it back.")
def time_row(t):
    t.dev.go_home()
    t.dev.key("s")
    t.dev.wait_for(app="Settings", timeout=20)
    if not t.dev.state().button("Time"):
        raise Skip("no Time page")
    t.dev.click("Time")
    time.sleep(2)
    st = t.dev.state()
    rows = _rows(st)
    if not rows:
        raise Skip("the 12/24 row is not listed on this page")
    x, y = 800, rows[-1][1] + 6
    before = rows[-1][2]
    t.shot("before", st)
    t.dev.run(["input", "swipe", str(x), str(y), str(x), str(max(0, y - 300)), "200"], retries=0)
    time.sleep(2)
    st = t.dev.state()
    t.shot("after-swipe", st)
    labels = [r[2] for r in _rows(st)]
    t.check("a swipe that starts on the 12/24 row leaves it at %s" % before, labels and labels[-1] == before, "row now %s" % labels)
    other = "12-hour" if before == "24-hour" else "24-hour"
    st = t.dev.state()
    row = _rows(st)[-1]
    t.on_restore(lambda: _set_back(t, before), "tap the 12/24 row back to %s" % before)
    t.dev.tap(800, row[1] + 6)
    time.sleep(2)
    st = t.dev.state()
    t.shot("after-tap", st)
    labels = [r[2] for r in _rows(st)]
    t.check("a tap on the row flips it to %s" % other, labels and labels[-1] == other, "row now %s" % labels)
    _set_back(t, before)
    st = t.dev.state()
    labels = [r[2] for r in _rows(st)]
    t.check("the second tap puts it back to %s" % before, labels and labels[-1] == before, "row now %s" % labels)


def _set_back(t, want):
    st = t.dev.state()
    rows = _rows(st)
    if rows and rows[-1][2] != want:
        t.dev.tap(800, rows[-1][1] + 6)
        time.sleep(2)
