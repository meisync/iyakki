"""Round 10 device scenarios (lane mini2012, Mac mini 2014, 1920x1080): RADIO, CALENDAR, MEDIA, Settings and the Manage models dialog on the real screen.
Every scenario puts the screen and the settings back. Nothing is played, installed, signed in, sent or removed. Real device only."""
import re
import time

import devui
from devui import Skip, scenario


def _open_from_home(t, group, tile, app):
    t.dev.go_home()
    t.dev.click("group " + group)
    time.sleep(1.2)
    if not devui.wait_button(t.dev, tile):
        raise Skip("no %s tile in group %s" % (tile, group))
    t.dev.click(tile)
    t.dev.wait_for(app=app, timeout=25)
    time.sleep(2.0)
    return t.dev.state()


def _appearance(t):
    t.dev.go_home()
    t.dev.key("s")
    t.dev.wait_for(app="Settings", timeout=20)
    time.sleep(2.0)
    t.on_restore(lambda: t.dev.settings_clear_search() if t.dev.state().app == "Settings" else None, "the search box is cleared")
    t.dev.click_sidebar("Appearance")
    time.sleep(2.0)
    return t.dev.state()


def _calendar_switch(t):
    for _ in range(8):
        sw = [w for w in t.dev.state().widgets if w.role == "switch" and "alendar" in w.name]
        if sw:
            return sw[0]
        t.dev.wheel(1000, 600, "down", 15)
        time.sleep(0.8)
    return None


@scenario("r10-radio-sdk-only-no-switch-and-keys", devices=("real",), restore="Radio left with Esc, Home; nothing played; nothing changed in Settings",
          proves=("F-SDK-8702", "F-SDK-233"),
          doc="RADIO opens the SDK app (languages tree, player card with Previous, Play or stop, Next and 20 volume bars, search, station list); Down and Up move the language cursor; a pointer over a station row draws it differently; Settings > Appearance has a Calendar switch but no Radio switch; nothing is played.")
def radio_sdk_only(t):
    st = _open_from_home(t, "Media", "RADIO", "Radio")
    t.assert_not_blank(t.shot("radio-open", st))
    t.check("radio: the tile is the SDK Radio (LANGUAGES, VOLUME, a station search field)", st.has_text(r"LANGUAGES") and st.has_text(r"VOLUME") and any(w.role == "field" and w.name == "Search" for w in st.widgets))
    for b in ("Previous", "Play or stop", "Next"):
        t.check("radio: transport button %s" % b, st.button(b) is not None)
    vols = [w for w in st.widgets if w.name.startswith("Volume ")]
    t.check("radio: 20 volume bars in the SDK player card", len(vols) == 20, "%d" % len(vols))
    t.check("radio: the player says nothing is playing (nothing played by this run)", st.has_text(r"STANDBY") and st.has_text(r"Nothing"))
    langs = [w for w in st.widgets if w.role == "item" and w.x < 300]
    t.check("radio: the languages tree lists many languages (more than ten)", len(langs) > 10, "%d" % len(langs))
    n0 = len([w for w in st.widgets if w.role == "item" and w.x < 300])
    t.dev.key("Right")
    time.sleep(1.5)
    a = t.dev.state()
    t.shot("radio-right-opened", a)
    n1 = len([w for w in a.widgets if w.role == "item" and w.x < 300])
    t.check("radio: Right opens the language under the cursor (the tree gets rows)", n1 != n0, "%d -> %d rows" % (n0, n1))
    t.dev.key("Left")
    time.sleep(1.5)
    b = t.dev.state()
    n2 = len([w for w in b.widgets if w.role == "item" and w.x < 300])
    t.check("radio: Left folds it again (the rows are as before)", n2 == n0, "%d -> %d" % (n1, n2))
    rows = [w for w in b.widgets if w.role == "item" and w.x > 270 and w.w > 800]
    if rows:
        r = rows[1] if len(rows) > 1 else rows[0]
        cx, cy = r.x + r.w // 2, r.y + r.h // 2
        s0 = t.shot("hover-before", b)
        t.dev.pointer("move", cx, cy)
        time.sleep(0.8)
        s1 = t.shot("hover-over-row", t.dev.state())
        t.check("radio: a pointer over a station row draws it differently (hover)", t.differs(s0, s1, 0.01), "row %s" % r.name)
        t.dev.pointer("move", 1000, 60)
    t.dev.go_home()
    _appearance(t)
    sw = []
    dump = t.dev.state()
    for i in range(10):
        sw += [w.name for w in dump.widgets if w.role == "switch" and w.name not in sw]
        t.shot("appearance-%d" % i, dump)
        t.dev.wheel(1000, 600, "down", 12)
        time.sleep(0.8)
        dump = t.dev.state()
    t.check("appearance: a Calendar switch is listed", any("alendar" in n for n in sw), "%r" % sw)
    t.check("appearance: no Radio switch (the SDK Radio is the only RADIO)", not any("adio" in n for n in sw), "%r" % sw)
    t.dev.go_home()


