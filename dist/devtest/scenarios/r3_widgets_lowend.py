"""R3 lane mini2012 (2026-12-14): low-end hardware behaviour of the SDK host, measured on a real computer (Mac mini 2014, 1920x1080, a software-drawn
frame buffer). Loaded by builtin_scenarios.load_python_scenarios.

widgets-idle-cpu (F-SDK-343, F-SDK-7488): the UI program's own CPU time (the `CPU s` column of `iyakki dev ps`) is read over three windows of
ten seconds on the Widgets bench's Refresh heartbeat page (the host refreshes the page once a second) and on a page that does not move. The least
busy window must stay under a third of one core, so an app that asks for one refresh a second does not keep a low-end computer busy, and the page
must really be refreshed by the host (the counter on the page grows). Nothing is changed; the bench state is dropped when the app is left.
"""
import re
import time

import devui
from devui import scenario

WINDOW = 10.0
THIRD_OF_A_CORE = 0.33


def ui_cpu_seconds(t):
    for line in t.dev.run(["ps"]).splitlines():
        if "iyakki-ui" in line and "--socket" in line:
            m = re.match(r"\s*\d+\s+\d+\s+\S+\s+\S+\s+[\d.]+\s+\S+\s+(\d+)\s", line)
            if m:
                return int(m.group(1))
    raise devui.CheckFailed("no iyakki-ui line in `iyakki dev ps`")


def least_busy(t):
    best = None
    for _ in range(3):
        a, t0 = ui_cpu_seconds(t), time.time()
        time.sleep(WINDOW)
        b, t1 = ui_cpu_seconds(t), time.time()
        share = (b - a) / (t1 - t0)
        best = share if best is None else min(best, share)
    return best


def counter(t):
    m = re.search(r"Refreshes received: (\d+)", t.dev.state().text())
    return int(m.group(1)) if m else None


@scenario("widgets-idle-cpu", devices=("real",), restore="none (the Widgets bench state is dropped when the app is left)",
          doc="UI program CPU while the Widgets bench shows a page that refreshes once a second and a page that stands still: under a third of a core (F-SDK-343, F-SDK-7488).")
def widgets_idle_cpu(t):
    t.dev.click("group Build")
    t.dev.wait_for(app="Home", text="SAMPLE")
    t.dev.click("SAMPLE")
    time.sleep(1.5)
    if t.dev.state().app.lower() != "widgets":
        raise devui.Skip("the Widget test bench switch (Settings > Appearance) is off; the runner never turns it on")
    t.dev.click("Scrolling and gestures")
    t.dev.click("Refresh heartbeat")
    t.dev.wait_for(text="Refreshes received")
    first = counter(t)
    share = least_busy(t)
    last = counter(t)
    t.shot("heartbeat", t.dev.state())
    t.check("the host refreshed the page by itself (the counter grew over 30 s)", first is not None and last is not None and last - first >= 20, "from %s to %s" % (first, last))
    t.check("heartbeat page: the UI program's least busy 10 s used under a third of one core", share < THIRD_OF_A_CORE, "%.0f %% of one core" % (share * 100))
    t.dev.click("Forms")
    t.dev.click("Tab strip and segmented control")
    t.dev.wait_for(text="Content of the tab")
    share = least_busy(t)
    t.shot("still", t.dev.state())
    t.check("a page that stands still: the UI program's least busy 10 s used under a third of one core", share < THIRD_OF_A_CORE, "%.0f %% of one core" % (share * 100))
