"""The autotest verbs added to the dist/devtest `.scn` format (no new format; the safety guard of devui still checks every input).

  expect-golden STEP [mask=x,y,w,h ...] [budget=PERCENT]   the shot labelled STEP against dist/autotest/golden/<ROW>/STEP.png (a missing golden is NEW)
  expect-audit REGEX                                       the audit tail of the device (`dev logs --system --source audit`) matches
  expect-serial REGEX                                      the guest's serial log matches (QEMU only)
  expect-sh COMMAND ==> REGEX                              a command in the guest through `dev shell` (answered by the dev machine switch) prints a match
  expect-info REGEX                                        `dev info` (the compatibility report and the device lines) matches
  expect-config KEY VALUE                                  `dev config get KEY` equals VALUE
  expect-http URL STATUS [REGEX]                           a loopback URL ({http} is the guest's forwarded web port, https or http) answers STATUS (and the body matches)
  expect-fake-saw NAME METHOD PATH-REGEX [MIN]             the fake NAME of the `net:` header recorded at least MIN (default 1) requests with that method (`*` = any) and path
  expect-fake-none NAME                                    the fake NAME recorded no request at all (the product did not call out)
  config-set KEY VALUE                                     `dev config set` for the scenario; the value read before is put back at the end, even when a check failed
  expect-button LABEL / expect-no-button LABEL             `dev state` lists (or does not list) a button whose name contains LABEL (case ignored)
  expect-focus REGEX / expect-no-focus                     the focused field named by `dev state` matches REGEX / nothing has the focus (check this BEFORE any `text`)
  expect-no-text REGEX                                     the text of `dev state` does NOT match REGEX (e.g. a secret never listed)
  expect-buttons-changed BEFORE AFTER [MIN_PIXELS]         the area of the buttons (below the top bar, from the BEFORE shot's state) differs between two shots by at least
                                                           MIN_PIXELS (default 20) pixels: a focus ring or a pressed look; the clock in the top bar is outside it
  pause SECONDS                                            wait (at most 30 s) for a slow effect, e.g. a driver reading a setting again
  scroll-on REGEX [down|up] [DISTANCE]                     a guarded swipe that STARTS on the first screen line matching REGEX (a list inside a page)
  expect-line-moved BEFORE AFTER REGEX                     the line matching REGEX is at another y in the state of the two shots
  expect-line-fixed BEFORE AFTER REGEX                     the line matching REGEX is at the same y (within 4 px) in both
  expect-pixels-same BEFORE AFTER [MAX_PIXELS]             at most MAX_PIXELS (default 3000) pixels differ between the two shots (the clock and nothing else)
  remember-value KEY LABEL-REGEX                           read the value drawn right of the row whose label matches (a dropdown's current choice) and keep it as KEY
  pick-in-dropdown LABEL-REGEX OPTION                      tap the value of that row (opens the dropdown) and press the option named OPTION
  restore-pick LABEL-REGEX KEY                             at the end, choose the remembered value KEY again in that row's dropdown (even when a check failed)
  skip-unless-screen-width PIXELS                          skip the scenario on a narrower screen
  expect-topbar-changed BEFORE AFTER [MIN_PIXELS]          the right part of the top bar (its buttons and accents) differs by at least MIN_PIXELS (default 300)
  covers N                                                 documentation only: marks that the checks above this line belong to clause N (no effect on the result)
  wheel, pinch, drag, drag-from, hold, press, move, release, chord, set-size, set-scale, expect-text-exact, expect-focus-value, expect-widget, for-row
                                                           the test-tooling steps of dist/devtest/gesture_verbs.py (F-DEV-32; registered by builtin_scenarios, so they work here too;
                                                           a drag that starts on a switch is refused by the guard)

Sound verbs (listen.py judges the guest's recording of this scenario's window; the QEMU session records with -audiodev wav, see AUTOTEST.md):
  expect-tone HZ [tol] [left|right]                        a tone at HZ within tol Hz (default 10) is there, at -40 dBFS or louder, for 0.2 s or more
  expect-level LOW HIGH                                    the RMS of the window is between LOW and HIGH dBFS
  expect-silence                                           no window of the recording is louder than -60 dBFS
  expect-sound-within SECONDS                              the first sound starts no later than SECONDS after the scenario began
  expect-speech MIN MAX                                    the voiced span (energy envelope, hangover) lasts MIN to MAX seconds; it does NOT recognise words
A sound verb with no recording is refused (the check fails with the reason), never passed.

`ACTIVE` is the runner's hand-over: current row, golden folder, the update switch and the guest helpers. Pure when `ACTIVE` is faked.
"""
import os
import re
import ssl
import sys
import urllib.error
import urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "devtest"))
sys.path.insert(0, HERE)
import builtin_scenarios  # noqa: E402
import devui  # noqa: E402
import golden  # noqa: E402
import listen  # noqa: E402

