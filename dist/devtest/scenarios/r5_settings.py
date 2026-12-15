"""Round 5 device scenario for SETTINGS (lane hp-t7): the whole sidebar is walked page by page, read only. Each page is opened by its sidebar
button (folded `More (n)` groups are opened first), must draw something, must not scroll sideways and must not say the core did not answer.
Nothing is switched, saved or typed. Loaded by builtin_scenarios.load_python_scenarios."""
import re
import time

import devui
from devui import Skip, scenario

BAD = re.compile(r"did not answer|panicked|not reachable|internal error|unwrap|RUST_BACKTRACE", re.I)


def _trace(msg):
    """A line per step in the file named by IYAKKI_R5_TRACE (a run that ends in a restart of the screen leaves its last step there)."""
    import os
    path = os.environ.get("IYAKKI_R5_TRACE")
    if path:
        with open(path, "a") as f:
            f.write(msg + "\n")


def side(t):
    return [b for b in t.dev.state().buttons if b.x < 320 and b.w >= 300 and b.h <= 30 and not b.secret]


@scenario("r5-settings-sidebar-walk", devices=("real",), restore="none (read only)",
          doc="F-SET-80, F-SDK-9976, F-SDK-381, F-SDK-584, F-SDK-1281: SETTINGS: every page of the sidebar (folded groups opened) opens, draws content, does not overflow sideways and never says the core did not answer.")
def walk(t):
    st = t.dev.go_home()
    t.dev.key("s")
    t.dev.wait_for(app="Settings", timeout=15)
    time.sleep(1.0)
    t.dev.settings_clear_search()
    visited, skipped, bad, empty, over = [], [], [], [], []
    seen = set()
    stuck = 0
    for rnd in range(60):
        todo = [b for b in side(t) if b.label not in seen and b.label not in ("Collapse the list", "Search")]
        if not todo:
            # reveal more of the sidebar
            before = {b.label for b in side(t)}
            _trace("scroll sidebar")
            t.dev.scroll(150, 1000, down=True, distance=900)
            time.sleep(0.8)
            after = {b.label for b in side(t)}
            stuck = stuck + 1 if after == before else 0
            if stuck >= 3:
                break
            continue
        stuck = 0
        b = todo[0]
        seen.add(b.label)
        if b.label.startswith("More ("):
            t.dev.tap(*b.centre, label=b.label)
            time.sleep(0.6)
            continue
        _trace("open " + b.label)
        try:
            t.dev.tap(*b.centre, label=b.label)
        except devui.Refused as e:
            skipped.append("%s (%s)" % (b.label, str(e)[:40]))
            continue
        time.sleep(1.2)
        st = t.dev.state()
        if st.app.lower() != "settings":
            bad.append("%s left Settings (%s)" % (b.label, st.app))
            t.dev.go_home(); t.dev.key("s"); t.dev.wait_for(app="Settings", timeout=15)
            continue
        visited.append(b.label)
        content = [l for l in st.lines if l[0] >= 330 and 60 < l[1] < 1150]
        if len(content) < 2 and not [x for x in st.buttons if x.x >= 330 and x.y > 60]:
            empty.append(b.label)
        m = BAD.search(st.text())
        if m:
            bad.append("%s says %r" % (b.label, m.group(0)))
        wide = [x for x in st.buttons if x.x + x.w > st.width + 4]
        if wide:
            over.append(b.label)
        if len(visited) in (1, 10, 25, 40):
            t.shot("page-%s" % re.sub(r"\W+", "-", b.label)[:20], st)
    t.note("visited %d pages: %s" % (len(visited), "; ".join(visited)))
    t.note("refused by the guard: %s" % "; ".join(skipped))
    t.check("at least 40 pages were opened (%d)" % len(visited), len(visited) >= 40, ", ".join(visited)[:300])
    t.check("no page is empty", not empty, ", ".join(empty))
    t.check("no page says the core did not answer or panicked", not bad, "; ".join(bad)[:400])
    t.check("no control is drawn past the right edge", not over, ", ".join(over))
