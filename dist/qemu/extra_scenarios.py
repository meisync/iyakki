#!/usr/bin/env python3
"""More real-image scenarios (2026-12-05, lane qemu-tests): the screen program of the lean image driven through the developer client (`dev state` text, `dev input` clicks and keys) with the
core's audit lines and the guest's own files as the second witness. Run through core_scenarios' harness against a guest that is already up and paired:

    python3 extra_scenarios.py attach OUTDIR [--only ID,ID]          (OUTDIR = the folder of `core_scenarios.py run ... --keep`)

Only apps whose SDK version is the image's DEFAULT are driven here (SETTINGS and CHAT, `iyakki_shared::sdkapps::DEFAULT_ON`, plus the Home screen): the other apps open their usual screen
until the person switches them, so a screen read there would not prove the SDK row."""
import os
import re
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import core_scenarios as C  # noqa: E402

# Negative check (a scenario must FAIL when the feature is broken): SCN_NEGATIVE="text one|text two" takes every line of `dev state` that holds one of these texts away before the scenario reads it,
# as if the screen lacked that sentence or button. Example: SCN_NEGATIVE="Stay" must make home_escape_asks_before_sign_out FAIL.
NEGATIVE = [x for x in os.environ.get("SCN_NEGATIVE", "").split("|") if x]
if NEGATIVE:
    _real_screen_app = C.screen_app

    def _screen_app_without(c):
        app, out = _real_screen_app(c)
        return app, "\n".join(ln for ln in out.split("\n") if not any(n in ln for n in NEGATIVE))
    C.screen_app = _screen_app_without

CHROME = ("clock", "inbox", "layout", "screenshot", "devices", "help", "Back", "settings", "volume", "home", "developer mode on", "clipboard history")


def page_buttons(c):
    """The labels of the clickable things of the open app without the top bar's own buttons."""
    return [b[4] for b in C.buttons_of(C.screen_app(c)[1]) if b[4] not in CHROME]


def dialog_open(c):
    return "Behind the dialog" in C.screen_app(c)[1]


def press_save(c, tries=3):
    """Press the open dialog's Save until the dialog is gone (the first press of a form sometimes only takes the field's focus away). Returns the number of presses."""
    for i in range(1, tries + 1):
        c.dev.run("input", "click", "Save")
        time.sleep(3)
        if not dialog_open(c):
            return i
    raise AssertionError("the dialog is still open after %d presses of Save: %s" % (tries, [b[4] for b in C.dialog_buttons(C.screen_app(c)[1])][:8]))


def delete_key_dialog(c, name):
    """Open the menu of the key card `name` and press its Delete key. The question must name `name` (`Type NAME to delete it from your vault`) before anything is typed (never delete another key)."""
    label = "Delete key (%s)" % name
    for _ in range(5):  # the card can take a moment to be a button after the page redrew
        if label not in [b[4] for b in C.buttons_of(C.screen_app(c)[1])]:
            c.dev.run("input", "click", "More (%s)" % name)
            time.sleep(1)
        rc, out = c.dev.run("input", "click", label)
        if rc == 0:
            break
        time.sleep(2)
    assert rc == 0, "the key card %r has no Delete key: %s" % (name, out[:100])
    time.sleep(1.5)
    labels = [b[4] for b in C.dialog_buttons(C.screen_app(c)[1])]
    assert any(l.startswith("Type %s to delete" % name) for l in labels), "Delete key asks about another key (or nothing): %s" % labels[:4]


def go_home(c):
    app, _ = C.screen_app(c)
    if app != "Home":
        c.dev.run("input", "click", "home")
        time.sleep(1.5)
    return C.screen_app(c)


# ---------------------------------------------------------------------------------------------------------------- Home

