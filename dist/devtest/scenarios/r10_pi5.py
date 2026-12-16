"""Round 10 device scenarios (lane pi5, Raspberry Pi 5, aarch64, 1920x1080, signed in, trusted dev computer). The core on this board is older than the
client: `input wheel`, `input drag`, `surface`, `input chord` and `state --widgets` are not served (KI-20601 to KI-20604), so these scenarios use only
the text state, `click`, `tap`, `key`, `text` and screenshots. Nothing is saved, sent or removed; every dialog is cancelled."""
import re
import time

import devui
from devui import Skip, scenario


def _settings_page(t, label):
    t.dev.go_home()
    t.dev.key("s")
    t.dev.wait_for(app="Settings", timeout=20)
    time.sleep(2.0)
    t.on_restore(lambda: t.dev.settings_clear_search() if t.dev.state().app == "Settings" else None, "the search box is cleared")
    t.dev.click_sidebar(label)
    time.sleep(2.5)
    return t.dev.state()


def _page_down_to(t, label, tries=10, focus_line=None):
    """Page Down scrolls the page only when the pointer was last put on the page body: tap the text line `focus_line` first (a plain text, no control)."""
    if focus_line:
        ln = t.dev.state().line(focus_line)
        if ln:
            t.dev.tap(ln[0] + 20, ln[1] + 8, label="page text")
            time.sleep(0.6)
    for _ in range(tries):
        b = t.dev.state().button(label)
        if b:
            return b
        t.dev.key("PageDown")
        time.sleep(1.0)
    return None


def _line_xy(st, pattern):
    ln = st.line(pattern)
    return ln


@scenario("r10-pi5-browser-filter-file-browse-chooser", devices=("real",), restore="the chooser and the form are cancelled (nothing is saved), the search box is cleared, Home",
          proves=("F-SDK-582",),
          doc="Settings, Browser, Add file: the form 'Add a filter list file' has a Browse button beside the File path; it opens the file chooser over the person's files (Cancel, Choose, Up, New folder, Search, folders); Cancel changes nothing in the field; choosing a file puts its full path in the field; the form is then cancelled and nothing is saved.")
def browse_chooser(t):
    st = _settings_page(t, "Browser")
    if not st.has_text(r"What the web browser may do"):
        raise Skip("the Browser page did not open")
    b = _page_down_to(t, "Add file", focus_line=r"What the web browser may do")
    t.check("browser page: the Add file button of the filter lists is reached by Page Down", b is not None)
    if b is None:
        return
    t.shot("browser-add-file-row", t.dev.state())
    t.dev.tap(*b.centre, label="Add file")
    time.sleep(2.0)
    st = t.dev.state()
    t.shot("form-open", st)
    t.check("form: titled 'Add a filter list file' with a File path field and Cancel and Save", st.has_text(r"Add a filter list file") and st.button("File path") is not None and st.button("Cancel") is not None and st.button("Save") is not None)
    t.on_restore(lambda: t.dev.state().button("Cancel") and t.dev.click("Cancel"), "the form is cancelled")
    br = st.line(r"^Browse$")
    t.check("form: a Browse button stands beside the File path", br is not None, "%r" % (br,))
    if br is None:
        return
    fx, fy = br[0] + 20, br[1] + 8
    t.dev.tap(fx, fy, label="Browse")
    time.sleep(2.0)
    st = t.dev.state()
    t.shot("chooser-open", st)
    names = [x.label for x in st.buttons]
    t.check("chooser: opens over the person's files with Cancel, Choose, Up, New folder and Search", all(n in names for n in ("Cancel", "Choose", "Up", "New folder", "Search")), "%r" % names[-16:])
    folders = [n for n in names if n.endswith("/")]
    t.check("chooser: lists the person's own folders (Documents/, Downloads/)", "Documents/" in folders and "Downloads/" in folders, "%r" % folders)
    # Cancel in the chooser: the field stays empty
    cancels = [x for x in st.buttons if x.label == "Cancel"]
    top = max(cancels, key=lambda x: x.y) if len(cancels) > 1 else cancels[0]
    chooser_cancel = [x for x in cancels if x.x != min(c.x for c in cancels)] or cancels
    t.dev.tap(*cancels[-1].centre, label="Cancel (chooser)")
    time.sleep(1.5)
    st = t.dev.state()
    t.shot("chooser-cancelled", st)
    t.check("chooser: Cancel closes it and the form is still open", st.button("Choose") is None and st.button("File path") is not None and st.has_text(r"Add a filter list file"))
    # pick a file
    br = st.line(r"^Browse$")
    t.dev.tap(br[0] + 20, br[1] + 8, label="Browse again")
    time.sleep(2.0)
    t.dev.click("Documents/")
    time.sleep(1.5)
    st = t.dev.state()
    files = [x.label for x in st.buttons if x.label.endswith(".txt")]
    t.shot("chooser-documents", st)
    if not files:
        t.skipped_check("choosing a file puts its path in the field", "no .txt file in Documents on this machine")
    else:
        t.dev.click(files[0])
        time.sleep(1.0)
        if t.dev.state().button("Choose"):
            t.dev.click("Choose")
        time.sleep(1.5)
        st = t.dev.state()
        t.shot("chooser-chosen", st)
        t.check("chooser: choosing %s puts its full path (ending /Documents/%s) in the File path field" % (files[0], files[0]), st.has_text(r"/Documents/" + re.escape(files[0])) and st.button("Choose") is None, "")
    t.dev.click("Cancel")
    time.sleep(1.0)
    t.check("the form is cancelled again, nothing saved (no filter list is named)", t.dev.state().has_text(r"None downloaded yet") or t.dev.state().has_text(r"Ads and trackers"))
    t.dev.go_home()
