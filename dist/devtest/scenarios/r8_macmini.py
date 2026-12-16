"""Round 8 device scenarios (lane macmini-disk, Mac mini 2018 on a 3840x2160 screen): the new developer tools (wheel, finger drag, chords, a test surface of 1024x768,
whole widget lists) used on SDK apps. Each scenario draws on a 1024x768 test surface (the 4K screen shows the whole list at once, so nothing scrolls), puts the real
screen back at the end, and leaves every setting as it was. Nothing is installed, signed in, sent, saved or removed. Real device only.
Loaded by builtin_scenarios.load_python_scenarios."""
import re
import time

import devui
from devui import Skip, scenario

W, H = 1024, 768


def _surface(t):
    """Draw on a 1024x768 surface; the real screen comes back in the restore (registered BEFORE the change)."""
    t.on_restore(t.dev.reset_size, "the real screen size")
    t.dev.set_size(W, H, seconds=900)


def _items(st, role="item", xmin=0, xmax=10 ** 6):
    return [w for w in sorted(st.widgets, key=lambda w: (w.y, w.x)) if w.role == role and xmin <= w.x < xmax]


def _first(st, **kw):
    it = _items(st, **kw)
    return it[0].name if it else None


def _open_settings(t):
    t.dev.go_home()
    t.dev.key("s")
    t.dev.wait_for(app="Settings", timeout=20)
    time.sleep(1.5)


def _group(t, name, tile):
    """Home, the launcher group `name`, then the tile `tile` (the group tabs are buttons named `group NAME`)."""
    t.dev.go_home()
    st = t.dev.state()
    if st.button("group " + name):
        t.dev.click("group " + name)
        time.sleep(1.5)
    if not devui.wait_button(t.dev, tile):
        raise Skip("no %s tile in the group %s" % (tile, name))
    t.dev.click(tile)


@scenario("r8-settings-tree-wheel-finger-key", devices=("real",), restore="the tree is wheeled back to the top, the search box is cleared, the surface is reset, Home",
          proves=("F-SDK-340", "F-SDK-445", "F-SDK-740", "F-SDK-870"),
          doc="Settings page tree (an SDK scroll area) on a 1024x768 surface: the wheel, a finger drag (no click) and the Down key each move the tree and open no page; then the Models page: its 'Scroll bar' control follows the wheel in percent.")
def settings_tree(t):
    _surface(t)
    _open_settings(t)
    top = _first(t.dev.state(), xmax=300)
    t.check("the tree starts at its first page", top == "Overview", top)
    wipe = lambda: (t.dev.wheel(120, 400, "up", 50), None)[1]
    t.on_restore(wipe, "wheel the tree back to the top")
    hint = "Choose a page on the left."

    def stays(label):
        st = t.dev.state()
        t.check("%s: still Settings with no page opened" % label, st.app.lower() == "settings" and st.has_text(re.escape(hint)), "app %s" % st.app)

    # wheel
    t.dev.wheel(120, 400, "down", 5)
    st = t.dev.state()
    moved = _first(st, xmax=300)
    t.for_rows("F-SDK-340", "F-SDK-870")
    t.check("wheel down 5 moves the tree (first row changed)", moved != top, "%s -> %s" % (top, moved))
    t.shot("after-wheel", st)
    stays("wheel")
    t.dev.wheel(120, 400, "up", 50)
    t.check("wheel up 50 brings the tree back to the top", _first(t.dev.state(), xmax=300) == top, "")
    # finger drag over the rows (starts on a row: must scroll, never click)
    t.for_rows("F-SDK-445", "F-SDK-740", "F-SDK-340", "F-SDK-870")
    t.dev.drag(120, 600, 120, 200, ms=400, finger=True)
    st = t.dev.state()
    moved = _first(st, xmax=300)
    t.check("a finger drag up over the rows moves the tree", moved != top, "%s -> %s" % (top, moved))
    stays("finger drag")
    t.dev.drag(120, 200, 120, 700, ms=400, finger=True)
    back = _first(t.dev.state(), xmax=300)
    t.check("a finger drag down brings it back to the top", back == top, back)
    stays("finger drag back")
    # keyboard: Down in the search box follows the selection and scrolls the tree
    t.for_rows("F-SDK-340", "F-SDK-870")
    for _ in range(30):
        t.dev.key("down")
    moved = _first(t.dev.state(), xmax=300)
    t.check("the Down key (30 presses) scrolls the tree", moved != top, "%s -> %s" % (top, moved))
    t.dev.wheel(120, 400, "up", 50)
    # a page with a scroll bar: Models, through the search box
    t.for_rows("F-SDK-340")
    t.dev.click("Search")
    t.on_restore(lambda: _clear_search(t), "clear the search box")
    t.dev.text("Models")
    time.sleep(1.5)
    st = t.dev.state()
    row = [w for w in st.widgets if w.role in ("item", "button") and w.x < 300 and w.name == "Models"]
    if not row:
        raise Skip("no Models page found by the search")
    t.dev.tap(row[0].x + 20, row[0].y + 8, label="Models")
    time.sleep(2.5)
    st = t.dev.state()
    bar = st.widget("Scroll bar")
    t.check("the Models page has a control named 'Scroll bar' with a percent value", bar is not None and "percent" in bar.value, bar and bar.value)
    if bar is not None:
        before = bar.value
        t.dev.wheel(600, 300, "down", 6)
        st2 = t.dev.state()
        after = st2.widget("Scroll bar")
        t.check("the wheel moves the page and the scroll bar's percent follows", after is not None and after.value != before, "%s -> %s" % (before, after and after.value))
        t.shot("models-scrolled", st2)
        t.dev.wheel(600, 300, "up", 20)
        again = t.dev.state().widget("Scroll bar")
        t.check("the wheel up puts the bar back", again is not None and again.value == before, again and again.value)


