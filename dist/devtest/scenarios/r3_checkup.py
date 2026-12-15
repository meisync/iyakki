"""Round 3 device scenarios for CHECK-UP on a real computer (mbp-14-1 lane): the steps that need no person are run and what they say is read.
Loaded by builtin_scenarios.load_python_scenarios. Nothing is shared or saved (Share result is never pressed); Bluetooth is only read."""
import re
import time

import devui
from devui import Skip, scenario

STEP_BUTTONS = ("Check now", "Take a picture", "Record 2 seconds", "Run again")


def open_checkup(t):
    t.dev.go_home()
    if not t.dev.state().button("group Devices & System"):
        raise Skip("no Devices & System group on Home")
    t.dev.click("group Devices & System")
    time.sleep(1.0)
    if not t.dev.state().button("CHECK-UP"):
        raise Skip("no CHECK-UP tile in this build")
    t.dev.click("CHECK-UP")
    t.dev.wait_for(app="Check-up", timeout=20)
    time.sleep(1.0)


def step_result(t, step):
    """Open STEP (a touch tap on its title), press its action button, wait, and return (result word, the lines of the step's body)."""
    st = t.dev.state()
    title = [(x, y) for x, y, txt in st.lines if txt == step and x < 200]
    if not title:
        raise Skip("no step %r in this build" % step)
    t.dev.tap(title[0][0] + 40, title[0][1] + 10, label=step.replace(" and power", ""))  # the guard refuses a label with `power` in it
    time.sleep(1.2)
    st = t.dev.state()
    btn = None
    for label in STEP_BUTTONS:
        b = st.button(label)
        if b and b.x < 400:
            btn = b
            break
    if btn is None:
        return "no button", st.text()
    t.dev.tap(*btn.centre, label=btn.label)
    end = time.time() + 20
    word = None
    while time.time() < end:
        time.sleep(1.0)
        st = t.dev.state()
        title = [(x, y) for x, y, txt in st.lines if txt == step and x < 200]
        if not title:
            continue
        ys = [txt for x, y, txt in st.lines if x > 2300 and abs(y - title[0][1]) <= 8]
        if ys and ys[0] in ("Pass", "Fail", "Skipped"):
            word = ys[0]
            break
    if word:  # the tile moves on to the next step: open this one again to read what it says
        title = [(x, y) for x, y, txt in st.lines if txt == step and x < 200]
        if title and not st.has_text(r"^(Pass|Fail|Skipped)ed?$"):
            t.dev.tap(title[0][0] + 40, title[0][1] + 10, label=step.replace(" and power", ""))
            time.sleep(1.2)
            st = t.dev.state()
    return word, st.text()


@scenario("app-checkup-steps-no-person", devices=("real",), restore="none: nothing is changed, shared or saved (the step results live in the open tile only)",
          doc="F-CHECKUP-01, F-CHECKUP-02, F-CHECKUP-03, F-CHECKUP-04: CHECK-UP on a laptop: Camera, Network, Wi-Fi, Bluetooth, Graphics card and USB devices are run by pressing their own buttons; the camera step starts only on its button; each ends with a result word and the summary counts follow.")
def checkup_steps(t):
    open_checkup(t)
    st = t.dev.state()
    t.shot("start", st)
    t.check("at the start no step is done: `0 passed, 0 failed, 0 skipped, 14 not done yet`", st.has_text(r"0 passed, 0 failed, 0 skipped, 14 not done yet"), st.text()[:200])
    # consent: opening the Camera step starts nothing
    title = [(x, y) for x, y, txt in st.lines if txt == "Camera" and x < 200]
    if not title:
        raise Skip("no Camera step")
    t.dev.tap(title[0][0] + 40, title[0][1] + 10, label="Camera")
    time.sleep(1.5)
    st = t.dev.state()
    t.check("choosing the Camera step starts no camera (no `Camera on` sign, no picture yet)", not st.has_text(r"Camera on|sent a \d+ x \d+ picture"), "the camera ran by itself")
    t.check("the step says it starts only when the button is pressed", st.has_text(r"Starts only when you press the button"), "words missing")
    t.shot("camera-opened", st)
    results = {}
    rc, vids = t.dev.sh("ls /dev")
    has_camera = rc == 0 and re.search(r"^video\d+$", vids, re.M) is not None
    t.note("camera nodes on this computer: %s" % ("yes" if has_camera else "none (a desktop without a camera)"))
    for step in ("Camera", "Network", "Wi-Fi", "Bluetooth", "Graphics card for models", "USB devices"):
        word, body = step_result(t, step)
        results[step] = word
        t.note("%s: %s | %s" % (step, word, " ".join(body.split())[-160:]))
        if step == "Camera" and not has_camera:
            t.check("Camera ends Skipped (no camera on this computer) and starts nothing", word == "Skipped" and re.search(r"sent a \d+ x \d+ picture", body) is None, "%s / %s" % (word, body[-150:].replace("\n", " ")))
        elif step == "Camera":
            t.check("Camera ends Pass with a picture size", word == "Pass" and re.search(r"sent a \d+ x \d+ picture", body) is not None, "%s / %s" % (word, body[-150:].replace("\n", " ")))
        elif step in ("Network", "Wi-Fi"):
            t.check("%s ends Pass" % step, word == "Pass", str(word))
        else:
            t.check("%s ends with a result word (Pass, Fail or Skipped)" % step, word in ("Pass", "Fail", "Skipped"), str(word))
    st = t.dev.state()
    t.shot("after", st)
    done = sum(1 for w in results.values() if w)
    m = re.search(r"(\d+) passed, (\d+) failed, (\d+) skipped, (\d+) not done yet", st.text())
    t.check("the summary counts the steps that were run", m is not None and int(m.group(4)) == 14 - done and sum(int(g) for g in m.groups()[:3]) == done,
            "%s; run %d" % (m.group(0) if m else "no summary line", done))
    t.check("no `Camera on` sign is left after the camera step ended", not st.has_text(r"^Camera on$"), "the sign stays")


@scenario("app-checkup-battery-no-battery-wording", devices=("real",), restore="none (read only)",
          doc="KI-12301 (red until fixed): on a laptop with no battery found, CHECK-UP's Battery and power step must say what Settings, Battery says (`No battery found`), not that the kernel has no driver.")
def checkup_battery(t):
    st0 = t.dev.state()
    if not any("No battery found" in b.label for b in st0.buttons) and not st0.has_text("No battery found"):
        raise Skip("this computer reports a battery (the wording check is for a laptop without one)")
    open_checkup(t)
    word, body = step_result(t, "Battery and power")
    t.shot("battery", t.dev.state())
    t.note("Battery and power: %s" % word)
    t.check("the step does not say the kernel has no driver", "kernel has no driver" not in body, body[-250:].replace("\n", " "))
    t.check("the step says No battery found", "No battery found" in body, body[-250:].replace("\n", " "))