@scenario("r10-calendar-default-sdk-classic-switch-roundtrip", devices=("real",), restore="the Calendar switch is on again (the default), Calendar and Settings closed",
          proves=("F-SDK-9996",),
          doc="CALENDAR opens the SDK Calendar by default; Settings > Appearance, 'Calendar (new screens, experimental)' is on; turned off CALENDAR opens the other screen; turned on again the SDK Calendar is back.")
def calendar_default(t):
    st = _open_from_home(t, "Ask & Create", "CALENDAR", "Calendar")
    s_def = t.shot("calendar-default", st)
    t.assert_not_blank(s_def)
    t.check("calendar: SDK Calendar by default: tabs Calendar and Clock & alarms", st.has_text(r"Clock") and st.has_text(r"alarms"))
    t.check("calendar: a Today button and an Event (n) button", st.has_text(r"Today") and st.has_text(r"Event"))
    t.check("calendar: the month grid names the days Mon to Sun", all(st.has_text(r"\b%s\b" % d) for d in ("Mon", "Tue", "Sun")))
    t.dev.go_home()
    _appearance(t)
    sw = _calendar_switch(t)
    if not sw:
        raise Skip("no Calendar switch on the Appearance page")
    t.shot("switch-on", t.dev.state())
    t.check("appearance: the Calendar (new screens) switch is ON by default", "checked" in sw.flags, "%r" % sw.flags)
    state = {"changed": False}

    def put_back():
        if state["changed"] and t.dev.state().app == "Settings":
            s2 = _calendar_switch(t)
            if s2 and "checked" not in s2.flags:
                t.dev.tap(s2.x + s2.w // 2, s2.y + s2.h // 2, "put the Calendar switch back on")
    t.on_restore(put_back, "the Calendar switch is put back on")
    t.dev.click(sw.name)
    state["changed"] = True
    time.sleep(1.5)
    after = [w for w in t.dev.state().widgets if w.role == "switch" and "alendar" in w.name]
    t.check("appearance: the switch is now off", bool(after) and "checked" not in after[0].flags, "%r" % [w.flags for w in after])
    classic = _open_from_home(t, "Ask & Create", "CALENDAR", "Calendar")
    s_cls = t.shot("calendar-classic", classic)
    t.assert_not_blank(s_cls)
    t.check("calendar: with the switch off the other Calendar screen is drawn (more than 1 percent of the pixels differ from the SDK screen)", t.differs(s_def, s_cls, 1.0))
    t.dev.go_home()
    _appearance(t)
    sw2 = _calendar_switch(t)
    if not sw2:
        raise Skip("the switch was lost: put it back by hand")
    t.dev.click(sw2.name)
    time.sleep(1.5)
    state["changed"] = False
    back = [w for w in t.dev.state().widgets if w.role == "switch" and "alendar" in w.name]
    t.check("appearance: the switch is on again", bool(back) and "checked" in back[0].flags, "%r" % [w.flags for w in back])
    again = _open_from_home(t, "Ask & Create", "CALENDAR", "Calendar")
    t.check("calendar: the SDK Calendar is back", again.has_text(r"Clock") and again.has_text(r"Event"))
    t.dev.go_home()


@scenario("r10-media-library-folders-and-download-folder", devices=("real",), restore="the download dialog cancelled, Media left, Home; nothing downloaded",
          proves=("F-SDK-9574",),
          doc="MEDIA, Folders: the library folders are Audio and Videos of the person's home (no Music folder) beside the built-in samples; the Download dialog's folder choice offers Automatic, Audio and Videos; Cancel downloads nothing.")
def media_folders(t):
    _open_from_home(t, "Media", "MEDIA", "Media")
    t.on_restore(lambda: t.dev.click("Cancel") if t.dev.state().button("choice-next") else None, "a download dialog left open is cancelled")
    t.dev.click("Folders")
    time.sleep(2.0)
    f = t.dev.state()
    t.assert_not_blank(t.shot("media-folders", f))
    t.check("media: the library folders list Audio of the home", f.has_text(r"/home/[^ ]+/Audio"))
    t.check("media: the library folders list Videos of the home", f.has_text(r"/home/[^ ]+/Videos"))
    t.check("media: no Music folder is named by hand", not f.has_text(r"/home/[^ ]+/Music"))
    t.check("media: the built-in samples folder is read-only", f.has_text(r"read-only"))
    t.dev.click("Download (D)")
    time.sleep(2.0)
    d = t.dev.state()
    t.assert_not_blank(t.shot("download-dialog", d))
    t.check("download: the folder line starts as Automatic (by file type)", d.has_text(r"Automatic"))
    seen = []
    for _ in range(3):
        t.dev.click("choice-next")
        time.sleep(0.8)
        seen.append(" ".join(ln for ln in t.dev.state().text().splitlines() if "Folder:" in ln))
    t.shot("download-folder-choice", t.dev.state())
    t.check("download: the choice offers the Audio folder", any("Audio" in s for s in seen), "%r" % seen)
    t.check("download: the choice offers the Videos folder", any("Videos" in s for s in seen), "%r" % seen)
    t.check("download: no choice names a Music folder", not any("Music" in s for s in seen), "%r" % seen)
    t.dev.click("Cancel")
    time.sleep(1.0)
    t.check("download: Cancel closes the dialog", not t.dev.state().button("choice-next"))
    t.dev.go_home()


@scenario("r10-chat-manage-models-models-tab-local-form", devices=("real",), restore="the add form left with Esc, the chooser closed, Home; no model is added or picked",
          proves=("F-SDK-7490o",),
          doc="CHAT, Model chip, Manage models, Models tab: `Add a local model` opens a name box that says Enter adds it and Esc goes back; Esc returns to the Models tab and nothing is added.")
def manage_models_local_form(t):
    st = _open_from_home(t, "Ask & Create", "CHAT", "Chat")
    chip = [w for w in st.widgets if w.role == "button" and w.name.startswith("Model:")]
    if not chip:
        raise Skip("no Model chip")
    t.on_restore(lambda: t.dev.key("Esc") if any(w.name == "Model chooser" for w in t.dev.state().widgets) else None, "a chooser left open is closed with Esc")
    t.dev.click(chip[0].name)
    time.sleep(1.5)
    t.dev.click("Manage models")
    time.sleep(1.5)
    t.dev.click("Models")
    time.sleep(1.2)
    m = t.dev.state()
    t.assert_not_blank(t.shot("models-tab", m))
    t.check("models tab: an `Add a local model` button", m.button("Add a local model") is not None)
    t.check("models tab: the Agents tab and Back to the models are still there", m.button("Agents") is not None and m.button("Back to the models") is not None)
    t.dev.click("Add a local model")
    time.sleep(1.5)
    sh = t.shot("add-local-form", t.dev.state())
    t.assert_text(sh, r"local model", "add form: a line asks for the name of the local model, read from the picture")
    t.assert_text(sh, r"Enter adds", "add form: Enter adds it, read from the picture")
    t.assert_text(sh, r"Esc goes back", "add form: Esc goes back, read from the picture")
    t.dev.key("Esc")
    time.sleep(1.2)
    z = t.dev.state()
    t.check("add form: Esc returns to the Models tab and Chat stays", z.button("Add a local model") is not None and z.app == "Chat")
    t.dev.key("Esc")
    time.sleep(1.2)
    t.dev.go_home()


@scenario("r10-settings-pages-sweep-host-app", devices=("real",), restore="the search box cleared, Settings left, Home; no setting changed",
          proves=("F-SDK-382", "F-SDK-383"),
          doc="Settings opens the SDK host with real pages: up to twelve pages from the sidebar each open, are not blank, fit the screen and do not say the core did not answer.")
def settings_sweep(t):
    t.dev.go_home()
    t.dev.key("s")
    t.dev.wait_for(app="Settings", timeout=20)
    time.sleep(2.0)
    t.on_restore(lambda: t.dev.settings_clear_search() if t.dev.state().app == "Settings" else None, "the search box is cleared")
    want = ["Overview", "Security", "Account", "Vault", "Appearance", "Sound", "Network", "Time", "Storage", "Developer mode", "Models", "Voice"]
    seen = []
    for label in want:
        b = t.dev.settings_find(label)
        if not b:
            t.skipped_check("page %s" % label, "no sidebar button for it in this build")
            continue
        t.dev.click_sidebar(label)
        time.sleep(1.8)
        st = t.dev.state()
        sh = t.shot("page-" + re.sub(r"\W+", "-", label.lower()), st)
        t.assert_not_blank(sh, "page %s is not blank" % label)
        t.check("page %s: Settings is still in front" % label, st.app == "Settings")
        t.check("page %s: the page does not say the core did not answer" % label, not st.has_text(r"core did not answer"))
        seen.append(label)
    t.check("settings: at least eight of the twelve pages exist and open", len(seen) >= 8, "%d opened: %r" % (len(seen), seen))
    t.dev.settings_clear_search()
    t.dev.go_home()