def _clear_search(t):
    st = t.dev.try_state()
    if st and st.app.lower() == "settings" and st.button("Clear"):
        t.dev.click("Clear")


@scenario("r8-radio-two-regions-wheel-finger", devices=("real",), restore="both lists wheeled back to the top; the language stays as it was; the surface is reset; Home",
          proves=("F-SDK-340", "F-SDK-740", "F-SDK-870"),
          doc="RADIO on a 1024x768 surface: the wheel over the languages list moves the languages and not the stations, the wheel over the stations moves the stations and not the languages, and a finger drag over the languages scrolls without choosing one. No station is played.")
def radio_regions(t):
    _surface(t)
    _group(t, "Media", "RADIO")
    t.dev.wait_for(app="Radio", timeout=25)
    time.sleep(3)
    st = t.dev.state()
    langs = lambda s: _first(s, xmax=190)
    stats = lambda s: _first(s, xmin=190)
    sel = lambda s: [w.name for w in _items(s, xmax=190) if "selected" in w.flags]
    l0, s0, sel0 = langs(st), stats(st), sel(st)
    if not l0 or not s0:
        raise Skip("the radio screen shows no language list or no station list (no network?)")
    t.on_restore(lambda: (t.dev.wheel(100, 400, "up", 50), t.dev.wheel(600, 450, "up", 50)), "wheel both lists to the top")
    t.shot("start", st)
    t.for_rows("F-SDK-340", "F-SDK-870")
    t.dev.wheel(100, 400, "down", 5)
    st = t.dev.state()
    t.check("wheel over the languages moves the languages", langs(st) != l0, "%s -> %s" % (l0, langs(st)))
    t.check("...and not the stations", stats(st) == s0, "%s -> %s" % (s0, stats(st)))
    t.dev.wheel(100, 400, "up", 50)
    t.dev.wheel(600, 450, "down", 5)
    st = t.dev.state()
    t.check("wheel over the stations moves the stations", stats(st) != s0, "%s -> %s" % (s0, stats(st)))
    t.check("...and not the languages", langs(st) == l0, "%s -> %s" % (l0, langs(st)))
    t.dev.wheel(600, 450, "up", 50)
    t.for_rows("F-SDK-740", "F-SDK-340", "F-SDK-870")
    t.dev.drag(100, 500, 100, 150, ms=400, finger=True)
    st = t.dev.state()
    t.check("a finger drag over the languages scrolls them", langs(st) != l0, "%s -> %s" % (l0, langs(st)))
    t.check("...and selects no other language (what is selected in view is still the old choice, or nothing in view)", set(sel(st)) <= set(sel0), "%s -> %s" % (sel0, sel(st)))
    t.check("...and leaves the stations where they were", stats(st) == s0, "%s -> %s" % (s0, stats(st)))
    t.shot("after-finger", st)
    t.dev.wheel(100, 400, "up", 50)
    time.sleep(1.5)
    now = sel(t.dev.state())
    t.check("back at the top the selected language is the one it was", now == sel0, "%s -> %s" % (sel0, now))


