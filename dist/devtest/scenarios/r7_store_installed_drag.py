"""r7 hp-t7 (F-SDK-8623): Store, Installed: the dev client's slow `input swipe` is a press that is held and then carried, so it can show a long-press carry of an installed row.
It carries the second row up over the first and the two change places; the same carry puts them back. The groups view here draws one row to a line (not tiles).
What it cannot show: a real finger on a touch screen, and a drop between two groups (the first groups view with one group only). Real device only. Loaded by builtin_scenarios.load_python_scenarios."""
import re
import time

import devui
from devui import Skip, scenario


def names(st):
    """The installed row names as listed top to bottom (a name is drawn in the left column, bold, before its chips)."""
    rows = sorted((y, t) for x, y, t in st.lines if x < 200 and re.match(r"^(iyakki|k3s|lang)-[a-z0-9-]+$", t))
    return [t for _, t in rows]


def row_y(st, name):
    for x, y, t in st.lines:
        if x < 200 and t == name:
            return y
    return None


@scenario("r7-store-installed-long-press-carry", devices=("real",), restore="the carried row is carried back to where it was",
          doc="F-SDK-8623: Store, Installed: a held press and carry (slow swipe) moves a row up one place; a second carry puts it back; the page stays in the Store.")
def carry(t):
    t.dev.go_home()
    t.dev.click("STORE")
    t.dev.wait_for(app="Store", timeout=20)
    t.dev.click("Installed")
    time.sleep(2)
    t.on_restore(lambda: _group_by(t, "None"), "Group by back to None")
    _group_by(t, "My groups")
    time.sleep(1)
    st = t.dev.state()
    before = names(st)
    if len(before) < 3:
        raise Skip("fewer than three installed rows are listed")
    t.shot("before", st)
    first, second = before[0], before[1]
    y1, y2 = row_y(st, first), row_y(st, second)
    x = 600
    t.on_restore(lambda: _back(t, first), "carry %s back to the first place" % first)
    t.dev.run(["input", "swipe", str(x), str(y2 + 25), str(x), str(y1 + 9), "1500"], retries=0)
    time.sleep(2)
    st = t.dev.state()
    t.shot("after-carry-up", st)
    after = names(st)
    t.check("the carry stays in the Store", st.app.lower() == "store", "app %s" % st.app)
    t.check("%s now comes before %s" % (second, first), after[:2] == [second, first], "order %s" % after[:3])
    _back(t, first)
    st = t.dev.state()
    t.shot("after-carry-back", st)
    t.check("a second carry puts the rows back", names(st)[:2] == [first, second], "order %s" % names(st)[:3])


def _group_by(t, want):
    """The Group by button cycles None, My groups, Category, Kind, Source: press it until it names `want` (a view setting only)."""
    for _ in range(6):
        st = t.dev.try_state()
        if st is None or st.app.lower() != "store":
            return
        if st.button("Group by: %s" % want):
            return
        t.dev.click("Group by")
        time.sleep(1.5)


def _back(t, first):
    st = t.dev.try_state()
    if st is None or st.app.lower() != "store":
        return
    rows = names(st)
    if rows and rows[0] != first and first in rows:
        y1, y2 = row_y(st, rows[0]), row_y(st, first)
        t.dev.run(["input", "swipe", "600", str(y2 + 25), "600", str(y1 + 9), "1500"], retries=0)
        time.sleep(2)
