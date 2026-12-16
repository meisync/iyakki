"""F-DEV-32: the test-tooling steps of the `.scn` format (wheel, pinch, drag, hold, chord, press/move/release, set-size, exact text, focus value,
widget, for-row). Every step that sends something goes through a guarded method of `devui.Device` (a fresh state first; a press that travels
is refused on a switch). `builtin_scenarios` registers `VERBS` in its extra-verb table, so `dist/devtest/run.py` and `dist/autotest` both have them.

  wheel down|up|left|right [X Y [NOTCHES]]     the mouse wheel (the middle of the screen when no place is given; 3 notches)
  pinch X Y FROM% TO% [MS]                     two fingers around a place: `pinch 640 360 100 150` spreads to one and a half times
  drag X1 Y1 X2 Y2 [hold=MS] [ms=MS] [finger] [force]    press, hold, travel, release; `finger`: a finger (scrolls, never clicks)
  drag-from LABEL DX DY [hold=MS] [ms=MS] [finger] [force]    the same, starting at the middle of the control called LABEL
  hold X Y [MS] [force]                        a long press at one place (700 ms)
  press X Y [force] | move X Y | release X Y   a drag made by hand; a `press` registers a release at the same place for the end of the scenario
  chord NAME                                   a key with modifiers: ctrl+shift+l, alt+2, ctrl+2, ctrl+tab, ctrl+alt+left, fn+volumeup
  set-size WxH [seconds=N]                     draw on a test surface (640x480, 800x480, 360x740...); the real screen comes back at the end
  rightclick X Y                               a right click (the context menu); toggles nothing
  drag ... steps=N                             the mouse button in N moves (2 to 200); KI-22201, KI-22004
  media NAME                                   a media key: play-pause, next, previous, stop, volumeup, volumedown, volumemute
  set-scale FACTOR                             the text size (a word or 0.85, 1, 1.25, 1.5, 2) applied at once; the size read before is put back at the end
  expect-text-exact TEXT                       some text of the screen IS this, whole (a line, a control's name or value); no OCR
  expect-focus-value [role=ROLE] [name="NAME"] VALUE    the focused control holds exactly VALUE
  expect-widget ROLE NAME [= VALUE]            a control of this role and name is on the screen (and holds VALUE)
  for-row F-X-1 [F-Y-2 ...] | for-row all      the checks from here on are evidence for these rows only (see `proves:`)
"""
import re

import devui

_OPT = re.compile(r'(\w+)=("[^"]*"|\S+)')


def _split(arg, flags=()):
    """Positional words, key=value options and bare flags of a step."""
    opts = {k: v.strip('"') for k, v in _OPT.findall(arg)}
    words = [w for w in _OPT.sub(" ", arg).split()]
    found = {f for f in flags if f in words}
    return [w for w in words if w not in found], opts, found


def _ints(words, n, what):
    if len(words) < n:
        raise devui.CheckFailed("%s: %d numbers are needed, got %r" % (what, n, " ".join(words)))
    try:
        return [int(w) for w in words[:n]]
    except ValueError:
        raise devui.CheckFailed("%s takes whole numbers, not %r" % (what, " ".join(words[:n])))


def _ms(opts, key, default):
    try:
        return int(opts.get(key, default))
    except ValueError:
        raise devui.CheckFailed("%s= takes milliseconds" % key)


def v_wheel(t, arg):
    words = arg.split()
    if not words or words[0] not in ("down", "up", "left", "right") or len(words) not in (1, 3, 4):
        raise devui.CheckFailed("wheel takes `down|up|left|right [X Y [NOTCHES]]`, not %r" % arg)
    if len(words) == 1:
        st = t.dev.state()
        x, y = st.width // 2, st.height // 2
    else:
        x, y = _ints(words[1:], 2, "wheel")
    t.dev.wheel(x, y, words[0], _ints(words[3:], 1, "wheel")[0] if len(words) == 4 else 3)