@scenario("r8-store-installed-wheel", devices=("real",), restore="the list is wheeled back to the top and the tab is put back to Discover; the surface is reset; Home",
          proves=("F-SDK-870",),
          doc="STORE, Installed (a tile grid) on a 1024x768 surface: the wheel scrolls the grid and opens nothing.")
def store_wheel(t):
    _surface(t)
    _group(t, "Devices & System", "STORE")
    t.dev.wait_for(app="Store", timeout=25)
    time.sleep(2)
    t.dev.click("Installed")
    time.sleep(2)
    t.on_restore(lambda: _store_discover(t), "back to the Discover tab")
    st = t.dev.state()
    top = _first(st)
    if not top:
        raise Skip("nothing installed is listed")
    t.dev.wheel(500, 400, "down", 8)
    st = t.dev.state()
    t.check("the wheel moves the grid (first tile changed)", _first(st) != top, "%s -> %s" % (top, _first(st)))
    t.check("and the Store is still on its Installed list (no details page)", st.app.lower() == "store" and st.widget("Installed", "tab") is not None, "")
    t.shot("scrolled", st)
    t.dev.wheel(500, 400, "up", 50)
    t.check("the wheel up brings the first tile back", _first(t.dev.state()) == top, "")


def _store_discover(t):
    st = t.dev.try_state()
    if st and st.app.lower() == "store" and st.button("Discover"):
        t.dev.wheel(500, 400, "up", 50)
        t.dev.click("Discover")


@scenario("r8-chat-keys-and-model-chooser-chords", devices=("real",), restore="Chats and My documents toggled back to how they were, the chooser closed with Cancel, the surface reset, Home",
          proves=("F-SDK-313", "F-SDK-8903"),
          doc="CHAT: Ctrl+W shows and hides the list of chats, Ctrl+D My documents, Ctrl+P opens the model chooser, and in the chooser Ctrl+1 to Ctrl+5 pick All, Claude, GPT, Gemini and Local (the list changes to the models of that vendor). Nothing is chosen, sent or saved.")
def chat_keys(t):
    _surface(t)
    t.dev.go_home()
    if not t.dev.state().button("dock CHAT"):
        raise Skip("no CHAT on the dock")
    t.dev.click("dock CHAT")
    t.dev.wait_for(app="Chat", timeout=25)
    time.sleep(2)

    def flag(name):
        w = t.dev.state().widget(name, "button")
        return None if w is None else ("checked" in w.flags)

    chats0, docs0 = flag("Chats"), flag("My documents")
    t.on_restore(lambda: _chat_back(t, chats0, docs0), "Chats / My documents back, chooser closed")
    t.for_rows("F-SDK-313")
    if chats0 is not None:
        t.dev.chord("ctrl+w")
        t.check("Ctrl+W flips the Chats list", flag("Chats") == (not chats0), "%s -> %s" % (chats0, flag("Chats")))
        t.dev.chord("ctrl+w")
        t.check("a second Ctrl+W flips it back", flag("Chats") == chats0, "")
    if docs0 is not None:
        t.dev.chord("ctrl+d")
        t.check("Ctrl+D flips My documents", flag("My documents") == (not docs0), "%s -> %s" % (docs0, flag("My documents")))
        t.dev.chord("ctrl+d")
        t.check("a second Ctrl+D flips it back", flag("My documents") == docs0, "")
    t.dev.chord("ctrl+p")
    st = t.dev.state()
    t.check("Ctrl+P opens the model chooser", st.widget("Close the model chooser") is not None, "")
    t.shot("chooser", st)

    def vendor_models():
        s = t.dev.state()
        return [w.name for w in _items(s, xmin=0) if re.match(r"^(Claude|GPT|Gemini) ", w.name)]

    t.for_rows("F-SDK-8903")
    t.dev.chord("ctrl+2")
    claude = vendor_models()
    t.check("Ctrl+2 (Claude): only Claude models are listed", bool(claude) and all(n.startswith("Claude ") for n in claude), claude[:3])
    t.dev.chord("ctrl+3")
    gpt = vendor_models()
    t.check("Ctrl+3 (GPT): only GPT models are listed", bool(gpt) and all(n.startswith("GPT ") for n in gpt), gpt[:3])
    t.dev.chord("ctrl+4")
    gem = vendor_models()
    t.check("Ctrl+4 (Gemini): only Gemini models are listed", bool(gem) and all(n.startswith("Gemini ") for n in gem), gem[:3])
    t.dev.chord("ctrl+1")
    names = [w.name for w in _items(t.dev.state())]
    t.check("Ctrl+1 (All): the provider rows are back", "Settings model" in names, names[:4])
    t.shot("all-again", t.dev.state())


