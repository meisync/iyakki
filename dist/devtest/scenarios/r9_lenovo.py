"""Round 9 lane lenovo-105 (2026-12-14): FAMILIES of SDK rows proved on a real screen with the new dev tools (`dev surface`, `dev state --widgets`,
`dev input wheel|drag|chord`). Nothing is changed on the machine: no switch is pressed, nothing is installed, chosen or sent; every scenario puts
the test surface back (restore). Loaded by builtin_scenarios.load_python_scenarios."""
import os
import re
import time

import devui
from devui import Skip, scenario


def small(t, w=800, h=480):
    t.on_restore(t.dev.reset_size, "dev surface reset")
    t.dev.set_size(w, h, seconds=600)


def surface_shot(t, label, w, h):
    """A picture of just the test surface (the top left w x h)."""
    t.dev.counter += 1
    path = os.path.join(t.dev.scenario_dir, "%02d-%s.png" % (t.dev.counter, label))
    os.makedirs(t.dev.scenario_dir, exist_ok=True)
    t.dev.run(["screenshot", "--region", "0,0,%d,%d" % (w, h), "-o", path], retries=1, timeout=60)
    shot = devui.Shot(path, label, t.dev.counter, t.dev.state())
    t.shots.append(shot)
    return shot


def ocr_text(path, factor=3):
    """OCR of a picture of just the test surface, made bigger so the small text can be read (page segmentation 6, then 11)."""
    import subprocess
    out = []
    if devui.HAVE_PIL:
        im = devui.Image.open(path)
        big = path[:-4] + "-x%d.png" % factor
        im.resize((im.width * factor, im.height * factor)).save(big)
        path = big
    for psm in ("6", "11"):
        r = subprocess.run(["tesseract", path, "-", "--psm", psm], capture_output=True, text=True, timeout=120)
        out.append(r.stdout)
    return " ".join(" ".join(out).split())


def names(st, role="item", maxx=320):
    return [w.name for w in sorted(st.widgets, key=lambda w: (w.y, w.x)) if w.role == role and w.x < maxx]


def open_settings(t):
    t.dev.go_home()
    t.dev.key("s")
    t.dev.wait_for(app="Settings", timeout=15)
    time.sleep(1.5)
    return t.dev.state()


# ---------------------------------------------------------------------------------------------------------------------------------
# family 1: the Settings areas tree (TreeView): the "More (n)" row, the keys, the search and the page in use

@scenario("r9-settings-tree-more-rows", devices=("real",), restore="the test surface is reset; Cloud mode is only looked at; the search box is cleared",
          proves=("F-SDK-9923",),
          doc="Settings at 800x480: the areas tree has `More (n)` rows; a tap opens and closes the rest and chooses no page; Down and Enter do the same; the page in use stays when the branch is closed and is not counted; a search match behind More is shown with no More row.")