def v_pinch(t, arg):
    words = arg.split()
    x, y, start, end = _ints(words, 4, "pinch")
    t.dev.pinch(x, y, start, end, _ints(words[4:], 1, "pinch")[0] if len(words) > 4 else 400)


def v_drag(t, arg):
    words, opts, flags = _split(arg, ("finger", "force"))
    x1, y1, x2, y2 = _ints(words, 4, "drag")
    t.dev.drag(x1, y1, x2, y2, hold=_ms(opts, "hold", 0), ms=_ms(opts, "ms", 400), finger="finger" in flags, force="force" in flags, steps=_steps(opts))


def _steps(opts):
    if "steps" not in opts:
        return None
    try:
        n = int(opts["steps"])
    except ValueError:
        n = 0
    if not 2 <= n <= 200:
        raise devui.CheckFailed("steps= takes 2 to 200")
    return n


def v_rightclick(t, arg):
    x, y = _ints(arg.split(), 2, "rightclick")
    t.dev.rightclick(x, y)


MEDIA_KEYS = {"play-pause": "MediaPlayPause", "playpause": "MediaPlayPause", "next": "MediaNext", "previous": "MediaPrevious", "prev": "MediaPrevious",
              "stop": "MediaStop", "volumeup": "VolumeUp", "volumedown": "VolumeDown", "volumemute": "VolumeMute"}


def v_media(t, arg):
    name = MEDIA_KEYS.get(arg.strip().lower())
    if name is None:
        raise devui.CheckFailed("media takes one of %s, not %r" % (", ".join(sorted(MEDIA_KEYS)), arg))
    t.dev.key(name)


def v_drag_from(t, arg):
    """Start at the middle of a control found by name, so a scenario needs no pixel place."""
    m = re.match(r'^(?:"([^"]+)"|(.+?))\s+(-?\d+)\s+(-?\d+)((?:\s+\S+)*)$', arg.strip())
    if not m:
        raise devui.CheckFailed("drag-from takes `LABEL DX DY [hold=MS] [ms=MS] [finger] [force]`, not %r" % arg)
    label, dx, dy = m.group(1) or m.group(2), int(m.group(3)), int(m.group(4))
    _, opts, flags = _split(m.group(5), ("finger", "force"))
    b = t.dev.state().button(label)
    if b is None:
        raise devui.CheckFailed("drag-from: no control called %r on the screen" % label)
    x, y = b.centre
    t.dev.drag(x, y, max(0, x + dx), max(0, y + dy), hold=_ms(opts, "hold", 0), ms=_ms(opts, "ms", 400), finger="finger" in flags, force="force" in flags)


def v_hold(t, arg):
    words, _, flags = _split(arg, ("force",))
    x, y = _ints(words, 2, "hold")
    t.dev.hold(x, y, _ints(words[2:], 1, "hold")[0] if len(words) > 2 else 700, force="force" in flags)


def _pointer(step):
    def verb(t, arg):
        words, _, flags = _split(arg, ("force",))
        x, y = _ints(words, 2, step)
        t.dev.pointer(step, x, y, force="force" in flags)
        if step == "press":
            # a button that is left down would turn every later move into a drag: it comes up at the end whatever happens
            state = t.__dict__.setdefault("_pointer_down", [None])
            if state[0] is None:
                t.on_restore(lambda: _release_left_down(t), "release the pointer")
            state[0] = (x, y)
        elif step == "release":
            t.__dict__.setdefault("_pointer_down", [None])[0] = None
        elif t.__dict__.get("_pointer_down", [None])[0] is not None:
            t.__dict__["_pointer_down"][0] = (x, y)
    return verb


def _release_left_down(t):
    at = t.__dict__.get("_pointer_down", [None])[0]
    if at is not None:
        t.dev.pointer("release", at[0], at[1])
        t.__dict__["_pointer_down"][0] = None