def _chat_back(t, chats0, docs0):
    st = t.dev.try_state()
    if st is None or st.app.lower() != "chat":
        return
    if st.button("Cancel"):
        t.dev.click("Cancel")
        time.sleep(1)
    for name, key, was in (("Chats", "ctrl+w", chats0), ("My documents", "ctrl+d", docs0)):
        w = t.dev.state().widget(name, "button")
        if was is not None and w is not None and ("checked" in w.flags) != was:
            t.dev.chord(key)


def _open_add_provider(t):
    _open_settings(t)
    t.dev.click("Search")
    t.on_restore(lambda: _models_back(t), "cancel the form, clear the search")
    t.dev.text("Models")
    time.sleep(1.5)
    st = t.dev.state()
    row = [w for w in st.widgets if w.role in ("item", "button") and w.x < 300 and w.name == "Models"]
    if not row:
        raise Skip("no Models page found by the search")
    t.dev.tap(row[0].x + 20, row[0].y + 8, label="Models")
    time.sleep(2.5)
    if not t.dev.state().button("+ Add provider"):
        raise Skip("no Add provider button on the Models page")
    t.dev.click("+ Add provider")
    time.sleep(2)


def _models_back(t):
    st = t.dev.try_state()
    if st is None or st.app.lower() != "settings":
        return
    if st.button("Cancel"):
        t.dev.click("Cancel")
        time.sleep(1)
    if t.dev.state().button("Clear"):
        t.dev.click("Clear")


@scenario("r8-models-add-provider-dropdown", devices=("real",), restore="the form is left with Cancel (nothing saved), the search box is cleared, the surface is reset, Home",
          proves=("F-SDK-9660",),
          doc="Settings, Models, Add provider: the Type box is a searchable drop down: it opens with named options, typing filters them, Down and Enter take one and the box shows it. Cancel; nothing is saved.")
def provider_dropdown(t):
    _surface(t)
    _open_add_provider(t)
    st = t.dev.state()
    typ = st.widget("Type", "field")
    t.check("the Add form has a Type box holding its default", typ is not None and typ.value != "", typ and typ.value)
    first = typ.value
    t.dev.click("Type")
    time.sleep(1.2)
    st = t.dev.state()
    typ = st.widget("Type", "field")
    opts = [w.name for w in st.widgets if w.name.startswith("Option ")]
    t.check("a click opens it (expanded) and lists named options", typ is not None and "expanded" in typ.flags and len(opts) >= 3, "%s %s" % (typ and typ.flags, opts[:3]))
    t.shot("open", st)
    t.dev.text("open")
    time.sleep(1.2)
    st = t.dev.state()
    opts = [w.name for w in st.widgets if w.name.startswith("Option ")]
    t.check("typing 'open' filters the list to options holding it", bool(opts) and all("open" in o.lower() for o in opts), opts)
    t.check("...and drops the others (fewer than before)", len(opts) < 6, len(opts))
    t.dev.key("down")
    t.dev.key("enter")
    time.sleep(1.5)
    st = t.dev.state()
    typ = st.widget("Type", "field")
    t.check("Down then Enter take the second match and the box shows it", typ is not None and typ.value == "OpenRouter" and "expanded" not in typ.flags, typ and (typ.value, typ.flags))
    t.shot("chosen", st)
    t.check("the choice is not saved by that: the form is still open with Save", st.button("Save") is not None, "")


@scenario("r8-models-add-provider-eye", devices=("real",), restore="the form is left with Cancel (nothing saved), the search box is cleared, the surface is reset, Home",
          proves=("F-SDK-7530", "F-SDK-7531"),
          doc="Settings, Models, Add provider: the API key box has an eye button named 'Show password'; a tap on it turns it into 'Hide password' (the key is never typed or read). KI-19101: the box's own hit region covers the eye, so the tap does nothing.")