SOUND_VERBS = ("expect-tone", "expect-level", "expect-silence", "expect-sound-within", "expect-speech")


class Active:
    row = ""
    golden_root = os.path.join(HERE, "golden")
    update_golden = False
    sh = None            # callable(command) -> (exit code, output), or None
    serial = None        # callable() -> text, or None
    http_base = None     # the guest's forwarded web port on this host, e.g. "https://127.0.0.1:28443" (the QEMU profile hands it over), or None
    fakes = None         # the run's netfakes.NetProfile (header `net:`), or None
    new_goldens = []     # [(row, step, path)] the runner turns into NEW-GOLDEN
    golden_diffs = []    # [(row, step, diff png path)]
    wav_path = None      # the QEMU guest's recording (-audiodev wav), or None: the sound verbs are then refused
    wav_start = 0       # frames already in that file when this scenario began: the window the sound verbs judge

    @classmethod
    def reset(cls, row="", **kw):
        cls.row, cls.sh, cls.serial, cls.http_base, cls.fakes = row, None, None, None, None
        cls.update_golden, cls.golden_root = False, os.path.join(HERE, "golden")
        cls.new_goldens, cls.golden_diffs = [], []
        cls.wav_path, cls.wav_start = None, 0
        for k, v in kw.items():
            setattr(cls, k, v)
        if cls.wav_path and os.path.isfile(cls.wav_path):
            cls.wav_start = listen.frame_count(cls.wav_path)


def _find_shot(t, step):
    for s in reversed(t.shots):
        if s.label == step:
            return s
    return t.shot(step, t.dev.state())


def v_expect_golden(t, arg):
    words = arg.split()
    if not words:
        raise devui.CheckFailed("expect-golden needs a step name")
    step, rest = words[0], words[1:]
    masks = golden.parse_masks([w for w in rest if w.startswith("mask=")])
    budget = golden.DEFAULT_BUDGET
    for w in rest:
        if w.startswith("budget="):
            budget = float(w.split("=", 1)[1])
    if not golden.HAVE_PIL:
        t.skipped_check("golden %s" % step, "no PIL")
        return
    shot = _find_shot(t, step)
    gp = golden.golden_path(Active.golden_root, Active.row, step)
    if not os.path.isfile(gp):
        if Active.update_golden:
            os.makedirs(os.path.dirname(gp), exist_ok=True)
            with open(shot.path, "rb") as src, open(gp, "wb") as dst:
                dst.write(src.read())
        Active.new_goldens.append((Active.row, step, shot.path))
        t.note("NEW golden %s/%s: a candidate for review, not a pass" % (Active.row, step))
        return
    if Active.update_golden:
        with open(shot.path, "rb") as src, open(gp, "wb") as dst:
            dst.write(src.read())
        t.note("golden %s/%s rewritten (--update-golden); review it before committing" % (Active.row, step))
        return
    r = golden.compare(gp, shot.path, masks, budget)
    if not r["ok"] and r["size_ok"]:
        dp = os.path.splitext(shot.path)[0] + "-golden-diff.png"
        golden.write_diff_picture(gp, shot.path, r["_hot"], dp)
        Active.golden_diffs.append((Active.row, step, dp))
    t.check("golden %s within %.2f%% (%d pixels counted)" % (step, budget, r["counted"]), r["ok"],
            "%.3f%% changed" % r["changed_percent"] if r["size_ok"] else "the picture size differs from the golden")