@C.scenario("home_escape_asks_before_sign_out", ["F-SDK-7499"])
def sc_home_escape(c):
    go_home(c)
    app, st = C.screen_app(c)
    assert app == "Home", "not on Home: %s" % app
    me = [x for x in C.screen_words(st) if "scnadmin" in x]
    assert me, "no signed-in name on Home before the key"
    c.dev.run("input", "key", "Escape")
    time.sleep(1.5)
    app, st = C.screen_app(c)
    words = C.screen_words(st)
    assert "Sign out?" in words and "Stay" in [b[4] for b in C.buttons_of(st)], "Esc on Home did not ask 'Sign out?' with Sign out and Stay: %s" % [w for w in words if "ign" in w or "tay" in w]
    assert any("Open apps close and the vault locks" in w for w in words), "the question does not say what signing out does"
    assert app == "Home" and any("scnadmin" in x for x in words), "the person was signed out by Esc alone (app %s)" % app
    c.dev.run("input", "key", "n")
    time.sleep(1.5)
    app, st = C.screen_app(c)
    assert app == "Home" and "Sign out?" not in C.screen_words(st), "n did not close the question and stay on Home"
    c.dev.run("input", "key", "Escape")
    time.sleep(1.5)
    assert "Sign out?" in C.screen_words(C.screen_app(c)[1])
    c.dev.run("input", "click", "Stay")
    time.sleep(1.5)
    app, st = C.screen_app(c)
    words = C.screen_words(st)
    assert app == "Home" and "Sign out?" not in words and any("scnadmin" in x for x in words), "Stay did not keep the person signed in on Home"
    audit = [r for r in c.audit() if r["action"].startswith("login") and r["ts"] >= c.t0]
    assert not [r for r in audit if "out" in r["action"] or "out" in r["detail"]], "a sign-out is in the audit: %s" % audit[-2:]
    return "Esc on Home asked 'Sign out?' (Sign out / Stay, 'Open apps close and the vault locks'); n and the Stay button closed the question; the person stayed signed in as scnadmin and no sign-out is in the audit"


# ---------------------------------------------------------------------------------------------------------------- CHAT (the SDK version is the default)

@C.scenario("chat_toolbar_list_and_grouping", ["F-SDK-9921", "F-SDK-1701", "F-SDK-5701"])
def sc_chat_toolbar(c):
    C.reset_home_group(c)
    app, _ = C.open_tile(c, "CHAT")
    assert app == "Chat", "CHAT did not open: %s" % app
    b = page_buttons(c)
    switches = ["My documents", "Read aloud", "Agent", "Compress", "Dictate", "Jobs", "Chats"]
    missing = [x for x in switches if x not in b]
    assert not missing, "the toolbar lacks its labelled switches %s (buttons: %s)" % (missing, b[:30])
    assert b.index("My documents") < b.index("Chats"), "the switches are not in the documented order"
    for need in ("Hide", "+ New chat", "Filter chats", "Send", "Model: default", "Role: default"):
        assert need in b, "the chat screen lacks %r: %s" % (need, b)
    grp = [x for x in b if x.startswith("Group: ")]
    assert grp == ["Group: state"], "the list of chats starts grouped by state: %s" % grp
    c.dev.run("input", "click", "Group: state")
    time.sleep(1.5)
    grp2 = [x for x in page_buttons(c) if x.startswith("Group: ")]
    assert grp2 and grp2 != grp, "the Group button did not change its grouping: %s" % grp2
    for _ in range(4):  # cycle back to the start (the grouping is the person's setting: leave it as found)
        if grp2 == grp:
            break
        c.dev.run("input", "click", grp2[0])
        time.sleep(1.2)
        grp2 = [x for x in page_buttons(c) if x.startswith("Group: ")]
    assert grp2 == grp, "the grouping did not come back to %s: %s" % (grp, grp2)
    c.dev.run("input", "click", "Hide")
    time.sleep(1.5)
    hidden = page_buttons(c)
    assert "Hide" not in hidden and "+ New chat" not in hidden and "Filter chats" not in hidden, "Hide left the list of chats on the screen: %s" % hidden[:10]
    assert "Send" in hidden and "Chats" in hidden, "the conversation or the Chats switch went with the list: %s" % hidden
    c.dev.run("input", "click", "Chats")
    time.sleep(1.5)
    shown = page_buttons(c)
    assert "Hide" in shown and "+ New chat" in shown and "Filter chats" in shown, "the Chats switch did not bring the list back: %s" % shown[:10]
    return "CHAT (the default SDK version): the toolbar holds the seven labelled switches %s in order; the list of chats (Hide, + New chat, Group, Filter) starts grouped by state, Group changed it and cycled back; Hide took the list off and the Chats switch put it back; Model and Role say default" % switches


