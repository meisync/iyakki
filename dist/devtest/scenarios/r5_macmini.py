"""Device UI scenarios of round 5 (lane r5, Mac mini 2018 with a disk install): fixes proven on the device that cannot be seen on a picture here
(a screenshot never answers on this machine, KI-9564), so they read the places of the buttons and the text of `dev state`.
Nothing is committed, staged, saved or chosen; every toggle is put back.
"""
import time

import devui
from devui import Skip, scenario

import sys
import importlib.util
import os
_spec = importlib.util.spec_from_file_location("r3_helpers", os.path.join(os.path.dirname(os.path.abspath(__file__)), "r3_apps.py"))
r3 = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(r3)   # only the helpers are used; its @scenario names register twice, so the registry must tolerate that (checked below)


def _repo_with_changed_file(t):
    """Open the GIT app and the first clone that has a changed file; open that file's diff. Returns the state or raises Skip."""
    r3.open_tile(t, "Build", "GIT")
    st = t.dev.wait_for(app="GIT", timeout=15)
    repos = [b for b in st.buttons if b.x < 420 and b.y > 120 and b.label not in r3.GIT_CHROME and b.w > 300]
    for rp in repos:
        t.dev.click(rp.label)
        t.dev.wait_for(text=r"Changes", timeout=15)
        time.sleep(1.5)
        files = [b for b in t.dev.state().buttons if b.x > 400 and b.y > 190 and b.w > 1000 and b.label not in r3.GIT_CHROME]
        if files:
            t.dev.click(files[0].label)
            return t.dev.wait_for(text=r"diff --git", timeout=15)
        r3.click_back(t)
    raise Skip("no clone with a changed file on this computer")


@scenario("git-diff-view-toggles", devices=("real",), restore="Side by side and Keep long lines whole are put back to One column and whole lines (finally); Back to the list",
          doc="GIT (KI-14301): in a file diff the button Side by side shows two columns and turns into One column; Keep long lines whole turns into Wrap long lines and back; both work in both orders.")
def git_diff_view_toggles(t):
    _repo_with_changed_file(t)
    names = lambda: [b.label for b in t.dev.state().buttons]

    def undo():
        for a, b in (("One column", "Side by side"), ("Wrap long lines", "Keep long lines whole")):
            if a in names():
                t.dev.click(a)
                time.sleep(1)
    t.on_restore(undo, "view buttons back")
    t.on_restore(lambda: r3.click_back(t), "back to the list")
    L = names()
    t.check("the diff has Side by side and Keep long lines whole", "Side by side" in L and "Keep long lines whole" in L)
    t.dev.click("Side by side")
    time.sleep(2)
    st = t.dev.state()
    t.check("Side by side turns into One column", "One column" in names() and "Side by side" not in names())
    right = [x for x, y, txt in st.lines if x > 1500 and y > 250 and txt in ("pub", "const", "let", "fn", "use", "+", "-")]
    t.check("two columns are drawn (diff words appear in the right half)", len(right) >= 3, "%d words right of x 1500" % len(right))
    t.dev.click("Keep long lines whole")
    time.sleep(1.5)
    t.check("Keep long lines whole turns into Wrap long lines", "Wrap long lines" in names() and "Keep long lines whole" not in names())
    t.dev.click("One column")
    time.sleep(1.5)
    st = t.dev.state()
    t.check("One column goes back to the single column", "Side by side" in names() and not [1 for x, y, txt in st.lines if x > 1500 and y > 250 and txt in ("pub", "const", "let", "fn")])
    t.check("Wrap long lines is still on after the column change", "Wrap long lines" in names())
    t.dev.click("Wrap long lines")
    time.sleep(1.2)
    t.check("Wrap long lines goes back to Keep long lines whole", "Keep long lines whole" in names())


@scenario("remotefiles-form-footer-clear-of-fields", devices=("real",), restore="the New connection form is cancelled (nothing is saved)",
          doc="REMOTE FILES (KI-12701): the New connection form lists its fields in order and Cancel and Save lie below the last field, not over it (on a screen the form fits; the scroll of a small screen is not run).")
def remotefiles_form_footer(t):
    st = t.dev.state()
    if st.app.lower() == "home":
        if not st.button("group Devices & System"):
            raise Skip("no group Devices & System")
        t.dev.click("group Devices & System")
        time.sleep(1)
        t.dev.key("PageDown")   # the tile is on the second page of the group
        time.sleep(1)
        if not t.dev.state().button("REMOTE FILES"):
            raise Skip("no REMOTE FILES tile")
        t.dev.click("REMOTE FILES")
    t.dev.wait_for(app="Remote files", timeout=15)
    t.dev.key("n")
    st = t.dev.wait_for(text="New connection", timeout=10)
    t.on_restore(lambda: t.dev.click("Cancel") if t.dev.state().button("Cancel") else None, "cancel the form")
    by = {b.label: b for b in st.buttons}
    fields = [b for b in st.buttons if b.label in ("Name", "Host", "Port", "User", "Password") or b.label.startswith(("Protocol:", "Option"))]
    t.check("the form draws Name, Protocol, Host, Port, User and Password", {"Name", "Host", "Port", "User", "Password"} <= set(by) and any(b.label.startswith("Protocol:") for b in fields))
    last = max(b.y + b.h for b in fields)
    t.check("Cancel and Save lie below the last field", "Cancel" in by and "Save" in by and by["Cancel"].y >= last and by["Save"].y >= last, "last field ends %d, Cancel at %s" % (last, by.get("Cancel") and by["Cancel"].y))
    ys = [b.y for b in sorted(fields, key=lambda b: b.y)]
    t.check("no two fields overlap", all(b2.y >= b1.y + b1.h - 1 or b2.x >= b1.x + b1.w or b1.x >= b2.x + b2.w for i, b1 in enumerate(fields) for b2 in fields[i + 1:]))
    t.dev.click("Cancel")
    end = time.time() + 8
    while time.time() < end and "Save" in r3.labels(t):
        time.sleep(0.7)
    t.check("Cancel closes the form", "Save" not in r3.labels(t))


@scenario("tales-write-wide-panes", devices=("real",), restore="none (read-only)",
          doc="TALES Write on a wide screen (KI-12103, KI-12404): the left panel (who, kind, length, mood, language, model) and the idea box are two panes that do not overlap; the heading text itself is drawn by the app and is not in `dev state`, so only the panes are checked.")
def tales_wide_panes(t):
    r3.open_tile(t, "Ask & Create", "TALES")
    st = t.dev.wait_for(app="Tales", timeout=15)
    left = [b for b in st.buttons if b.y > 150 and b.x < 450 and b.label not in ("Your story idea", "Create story", "Clear")]
    idea = st.button("Your story idea")
    t.check("the left panel and the idea box are drawn", len(left) >= 10 and idea is not None)
    edge = max(b.x + b.w for b in left)
    t.check("the idea box starts right of the left panel's widest row (no overlap)", idea.x >= edge, "left panel ends %d, idea box starts %d" % (edge, idea.x))
    t.check("the idea box starts below the tab bar", idea.y >= 120, "y %d" % idea.y)
    t.note("heading drawing over the first label (KI-12103) is not in the state text and no screenshot answers here: not proven")