def v_expect_audit(t, arg):
    text = t.dev.run(["logs", "--system", "--source", "audit", "-n", "400"])
    m = re.search(arg, text)
    t.check("audit tail matches %r" % arg, m is not None, ("found %r" % m.group(0)[:80]) if m else "not in the last 400 audit lines")


def v_expect_serial(t, arg):
    if Active.serial is None:
        raise devui.Skip("no serial log on this target")
    m = re.search(arg, Active.serial())
    t.check("serial log matches %r" % arg, m is not None, ("found %r" % m.group(0)[:80]) if m else "not in the serial log")


def v_expect_sh(t, arg):
    if Active.sh is None:
        raise devui.Skip("no guest shell on this target")
    cmd, sep, rx = arg.partition("==>")
    if not sep:
        raise devui.CheckFailed("expect-sh is `COMMAND ==> REGEX`")
    code, out = Active.sh(cmd.strip())
    m = re.search(rx.strip(), out)
    t.check("`%s` prints %r" % (cmd.strip()[:60], rx.strip()), code == 0 and m is not None, "exit %s, output: %s" % (code, out[-120:].replace("\n", " | ")))


def v_expect_info(t, arg):
    text = t.dev.info()
    m = re.search(arg, text)
    t.check("dev info matches %r" % arg, m is not None, ("found %r" % m.group(0)[:80]) if m else "not in `dev info`")


def v_expect_config(t, arg):
    key, _, want = arg.partition(" ")
    got = t.dev.config_get(key)
    val = got.split("=", 1)[1].strip() if "=" in got else got.strip()
    t.check("config %s is %s" % (key, want.strip()), val == want.strip(), "read %r" % val)


def v_expect_http(t, arg):
    words = arg.split(None, 2)
    if len(words) < 2:
        raise devui.CheckFailed("expect-http is `URL STATUS [REGEX]`")
    url = words[0]
    if "{http}" in url:
        if not Active.http_base:
            raise devui.Skip("no forwarded web port on this target")
        url = url.replace("{http}", Active.http_base)
    if not re.match(r"^https?://(127\.0\.0\.1|localhost)[:/]", url):
        raise devui.CheckFailed("expect-http only talks to loopback, not %s" % url)
    ctx = None
    if url.startswith("https://"):   # the guest's own web port: a certificate of its own, checked by fingerprint elsewhere (core_scenarios.Web), loopback only here
        ctx = ssl.create_default_context()
        ctx.check_hostname, ctx.verify_mode = False, ssl.CERT_NONE
    try:
        with urllib.request.urlopen(url, timeout=10, context=ctx) as r:
            status, body = r.status, r.read(65536).decode("utf-8", "replace")
    except urllib.error.HTTPError as e:
        status, body = e.code, ""
    ok = str(status) == words[1] and (len(words) < 3 or re.search(words[2], body) is not None)
    t.check("%s answers %s" % (url, words[1]), ok, "status %s" % status)


def _fake(arg_name):
    if Active.fakes is None:
        raise devui.Skip("no net profile in this run (header `net: NAMES`)")
    if arg_name not in Active.fakes:
        raise devui.CheckFailed("the fake %r is not part of this scenario's `net:` header (running: %s)" % (arg_name, ", ".join(Active.fakes.names)))
    return Active.fakes[arg_name]


def v_expect_fake_saw(t, arg):
    words = arg.split()
    if len(words) not in (3, 4):
        raise devui.CheckFailed("expect-fake-saw is `NAME METHOD PATH-REGEX [MIN]`")
    f = _fake(words[0])
    need = int(words[3]) if len(words) == 4 else 1
    n = f.count(words[1], words[2])
    t.check("fake %s saw %s %s (at least %d)" % (words[0], words[1], words[2], need), n >= need, "%d seen; paths: %s" % (n, ", ".join(sorted({r["path"] for r in f.requests()}))[:200] or "none"))