# ---------------------------------------------------------------------------------------------------------------- SETTINGS (the SDK version is the default)

@C.scenario("settings_git_ssh_key_generate_check_and_delete", ["F-SDK-391"])
def sc_git_keys(c):
    C.settings_open(c, "git", "Git and SSH keys")
    t0 = max(r["ts"] for r in c.audit())
    name = "scnkey"
    if name in C.screen_words(C.screen_app(c)[1]):  # a key left by an earlier run of this scenario (a card named by the key)
        delete_key_dialog(c, name)
        C.fill_field(c, "Type " + name, name, clear=False)
        press_save(c)
    c.dev.run("input", "click", "Generate key")
    time.sleep(2)
    assert dialog_open(c), "Generate key opened no form"
    C.fill_field(c, "Name", name, clear=False)
    C.fill_field(c, "Comment", "scn", clear=30)
    presses = press_save(c)
    words = C.screen_words(C.screen_app(c)[1])
    made = [x for x in words if x.startswith("Made the key " + name)]
    assert made, "no 'Made the key' sentence after Save: %s" % [x for x in words if "key" in x.lower()][:6]
    assert name in words and "SSH key" in words, "the new key is not listed as a card: %s" % [x for x in words if "scn" in x or x.startswith("SSH")]
    fp = [x for x in words if x.startswith("SHA256:") and "not used by any host" in x]
    assert len(fp) >= 1, "the new key shows its SHA256 fingerprint line: %s" % fp
    shown = [x for x in words if "AAAAC3NzaC1lZDI1NTE5" in x]
    assert shown, "no short form of the public key (an ed25519 key starts AAAAC3NzaC1lZDI1NTE5)"
    assert not [x for x in words if "PRIVATE KEY" in x], "a private key is on the screen"
    # Delete asks for the name first: a wrong name deletes nothing, the right one does
    delete_key_dialog(c, name)
    C.fill_field(c, "Type " + name, "wrong", clear=False)
    c.dev.run("input", "click", "Save")
    time.sleep(3)
    still = name in C.screen_words(C.screen_app(c)[1])
    if dialog_open(c):
        c.dev.run("input", "click", "Cancel")
        time.sleep(1.5)
    assert still and name in C.screen_words(C.screen_app(c)[1]), "a wrong name deleted the key"
    delete_key_dialog(c, name)
    C.fill_field(c, "Type " + name, name, clear=False)
    press_save(c)
    words = C.screen_words(C.screen_app(c)[1])
    assert name not in words, "the key is still listed after its name was typed: %s" % [x for x in words if "scn" in x]
    return "Settings, Git and SSH keys: Generate key (name %s) made an ed25519 key in the vault (sentence 'Made the key', its SHA256 line and public short form listed, no private half on the screen; Save pressed %d time(s)); Delete key asked for the name, a wrong name kept the key, the right one removed it" % (name, presses)


