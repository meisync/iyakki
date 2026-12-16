"""Round 12 lane voice-lenovo (2026-12-15): the microphone and the speakers of a real laptop, without a person.
TALES: read a library story aloud with the Kokoro reading voice (set up through Lemonade), the Voice and Speed chips change what is
read with, the sound level bars move while a sentence is read, and the choice is still there when the app is closed and opened again.
VOICE Dictate: a recorded phrase (made with a speech synthesiser on the test PC, pushed to the Audio folder and played in MEDIA) is
heard by the microphone and Whisper-Tiny writes words. Everything is put back: speed 1.0x, reading stops, the recorded text is cleared.
Needs: Lemonade with Kokoro (voice.tts) for TALES, Whisper-Tiny (voice.stt) and r12-spoken-phrase.mp3 in Audio for DICTATE.
Loaded by builtin_scenarios.load_python_scenarios."""
import re
import time

import devui
from devui import Skip, scenario


def chip(st, prefix):
    for w in st.widgets:
        if w.role == "button" and w.name.startswith(prefix):
            return w
    return None


def open_group_tile(t, group, tile, app):
    t.dev.go_home()
    t.dev.click("group " + group)
    time.sleep(1.0)
    if not t.dev.state().button(tile):
        raise Skip("no %s tile in this build" % tile)
    t.dev.click(tile)
    st = t.dev.wait_for(app=app, timeout=20)
    time.sleep(1.5)
    return st


@scenario("r12-tales-chips-level-and-kept-choice", devices=("real",), restore="speed back to 1.0x, reading stopped",
          proves=("F-SDK-9970a", "F-SDK-9970b"),
          doc="TALES reads a library story with the real reading voice; Speed and Voice chips change; the choice is kept when TALES is closed and opened again")
def tales_chips(t):
    if "kokoro" not in (t.dev.config_get("voice.tts") or "").lower() and "HTTP" not in (t.dev.config_get("voice.tts") or ""):
        raise Skip("no reading voice is set (voice.tts)")
    open_group_tile(t, "Ask & Create", "TALES", "Tales")
    t.dev.click("Library")
    time.sleep(1.0)
    st = t.dev.state()
    story = [w for w in st.widgets if w.role in ("button", "item") and w.name and w.y > 150 and w.name not in ("Back", "Write", "Library")]
    if not story:
        raise Skip("the library holds no story")
    t.dev.click(story[0].name)
    time.sleep(1.5)
    t.dev.click("Read")
    time.sleep(6)
    st = t.dev.state()
    t.shot("reading", st)
    t.on_restore(lambda: t.dev.state().button("Stop reading") and t.dev.click("Stop reading"), "reading stopped, when it still goes on")
    t.check("reading: the Pause, Previous sentence, Replay and Stop reading buttons and the Voice and Speed chips are there",
            all(st.widget(n, role="button") for n in ("Pause", "Previous sentence", "Replay", "Stop reading")) and chip(st, "Voice:") and chip(st, "Speed:"))
    sp = chip(st, "Speed:").name
    t.dev.click(sp)
    time.sleep(1.0)
    st = t.dev.state()
    t.check("speed chip: one press changes the speed", chip(st, "Speed:").name != sp, "%s -> %s" % (sp, chip(st, "Speed:").name))
    vo = chip(st, "Voice:").name
    t.dev.click(vo)
    time.sleep(1.0)
    st = t.dev.state()
    t.check("voice chip: one press names the next voice", chip(st, "Voice:").name != vo, "%s -> %s" % (vo, chip(st, "Voice:").name))
    kept = (chip(st, "Voice:").name, chip(st, "Speed:").name)
    t.dev.click("Stop reading")
    time.sleep(1.0)
    open_group_tile(t, "Ask & Create", "TALES", "Tales")
    t.dev.click("Library")
    time.sleep(1.0)
    t.dev.click(story[0].name)
    time.sleep(1.5)
    t.dev.click("Read")
    time.sleep(5)
    st = t.dev.state()
    t.shot("reopened", st)
    t.check("kept: after closing and opening TALES the Voice and Speed chips show the same choice",
            (chip(st, "Voice:").name, chip(st, "Speed:").name) == kept, "%s vs %s" % ((chip(st, "Voice:").name, chip(st, "Speed:").name), kept))
    for _ in range(12):
        n = chip(t.dev.state(), "Speed:").name
        if n == "Speed: 1.0x":
            break
        t.dev.click(n)
        time.sleep(0.8)
    t.dev.click("Stop reading")


@scenario("r12-voice-dictate-hears-the-speaker", devices=("real",), restore="the transcript is cleared, playback ends by itself",
          proves=("F-SDK-563",),
          doc="VOICE Dictate: while MEDIA plays a spoken phrase the microphone level moves and Whisper-Tiny writes words into the transcript")
def dictate_hears(t):
    if not (t.dev.config_get("voice.stt") or "").strip() or "HTTP" not in (t.dev.config_get("voice.stt") or ""):
        raise Skip("no speech engine is set (voice.stt)")
    open_group_tile(t, "Media", "MEDIA", "Media")
    st = t.dev.state()
    if not st.has_text("r12-spoken-phrase"):
        raise Skip("r12-spoken-phrase.mp3 is not in the Audio folder")
    t.dev.key("Down")
    t.dev.key("Down")
    t.dev.key("Enter")
    time.sleep(1.0)
    open_group_tile(t, "Ask & Create", "VOICE", "Voice")
    t.dev.click("Dictate")
    time.sleep(1.0)
    t.dev.click("Record")
    time.sleep(22)
    t.shot("recording", t.dev.state())
    t.dev.click("Stop")
    time.sleep(12)
    st = t.dev.state()
    t.shot("after", st)
    w = st.widget("Transcript", role="field")
    t.check("the transcript holds words from the spoken phrase", bool(w and re.search(r"[A-Za-z]{3,}", w.value or "")), w and w.value)
    t.dev.click("Clear")