def v_expect_fake_none(t, arg):
    f = _fake(arg.strip())
    n = len(f.requests())
    t.check("fake %s saw no request" % arg.strip(), n == 0, "%d request(s) seen" % n)


def v_click_if_button(t, arg):
    """Press the button only when the screen shows it (a toast such as "Set the time zone from the network?" in a fresh guest); never fails, never skips."""
    st = t.dev.state()
    if st is not None and st.button(arg):
        t.dev.click(arg)


def v_click_unless_button(t, arg):
    """`click-unless-button WANTED | CLICK`: press CLICK only when no button WANTED is listed (a toggle that must end up on); the press is undone at the end; r5 lane lenovo-105."""
    wanted, _, press = arg.partition("|")
    wanted, press = wanted.strip(), press.strip()
    if not wanted or not press:
        raise devui.CheckFailed("click-unless-button is `WANTED | CLICK`")
    st = t.dev.state()
    if st is not None and not any(wanted.lower() in b.label.lower() for b in st.buttons):
        t.dev.click(press)
        t.on_restore(lambda: t.dev.click(press), "press %s again (the toggle was off when the scenario began)" % press)


def _state(t):
    st = t.dev.state()
    if st is None:
        raise devui.CheckFailed("the screen state is unknown")
    return st


def v_config_set(t, arg):
    key, _, value = arg.partition(" ")
    if not key:
        raise devui.CheckFailed("config-set is `KEY VALUE`")
    if re.search(r"pair|firewall|password|token|secret|vault|update|reset|developer|devmode|trust|wipe|format|net\.|wifi|vpn", key, re.I):
        raise devui.CheckFailed("config-set refuses the key %r: only look, display and keyboard settings may be changed by a scenario" % key)
    got = t.dev.config_get(key)
    old = got.split("=", 1)[1].strip() if "=" in got else got.strip()
    old = "" if old == '""' else old   # `dev config get` prints an empty value as ""
    t.dev.config_set(key, value.strip())
    t.on_restore(lambda k=key, o=old: t.dev.config_set(k, o), "config set %s back to %r" % (key, old))
    t.note("config %s: %r -> %r (put back at the end)" % (key, old, value.strip()))


def v_expect_button(t, arg):
    st = _state(t)
    t.check("a button named %r is listed" % arg, any(arg.lower() in b.label.lower() for b in st.buttons), "%d buttons listed" % len(st.buttons))


def v_expect_no_button(t, arg):
    st = _state(t)
    t.check("no button named %r is listed" % arg, not any(arg.lower() in b.label.lower() for b in st.buttons), "%d buttons listed" % len(st.buttons))


def v_expect_focus(t, arg):
    st = _state(t)
    t.check("the focused field matches %r" % arg, bool(st.focused) and re.search(arg, st.focused, re.I) is not None, "focused: %r" % st.focused)


def v_expect_no_focus(t, arg):
    st = _state(t)
    t.check("no field has the focus", not st.focused and not st.focused_secret, "focused: %r" % st.focused)


def v_expect_no_text(t, arg):
    st = _state(t)
    m = re.search(arg, st.text(), re.I)
    t.check("the state text does not match %r" % arg, m is None, ("found %r" % m.group(0)[:40]) if m else "absent")


def buttons_box(state, pad=8):
    """(x0, y0, x1, y1) around every button of the state that lies below the top bar (the top 4.5 percent of the screen), or None."""
    bs = [b for b in state.buttons if b.y >= state.height * 0.045 and b.w > 0 and b.h > 0]
    if not bs:
        return None
    return (max(0, min(b.x for b in bs) - pad), max(0, min(b.y for b in bs) - pad),
            max(b.x + b.w for b in bs) + pad, max(b.y + b.h for b in bs) + pad)


def changed_pixels(a_img, b_img, box, per_channel=24):
    from PIL import ImageChops
    d = ImageChops.difference(a_img.convert("RGB").crop(box), b_img.convert("RGB").crop(box))
    r, g, b = d.split()
    m = ImageChops.lighter(ImageChops.lighter(r, g), b)
    return sum(m.histogram()[per_channel + 1:])