@C.scenario("settings_appearance_look_choice_reaches_the_shell", ["F-SDK-421", "F-SDK-460"])
def sc_look(c):
    w = C.settings_open(c, "appear", "Appearance")
    prev = [x for x in w if x.startswith("Preview:")]
    assert prev, "the Appearance page has no live preview line: %s" % w[:20]
    labels = C.open_choice(c, "Look")  # a choice row since the redesign: the row `Look`, then `Look: CHOICE`
    assert {"Default", "Compact", "Classic", "Material light"} <= set(labels), "the Look choices: %s" % labels

    def preview():
        return [x for x in C.screen_words(C.screen_app(c)[1]) if x.startswith("Preview:")]

    def choose(label):
        C.choose(c, "Look", label[len("Look: "):])
        time.sleep(2)
        return preview()
    t0 = max(r["ts"] for r in c.audit())
    # the Look the person had (a real computer may have its own, 'My look'): read it from the checked choice and put exactly that back at the end
    mine = [re.search(r'button "Look: ([^"]+)" \[checked\]', C.screen_app(c)[1])]
    mine = mine[0].group(1) if mine[0] else None
    classic = choose("Look: Classic")
    assert classic and "rounded icons" in classic[0] and "launcher grid" in classic[0] and "dock off" in classic[0], "Look Classic did not change the preview to its own icon shape, launcher and dock: %s" % classic
    default = choose("Look: Default")  # the machine's own default Look: put back whatever was chosen before
    assert default and "squircle icons" in default[0] and "launcher paged" in default[0] and "dock bottom" in default[0], "Look Default's preview: %s" % default
    if mine and mine not in ("Default", "Classic"):
        choose("Look: " + mine)
        back = preview()
        assert back and back[0] == prev[0], "the Look %r was not put back: the preview was %r, is %r" % (mine, prev[0], back and back[0])
    rows = [r for r in c.audit() if r["ts"] >= t0 and r["action"] == "settings.display.look"]
    details = [r["detail"] for r in rows]
    assert "look Classic" in details and "look Default" in details, "the two Look choices are not both audited as settings.display.look: %s" % details
    return "Settings, Appearance (the SDK panel over the real adapter): Look Classic changed the live preview to '%s' and Look Default back to '%s'; both are audited as settings.display.look (%s); the Look was %s before" % (classic[0], default[0], "; ".join(details), prev[0][:70])


PAGES_MODELS = [("model", "Models"), ("model", "Model router (experimental)"), ("model", "Model host"), ("model", "Model options"), ("model", "Lemonade models"),
                ("model", "Google Gemini (experimental)"), ("model", "Documents (RAG)"), ("model", "Order of found passages"), ("model", "Skills")]
PAGES_PEOPLE = [("cloud", "Cloud mode"), ("cloud", "Cloud access"), ("notif", "Notifications"), ("notif", "Matrix account"), ("announce", "Announce this device")]


def page_body(words):
    """The sentences of a Settings page: words of more than 24 characters (the sidebar and the buttons are short)."""
    return [x for x in words if len(x) > 24 and not x.startswith(("Preview:", "Skin file", "Pinned apps"))]


def open_every_page(c, pages):
    out = []
    for q, label in pages:
        w = C.settings_open(c, q, label)
        body = page_body(w)
        bad = [x for x in w if "this core does not serve this call" in x or x.lower().startswith("unavailable")]
        assert not bad, "the page %r answers with an unavailable sentence: %s" % (label, bad[:2])
        assert len(body) >= 2, "the page %r shows no sentences of its own: %s" % (label, w[:12])
        out.append("%s (%d lines)" % (label, len(body)))
    return out


@C.scenario("settings_models_area_pages_open_on_the_real_adapters", ["F-SDK-560"])
def sc_models_pages(c):
    done = open_every_page(c, PAGES_MODELS)
    return "the nine pages of the Models area opened from the Settings tree on the real adapters, each with sentences of its own and none saying the core does not serve the call: %s" % "; ".join(done)


@C.scenario("settings_people_area_pages_open_on_the_real_adapters", ["F-SDK-525"])
def sc_people_pages(c):
    done = open_every_page(c, PAGES_PEOPLE)
    return "the pages of the People area (Cloud mode, Cloud access, Notifications, Matrix account, Announce this device) opened on the real adapters, each with sentences of its own and none saying the core does not serve the call: %s" % "; ".join(done)


