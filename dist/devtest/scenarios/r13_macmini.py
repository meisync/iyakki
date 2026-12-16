"""Round 13 device scenarios (lane macmini-disk, Mac mini 2018 on a 3840x2160 screen). Real device only.
Each scenario draws on a 1024x768 test surface (so a record is longer than the window), puts the real screen back at the end and leaves every
setting as it was. Nothing is installed, signed in, sent, saved or removed. Loaded by builtin_scenarios.load_python_scenarios."""
import time

import devui
from devui import Skip, scenario

W, H = 1024, 768


def _surface(t):
    t.on_restore(t.dev.reset_size, "the real screen size")
    t.dev.set_size(W, H, seconds=900)


def _open_runs(t):
    t.dev.go_home()
    t.dev.click("group Build")
    time.sleep(1.2)
    if not devui.wait_button(t.dev, "RUNS"):
        raise Skip("no RUNS tile")
    t.dev.click("RUNS")
    t.dev.wait_for(app="Runs", timeout=20)
    time.sleep(2.0)


def _record_lines(st):
    """The texts of the open record: the right-hand pane (x >= 300) below the buttons row."""
    return [tx for x, y, tx in st.lines if x >= 300 and y >= 125]


def _longest_run_row(st):
    """The list row of a run (x < 300, a `completed` line beside it) to open; the first run row below the header."""
    rows = sorted([(y, x, tx) for x, y, tx in st.lines if x < 300 and y > 90 and tx and tx not in ("Runs", "Jobs", "Search")], key=lambda r: r[0])
    return rows[0] if rows else None


def _open_a_long_record(t):
    """Open runs until one has a record longer than the window (the status says `1-N of M lines` with M > N)."""
    st = t.dev.state()
    ys = sorted({y for x, y, tx in st.lines if x < 300 and 90 < y < 700 and tx not in ("Runs", "Jobs", "Search", "completed", "failed")})
    for y in ys[:14]:
        t.dev.tap(100, y + 6)
        time.sleep(1.5)
        s2 = t.dev.state()
        m = s2.search(r"1.(\d+) of (\d+) lines")
        if m and int(m.group(2)) > int(m.group(1)):
            return s2
    return None


@scenario("r13-runs-record-page-keys-and-selection", devices=("real",), restore="the surface is reset, the selection is cleared by a tap, Home; nothing is deleted or copied out of the computer",
          proves=("F-SDK-325", "F-SDK-326"),
          doc="RUNS (SDK) on a 1024x768 surface: Page Down, Page Up, End and Home move the open record (the window shows another part and the line count moves); in Jobs the log opened by Log follows its end (Following), Page Up leaves it (Follow) and End follows again; Ctrl+A with Ctrl+C say `Copied the selection.`")
def runs_keys(t):
    _surface(t)
    _open_runs(t)
    st = _open_a_long_record(t)
    if st is None:
        raise Skip("no run with a record longer than the window")
    t.shot("record-top", st)
    first = _record_lines(st)[:3]
    cnt0 = st.search(r"1.\d+ of \d+ lines").group(0)
    t.for_rows("F-SDK-325")
    t.dev.key("PageDown")
    time.sleep(1.0)
    s1 = t.dev.state()
    t.shot("after-page-down", s1)
    t.check("Page Down moves the record to a later part (%s -> %s)" % (cnt0, s1.search(r"\d+.\d+ of \d+ lines").group(0)), _record_lines(s1)[:3] != first, "")
    t.dev.key("End")
    time.sleep(1.0)
    s2 = t.dev.state()
    t.shot("after-end", s2)
    last = s2.search(r"\d+.\d+ of \d+ lines")
    m = last and __import__("re").search(r"(\d+).(\d+) of (\d+)", last.group(0))
    t.check("End goes to the end of the record (the last line number is the line count)", bool(m) and m.group(2) == m.group(3), last.group(0) if last else "no count")
    t.dev.key("PageUp")
    time.sleep(1.0)
    s3 = t.dev.state()
    t.check("Page Up from the end goes back a page", _record_lines(s3)[:3] != _record_lines(s2)[:3], "")
    t.dev.key("Home")
    time.sleep(1.0)
    s4 = t.dev.state()
    t.shot("after-home", s4)
    t.check("Home goes back to the top of the record (the first lines are the first ones again)", _record_lines(s4)[:3] == first, "%r vs %r" % (_record_lines(s4)[:3], first))
    t.dev.key("PageUp")
    time.sleep(0.8)
    t.check("Page Up at the top stays at the top", _record_lines(t.dev.state())[:3] == first, "")
    # selection (F-SDK-326): Ctrl+A and Ctrl+C
    t.for_rows("F-SDK-326")
    t.dev.tap(700, 400)
    time.sleep(1.0)
    t.dev.chord("ctrl+a")
    time.sleep(0.8)
    t.dev.chord("ctrl+c")
    time.sleep(1.0)
    s6 = t.dev.state()
    t.shot("select-all-copied", s6)
    t.check("Ctrl+A then Ctrl+C copy the whole record", s6.has_text(r"Copied the selection"), "")
    t.dev.tap(700, 400)
    time.sleep(0.8)
    # the job log (F-SDK-325, second test)
    t.for_rows("F-SDK-325")
    t.dev.click("Jobs")
    time.sleep(1.5)
    sj = t.dev.state()
    logs = [b for b in sj.buttons if b.label == "Log"]
    if not logs:
        raise Skip("no job with a log in the Jobs list")
    b = logs[0]
    t.dev.tap(b.x + b.w // 2, b.y + b.h // 2, label="Log")
    time.sleep(1.5)
    sl = t.dev.state()
    t.shot("job-log", sl)
    t.check("the job log opens and follows its end (`Following`)", sl.has_text(r"Following") and sl.button("Copy log") is not None, "")
    t.dev.key("PageUp")
    time.sleep(0.8)
    sl2 = t.dev.state()
    t.check("Page Up leaves the end (the control reads `Follow`)", sl2.search(r"\bFollow\b") is not None and not sl2.has_text(r"Following"), "")
    t.dev.key("End")
    time.sleep(0.8)
    sl3 = t.dev.state()
    t.shot("job-log-following", sl3)
    t.check("End follows the end of the log again (`Following`)", sl3.has_text(r"Following"), "")
    t.dev.click("Close")
    time.sleep(0.8)
    t.dev.go_home()


@scenario("r13-runs-record-mouse-drag-selects", devices=("real",), restore="the surface is reset, Home; nothing is copied out of the computer",
          proves=("F-SDK-326",),
          doc="RUNS (SDK) on a 1024x768 surface: a mouse drag over the open record selects text and Ctrl+C says `Copied the selection.` (KI-22201: the injected drag selects nothing).")
def runs_drag(t):
    _surface(t)
    _open_runs(t)
    st = _open_a_long_record(t)
    if st is None:
        raise Skip("no run with a record longer than the window")
    t.dev.drag(330, 152, 800, 200, ms=800)
    time.sleep(0.8)
    t.shot("after-drag", t.dev.state())
    t.dev.chord("ctrl+c")
    time.sleep(1.0)
    s5 = t.dev.state()
    t.shot("drag-then-copy", s5)
    t.check("a mouse drag over the record and Ctrl+C say the selection is copied", s5.has_text(r"Copied the selection"), "")
    t.dev.go_home()