def v_skip_unless_screen_width(t, arg):
    st = _state(t)
    if st.width < int(arg):
        raise devui.Skip("the screen is %d px wide, the row is about screens of %s px or more" % (st.width, arg))


def v_expect_topbar_changed(t, arg):
    words = arg.split()
    if len(words) not in (2, 3):
        raise devui.CheckFailed("expect-topbar-changed is `BEFORE AFTER [MIN_PIXELS]`")
    if not devui.HAVE_PIL:
        raise devui.Skip("no PIL: pictures cannot be compared")
    a, b = _find_shot(t, words[0]), _find_shot(t, words[1])
    w, h = a.image.size
    box = (int(w * 0.40), 0, w, max(2, int(h * 0.045)))   # the right part of the top bar: its buttons and accents (the clock is a few pixels)
    need = int(words[2]) if len(words) == 3 else 300
    n = changed_pixels(a.image, b.image, box)
    t.check("the top bar differs between %s and %s by at least %d pixels" % (words[0], words[1], need), n >= need, "%d pixels differ" % n)


def v_expect_buttons_changed(t, arg):
    words = arg.split()
    if len(words) not in (2, 3):
        raise devui.CheckFailed("expect-buttons-changed is `BEFORE AFTER [MIN_PIXELS]`")
    if not devui.HAVE_PIL:
        raise devui.Skip("no PIL: pictures cannot be compared")
    a, b = _find_shot(t, words[0]), _find_shot(t, words[1])
    box = buttons_box(a.state) if a.state is not None else None
    if box is None:
        raise devui.CheckFailed("the shot %r has no state with buttons to find the area from" % words[0])
    need = int(words[2]) if len(words) == 3 else 20
    n = changed_pixels(a.image, b.image, box)
    t.check("the button area differs between %s and %s by at least %d pixels" % (words[0], words[1], need), n >= need, "%d pixels differ in %s" % (n, box))


def _line_y(shot, rx):
    if shot.state is None:
        raise devui.CheckFailed("the shot %r has no screen state" % shot.label)
    ln = shot.state.line(rx)
    if ln is None:
        raise devui.CheckFailed("no line matching %r on the shot %r" % (rx, shot.label))
    return ln[1]


def v_pause(t, arg):
    import time
    try:
        n = float(arg)
    except ValueError:
        raise devui.CheckFailed("pause is `SECONDS`")
    time.sleep(max(0.0, min(30.0, n)))


def v_scroll_on(t, arg):
    words = arg.split()
    direction, dist = "down", 100
    while words and (words[-1] in ("down", "up") or words[-1].isdigit()):
        w = words.pop()
        if w.isdigit():
            dist = int(w)
        else:
            direction = w
    rx = " ".join(words)
    st = _state(t)
    ln = st.line(rx) if rx else None
    if ln is None:
        raise devui.CheckFailed("scroll-on: no line matching %r on the screen" % rx)
    t.dev.scroll(ln[0] + 20, ln[1] + 8, down=direction == "down", distance=dist)


def v_expect_line_moved(t, arg):
    a, b, rx = (arg.split(None, 2) + ["", "", ""])[:3]
    ya, yb = _line_y(_find_shot(t, a), rx), _line_y(_find_shot(t, b), rx)
    t.check("the line %r moved (y %d to %d)" % (rx, ya, yb), abs(ya - yb) > 4, "y %d to %d" % (ya, yb))


def v_expect_line_fixed(t, arg):
    a, b, rx = (arg.split(None, 2) + ["", "", ""])[:3]
    ya, yb = _line_y(_find_shot(t, a), rx), _line_y(_find_shot(t, b), rx)
    t.check("the line %r stayed (y %d to %d)" % (rx, ya, yb), abs(ya - yb) <= 4, "y %d to %d" % (ya, yb))


