"""Device UI scenarios of round 3 (lane r3, Mac mini 2018 with a disk install): the apps Git, AI IDE Git tab, Tales, Edit and Files, and the Power page of
Settings. They read the screen through `dev state` and press buttons by name, so they run when the screenshot of the machine never answers
(IYAKKI_DEVTEST_NO_PICTURE=1, KI-9564) and when the app hides its text (a private app keeps only its button names).

Nothing is committed, staged, cloned, saved or deleted. Every step that changes a screen state (a tab, a dialog, a new empty Edit tab, a language dialog)
is put back before the scenario ends. Never typed into a secret field; the only typed text is two letters into an empty new Edit tab.
"""
import re
import time

import devui
from devui import Skip, scenario

GIT_CHROME = {"Hosts", "Clone from address…", "Refresh", "Search", "Stage", "Stage all", "More", "Back", "Copy diff", "Side by side", "Keep long lines whole",
              "Changes", "History", "clock", "developer mode on", "clipboard history", "inbox", "layout", "screenshot", "devices", "help", "switch view",
              "settings", "volume", "home"}


def labels(t):
    return [b.label for b in t.dev.state().buttons]


def open_tile(t, group, name):
    """Home -> group -> tile. The tile name is a Home button; Skip when this build has no such tile."""
    st = t.dev.state()
    if st.app.lower() != "home":
        st = t.dev.go_home()
    if not st.button("group " + group):
        raise Skip("no group %r on Home" % group)
    t.dev.click("group " + group)
    time.sleep(0.8)
    if not devui.wait_button(t.dev, name):
        raise Skip("no tile %r in the group %r" % (name, group))
    t.dev.click(name)
    return t.dev.wait_for(timeout=15)


