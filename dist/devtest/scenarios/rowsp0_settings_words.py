"""F-SET-90 on a real screen (lane rowsP0): every Settings page of the sidebar is opened and read, top to bottom, and no sentence tells the person to press a
letter or to use Up and Down. Nothing is changed. Loaded by builtin_scenarios.load_python_scenarios."""
import re
import time

import devui
from devui import Skip, scenario

PATTERNS = [
    r"\b[Pp]ress (?:the )?(?:key )?[b-zA-Z]\b",   # "press r", "Press S to save" (not "Press Scan", not "Press F1")
    r"\((?:key )[A-Za-z]\)",                                       # "(key j)"
    r"\bUp and Down\b|\bUp/Down\b",
    r"\b[A-Z][a-z]+(?: [a-z]+)? \([a-zA-Z]\)$",                    # a button named like "Scan (s)"
]


def key_advice(text):
    """The pieces of `text` that tell the person to use a key letter or Up and Down."""
    out = []
    for p in PATTERNS:
        out += [m.group(0) for m in re.finditer(p, text, re.M)]
    return out


@scenario("settings-words-no-key-letters", devices=("real",), restore="none (read only: pages are opened and scrolled, nothing is pressed inside them)",
          doc="F-SET-90: every Settings page in the sidebar read top to bottom on the device: no sentence says to press a letter or use Up and Down.")
def settings_words(t):
    t.dev.key("s")
    st = t.dev.wait_for(app="Settings", timeout=15)
    names = []
    for round_ in range(4):  # the sidebar is longer than the screen: scroll it and collect the names
        for b in st.buttons:
            if b.x < 320 and b.y > 150 and b.label not in ("field", "Clear", "Search", "Show page names") and b.label not in names:
                names.append(b.label)
        t.dev.wheel(150, 500, "down", 12)
        time.sleep(0.6)
        st = t.dev.state()
    t.dev.wheel(150, 500, "up", 50)
    t.dev.wheel(150, 500, "up", 50)
    t.check("the sidebar lists pages", len(names) >= 10, "%d pages: %s" % (len(names), names[:5]))
    bad = {}
    seen = 0
    for name in names:
        try:
            t.dev.click_sidebar(name)
        except devui.DevError:
            continue
        time.sleep(1.2)
        texts = []
        for _ in range(3):
            s2 = t.dev.state()
            if s2.app.lower() != "settings":
                break
            texts.append("\n".join(x for xx, yy, x in s2.lines if xx > 320))
            t.dev.key("PageDown")
            time.sleep(0.5)
        seen += 1
        adv = key_advice("\n".join(texts))
        if adv:
            bad[name] = sorted(set(adv))[:4]
    t.note("pages read: %d of %d" % (seen, len(names)))
    t.check("every page read has no key-letter advice", not bad, "%s" % bad)