def v_expect_pixels_same(t, arg):
    words = arg.split()
    if len(words) not in (2, 3):
        raise devui.CheckFailed("expect-pixels-same is `BEFORE AFTER [MAX_PIXELS]`")
    if not devui.HAVE_PIL:
        raise devui.Skip("no PIL: pictures cannot be compared")
    a, b = _find_shot(t, words[0]), _find_shot(t, words[1])
    if a.image.size != b.image.size:
        raise devui.CheckFailed("the two shots differ in size")
    top = max(1, int(a.image.size[1] * 0.05))   # the top bar (clock) is left out
    box = (0, top, a.image.size[0], a.image.size[1])
    n = changed_pixels(a.image, b.image, box)
    cap = int(words[2]) if len(words) == 3 else 3000
    t.check("%s and %s differ in at most %d pixels (below the top bar)" % (words[0], words[1], cap), n <= cap, "%d pixels differ" % n)


REMEMBERED = {}


def row_value(state, label_rx):
    """(x, y, text) of the value drawn to the right of a row whose label matches label_rx (within 14 px of the label's y: the value's type is a size larger; at least 300 px further right), or None. The first matching label that has a value wins."""
    for lx, ly, ltx in state.lines:
        if not re.search(label_rx, ltx, re.I):
            continue
        cands = [(x, y, tx) for x, y, tx in state.lines if abs(y - ly) <= 14 and x >= lx + 300 and tx.strip() and tx.strip() not in ("⌄", "›")]
        if cands:
            return max(cands, key=lambda c: c[0])
    return None


def v_remember_value(t, arg):
    key, _, rx = arg.partition(" ")
    v = row_value(_state(t), rx.strip())
    if not key or v is None:
        raise devui.CheckFailed("remember-value: no value found right of a row matching %r" % rx)
    REMEMBERED[key] = v[2].strip()
    t.note("remembered %s = %r" % (key, REMEMBERED[key]))


def _pick(t, rx, option):
    v = row_value(_state(t), rx)
    if v is None:
        raise devui.CheckFailed("no dropdown value right of a row matching %r" % rx)
    if v[2].strip() == option:
        return False
    t.dev.tap(v[0] + 10, v[1] + 8, "")
    t.dev.click(option)
    return True


def v_pick_in_dropdown(t, arg):
    rx, _, option = arg.partition(" ")
    if not option.strip():
        raise devui.CheckFailed("pick-in-dropdown is `LABEL-REGEX OPTION` (the regex has no spaces)")
    _pick(t, rx, option.strip())


def v_restore_pick(t, arg):
    rx, _, key = arg.partition(" ")
    want = REMEMBERED.get(key.strip())
    if want is None:
        raise devui.CheckFailed("restore-pick: nothing remembered as %r (use remember-value first)" % key.strip())
    t.on_restore(lambda: _pick(t, rx, want), "pick %r back in %s" % (want, rx))


def v_covers(t, arg):
    t.note("covers clause %s" % arg)


def uses_sound(steps):
    """True when a scenario's steps (text lines) use a sound verb: the QEMU session must then record its audio."""
    return any(line.split(" ", 1)[0] in SOUND_VERBS for line in steps)


def _recording():
    """The guest recording of this scenario's window. Refused (a failed check with the reason) when there is none."""
    if not Active.wav_path:
        raise devui.CheckFailed("refused: a sound check needs the guest's recording, and this run has none (the QEMU profile records with -audiodev wav; targets: qemu)")
    if not os.path.isfile(Active.wav_path):
        raise devui.CheckFailed("refused: no recording at %s (the guest did not write its audio)" % Active.wav_path)
    try:
        return listen.load(Active.wav_path, start_frame=Active.wav_start)
    except (listen.WavError, OSError) as ex:
        raise devui.CheckFailed("refused: the recording at %s cannot be read: %s" % (Active.wav_path, ex))


def _number(word, usage):
    try:
        return float(word)
    except ValueError:
        raise devui.CheckFailed("%s: %r is not a number" % (usage, word))