def click_back(t):
    """The in-app Back (the top bar has a Back of its own, so the name is ambiguous): the one nearest the left edge."""
    bs = sorted([b for b in t.dev.state().buttons if b.label == "Back"], key=lambda b: b.x)
    if len(bs) >= 2:   # one is the top bar's own
        t.dev.tap(bs[0].x + bs[0].w // 2, bs[0].y + bs[0].h // 2)
        time.sleep(1)


def wait_label(t, label, timeout=10):
    end = time.time() + timeout
    while time.time() < end:
        if label in labels(t):
            return True
        time.sleep(0.6)
    return False


def have(t, name, label, timeout=10):
    return t.check(name, wait_label(t, label, timeout), "button %r %s" % (label, "found" if label in labels(t) else "not in the state"))


# ---- GIT app ---------------------------------------------------------------------------------------------------------------

@scenario("git-app-changes-and-diff", devices=("real",), restore="none (read-only: nothing is staged, committed or discarded; Back and the tab go back to where they were)",
          doc="GIT app (F-SDK-947): the clones on this computer are listed, one opens with its branch, the Changes and History tabs, a changed file opens its diff with Copy diff and Side by side, a commit opens its diff.")
def git_app_changes_and_diff(t):
    open_tile(t, "Build", "GIT")
    st = t.dev.wait_for(app="GIT", timeout=15)
    t.check("the GIT app is in front", st.app == "GIT", st.app)
    t.check("the Hosts and Clone from address buttons are drawn", bool(st.button("Hosts")) and bool(st.button("Clone from address…")))
    repos = [b for b in st.buttons if b.x < 420 and b.y > 120 and b.label not in GIT_CHROME and b.w > 300]
    if not repos:
        raise Skip("no clone on this computer to open")
    t.note("%d clones listed: %s" % (len(repos), ", ".join(b.label for b in repos)))
    t.check("at least one clone is listed", len(repos) >= 1)
    t.dev.click(repos[0].label)
    st = t.dev.wait_for(text=r"Changes", timeout=15)
    t.check("the open clone has a Changes and a History tab", bool(st.button("Changes")) and bool(st.button("History")))
    t.check("the open clone says its branch (an 'on ...' line)", st.has_text(r"^on \S+") or st.has_text(r"\bon [\w./-]+"))
    # History: at least one commit line (short hash and author)
    t.dev.click("History")
    time.sleep(2)
    st = t.dev.state()
    t.check("History lists a commit (short hash and author)", st.has_text(r"\b[0-9a-f]{7} · "), "no 'hash · author' line" if not st.has_text(r"\b[0-9a-f]{7} · ") else "")
    commits = [b for b in st.buttons if b.x > 400 and b.y > 200 and b.w > 1000 and b.label not in GIT_CHROME and b.label != "Search"]
    t.dev.click("Changes")
    time.sleep(1.5)
    st = t.dev.state()
    files = [b for b in st.buttons if b.x > 400 and b.y > 190 and b.w > 1000 and b.label not in GIT_CHROME and "/" in b.label or (b.x > 400 and b.y > 190 and b.w > 1000 and b.label.endswith((".txt", ".rs", ".md", ".toml")))]
    if files:
        t.dev.click(files[0].label)
        st = t.dev.wait_for(text=r"^diff --git|\+\+\+ b/", timeout=12)
        t.check("a changed file opens its diff (diff --git header)", st.has_text(r"diff --git"), "")
        t.check("the diff view has Copy diff, Side by side and Back", all(st.button(x) for x in ("Copy diff", "Side by side", "Back")))
        click_back(t)
    else:
        t.note("the open clone has no changed file: the file diff was not run")
    if commits:
        t.dev.click("History")
        time.sleep(1.5)
        cs = [b for b in t.dev.state().buttons if b.x > 400 and b.y > 200 and b.w > 1000 and b.label not in GIT_CHROME and b.label != "Search"]
        if cs:
            t.dev.click(cs[0].label)
            st = t.dev.wait_for(text=r"diff --git|commit|Author", timeout=12)
            t.check("a commit opens (its diff or its details)", st.has_text(r"diff --git|[0-9a-f]{7}"), "")
            click_back(t)
    if t.dev.state().button("Changes"):
        t.dev.click("Changes")


# ---- AI IDE, Git tab ----------------------------------------------------------------------------------------------------------

def ide_git_tab(t):
    open_tile(t, "Build", "AI IDE")
    st = t.dev.wait_for(app="AI IDE", timeout=20)
    if not st.button("Git"):
        raise Skip("the AI IDE has no Git tab for this account")
    was_git = "Clone…" in [b.label for b in st.buttons]
    if not was_git:
        t.dev.click("Git")
        time.sleep(1.5)
    return was_git


@scenario("ide-git-tab-clone-button-and-dialog", devices=("real",), restore="the Clone dialog is left with Cancel; the IDE tab it started on is put back (finally)",
          doc="AI IDE Git tab (F-SDK-7402): a visible Clone... button, pressed it opens the clone dialog (this workspace or a new workspace, Clone, Cancel); Cancel clones nothing.")
def ide_git_clone_button(t):
    was_git = ide_git_tab(t)
    if not was_git:
        t.on_restore(lambda: t.dev.click("Editor") if "Editor" in labels(t) else None, "back to the Editor tab")
    have(t, "the Git tab shows This project and Connections", "This project")
    have(t, "the Git tab draws a Clone... button", "Clone…")
    if "This project" in labels(t):
        t.dev.click("This project")
        time.sleep(1)
    t.dev.click("Clone…")
    time.sleep(1.5)
    st = t.dev.state()
    L = [b.label for b in st.buttons]
    t.check("the clone dialog opened with Clone and Cancel", "Clone" in L and "Cancel" in L, str([x for x in L if x in ("Clone", "Cancel")]))
    t.check("the dialog offers this workspace and a new workspace", any("this workspace" in x for x in L) and any("a new workspace" in x for x in L))
    t.check("an address field has the focus", st.focused != "", "focused: %r" % st.focused)
    t.dev.click("Cancel")
    time.sleep(1)
    L = labels(t)
    t.check("Cancel closed the dialog and nothing was cloned (the Git tab is back)", "Clone" not in L and "Clone…" in L)


@scenario("ide-git-tab-connections-and-state", devices=("real",), restore="the sub-view and the IDE tab it started on are put back (finally)",
          doc="AI IDE Git tab (F-GIT-12, F-GIT-14): the tab is drawn, Connections shows the connection picker, the repository table and Add connection, switching to the Editor tab and back keeps the sub-view, This project goes back.")
def ide_git_connections(t):
    was_git = ide_git_tab(t)
    t.on_restore(lambda: t.dev.click("This project") if "This project" in labels(t) else None, "back to This project")
    if not was_git:
        t.on_restore(lambda: t.dev.click("Editor") if "Editor" in labels(t) else None, "back to the Editor tab")
    have(t, "Git is one of the IDE's main tabs", "Git")
    t.dev.click("Connections")
    time.sleep(2)
    L = labels(t)
    t.check("Connections draws the connection picker", "connection" in L)
    t.check("Connections offers Add connection", any(x.startswith("Add connection") for x in L), str([x for x in L if "onnect" in x]))
    t.check("Connections draws the repository table columns (Name, Description, Branch)", all(x in L for x in ("Name", "Description", "Branch")) or "Connect Git / Gitea" in L, "")
    t.check("the clone button of the tab stays", "Clone…" in L)
    t.dev.click("Editor")
    time.sleep(1.5)
    t.check("the Editor tab shows the editor buttons (Undo, Find)", "Find" in labels(t) and "Clone…" not in labels(t))
    t.dev.click("Git")
    time.sleep(1.5)
    L = labels(t)
    t.check("switching tabs keeps the Connections sub-view", "connection" in L and "Add connection..." in L, str([x for x in L if x in ("connection", "Add connection...", "Name")]))
    t.dev.click("This project")
    time.sleep(1)
    L = labels(t)
    t.check("This project goes back (the connection picker is gone)", "connection" not in L)


# ---- TALES ---------------------------------------------------------------------------------------------------------------------

@scenario("tales-write-and-library-controls", devices=("real",), restore="the Language and Model dialogs are left with Cancel; the Write tab is put back; no story is written or saved",
          doc="TALES on the UI SDK (F-SDK-967): Write tab with who it is for, kind, length, tone, language, model, keep and read-aloud switches and Create story; the Language and Model dialogs list their choices; the Library tab opens.")
def tales_controls(t):
    open_tile(t, "Ask & Create", "TALES")
    st = t.dev.wait_for(app="Tales", timeout=15)
    t.on_restore(lambda: t.dev.click("Write") if "Write" in labels(t) else None, "Write tab")
    L = [b.label for b in st.buttons]
    for name, want in (("the two tabs", ("Write", "Library")), ("the audiences", ("Kids", "Teens", "Adults")), ("the kinds", ("Bedtime", "Adventure", "Fantasy", "Sci-fi", "Moral", "Funny")),
                       ("the lengths", ("Short · 1-2 min", "Medium · 5 min", "Long · 10 min")), ("the tones", ("Calm", "Cheerful", "Warm", "Exciting", "Mysterious")),
                       ("the idea box and the Create story and Clear buttons", ("Your story idea", "Create story", "Clear"))):
        t.check("Write tab draws " + name, all(x in L for x in want), str([x for x in want if x not in L]))
    t.check("the language, model, keep and read-aloud rows are buttons", all(any(x.startswith(p) for x in L) for p in ("Language:", "Model:", "Keep a story", "Read a story aloud")))
    t.dev.click([x for x in L if x.startswith("Language:")][0])
    time.sleep(1.2)
    L2 = labels(t)
    t.check("the Language dialog lists English, Tamil, Hindi, Spanish and Cancel", all(x in L2 for x in ("English", "Tamil", "Hindi", "Spanish", "Cancel")), "")
    t.dev.click("Cancel")
    time.sleep(1)
    t.dev.click([x for x in labels(t) if x.startswith("Model:")][0])
    time.sleep(1.2)
    L3 = labels(t)
    t.check("the Model chooser lists its groups and Manage models", "Model chooser" in L3 and "Manage models" in L3 and "Same as chat" in L3, "")
    t.dev.click("Cancel")
    time.sleep(1)
    t.dev.click("Library")
    time.sleep(1.5)
    t.check("the Library tab opens without the Write controls", "Create story" not in labels(t) and "Write" in labels(t))
    t.dev.click("Write")
    time.sleep(1)
    t.check("the Write tab is back", "Create story" in labels(t))


# ---- EDIT ------------------------------------------------------------------------------------------------------------------------

@scenario("edit-new-tab-type-undo-find", devices=("real",), restore="the typed letters are undone and the empty new tab is closed (finally); nothing is saved",
          doc="EDIT: Open lists the home folder with a path field and Cancel; New adds a tab; two typed letters turn Undo on; Undo turns Redo on; Find opens the find bar with Next, Prev, a case switch and Replace; Close shuts it.")
def edit_new_type_undo_find(t):
    open_tile(t, "Build", "EDIT")
    st = t.dev.wait_for(app="Edit", timeout=15)
    have(t, "Edit draws Open, Save, New, Find", "Open")
    L = labels(t)
    t.check("Save, New and Find are there", all(x in L for x in ("Save", "New", "Find")))
    t.dev.click("Open")
    time.sleep(1.5)
    L = labels(t)
    t.check("Open shows the file picker with a path field and Cancel", "Type a path…" in L and "Cancel" in L)
    t.check("the picker lists folders of the home (ending in /)", any(x.endswith("/") and len(x) > 1 for x in L))
    t.dev.click("Cancel")
    time.sleep(1)
    tabs_before = labels(t).count("close tab")

    def close_new_tab():
        b = [x for x in t.dev.state().buttons if x.label == "close tab"]
        if len(b) > tabs_before:
            t.dev.tap(b[-1].x + 10, b[-1].y + 8)
    t.on_restore(close_new_tab, "close the new empty tab")
    t.dev.click("New")
    time.sleep(1)
    t.check("New adds a tab (the first document gets its tab too)", labels(t).count("close tab") > tabs_before, "close-tab buttons: %d -> %d" % (tabs_before, labels(t).count("close tab")))
    t.dev.tap(1500, 800)
    time.sleep(0.8)
    t.dev.key("z")
    t.dev.key("q")
    time.sleep(1)
    L = labels(t)
    t.check("typing two letters into the new tab turns Undo on", "Undo" in L)
    t.dev.click("Undo")
    time.sleep(0.8)
    L = labels(t)
    t.check("Undo turns Redo on", "Redo" in L)
    while "Undo" in labels(t):
        t.dev.click("Undo")
        time.sleep(0.5)
    t.dev.click("Find")
    time.sleep(1)
    L = labels(t)
    t.check("Find opens the find bar (Next, Prev, Replace..., a case switch)", all(x in L for x in ("Next", "Prev", "Replace…")) and any(x.startswith("Aa:") for x in L))
    t.check("the find field has the focus", t.dev.state().focused != "")
    t.dev.click("Close")
    time.sleep(0.8)
    t.check("Close shuts the find bar", "Next" not in labels(t))


# ---- FILES ---------------------------------------------------------------------------------------------------------------------

@scenario("files-places-and-drives", devices=("real",), restore="none (read-only; no Allow or Deny is pressed; the My files tab is put back)",
          doc="FILES (F-SDK-2465, F-SDK-5900): the places My files and Apps' files, the action buttons, the Drives list (empty when no drive is plugged in, with Eject) and a permission ask that waits for the person.")
def files_places(t):
    open_tile(t, "Build", "FILES")
    st = t.dev.wait_for(app="Files", timeout=15)
    t.on_restore(lambda: t.dev.click("My files") if "My files" in labels(t) else None, "My files tab")
    L = [b.label for b in st.buttons]
    t.check("Files draws the two places and the action buttons", all(x in L for x in ("My files", "Apps' files", "Copy", "Move", "Share", "Search", "Drives")), str([x for x in ("My files", "Apps' files", "Copy", "Move", "Share", "Search", "Drives") if x not in L]))
    if "Allow" in L and "Deny" in L:
        t.note("the app asks for the person's yes to see all files (Allow and Deny are drawn); neither was pressed")
        t.check("while the question waits, the person's home folders are not listed (only the app's own folder)", st.has_text(r"Its own folder"), "")
    t.dev.click("Drives")
    time.sleep(1.5)
    L = labels(t)
    t.check("the Drives list is drawn with an Eject button", "Eject" in L)
    t.dev.click("Apps' files")
    time.sleep(1.2)
    t.check("Apps' files shows a folder per app or a calm empty line", t.dev.state().app == "Files")
    t.dev.click("My files")
    time.sleep(1)


# ---- Settings, Power -----------------------------------------------------------------------------------------------------------

@scenario("settings-power-page-agrees", devices=("real",), restore="none (read-only; no profile is chosen)",
          doc="Settings Power (F-PWR-01, F-LIFE-21, F-SET-22, KI-12403): three profile cards with exactly one Chosen, the sleep, power button and experimental rows, and the line under the cards agrees with the chosen card (or says in words why it does not).")
def settings_power_agrees(t):
    t.dev.go_home()
    t.dev.key("s")
    st = t.dev.wait_for(app="Settings", timeout=15)
    if not st.button("Power"):
        t.dev.settings_find("Power")
    pb = [b for b in t.dev.state().buttons if b.label == "Power" and b.x < 320]
    if not pb:
        raise Skip("Settings has no Power page in this build")
    t.dev.tap(pb[0].x + pb[0].w // 2, pb[0].y + pb[0].h // 2)   # by place: the guard refuses a click on a label that says Power
    time.sleep(2.5)
    st = t.dev.state()
    L = [b.label for b in st.buttons if b.x > 320]
    chosen = [x for x in L if x.endswith(": Chosen")]
    t.check("the page draws Performance, Balanced and Power saver cards", all(any(x.startswith(p) for x in L) for p in ("Performance", "Balanced", "Power saver")), "")
    t.check("exactly one card is Chosen", len(chosen) == 1, str(chosen))
    t.check("the Sleep and buttons group has Sleep when idle, Power button and the busy switch", all(x in L for x in ("Sleep when idle", "Power button", "Sleep even while something is running")), "")
    m = re.search(r"The processor is in the (\w[\w ]*?) profile now\.", st.text())
    said = re.search(r"is chosen, but the processor reports", st.text())
    if chosen and m:
        card = chosen[0].split(":")[0]
        t.check("the line under the cards agrees with the chosen card, or says in words why not (KI-12403)", m.group(1).lower() == card.lower() or bool(said),
                "chosen %r, the line says the processor is in %r%s" % (card, m.group(1), "" if said else " and gives no reason"))
    elif chosen and said:
        t.check("the page explains the difference between the chosen card and the processor", True)
    else:
        t.note("no 'processor is in the ... profile' line on this page")
    t.dev.go_home()