@C.scenario("settings_firewall_outgoing_rule_add_audit_delete", ["F-SDK-402"])
def sc_fw_outgoing(c):
    C.settings_open(c, "firewall", "Firewall")
    c.dev.run("input", "click", "Outgoing")
    time.sleep(2)
    words = C.screen_words(C.screen_app(c)[1])
    assert any(x.startswith("Outgoing rules:") for x in words), "no 'Outgoing rules:' line on the Outgoing tab: %s" % [x for x in words if "utgoing" in x][:4]
    for need in ("Add outgoing rule…", "Add forwarding…", "Add port forward…", "Outgoing switch…"):
        assert need in page_buttons(c), "the Outgoing tab lacks the button %r: %s" % (need, page_buttons(c))
    # the two other forms open with their own fields and close with Cancel, changing nothing
    t0 = max(r["ts"] for r in c.audit())
    forms = {}
    for button in ("Add forwarding…", "Add port forward…"):
        c.dev.run("input", "click", button)
        time.sleep(2)
        assert dialog_open(c), "%s opened no form" % button
        forms[button] = [b[4] for b in C.dialog_buttons(C.screen_app(c)[1]) if b[4] not in CHROME][:6]
        c.dev.run("input", "click", "Cancel")
        time.sleep(1.5)
        assert not dialog_open(c), "Cancel left the form of %s open" % button
    assert not [r for r in c.audit() if r["ts"] >= t0 and r["action"].startswith("firewall")], "opening and cancelling forms changed the firewall"
    # one real outgoing rule: made through the form, listed, audited, removed
    dest, ports, note = "203.0.113.5", "4433", "scnout"
    c.dev.run("input", "click", "Add outgoing rule…")
    time.sleep(2)
    assert dialog_open(c), "Add outgoing rule opened no form"
    C.fill_field(c, "Destination", dest, clear=False)
    C.fill_field(c, "Ports", ports, clear=False)
    C.fill_field(c, "Note", note, clear=False)
    press_save(c)
    words = C.screen_words(C.screen_app(c)[1])
    assert "Allow " + dest in words and any(("ports " + ports) in x and note in x for x in words), "the rule is not listed: %s" % [x for x in words if dest in x or ports in x][:4]
    rows = c.audit()
    added = [r for r in rows if r["ts"] >= t0 and r["action"] == "firewall.outgoing.add"]
    assert added and dest in added[0]["detail"], "no firewall.outgoing.add audit line for the rule: %s" % sorted({r["action"] for r in rows if r["ts"] >= t0})
    # the rule is a card since the Settings redesign: Delete is in the card's own menu (`More (Allow 203.0.113.5)`, then `Delete (Allow 203.0.113.5)`), not a loose button of the tab
    card = "Allow " + dest
    c.dev.run("input", "click", "More (%s)" % card)
    time.sleep(1.2)
    rc, out = c.dev.run("input", "click", "Delete (%s)" % card)
    assert rc == 0, "the card's menu has no Delete: %s %s" % (out[:100], page_buttons(c))
    time.sleep(2.5)
    words = C.screen_words(C.screen_app(c)[1])
    assert card not in words and not any(x.startswith("More (" + card) for x in page_buttons(c)), "the rule is still listed after Delete: %s" % [x for x in words if dest in x][:3]
    removed = [r for r in c.audit() if r["ts"] >= t0 and r["action"].startswith("firewall.outgoing") and r["action"] != "firewall.outgoing.add"]
    assert removed, "Delete left no firewall.outgoing audit line"
    return "Settings, Firewall, Outgoing tab (SDK panel on the real firewall adapter): the forwarding and port-forward forms opened with their own fields (%s) and Cancel changed nothing; an outgoing rule 'Allow %s TCP and UDP ports %s' was made through the form, listed with its note, audited as firewall.outgoing.add and removed by Delete (audited as %s)" % ("; ".join("%s: %s" % (k, v[:4]) for k, v in forms.items()), dest, ports, removed[0]["action"])


if __name__ == "__main__":
    sys.exit(C.main(sys.argv))