def v_expect_tone(t, arg):
    words = arg.split()
    usage = "expect-tone HZ [tol] [left|right]"
    if not words:
        raise devui.CheckFailed(usage)
    hz, tol, side = _number(words[0], usage), 10.0, None
    for w in words[1:]:
        if w in ("left", "right"):
            side = w
        else:
            tol = _number(w, usage)
    wav = _recording()
    try:
        r = listen.tone_present(wav, hz, tol_hz=tol, channel=side)
    except ValueError as ex:
        raise devui.CheckFailed("refused: %s" % ex)
    where = " on the %s channel" % side if side else ""
    detail = ("%.2f s at %.0f Hz, %.1f dBFS" % (r["seconds"], r["hz"], r["level_dbfs"])) if r["present"] else "no such tone in %.2f s of the recording" % (r["seconds"])
    t.check("tone %g Hz (+-%g Hz)%s" % (hz, tol, where), r["present"], detail)


def v_expect_level(t, arg):
    words = arg.split()
    if len(words) != 2:
        raise devui.CheckFailed("expect-level LOW HIGH (dBFS)")
    low, high = _number(words[0], "expect-level"), _number(words[1], "expect-level")
    lv = listen.level_dbfs(_recording())
    got = lv["rms_dbfs"]
    t.check("level between %g and %g dBFS" % (low, high), low <= got <= high, "RMS %.1f dBFS, peak %.1f dBFS" % (got, lv["peak_dbfs"]))


def v_expect_silence(t, arg):
    ok = listen.silence(_recording())
    t.check("silence (no window above -60 dBFS)", ok, "the recording is silent" if ok else "sound was heard in the recording")


def v_expect_sound_within(t, arg):
    if not arg.strip():
        raise devui.CheckFailed("expect-sound-within SECONDS")
    limit = _number(arg.split()[0], "expect-sound-within")
    wav = _recording()
    at = listen.first_sound_at(wav)
    t.check("sound starts within %g s" % limit, at is not None and at <= limit, "no sound at all" if at is None else "first sound at %.2f s" % at)


def v_expect_speech(t, arg):
    words = arg.split()
    if len(words) != 2:
        raise devui.CheckFailed("expect-speech MIN MAX (seconds of voiced span; it does not recognise words)")
    lo, hi = _number(words[0], "expect-speech"), _number(words[1], "expect-speech")
    r = listen.speech_like(_recording(), lo, hi)
    t.check("voice-like activity %g to %g s" % (lo, hi), r["ok"], "voiced span %.2f s in %d burst(s)" % (r["seconds"], r["bursts"]))


def register():
    builtin_scenarios.EXTRA_VERBS.update({"expect-golden": v_expect_golden, "expect-audit": v_expect_audit, "expect-serial": v_expect_serial,
                                          "expect-sh": v_expect_sh, "expect-info": v_expect_info, "expect-config": v_expect_config, "expect-http": v_expect_http, "covers": v_covers, "expect-fake-saw": v_expect_fake_saw, "expect-fake-none": v_expect_fake_none,
                                          "click-if-button": v_click_if_button, "click-unless-button": v_click_unless_button,
                                          "skip-unless-screen-width": v_skip_unless_screen_width, "expect-topbar-changed": v_expect_topbar_changed, "pause": v_pause, "scroll-on": v_scroll_on, "expect-line-moved": v_expect_line_moved, "expect-line-fixed": v_expect_line_fixed,
                                          "expect-pixels-same": v_expect_pixels_same, "remember-value": v_remember_value, "pick-in-dropdown": v_pick_in_dropdown, "restore-pick": v_restore_pick,
                                          "config-set": v_config_set, "expect-button": v_expect_button, "expect-no-button": v_expect_no_button, "expect-focus": v_expect_focus,
                                          "expect-no-focus": v_expect_no_focus, "expect-no-text": v_expect_no_text, "expect-buttons-changed": v_expect_buttons_changed,
                                          "expect-tone": v_expect_tone, "expect-level": v_expect_level, "expect-silence": v_expect_silence,
                                          "expect-sound-within": v_expect_sound_within, "expect-speech": v_expect_speech})


register()
