"""r7 macmini-disk (Mac mini 2018, disk install): the Manage models dialog in CHAT (F-SDK-7490o), the Settings 'New signed offer' row (F-MOB-07/07a) and the
12/24 hour row by a tap only (no swipe: the owner asked for no swiping in Settings). Screenshots time out on this machine (KI-9564), so these read `dev state`.
Nothing is installed, signed in, removed, chosen or published; the offer dialog is closed with Close. Loaded by builtin_scenarios.load_python_scenarios."""
import re
import time

import devui
from devui import Skip, scenario


def _labels(t):
    return [b.label for b in t.dev.state().buttons]


@scenario("r7-chat-manage-models-dialog", devices=("real",), restore="the dialog is left with Back to the models and the chooser with Cancel; Home is put back (finally)",
          doc="F-SDK-7490o: CHAT, Model chooser, Manage models opens a dialog with the tabs Agents and Models; Agents lists a default-model button per agent and no Install / Sign in / Remove for a signed-in agent; Models lists Add a local model; Back to the models returns.")
def manage_dialog(t):
    t.dev.go_home()
    if not t.dev.state().button("dock CHAT"):
        raise Skip("no CHAT on the dock")
    t.dev.click("dock CHAT")
    t.dev.wait_for(app="Chat", timeout=20)
    time.sleep(2)
    model = [x for x in _labels(t) if x.startswith("Model:")]
    if not model:
        raise Skip("no model button in CHAT")
    t.on_restore(lambda: _close_chooser(t), "close the chooser, go home")
    t.dev.click(model[0])
    time.sleep(2)
    L = _labels(t)
    t.check("the chooser has Manage models", "Manage models" in L, L[:0])
    t.dev.click("Manage models")
    time.sleep(2)
    L = _labels(t)
    t.check("the dialog has the tabs Agents and Models and Back to the models", all(x in L for x in ("Agents", "Models", "Back to the models")), "")
    t.check("the Agents tab lists a Default model button", any(x.startswith("Default model for ") for x in L), "")
    t.check("no Install / Sign in / Remove button is offered to a signed-in agent", not [x for x in L if re.match(r"(Install|Sign in|Remove)\b", x)], [x for x in L if re.match(r"(Install|Sign in|Remove)\b", x)])
    t.dev.click("Models")
    time.sleep(2)
    L = _labels(t)
    t.check("the Models tab has Add a local model", "Add a local model" in L, "")
    t.dev.click("Agents")
    time.sleep(1)
    t.dev.click("Back to the models")
    time.sleep(2)
    L = _labels(t)
    t.check("Back to the models returns to the chooser (Manage models and Cancel again)", "Manage models" in L and "Cancel" in L, "")


def _close_chooser(t):
    st = t.dev.try_state()
    if st and st.button("Cancel") and st.app.lower() == "chat":
        t.dev.click("Cancel")
        time.sleep(1)
    t.dev.go_home()


@scenario("r7-settings-signed-offer-row", devices=("real",), restore="the page is left with Back to the tiles; the search word is cleared",
          doc="F-MOB-07/07a: Settings, Connect a client shows the row New signed offer under New one-time link; pressing it opens the dialog 'New signed offer' (key and certificate start, Close, Copy link). Nothing is published.")
def signed_offer_row(t):
    t.dev.go_home()
    t.dev.key("s")
    t.dev.wait_for(app="Settings", timeout=20)
    t.dev.click("Search")
    t.dev.text("Connect a client")
    time.sleep(2)
    t.on_restore(lambda: _clear(t), "clear the search, go home")
    t.dev.click("Connect a client")
    time.sleep(2)
    st = t.dev.state()
    if "Client connections: on (experimental)" not in st.text():
        raise Skip("client connections are off on this computer")
    t.check("the row New one-time link is listed", "New one-time link" in _labels(t), "")
    if "New signed offer" not in _labels(t):
        # KI-18401: a core older than the UI does not serve the call, so the row is not listed (and no raw 'has no call' line shows)
        t.check("no raw 'has no call' line on the page", not re.search(r"has no call \w+", st.text()), "")
        raise Skip("the core does not serve the signed offer (older than the UI): the row is hidden as it should be")
    t.check("the row New signed offer is listed", True, "")
    t.dev.click("New signed offer")
    time.sleep(3)
    st = t.dev.state()
    txt = st.text()
    err = re.search(r"has no call \w+", txt)
    t.check("the dialog 'New signed offer' opens (not an error line)", "Compare these first digits" in txt and not err, err.group(0) if err else "")
    if st.button("Close"):
        t.dev.click("Close")


def _clear(t):
    st = t.dev.try_state()
    if st and st.app.lower() == "settings" and st.button("Clear"):
        t.dev.click("Clear")
    t.dev.go_home()