def provider_eye(t):
    _surface(t)
    _open_add_provider(t)
    st = t.dev.state()
    eye = st.widget("Show password", "button")
    box = st.widget("API key", "field")
    if eye is None or box is None:
        raise Skip("the form has no secret box with an eye")
    t.check("the API key box lists its value as [hidden] and has an eye named Show password", box.value == "[hidden]", box.value)
    cx, cy = eye.x + eye.w // 2, eye.y + eye.h // 2
    covered = st.widget_at(cx, cy)
    t.check("the topmost control at the middle of the eye is the eye (not the box)", covered is not None and covered.name == "Show password", covered and covered.name)
    t.dev.tap(cx, cy, label="eye")
    time.sleep(1.2)
    st = t.dev.state()
    t.check("after a tap on the eye its name is 'Hide password'", st.widget("Hide password", "button") is not None, [w.name for w in st.widgets if "password" in w.name.lower()])
    t.shot("after-eye-tap", st)


def _back_button(st):
    bs = [b for b in st.buttons if b.label == "Back" and b.x < 120]
    return bs[0] if bs else None


@scenario("r8-store-installed-tile-carry", devices=("real",), restore="the view is cycled back to what it was, an opened details page is left with Back, the list is wheeled to the top, the tab is put back to Discover, the surface is reset, Home",
          proves=("F-SDK-8623", "F-SDK-7442", "F-APPSTORE-26"),
          doc="STORE, Installed, view My groups (a tile grid): a mouse drag with a 700 ms hold from the second tile onto the first should carry it and change the order. KI-19100: today the press opens the tile's details instead.")
def store_carry(t):
    _surface(t)
    _group(t, "Devices & System", "STORE")
    t.dev.wait_for(app="Store", timeout=25)
    time.sleep(2)
    t.dev.click("Installed")
    time.sleep(2)
    t.on_restore(lambda: _store_discover(t), "back to the Discover tab")
    views = ["Flat", "My groups", "Category", "Type", "Catalog"]
    st = t.dev.state()
    cur = [w.name[6:] for w in st.widgets if w.name.startswith("View: ")]
    if not cur or cur[0] not in views:
        raise Skip("no View button on the Installed tab")
    start = cur[0]

    def to_view(want):
        for _ in range(6):
            s = t.dev.state()
            now = [w.name[6:] for w in s.widgets if w.name.startswith("View: ")]
            if now and now[0] == want:
                return True
            t.dev.click("View:")
            time.sleep(1.5)
        return False

    t.on_restore(lambda: to_view(start), "the view back to %s" % start)
    t.check("the My groups view can be reached", to_view("My groups"), "")
    st = t.dev.state()
    tiles = [w for w in _items(st) if w.role == "item" and w.w > 100 and w.h > 60]
    if len(tiles) < 2 or tiles[0].y != tiles[1].y:
        raise Skip("fewer than two tiles on the first row")
    a, b = tiles[0], tiles[1]
    names = [w.name for w in tiles[:6]]
    t.shot("before", st)
    t.dev.drag(b.x + b.w // 2, b.y + b.h // 2 - 20, a.x + a.w // 2, a.y + a.h // 2 - 20, hold=700, ms=900)
    time.sleep(2)
    st = t.dev.state()
    bk = _back_button(st)
    if bk is not None:
        t.shot("details-opened", st)
        t.note("the press opened the details page of the tile instead of carrying it")
        t.dev.tap(bk.x + bk.w // 2, bk.y + bk.h // 2, label="Back")
        time.sleep(2)
        st = t.dev.state()
    after = [w.name for w in [w for w in _items(st) if w.w > 100 and w.h > 60][:6]]
    t.check("a held press and carry moved the second tile before the first", after[:2] == [names[1], names[0]], "%s -> %s" % (names[:3], after[:3]))
    t.check("a held press and carry did not open the tile's details page", bk is None, "details page opened" if bk is not None else "")
    if after[:2] == [names[1], names[0]]:
        # put it back by the same carry
        a2, b2 = [w for w in _items(st) if w.w > 100 and w.h > 60][:2]
        t.dev.drag(b2.x + b2.w // 2, b2.y + b2.h // 2 - 20, a2.x + a2.w // 2, a2.y + a2.h // 2 - 20, hold=700, ms=900)
        time.sleep(2)