def v_chord(t, arg):
    t.dev.chord(arg.strip())


def v_set_size(t, arg):
    words, opts, _ = _split(arg)
    m = re.match(r"^(\d+)[xX](\d+)$", words[0]) if words else None
    if not m:
        raise devui.CheckFailed("set-size takes `WIDTHxHEIGHT [seconds=N]` (640x480, 800x480, 360x740), not %r" % arg)
    if not t.__dict__.get("_size_restore"):
        # registered BEFORE the change: the real screen comes back even when a later step fails (and the device ends the surface by itself in time)
        t.on_restore(t.dev.reset_size, "the real screen size")
        t.__dict__["_size_restore"] = True
    try:
        seconds = int(opts.get("seconds", 600))
    except ValueError:
        raise devui.CheckFailed("seconds= takes a number")
    t.dev.set_size(int(m.group(1)), int(m.group(2)), seconds=seconds)


def v_set_scale(t, arg):
    word = arg.strip()
    try:
        factor = float(word)
    except ValueError:
        factor = None
    sizes = {"small": 0.85, "normal": 1.0, "large": 1.25, "larger": 1.5, "huge": 2.0}
    if factor is None and word.lower() not in sizes or factor is not None and not any(abs(factor - f) < 0.001 for f in sizes.values()):
        raise devui.CheckFailed("set-scale takes Small, Normal, Large, Larger, Huge or 0.85, 1, 1.25, 1.5, 2, not %r" % arg)
    if not t.__dict__.get("_scale_restore"):
        before = t.dev.config_get("display.size").strip().strip('"')
        # registered BEFORE the change: the size comes back even when a later step fails
        t.on_restore(lambda: t.dev.set_text_size(before), "the text size back to %s" % before)
        t.__dict__["_scale_restore"] = True
    t.dev.set_text_size(word)


def v_expect_text_exact(t, arg):
    t.assert_text_exact(arg)


def v_expect_focus_value(t, arg):
    opts = {k: v.strip('"') for k, v in _OPT.findall(arg) if k in ("role", "name")}
    value = re.sub(r'\b(role|name)=("[^"]*"|\S+)\s*', "", arg).strip()
    t.assert_focus_value(value, role=opts.get("role"), name=opts.get("name"))


def v_expect_widget(t, arg):
    m = re.match(r"^(\w+)\s+(.+?)(?:\s+=\s+(.*))?$", arg.strip())
    if not m:
        raise devui.CheckFailed("expect-widget takes `ROLE NAME [= VALUE]`, not %r" % arg)
    role, name, value = m.group(1), m.group(2).strip().strip('"'), m.group(3)
    st = t.dev.state()
    w = st.widget(name, role)
    label = "%s %r" % (role, name) + ("" if value is None else " holds %r" % value)
    if w is None:
        other = st.widget(name)
        t.check(label, False, ("it is a %s" % other.role) if other is not None else ("no such control" + ("" if st.has_widgets else " (this image lists no controls in `dev state`)")))
    else:
        t.check(label, value is None or w.value == value.strip(), "value %r%s" % (w.value, (" [%s]" % ", ".join(w.flags)) if w.flags else ""))


def v_for_row(t, arg):
    rows = [] if arg.strip().lower() in ("all", "") else re.split(r"[,\s]+", arg.strip())
    t.for_rows(*rows)


VERBS = {"wheel": v_wheel, "pinch": v_pinch, "drag": v_drag, "drag-from": v_drag_from, "hold": v_hold, "press": _pointer("press"), "move": _pointer("move"),
         "release": _pointer("release"), "chord": v_chord, "set-size": v_set_size, "set-scale": v_set_scale, "rightclick": v_rightclick, "media": v_media, "expect-text-exact": v_expect_text_exact,
         "expect-focus-value": v_expect_focus_value, "expect-widget": v_expect_widget, "for-row": v_for_row}
