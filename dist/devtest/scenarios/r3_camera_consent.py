"""Round 3 device scenarios for the camera yes answers of an SDK app (mbp-14-1 lane): SAMPLE's Cameras pane asks on a card, the four answers behave as the
rows F-SDK-8910, 8911, 8912, 8913 and 9980 say, and Settings, Camera privacy lists and takes back a kept yes. Every kept yes is revoked again (finally)."""
import re
import time

import devui
from devui import Skip, scenario


def open_sample_cameras(t):
    t.dev.go_home()
    if not t.dev.state().button("group Build"):
        raise Skip("no Build group on Home")
    t.dev.click("group Build")
    time.sleep(1.0)
    if not t.dev.state().button("SAMPLE"):
        raise Skip("no SAMPLE tile in this build")
    t.dev.click("SAMPLE")
    t.dev.wait_for(app="SAMPLE", timeout=20)
    time.sleep(1.0)
    t.dev.click("Cameras")
    time.sleep(2.0)


def tick_and_show(t):
    """Tick the first camera of the list and press Show. Returns its name, or raises Skip when the list is empty."""
    end = time.time() + 10
    while True:
        st = t.dev.state()
        m = re.search(r"^\[([ x])\] (.+?) \(", st.text(), re.M)
        if m or time.time() > end:
            break
        time.sleep(0.7)
    if not m:
        if st.line(r"Live$") or "wants to show" in st.text():
            return None
        raise Skip("SAMPLE's Cameras pane lists no camera on this computer")
    if m.group(1) == " ":
        t.dev.click(m.group(2))
        time.sleep(0.6)
    t.dev.click("Show")
    time.sleep(2.0)
    return m.group(2)


def card(t):
    st = t.dev.state()
    return st if "wants to show" in st.text() else None


def wait_live(t, timeout=15):
    end = time.time() + timeout
    while time.time() < end:
        st = t.dev.state()
        if re.search(r"Live$", st.text(), re.M) and st.button("Snapshot"):
            return st
        time.sleep(0.6)
    return None


def open_privacy_page(t):
    """Settings, then the Camera privacy page found through the search box (the box is emptied again with Clear). Returns False when the page is not in this build."""
    t.dev.go_home()
    t.dev.key("s")
    t.dev.wait_for(app="Settings", timeout=15)
    time.sleep(1.5)
    if t.dev.state().button("Clear"):
        t.dev.click("Clear")
        time.sleep(0.5)
    t.dev.click("Search")
    time.sleep(0.5)
    t.dev.text("Camera privacy")
    time.sleep(1.5)
    st = t.dev.state()
    row = [(x, y, txt) for x, y, txt in st.lines if txt == "Camera privacy" and x < 320 and y > 120]
    if not row:
        t.dev.click("Clear")
        return False
    t.dev.tap(row[0][0] + 20, row[0][1] + 12, label="Camera privacy")
    time.sleep(1.5)
    t.dev.click("Clear")
    time.sleep(1.0)
    return True


def revoke_all(t):
    """Settings, Camera privacy: Revoke every row until none is left (a safe no-op when there is none)."""
    if not open_privacy_page(t):
        return
    for _ in range(6):
        rev = t.dev.state().button("Revoke")
        if not rev:
            break
        t.dev.tap(*rev.centre, label="Revoke")
        time.sleep(1.5)


@scenario("sample-cameras-consent-answers", devices=("real",), restore="every kept camera yes is taken back in Settings, Camera privacy (finally); the Settings search box is emptied",
          doc="F-SDK-8910, 8911, 8912, 8913, 9980 on a computer with a camera: the card of SAMPLE's Cameras pane; Just this once keeps nothing (asks again), Deny says no, This session shows in Camera privacy and Revoke makes it ask again, While this app is open holds until the app is left.")
def consent_answers(t):
    t.on_restore(lambda: revoke_all(t), "take back every kept camera yes")
    open_sample_cameras(t)
    name = tick_and_show(t)
    st = card(t)
    if st is None:
        raise Skip("no consent card (an earlier yes is kept; revoked by the restore, run again)")
    t.shot("card", st)
    t.check("the card names the app and the camera", re.search(r"sample \(Sample\) wants to show 1 camera: " + re.escape(name or ""), st.text()) is not None, st.text()[-300:])
    for label in ("Allow while this app is open", "Allow for this session", "Allow just this once", "Deny"):
        t.check("the card offers `%s`" % label, st.button(label) is not None, "button missing")
    t.check("the card says nothing is recorded or saved", "Nothing is recorded or saved" in st.text(), "words missing")
    t.note("fourth answer `Always allow this app` on the card: %s" % (st.button("Always allow this app") is not None))

    # Just this once: live now, nothing kept
    t.dev.click("Allow just this once")
    live = wait_live(t)
    t.check("Just this once: the live picture shows", live is not None, "no Live sign")
    if live:
        t.shot("once-live", live)
    t.dev.click("Close")
    time.sleep(1.5)
    name = tick_and_show(t) or name
    t.check("Just this once kept nothing: the card asks again", card(t) is not None, "no card on the second Show")

    # Deny
    t.dev.click("Deny")
    time.sleep(1.5)
    st = t.dev.state()
    t.shot("denied", st)
    t.check("Deny says `You said no.`", "You said no." in st.text(), st.text()[-200:])
    t.dev.click("Back to the list")
    time.sleep(1.0)

    # This session: Live, listed in Camera privacy, Revoke makes it ask again
    tick_and_show(t)
    if card(t) is None:
        raise devui.CheckFailed("the card did not come back after Deny")
    t.dev.click("Allow for this session")
    t.check("This session: the live picture shows", wait_live(t) is not None, "no Live sign")
    t.dev.click("Close")
    time.sleep(1.0)
    if not open_privacy_page(t):
        raise Skip("no Camera privacy page in this build")
    st = t.dev.state()
    t.shot("privacy-session", st)
    t.check("Camera privacy lists the app with `(this session)`", re.search(r"sample: .+\(this session\)", st.text()) is not None, st.text()[-300:])
    rev = st.button("Revoke")
    t.check("the row has a Revoke button", rev is not None, "no Revoke")
    if rev:
        t.dev.tap(*rev.centre, label="Revoke")
        time.sleep(1.5)
        st = t.dev.state()
        t.shot("privacy-revoked", st)
        t.check("Revoke says the app was taken back and asks again", "was taken back" in st.text() and "asks again" in st.text(), st.text()[-300:])
        t.check("no kept yes is left", "No app has a kept yes" in st.text(), st.text()[-300:])
    open_sample_cameras(t)
    tick_and_show(t)
    t.check("after Revoke the card is back", card(t) is not None, "no card")

    # While this app is open: kept until the app is left
    t.dev.click("Allow while this app is open")
    t.check("While open: the live picture shows", wait_live(t) is not None, "no Live sign")
    t.dev.click("Close")
    time.sleep(1.5)
    tick_and_show(t)
    held = card(t) is None and wait_live(t) is not None
    t.check("While open: the next Show in the same app opens without a card", held, "the card asked again" if card(t) else "no live picture")
    if held:
        t.dev.click("Close")
        time.sleep(1.0)
    open_sample_cameras(t)  # leaves SAMPLE (Home) and opens it again
    tick_and_show(t)
    t.check("While open ended with the app: the card asks again after SAMPLE was left and opened again", card(t) is not None, "no card")