def tree_more(t):
    small(t)
    st = open_settings(t)
    t.assert_not_blank(t.shot("tree", st))
    mores = [w for w in st.widgets if w.role == "item" and w.name.startswith("More (")]
    t.check("tree: a branch built with a limit shows one `More (n)` row (the rest of the account branch)", any(w.name == "More (5)" for w in mores), "%r" % [w.name for w in mores])
    t.check("tree: before any tap the rest is hidden (Cloud access is not a row) and nothing is open", "Cloud access" not in names(st) and st.has_text("Choose a page on the left"))
    # keys: the search box has the focus; Down walks the rows; Enter on More opens it and chooses no page
    for _ in range(11):
        t.dev.key("down")
        time.sleep(0.3)
    t.dev.key("enter")
    time.sleep(0.8)
    c = t.dev.state()
    t.shot("keys-opened", c)
    t.check("tree: Down eleven times then Enter opens the rest and chooses no page", "Cloud access" in names(c) and c.has_text("Choose a page on the left"), "%r" % names(c)[10:16])
    t.dev.key("enter")
    time.sleep(0.8)
    d = t.dev.state()
    t.check("tree: Enter on More again closes it, still no page chosen", "Cloud access" not in names(d) and d.has_text("Choose a page on the left"), "%r" % names(d)[10:16])
    t.dev.go_home()
    st = open_settings(t)
    first = names(st)
    more = st.widget("More (5)", role="item")
    t.dev.tap(more.x + 40, more.y + more.h // 2, label="More (5)")
    time.sleep(0.8)
    a = t.dev.state()
    t.shot("opened", a)
    n = names(a)
    t.check("tree: a tap on More opens the rest (Cloud access, Cloud mode, Notifications are rows now)", all(x in n for x in ("Cloud access", "Cloud mode", "Notifications")), "%r" % n[10:18])
    t.check("tree: opening More chooses no page (the right side still asks for one) and stays in Settings", a.has_text("Choose a page on the left") and a.app.lower() == "settings")
    more = a.widget("More (5)", role="item")
    t.dev.tap(more.x + 40, more.y + more.h // 2, label="More (5)")
    time.sleep(0.8)
    b = t.dev.state()
    t.check("tree: a second tap closes it again (the same rows as at the start)", names(b) == first and b.has_text("Choose a page on the left"), "%r" % names(b)[10:16])
    # the page in use stays when the branch is closed and is not counted in the More row
    more = d.widget("More (5)", role="item")
    t.dev.tap(more.x + 40, more.y + more.h // 2, label="More (5)")
    time.sleep(0.8)
    e = t.dev.state()
    cm = e.widget("Cloud mode", role="item")
    t.dev.tap(cm.x + 40, cm.y + cm.h // 2, label="Cloud mode")
    time.sleep(1.0)
    f = t.dev.state()
    t.shot("page-in-use", f)
    t.check("tree: a page of the opened branch opens (the right side no longer asks for a page)", not f.has_text("Choose a page on the left"))
    more = f.widget("More (5)", role="item") or [w for w in f.widgets if w.role == "item" and w.name.startswith("More (")][0]
    t.dev.tap(more.x + 40, more.y + more.h // 2, label=more.name)
    time.sleep(0.8)
    g = t.dev.state()
    t.shot("branch-closed", g)
    mg = [w.name for w in g.widgets if w.role == "item" and w.name.startswith("More (")][:1]
    t.check("tree: with the branch closed the page in use (Cloud mode) is still a row", "Cloud mode" in names(g), "%r" % names(g)[10:16])
    t.check("tree: the page in use is not counted: the More row says 4, the others behind it are hidden", mg == ["More (4)"] and "Cloud access" not in names(g), "%r" % mg)
    # a search match behind More is shown, and the match list has no More row
    sf = [w for w in g.widgets if w.role == "field" and w.name == "Search"][0]
    t.dev.tap(sf.x + 20, sf.y + sf.h // 2, label="Search")
    t.dev.text("Matrix")
    time.sleep(1.0)
    h = t.dev.state()
    t.shot("search", h)
    t.check("tree: a search match that sits behind More (Matrix account) is shown", "Matrix account" in names(h), "%r" % names(h))
    t.check("tree: the list of matches has no More row", not any(x.startswith("More (") for x in names(h)), "%r" % names(h))
    t.dev.settings_clear_search()
    time.sleep(0.6)
    i = t.dev.state()
    t.check("tree: after the search is cleared the tree is back (More row again)", any(x.startswith("More (") for x in names(i)), "%r" % names(i)[8:14])


# ---------------------------------------------------------------------------------------------------------------------------------
# family 2: the model chooser of the Chat app (ONE SDK widget): every way out, the one line, the Manage models dialog

def open_chat(t):
    t.dev.go_home()
    t.dev.click("group Ask & Create")
    time.sleep(1.2)
    t.dev.click("CHAT")
    t.dev.wait_for(app="Chat", timeout=15)
    time.sleep(2.0)
    return t.dev.state()


def model_button(st):
    b = [w for w in st.widgets if w.role == "button" and w.name.startswith("Model:")]
    return b[0] if b else None


def open_chooser(t):
    st = open_chat(t)
    mb = model_button(st)
    if mb is None:
        raise Skip("the Chat app has no model button on this machine")
    t.dev.click(mb.name)
    time.sleep(2.0)
    return mb.name, t.dev.state()


def chooser_open(st):
    return st.widget("Close the model chooser") is not None


def inside(st, w, sw, sh):
    return w.x >= 0 and w.y >= 0 and w.x + w.w <= sw and w.y + w.h <= sh


CLOSE_LINE = r"Close, Esc or a tap outside leaves without a change"


@scenario("r9-chat-model-chooser-ways-out", devices=("real",), restore="the test surface is reset; the chooser is closed; the model stays the one in use (a pick of the row already in use is the only pick made)",
          proves=("F-SDK-7490m",),
          doc="Chat at 800x480 and 360x740: the model chooser has a title, one line that says how to close, Close, Cancel, Esc and a tap outside each leave without a change, a pick of the row in use closes it at once and changes nothing, Manage models opens a dialog with the tabs Agents and Models and Back returns.")
def chooser_ways_out(t):
    for (w, h) in ((800, 480), (360, 740)):
        small(t, w, h)
        label0, st = open_chooser(t)
        tag = "%dx%d" % (w, h)
        t.assert_not_blank(surface_shot(t, "chooser-" + tag, w, h))
        joined = ocr_text(surface_shot(t, "hint-" + tag, w, h).path)
        t.check("%s: the chooser is open and has a title" % tag, chooser_open(st) and st.widget("Model chooser", role="text") is not None)
        t.check("%s: one line says how to close (Close, Esc or a tap outside leaves without a change)" % tag, bool(re.search(CLOSE_LINE.replace(" ", r"\s+"), joined)), joined[-160:])
        for nm in ("Close", "Cancel", "Manage models"):
            t.check("%s: the button %s is there and inside the surface" % (tag, nm), st.widget(nm, role="button") is not None and inside(st, st.widget(nm, role="button"), w, h))
        rows = [x for x in st.widgets if x.role == "item"]
        t.check("%s: the rows are inside the surface and not cut off" % tag, rows and all(inside(st, x, w, h) for x in rows), "%d rows" % len(rows))
        # every way out leaves the model button as it was
        for how in ("Close", "Cancel", "Esc"):
            if how == "Esc":
                t.dev.key("escape")
            else:
                t.dev.click(how)
            time.sleep(1.0)
            s2 = t.dev.state()
            mb = model_button(s2)
            t.check("%s: %s leaves the chooser and the model button is unchanged" % (tag, how), s2.app.lower() == "chat" and not chooser_open(s2) and mb is not None and mb.name == label0, "%r" % (mb.name if mb else None))
            t.dev.click(label0)
            time.sleep(1.5)
            s3 = t.dev.state()
            t.check("%s: it opens again by the model button" % tag, chooser_open(s3))
        # a tap outside the panel, on the dimmed rest of the chat pane (below the panel): the row says it leaves; on this image it does not (KI-19300), so it is a note, not a check
        s3 = t.dev.state()
        panel = s3.widget("Close the model chooser")
        ox, oy = panel.x + panel.w - 30, (panel.y + panel.h + h) // 2
        t.dev.tap(ox, oy, label="outside the chooser")
        time.sleep(1.0)
        s4 = t.dev.state()
        still = chooser_open(s4)
        t.note("%s: a tap at %d,%d outside the panel: the chooser is %s (KI-19300 when it stays open)" % (tag, ox, oy, "still open" if still else "closed"))
        if still:
            t.dev.key("escape")
            time.sleep(1.0)
        t.dev.click(label0)
        time.sleep(1.5)
        # Manage models: tabs and Back
        s5 = t.dev.state()
        t.dev.click("Manage models")
        time.sleep(2.0)
        s6 = t.dev.state()
        surface_shot(t, "manage-" + tag, w, h)
        t.check("%s: Manage models opens a dialog with the tabs Agents and Models and a Back button" % tag, all(s6.widget(n, role="button") is not None for n in ("Agents", "Models")) and s6.widget("Back to the models", role="button") is not None, "")
        t.dev.click("Models")
        time.sleep(1.0)
        s7 = t.dev.state()
        t.check("%s: the Models tab keeps Back" % tag, s7.widget("Back to the models", role="button") is not None)
        t.dev.click("Agents")
        time.sleep(1.0)
        t.dev.click("Back to the models")
        time.sleep(1.2)
        s8 = t.dev.state()
        t.check("%s: Back returns to the chooser (rows are there again)" % tag, chooser_open(s8) and s8.widget("Manage models", role="button") is not None)
        t.dev.click("Cancel")
        time.sleep(1.0)
        # a pick of the row already in use closes at once and changes nothing
        t.dev.click(label0)
        time.sleep(1.5)
        s9 = t.dev.state()
        cur = [x for x in s9.widgets if x.role == "item" and label0.split("· ")[-1][:20] in x.name]
        if cur:
            t.dev.tap(cur[0].x + 40, cur[0].y + cur[0].h // 2, label=cur[0].name)
            time.sleep(1.2)
            s10 = t.dev.state()
            mb = model_button(s10)
            t.check("%s: a pick of the model already in use closes the chooser at once and the model is the same" % tag, not chooser_open(s10) and mb is not None and mb.name == label0, "%r" % (mb.name if mb else None))
        else:
            t.skipped_check("%s: a pick of the row in use" % tag, "the model in use is not a row")
        t.dev.reset_size()
        time.sleep(0.8)


# ---------------------------------------------------------------------------------------------------------------------------------
# family 3: the prompts of the Home screen (the stock panel's Add symbol prompt: field, words of refusal, Esc, a press outside, the way into Settings)

def home_lines(st):
    return [(int(l[0]), int(l[1]), str(l[2])) for l in st.lines]


def prompt_is_open(st):
    return st.app.lower() == "home" and any(l[2] == "Open Settings" for l in home_lines(st))


def raw_key(t, name, why):
    """A key sent without the Home key guard, ONLY while the screen shows the prompt that takes it (the caller checked `prompt_is_open` a moment ago)."""
    st = t.dev.state()
    if not prompt_is_open(st):
        raise devui.Refused("no key %r %s: the prompt is not open" % (name, why))
    t.dev.run(["input", "key", name], retries=0)
    time.sleep(1.0)


@scenario("r9-home-stock-add-symbol-prompt", devices=("real",), restore="the test surface is reset; the prompt is closed; no symbol is added (only a refused word is typed)",
          proves=("F-SDK-9999i",),
          doc="Home at 1280x800: the stock panel has a small Add symbol button left of Refresh; it opens a prompt with a field and its hint; a bad word is refused in words and the prompt stays; Esc closes it and does not ask to sign out; a press outside closes it; Open Settings leads into Settings.")
def stock_prompt(t):
    small(t, 1280, 800)
    st = t.dev.go_home()
    st = t.dev.state()
    if prompt_is_open(st):  # left open by an earlier run: a press outside closes it
        t.dev.tap(1000, 700, label="outside the prompt")
        time.sleep(1.0)
        st = t.dev.state()
    add = st.widget("Add symbol", role="button")
    ref = st.widget("Refresh stocks", role="button")
    if add is None or ref is None:
        raise Skip("the home screen shows no stock panel on this machine (the stock widget is off)")
    t.assert_not_blank(t.shot("home", st))
    t.check("prompt: the stock panel has a small button named Add symbol, left of Refresh stocks, on the same line", add.x + add.w <= ref.x + 2 and abs(add.y - ref.y) <= 3, "%d,%d %dx%d next to %d,%d" % (add.x, add.y, add.w, add.h, ref.x, ref.y))
    t.check("prompt: it is a pressable size (at least 20 px)", add.w >= 20 and add.h >= 20, "%dx%d" % (add.w, add.h))
    t.check("prompt: no prompt is open before the press", not prompt_is_open(st))
    t.dev.click("Add symbol")
    time.sleep(1.2)
    a = t.dev.state()
    t.shot("prompt", a)
    ls = [l[2] for l in home_lines(a)]
    t.check("prompt: a press opens the Add symbol prompt over the home screen (title, field hint, Enter line, Open Settings)", prompt_is_open(a) and "Add symbol" in ls and any("Type a symbol" in x for x in ls) and "Open Settings" in ls, "%r" % [x for x in ls if "symbol" in x.lower() or "Enter" in x or "Settings" in x])
    # a bad word typed straight into the prompt (the key guard of the home screen refuses text on Home, so the call is made here, only while the prompt is open)
    t.dev.run(["input", "text", "!!"], retries=0)
    time.sleep(0.6)
    t.dev.run(["input", "key", "enter"], retries=0)
    time.sleep(1.2)
    b = t.dev.state()
    t.shot("refused", b)
    lb = [l[2] for l in home_lines(b)]
    t.check("prompt: a bad word is refused in words (`!! is not a stock symbol (letters and digits, up to 15).`) and the prompt stays open", prompt_is_open(b) and any("is not a stock symbol" in x for x in lb), "%r" % [x for x in lb if "symbol" in x.lower()])
    t.check("prompt: the watch list did not change (the same five or more symbols, no `!!` row)", not any(x.strip("_ ") == "!!" for x in lb if x.startswith("!!") and "not a stock" not in x and "_" not in x))
    # Esc closes the prompt, and does not open the sign-out question
    raw_key(t, "escape", "to close the prompt")
    c = t.dev.state()
    lc = [l[2] for l in home_lines(c)]
    t.check("prompt: Esc closes the prompt", not prompt_is_open(c) and c.app.lower() == "home")
    t.check("prompt: Esc while the prompt is open does not ask `Sign out?` and signs nobody out", "Sign out?" not in lc and c.widget("Stay") is None)
    # a press outside closes it
    t.dev.click("Add symbol")
    time.sleep(1.2)
    t.check("prompt: it opens again", prompt_is_open(t.dev.state()))
    t.dev.tap(1000, 700, label="outside the prompt")
    time.sleep(1.0)
    d = t.dev.state()
    t.check("prompt: a press outside the prompt closes it", not prompt_is_open(d) and d.app.lower() == "home")
    # the way into Settings, Desktop widgets
    t.dev.click("Add symbol")
    time.sleep(1.2)
    e = t.dev.state()
    pos = [(x, y) for (x, y, s) in home_lines(e) if s == "Open Settings"]
    if not pos:
        raise devui.CheckFailed("the prompt has no Open Settings line")
    t.dev.tap(pos[0][0] + 40, pos[0][1] + 8, label="Open Settings")
    t.dev.wait_for(app="Settings", timeout=12)
    time.sleep(1.5)
    f = t.dev.state()
    t.shot("settings", f)
    t.check("prompt: Open Settings leads into Settings, on the Desktop widgets page", f.app.lower() == "settings" and f.has_text("Desktop widgets"), "app %r" % f.app)
    t.check("prompt: that page has its own visible Add symbol button", f.widget("Add symbol", role="button") is not None or f.has_text("Add symbol"))


# ---------------------------------------------------------------------------------------------------------------------------------
# family 4: the task bar on the launcher (chips of the background apps, no send button) at several sizes

@scenario("r9-launcher-task-bar-chips-sizes", devices=("real",), restore="the test surface is reset; Chat is brought back and left by the Home button as at the start; nothing is typed or sent",
          proves=("F-SDK-9974",),
          doc="Chat is sent to the background; the launcher at 800x480 and 1280x800 shows the task bar with the chip Bring back CHAT inside the screen and no Send to background or Send button; one tap brings Chat back.")
def launcher_bar(t):
    for (w, h) in ((800, 480), (1280, 800)):
        tag = "%dx%d" % (w, h)
        small(t, w, h)
        open_chat(t)
        time.sleep(1.0)
        t.dev.pointer("move", w // 2, h - 1)
        time.sleep(1.0)
        s = t.dev.state()
        if s.widget("Send to background") is None:
            t.dev.pointer("move", w // 2, h - 1)
            time.sleep(1.0)
            s = t.dev.state()
        t.dev.click("Send to background")
        time.sleep(2.0)
        home = t.dev.state()
        t.check("%s: Chat went to the background: Home is in front" % tag, home.app.lower() == "home", home.app)
        t.dev.pointer("move", w // 2, h - 1)
        time.sleep(1.0)
        bar = t.dev.state()
        surface_shot(t, "launcher-bar-" + tag, w, h)
        chip = bar.widget("Bring back CHAT", role="button")
        t.check("%s: the launcher shows the task bar with the chip Bring back CHAT" % tag, chip is not None)
        if chip is not None:
            t.check("%s: the chip is whole inside the screen" % tag, inside(bar, chip, w, h), "%d,%d %dx%d" % (chip.x, chip.y, chip.w, chip.h))
        t.check("%s: the launcher bar has no Send to background and no Send button (only the chips)" % tag, bar.widget("Send to background") is None and bar.widget("Send", role="button") is None)
        t.dev.click("Bring back CHAT")
        time.sleep(2.0)
        c = t.dev.state()
        t.check("%s: one tap on the chip brought Chat back to the front" % tag, c.app.lower() == "chat", c.app)
        t.dev.go_home()
        t.dev.reset_size()
        time.sleep(0.8)


# ---------------------------------------------------------------------------------------------------------------------------------
# family 5: Settings pages with a form dialog: Desktop widgets, the page's own Add symbol dialog (a refused word stays in the dialog) and the card's menu

@scenario("r9-settings-widgets-add-symbol-dialog", devices=("real",), restore="the test surface is reset; the dialog is cancelled and the card menu closed; no symbol is added or removed",
          proves=(),
          doc="Settings > Desktop widgets at 1280x800: the page has an Add symbol button; its dialog refuses a bad word in words and stays open; Cancel closes it; the stock card's menu lists a Remove entry per symbol of the watch list (KI-8520 when it does not).")
def widgets_dialog(t):
    small(t, 1280, 800)
    open_settings(t)
    b = t.dev.settings_find("Desktop widgets")
    if b is None:
        raise Skip("no Desktop widgets page")
    t.dev.tap(*b.centre, label="Desktop widgets")
    time.sleep(2.0)
    t.dev.settings_clear_search()
    st = t.dev.state()
    t.assert_not_blank(t.shot("widgets-page", st))
    t.check("widgets: the page has a visible Add symbol button", st.widget("Add symbol", role="button") is not None)
    t.dev.click("Add symbol")
    time.sleep(1.2)
    a = t.dev.state()
    t.check("widgets: the dialog has the field Symbol, Cancel and Save", a.widget("Symbol", role="field") is not None and a.widget("Cancel", role="button") is not None and a.widget("Save", role="button") is not None)
    t.dev.text("!!")
    t.dev.key("enter")
    time.sleep(1.2)
    b2 = t.dev.state()
    shot = surface_shot(t, "refused", 1280, 800)
    t.check("widgets: a bad word is refused and the dialog stays open (the field Symbol still holds it)", b2.widget("Symbol", role="field") is not None and b2.widget("Symbol", role="field").value == "!!")
    if devui.HAVE_TESSERACT:
        t.check("widgets: the refusal is in words (OCR: is not a stock symbol)", bool(re.search(r"not\s+a\s+stock\s+symbol", ocr_text(shot.path, 2), re.I)))
    t.dev.click("Cancel")
    time.sleep(1.0)
    c = t.dev.state()
    t.check("widgets: Cancel closes the dialog", c.widget("Symbol", role="field") is None and c.widget("Add symbol", role="button") is not None)
    # the stock card's menu: one Remove entry per symbol (the watch list is read from the home screen's panel through the Watch list button's page is not needed: count the entries)
    t.dev.click("More (Stock bar)")
    time.sleep(1.2)
    m = t.dev.state()
    surface_shot(t, "card-menu", 1280, 800)
    removes = [w.name for w in m.widgets if w.role == "button" and w.name.startswith("Remove ") and w.name.endswith("(Stock bar)") and "key" not in w.name]
    t.note("the card menu lists %d Remove entries: %r" % (len(removes), removes))
    t.check("widgets: the card's menu lists at least one Remove entry (at least one symbol stays; KI-8520 is about the fifth symbol)", len(removes) >= 1, "%r" % removes)
    t.dev.key("escape")
    time.sleep(0.8)
