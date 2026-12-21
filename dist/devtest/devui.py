#!/usr/bin/env python3
"""devui: drive a real IYAKKI device (or a QEMU guest) through developer mode, take screenshots and check them.

Standard library only. Pillow and tesseract are used when they are installed; without them the image and OCR
checks are reported as "skipped: no PIL / no tesseract" and never as a pass.

The pure parts (guard rules, state and TSV parsing, contrast maths, report writer) need no device and are tested
by dist/devtest/tests. See docs/development/DEVICE-UI-TESTS.md for the rules.
"""
import base64
import html
import json
import os
import re
import shutil
import subprocess
import time

try:
    from PIL import Image, ImageChops, ImageStat
    HAVE_PIL = True
except ImportError:  # pragma: no cover - depends on the host
    Image = ImageChops = ImageStat = None
    HAVE_PIL = False
HAVE_TESSERACT = shutil.which("tesseract") is not None

DEFAULT_CLIENT = os.environ.get("IYAKKI_CLIENT") or os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "target", "release", "iyakki")


class DevError(Exception):
    """A client call failed (after retries)."""


class Refused(Exception):
    """The safe-guard layer refused a key, a tap or a text. Nothing was sent."""


class Skip(Exception):
    """The scenario cannot run here (feature not in this build, wrong device, wrong screen). Not a failure."""


class CheckFailed(AssertionError):
    pass


# --------------------------------------------------------------------------------------------------
# the screen state (`iyakki dev state --json`)

GLYPH_WORD_GAP = 14  # px between the starts of two glyphs of one word; wider means a space


def join_glyph_lines(lines):
    """With Settings > Appearance > Letter spacing 'Wider' the device reports every glyph as its own one-character line. Runs of
    one-character lines on one row are joined back into words (a gap over GLYPH_WORD_GAP px is a space); other lines are untouched."""
    out, run = [], []

    def flush():
        if run:
            x0, y0 = run[0][0], run[0][1]
            text, prev = "", None
            for x, _, c in run:
                if prev is not None and x - prev > GLYPH_WORD_GAP:
                    text += " "
                text += c
                prev = x
            out.append((x0, y0, text))
            run.clear()

    for x, y, t in lines:
        single = len(t) == 1 and not t.isspace()
        if single and run and run[-1][1] == y and 0 < x - run[-1][0] <= 3 * GLYPH_WORD_GAP:
            run.append((x, y, t))
            continue
        flush()
        if single:
            run.append((x, y, t))
        else:
            out.append((x, y, t))
    flush()
    return out


class State:
    def __init__(self, data):
        self.raw = data
        self.app = data.get("app", "") or ""
        self.page = data.get("page", "") or ""
        self.focused = data.get("focused", "") or ""
        self.focused_secret = bool(data.get("focused_secret"))
        self.cut = bool(data.get("cut"))
        self.text_hidden = bool(data.get("text_hidden"))
        scr = data.get("screen") or [0, 0]
        self.width, self.height = int(scr[0]), int(scr[1])
        raw = [(int(l.get("x", 0)), int(l.get("y", 0)), str(l.get("text", ""))) for l in data.get("lines", [])]
        self.lines = join_glyph_lines(raw)
        self.glyph_runs = len(self.lines) < len(raw)
        self.buttons = [Button(b) for b in data.get("buttons", [])]
        # F-DEV-26: the controls with role, value and whole text, the focused control, and every text of the screen (absent on an older image)
        self.widgets = [Widget(w) for w in data.get("widgets") or []]
        self.has_widgets = "widgets" in data
        f = data.get("focus")
        self.focus = {"role": str(f.get("role", "")), "name": str(f.get("name", "")), "value": str(f.get("value", ""))} if isinstance(f, dict) else None
        self.dump = [str(t) for t in data["dump"]] if isinstance(data.get("dump"), list) else [t for _, _, t in self.lines]

    def widget_at(self, x, y):
        """The topmost control at a place (the last one drawn there), or None."""
        for w in reversed(self.widgets):
            if w.w > 0 and w.h > 0 and w.x <= x < w.x + w.w and w.y <= y < w.y + w.h:
                return w
        return None

    def button_at(self, x, y):
        for b in reversed(self.buttons):
            if b.w > 0 and b.h > 0 and b.x <= x < b.x + b.w and b.y <= y < b.y + b.h:
                return b
        return None

    def widget(self, name, role=None):
        """The one control with this name (exact, then a part of it), optionally of one role; None when none or several match."""
        pool = [w for w in self.widgets if role is None or w.role == role]
        exact = [w for w in pool if w.name == name]
        if exact:
            return exact[0]
        part = [w for w in pool if name.lower() in w.name.lower()]
        return part[0] if len(part) == 1 else None

    def text(self):
        return "\n".join(t for _, _, t in self.lines)

    def search(self, pattern):
        """The match of `pattern` in the state text, or None. Rejoined glyph runs (Letter spacing Wider) lose or gain spaces around wide
        and narrow letters, so a second try ignores all blanks in the text and the pattern."""
        m = re.search(pattern, self.text(), re.I)
        if m or not self.glyph_runs:
            return m
        return re.search(re.sub(r"\s+", "", pattern), re.sub(r"\s+", "", self.text()), re.I)

    def has_text(self, pattern):
        return self.search(pattern) is not None

    def button(self, label):
        """Exact label first, then a part of a label if only one matches (the same rule as `dev input click`)."""
        exact = [b for b in self.buttons if b.label == label]
        if len(exact) >= 1:
            return exact[0]
        part = [b for b in self.buttons if label.lower() in b.label.lower()]
        return part[0] if len(part) == 1 else None

    def line(self, pattern):
        for x, y, t in self.lines:
            if re.search(pattern, t, re.I):
                return (x, y, t)
        return None


class Button:
    def __init__(self, b):
        self.label = str(b.get("label", ""))
        self.x, self.y, self.w, self.h = int(b.get("x", 0)), int(b.get("y", 0)), int(b.get("w", 0)), int(b.get("h", 0))
        self.secret = bool(b.get("secret"))

    @property
    def centre(self):
        return (self.x + self.w // 2, self.y + self.h // 2)


class Widget:
    """F-DEV-26: a control as `dev state` lists it: role (button, switch, field, tab, item, link, slider, text, image), name, value, the whole text inside it."""

    def __init__(self, w):
        self.role, self.name = str(w.get("role", "")), str(w.get("name", ""))
        self.value, self.text = str(w.get("value", "")), str(w.get("text", ""))
        self.x, self.y, self.w, self.h = int(w.get("x", 0)), int(w.get("y", 0)), int(w.get("w", 0)), int(w.get("h", 0))
        self.flags = [str(f) for f in w.get("flags") or []]


def parse_state(text):
    return State(json.loads(text))


# --------------------------------------------------------------------------------------------------
# the safe-guard layer: pure functions, tested without a device

SIGNED_OUT_APPS = re.compile(r"sign.?in|log.?in|lock|welcome|first.?start", re.I)
# keys that always sign out, lock, power off or restart, wherever the person is
ALWAYS_REFUSED_KEYS = {"power", "poweroff", "xf86poweroff", "sleep", "suspend", "super+l", "win+l", "meta+l", "ctrl+win+q",
                       "ctrl+super+q", "ctrl+meta+q", "ctrl+alt+delete", "ctrl+alt+del", "ctrl+alt+backspace"}
# on Home single letters are one-key shortcuts (o signs out, p opens the power menu, q and Esc sign out)
HOME_KEYS_ALLOWED = {"left", "right", "up", "down", "tab", "shift+tab", "pgup", "pgdn", "pageup", "pagedown", "home", "end",
                     "s", "w", "enter", "return"}
SIGN_OUT_KEYS = {"esc", "escape", "q"}
DANGEROUS_LABELS = re.compile(r"power|shut.?down|restart|reboot|sign.?out|log.?out|lock|delete|erase|wipe|forget|remove|reset|format", re.I)


def norm_key(key):
    k = key.strip().lower().replace(" ", "")
    k = k.replace("control", "ctrl").replace("super", "super").replace("windows", "win")
    return k


def key_refusal(key, st):
    """Return None when the key may be sent, else the reason it is refused. `st` is the current State or None (unknown)."""
    k = norm_key(key)
    if not k:
        return "empty key name"
    if k in ALWAYS_REFUSED_KEYS or k.endswith("+q") and "ctrl" in k and ("win" in k or "super" in k or "meta" in k):
        return "key %r signs out, locks or powers off" % key
    if st is None:
        return "screen state unknown: no key is sent blind"
    if SIGNED_OUT_APPS.search(st.app) and st.app.lower() != "settings":
        return "the screen shows %r (not signed in): scenarios never sign in" % st.app
    if st.focused_secret:
        return "a secret (password) field has focus"
    on_home = st.app.strip().lower() in ("home", "")
    if on_home and k not in HOME_KEYS_ALLOWED:
        why = "signs the person out" if k in SIGN_OUT_KEYS else "is a one-key shortcut on Home (apps, sign out, power menu)"
        return "key %r on Home %s" % (key, why)
    return None


def text_refusal(text, st):
    """Text is only typed into a focused, non-secret field, never on Home (there it is a string of shortcuts)."""
    if st is None:
        return "screen state unknown: no text is sent blind"
    if st.app.strip().lower() in ("home", ""):
        return "text on Home is a string of one-key shortcuts"
    if SIGNED_OUT_APPS.search(st.app) and st.app.lower() != "settings":
        return "the screen shows %r (not signed in)" % st.app
    if st.focused_secret:
        return "a secret (password) field has focus"
    if not st.focused:
        return "no text field has focus"
    return None


def drag_refusal(x, y, st, finger=False, force=False):
    """F-DEV-28: a press that travels (a swipe, a drag of the button, a hold) must not START on a switch: the press toggles it.
    A finger drag makes no press, so it may start anywhere. On an image that does not say what its controls are, a press that travels
    may not start on ANY button (it cannot be told which ones are switches). `force` is the scenario author's own word."""
    why = tap_refusal("", st)
    if why:
        return why
    if st is None:
        return "screen state unknown: no drag is sent blind"
    if finger or force:
        return None
    if st.has_widgets:
        w = st.widget_at(x, y)
        if w is not None and w.role == "switch":
            return "the drag starts on the switch %r: the press would toggle it (start beside it, or use a finger drag)" % w.name
        return None
    b = st.button_at(x, y)
    if b is not None:
        return "the drag starts on the button %r and this image does not say which buttons are switches (start beside it, use a finger drag, or force)" % b.label
    return None


CHORD_MODS = ("ctrl", "alt", "shift", "fn")


def chord_refusal(chord, st):
    """F-DEV-30: a chord is a key with modifiers; the key rules apply (never on Home unless it is a navigation key, never a power or sign-out chord)."""
    parts = norm_key(chord).split("+")
    if len(parts) < 2 or not all(p in CHORD_MODS for p in parts[:-1]) and not norm_key(chord).endswith("++"):
        return "%r is not a chord (ctrl+shift+l, alt+2, ctrl+tab, ctrl+alt+left, fn+volumeup)" % chord
    if parts[0] == "fn" and parts[-1] in ("power", "sleep", "lock", "signout", "suspend"):
        return "key %r signs out, locks or powers off" % chord
    return key_refusal(chord, st)


SETTINGS_SIDEBAR_PAGES = ("power",)  # pages of Settings whose name is on the forbidden list but which only show text (KI-26602)


def is_settings_sidebar_page(label, st):
    """True when `label` names a Settings page in the sidebar (x under 320): every button of that name is in the sidebar and Settings is in front.
    The top-bar Power menu button (or any other place) does not count."""
    if st is None or st.app.lower() != "settings" or label.strip().lower() not in SETTINGS_SIDEBAR_PAGES:
        return False
    same = [b for b in st.buttons if b.label.strip().lower() == label.strip().lower()]
    return bool(same) and all(b.x < 320 for b in same)


def tap_refusal(label, st):
    if st is not None and SIGNED_OUT_APPS.search(st.app) and st.app.lower() != "settings":
        return "the screen shows %r (not signed in)" % st.app
    if label and is_settings_sidebar_page(label, st):
        return None
    if label and DANGEROUS_LABELS.search(label):
        return "target %r looks like a power, sign-out or delete action" % label
    return None


# --------------------------------------------------------------------------------------------------
# OCR (tesseract TSV) and image maths

class Word:
    def __init__(self, text, left, top, width, height, conf, line):
        self.text, self.left, self.top, self.width, self.height, self.conf, self.line = text, left, top, width, height, conf, line

    @property
    def box(self):
        return (self.left, self.top, self.left + self.width, self.top + self.height)


def parse_tsv(tsv):
    """tesseract `tsv` output -> list of Word (level 5 rows with text)."""
    words = []
    for row in tsv.splitlines()[1:]:
        c = row.split("\t")
        if len(c) < 12 or c[0] != "5":
            continue
        t = c[11].strip()
        if not t:
            continue
        try:
            words.append(Word(t, int(c[6]), int(c[7]), int(c[8]), int(c[9]), float(c[10]), (int(c[2]), int(c[3]), int(c[4]))))
        except ValueError:
            continue
    return words


def words_text(words):
    lines, last = [], None
    for w in words:
        if last is None or w.line != last:
            lines.append([])
        lines[-1].append(w.text)
        last = w.line
    return "\n".join(" ".join(l) for l in lines)


def find_phrase(words, phrase, min_conf=0.0):
    """Find a phrase (case-insensitive, words in a row on one line) -> (left, top, right, bottom) or None."""
    want = [p.lower() for p in phrase.split()]
    if not want:
        return None
    norm = lambda s: re.sub(r"^\W+|\W+$", "", s.lower())
    for i in range(len(words) - len(want) + 1):
        seg = words[i:i + len(want)]
        if all(norm(seg[j].text) == norm(want[j]) and seg[j].conf >= min_conf for j in range(len(want))) and len({s.line for s in seg}) == 1:
            return (min(s.left for s in seg), min(s.top for s in seg), max(s.left + s.width for s in seg), max(s.top + s.height for s in seg))
    return None


def scale_point(x, y, image_size, screen_size):
    """OCR pixels (screenshot) -> screen coordinates `dev input tap` takes."""
    iw, ih = image_size
    sw, sh = screen_size
    if not iw or not ih:
        return (x, y)
    return (int(round(x * sw / iw)), int(round(y * sh / ih)))


def rel_luminance(rgb):
    def ch(c):
        c = c / 255.0
        return c / 12.92 if c <= 0.03928 else ((c + 0.055) / 1.055) ** 2.4
    r, g, b = rgb[:3]
    return 0.2126 * ch(r) + 0.7152 * ch(g) + 0.0722 * ch(b)


def contrast_ratio(l1, l2):
    hi, lo = max(l1, l2), min(l1, l2)
    return (hi + 0.05) / (lo + 0.05)


def region_contrast(pixels):
    """Contrast (WCAG ratio) of the text in a region given as a list of RGB tuples.
    Background = the commonest luminance band; text = the luminance furthest from it (1st/99th percentile, so a few
    anti-aliased pixels do not decide). A flat region gives 1.0."""
    if not pixels:
        return 1.0
    lums = sorted(rel_luminance(p) for p in pixels)
    n = len(lums)
    bands = {}
    for l in lums:
        bands.setdefault(int(l * 20), []).append(l)
    bg = sorted(max(bands.values(), key=len))[len(max(bands.values(), key=len)) // 2]
    lo, hi = lums[int(n * 0.01)], lums[min(n - 1, int(n * 0.99))]
    fg = lo if abs(lo - bg) > abs(hi - bg) else hi
    return contrast_ratio(bg, fg)


def blank_stats(pixels):
    """(mean luminance 0..255, standard deviation, distinct colours) of a list of RGB tuples."""
    n = len(pixels)
    if n == 0:
        return (0.0, 0.0, 0)
    lum = [0.299 * p[0] + 0.587 * p[1] + 0.114 * p[2] for p in pixels]
    mean = sum(lum) / n
    var = sum((v - mean) ** 2 for v in lum) / n
    return (mean, var ** 0.5, len(set(pixels)))


def is_blank(stats, lo=4.0, hi=251.0, min_std=3.0, min_colours=12):
    mean, std, colours = stats
    return not (lo <= mean <= hi and std >= min_std and colours >= min_colours)


def find_scrollbar(rows, min_width=3, max_width=28, min_fraction=0.06, tol=18):
    """A scrollbar thumb in a strip of the screen: `rows` is a list of rows (top to bottom), each a list of RGB tuples taken from the
    right-hand edge of the content (the left-most pixel of each row is the page's own background). A thumb is a run of at least
    `min_width` and at most `max_width` columns whose colour differs from that background by more than `tol` in every row of a vertical
    run that is at least `min_fraction` of the strip's height and a single colour from top to bottom of the run.
    Returns (x, y_top, y_bottom_exclusive) of the longest such run, or None."""
    if not rows or not rows[0]:
        return None
    h, w = len(rows), len(rows[0])

    def far(a, b):
        return max(abs(a[0] - b[0]), abs(a[1] - b[1]), abs(a[2] - b[2])) > tol

    best = None
    for x in range(w):
        y = 0
        while y < h:
            if not far(rows[y][x], rows[y][0]):
                y += 1
                continue
            y0, colour = y, rows[y][x]
            while y < h and far(rows[y][x], rows[y][0]) and not far(rows[y][x], colour):
                y += 1
            if (y - y0) >= max(2, int(h * min_fraction)) and (best is None or (y - y0) > (best[2] - best[1]) or (y - y0 == best[2] - best[1] and x < best[0])):
                best = (x, y0, y)
    if best is None:
        return None
    # the thumb must be a narrow band: count the columns beside the best one that carry the same run
    x, y0, y1 = best
    width = 0
    for cx in range(w):
        if all(far(rows[yy][cx], rows[yy][0]) and not far(rows[yy][cx], rows[y0][x]) for yy in range(y0, y1)):
            width += 1
    return (x, y0, y1) if min_width <= width <= max_width else None


def image_pixels(img, box=None, limit=60000):
    if box:
        img = img.crop(box)
    px = list(img.convert("RGB").getdata())
    if len(px) > limit:
        step = len(px) // limit + 1
        px = px[::step]
    return px


# --------------------------------------------------------------------------------------------------
# one screenshot

class Shot:
    def __init__(self, path, label, index, state=None):
        self.path, self.label, self.index, self.state = path, label, index, state
        self._words = None

    @property
    def image(self):
        return Image.open(self.path) if HAVE_PIL and self.path else None

    def words(self):
        if self._words is None:
            self._words = []
            if HAVE_TESSERACT and self.path:
                r = subprocess.run(["tesseract", self.path, "-", "--psm", "11", "tsv"], capture_output=True, text=True, timeout=180)
                self._words = parse_tsv(r.stdout)
        return self._words

    def ocr_text(self):
        return words_text(self.words())

    def find(self, phrase):
        return find_phrase(self.words(), phrase)

    def size(self):
        return self.image.size if HAVE_PIL else (0, 0)


# --------------------------------------------------------------------------------------------------
# the device

SHELL_READ_ONLY = {"cat", "ls", "grep", "egrep", "head", "tail", "wc", "stat", "test", "[", "echo", "uname", "df", "free", "ps", "pgrep", "id", "date",
                   "readlink", "sort", "uniq", "cut", "tr", "basename", "dirname", "printf", "true", "false"}
SHELL_WORDS = {"for", "in", "do", "done", "if", "then", "else", "elif", "fi"}


def shell_refusal(cmd):
    """None when `cmd` only reads (listing and reading commands joined by | ; && ||, for and if loops, no redirection, no command substitution), else why not."""
    if not cmd.strip():
        return "an empty command"
    for bad in (">", "`", "$(", "<(", "&\n"):
        if bad in cmd:
            return "%r is not allowed" % bad
    if re.search(r"(^|[^&])&($|[^&])", cmd):
        return "a background job is not allowed"
    segs = re.split(r"\|\||&&|\||;|\n", cmd)
    for seg in segs:
        words = seg.split()
        # `for f in A B; do CMD` and `then CMD` put a keyword first
        while words and words[0] in SHELL_WORDS:
            if words[0] == "for":
                words = []
                break
            words = words[1:]
        if not words:
            continue
        w = words[0]
        if re.match(r"^[A-Za-z_][A-Za-z0-9_]*=", w):
            continue  # a plain assignment
        if w not in SHELL_READ_ONLY:
            return "the command %r is not on the read-only list" % w
    return None


class Device:
    """One paired device (or QEMU guest) reached with the iyakki client. Every input goes through the guard."""

    def __init__(self, name, run_dir=None, client=None, home=None, kind="real", timeout=40, retries=2, pause=0.6):
        self.name, self.kind = name, kind
        self.client = client or DEFAULT_CLIENT
        self.home = home
        self.run_dir = run_dir or os.getcwd()
        self.timeout, self.retries, self.pause = timeout, retries, pause
        self.counter = 0
        self.scenario_dir = self.run_dir
        self.log = []

    # -- plumbing
    def _cmd(self, args):
        c = [self.client, "dev"] + list(args) + ["--device", self.name]
        if self.home:
            c += ["--home", self.home]
        return c

    def run(self, args, retries=None, timeout=None):
        """Run `iyakki dev ARGS`; returns stdout. Retries on a timeout or a connection error (idempotent calls only)."""
        retries = self.retries if retries is None else retries
        last = ""
        for attempt in range(retries + 1):
            try:
                r = subprocess.run(self._cmd(args), capture_output=True, text=True, timeout=timeout or self.timeout)
            except subprocess.TimeoutExpired:
                last = "timeout after %ss" % (timeout or self.timeout)
            else:
                self.log.append((args[:2], r.returncode))
                if r.returncode == 0:
                    return r.stdout
                last = (r.stdout + r.stderr).strip()[-300:]
                if re.search(r"refus|not allowed|scope|approval|denied", last, re.I):
                    break  # not transient
            time.sleep(1.0 + attempt)
        raise DevError("iyakki dev %s: %s" % (" ".join(args[:2]), last))

    # -- a read-only shell on the device (autotest `expect-sh` on a real machine)
    def sh(self, cmd):
        """Run a READ-ONLY command through `iyakki dev shell` (scope shell; the device asks or trusts this computer). Returns (exit code, output)."""
        why = shell_refusal(cmd)
        if why:
            raise CheckFailed("expect-sh on a real machine is read-only: " + why)
        c = [self.client, "dev", "shell", "--minutes", "5", "--reason", "autotest: a read-only check", "--device", self.name]
        if self.home:
            c += ["--home", self.home]
        c += ["--", "sh", "-c", cmd]
        r = subprocess.run(c, capture_output=True, text=True, timeout=90)
        out = "\n".join(l for l in r.stdout.splitlines() if not l.startswith("Shell access granted"))
        self.log.append((["shell"], r.returncode))
        return r.returncode, out + (r.stderr if r.returncode not in (0, 1) else "")

    # -- reading
    def state(self):
        return parse_state(self.run(["state", "--json"]))

    def try_state(self):
        try:
            return self.state()
        except (DevError, ValueError):
            return None

    def info(self):
        return self.run(["info"])

    def config_get(self, key):
        return self.run(["config", "get", key]).strip()

    def config_set(self, key, value):
        return self.run(["config", "set", key, value], retries=0)

    def screenshot(self, label, state=None):
        """Take a screenshot into the scenario folder as NN-label.png and return a Shot."""
        self.counter += 1
        os.makedirs(self.scenario_dir, exist_ok=True)
        safe = re.sub(r"[^A-Za-z0-9._-]+", "-", label).strip("-") or "shot"
        path = os.path.join(self.scenario_dir, "%02d-%s.png" % (self.counter, safe))
        if os.environ.get("IYAKKI_DEVTEST_NO_PICTURE"):
            # a machine whose screenshot never answers (KI-9564, the Mac mini 2018): the checks read `dev state` only and say so; picture checks are skipped, never passed
            return Shot(None, label, self.counter, state or self.try_state())
        # F-DEV-27 (KI-9564): a big screen is asked for a smaller picture (made small on the device); IYAKKI_DEVTEST_SHOT_SCALE=N forces one,
        # =1 forces the whole picture. A device of an older image refuses the flag: the whole picture is asked for then.
        scale = shot_scale(os.environ.get("IYAKKI_DEVTEST_SHOT_SCALE"), state.width if state is not None else 0)
        done = False
        if scale > 1 and not getattr(self, "no_small_shot", False):
            try:
                self.run(["screenshot", "--scale", str(scale), "-o", path], retries=0, timeout=max(self.timeout, 60))
                done = True
            except DevError as e:
                self.no_small_shot = True
                self.log.append((["screenshot", "small-refused"], str(e)[:120]))
        if not done:
            self.run(["screenshot", "-o", path])
        if not os.path.isfile(path) or os.path.getsize(path) < 100:
            raise DevError("screenshot %s was not written" % path)
        return Shot(path, label, self.counter, state)

    # -- input (every call is checked against a fresh state first)
    def _fresh(self):
        st = self.try_state()
        return st

    def key(self, name):
        st = self._fresh()
        why = key_refusal(name, st)
        if why:
            raise Refused(why)
        self.run(["input", "key", name], retries=0)
        time.sleep(self.pause)

    def text(self, s):
        st = self._fresh()
        why = text_refusal(s, st)
        if why:
            raise Refused(why)
        self.run(["input", "text", s], retries=0)
        time.sleep(self.pause)

    def scroll(self, x, y, down=True, distance=300):
        """The mouse wheel at (x, y): a vertical swipe, which the shell turns into pointer moves and one wheel step of three lines
        (`dev input swipe`; the device has no separate wheel command)."""
        st = self._fresh()
        why = tap_refusal("", st)
        if why:
            raise Refused(why)
        y2 = y - distance if down else y + distance
        self.run(["input", "swipe", str(int(x)), str(int(y)), str(int(x)), str(int(max(0, y2))), "200"], retries=0)
        time.sleep(self.pause)

    # -- F-DEV-28..31: test gestures (each is checked against a fresh state first, like every input)
    def wheel(self, x, y, direction="down", notches=3):
        """The mouse wheel at a place: `direction` is down, up, left or right (`dev input wheel`). Never a click."""
        if direction not in ("down", "up", "left", "right") or not 1 <= int(notches) <= 50:
            raise CheckFailed("wheel takes down|up|left|right and 1 to 50 notches")
        why = tap_refusal("", self._fresh())
        if why:
            raise Refused(why)
        self.run(["input", "wheel", str(int(x)), str(int(y)), direction, str(int(notches))], retries=0)
        time.sleep(self.pause)

    def pinch(self, x, y, start=100, end=150, ms=400):
        """Two fingers around a place, from one scale to another in percent (`dev input pinch`)."""
        why = tap_refusal("", self._fresh())
        if why:
            raise Refused(why)
        self.run(["input", "pinch", str(int(x)), str(int(y)), str(int(start)), str(int(end)), str(int(ms))], retries=0)
        time.sleep(self.pause + ms / 1000.0)

    def drag(self, x1, y1, x2, y2, hold=0, ms=400, finger=False, force=False, steps=None):
        """A drag that is a drag (`dev input drag`): the button goes down, is held `hold` ms, travels for `ms` and comes up; with
        `finger` it is a finger (touch events and a scroll, never a click). Refused when a press would start on a switch."""
        why = drag_refusal(int(x1), int(y1), self._fresh(), finger=finger, force=force)
        if why:
            raise Refused(why)
        args = ["input", "drag", str(int(x1)), str(int(y1)), str(int(x2)), str(int(y2)), "--hold", str(int(hold)), "--ms", str(int(ms))]
        if finger:
            args.append("--finger")
        if steps:
            # the mouse button in this many moves (`--steps`, 2 to 200)
            args += ["--steps", str(int(steps))]
        if force:
            args.append("--force")
        self.run(args, retries=0)
        time.sleep(self.pause + (hold + ms) / 1000.0)

    def rightclick(self, x, y):
        """A right click at a place (`dev input rightclick`): the context menu. It toggles nothing, so no switch guard."""
        why = tap_refusal("", self._fresh())
        if why:
            raise Refused(why)
        self.run(["input", "rightclick", str(int(x)), str(int(y))], retries=0)
        time.sleep(self.pause)

    def set_text_size(self, size):
        """The text size at once (`dev input textsize Large` or a factor 1.25), kept for the person at the screen."""
        self.run(["input", "textsize", str(size)], retries=0)
        time.sleep(self.pause)

    def hold(self, x, y, ms=700, force=False):
        """A long press: the button stays down at one place for `ms` (`dev input hold`)."""
        why = drag_refusal(int(x), int(y), self._fresh(), force=force)
        if why:
            raise Refused(why)
        self.run(["input", "hold", str(int(x)), str(int(y)), str(int(ms))] + (["--force"] if force else []), retries=0)
        time.sleep(self.pause + ms / 1000.0)

    def pointer(self, step, x, y, force=False):
        """One step of a drag made by hand: press, move or release (`dev input press|move|release`). A scenario that presses registers the release as a restore."""
        if step not in ("press", "move", "release"):
            raise CheckFailed("pointer takes press, move or release")
        st = self._fresh()
        why = drag_refusal(int(x), int(y), st, force=force) if step == "press" else tap_refusal("", st)
        if why:
            raise Refused(why)
        self.run(["input", step, str(int(x)), str(int(y))] + (["--force"] if force and step == "press" else []), retries=0)
        time.sleep(self.pause / 2)

    def chord(self, name):
        """A key with modifiers (`dev input chord ctrl+shift+l`); the key guard applies."""
        why = chord_refusal(name, self._fresh())
        if why:
            raise Refused(why)
        self.run(["input", "chord", name], retries=0)
        time.sleep(self.pause)

    def set_size(self, width, height, seconds=600):
        """F-DEV-31: draw on a test surface of this size (`dev surface WxH`); the device gives the real screen back by itself after `seconds`."""
        if not (240 <= int(width) <= 7680 and 240 <= int(height) <= 4320 and 10 <= int(seconds) <= 3600):
            raise CheckFailed("a test surface is 240x240 to 7680x4320 and lasts 10 to 3600 seconds")
        self.run(["surface", "%dx%d" % (int(width), int(height)), "--seconds", str(int(seconds))], retries=0)
        time.sleep(self.pause + 0.6)

    def reset_size(self):
        self.run(["surface", "reset"], retries=1)
        time.sleep(self.pause + 0.6)

    def tap(self, x, y, label=""):
        st = self._fresh()
        why = tap_refusal(label, st)
        if why:
            raise Refused(why)
        self.run(["input", "tap", str(int(x)), str(int(y))], retries=0)
        time.sleep(self.pause)

    def click(self, label):
        """Press a button by its name (`dev input click`); the shell refuses covered, ambiguous or secret ones."""
        st = self._fresh()
        why = tap_refusal(label, st)
        if why:
            raise Refused(why)
        self.run(["input", "click", label], retries=0)
        time.sleep(self.pause)

    def _side_button(self, label, st=None):
        st = st or self._fresh()
        side = [b for b in (st.buttons if st else []) if b.label == label and b.x < 320 and not b.secret]
        return side[0] if side else None

    def settings_clear_search(self):
        """Empty the Settings search box (it keeps its text between visits) and leave it, so the sidebar lists every page again."""
        if not self._empty_search():
            self.key("Esc")   # the box was focused by the `/` key: Esc leaves it; after the Clear button the box is empty and Esc would leave Settings (checked on the HP, KI-13402)

    def _empty_search(self):
        """Empty the search box. When Settings opens with the box already focused (the image of 2026-12) the `/` key is typed INTO it and Ctrl+a, Delete leave the text,
        so the page found nothing (KI-13402); the box's own Clear button (drawn once there is text) is pressed when it is there, after the `/` key when needed."""
        for step in range(2):
            st = self._fresh()
            clear = [b for b in (st.buttons if st else []) if b.label == "Clear" and b.x < 320 and not b.secret]
            if clear:
                self.tap(*clear[0].centre, label="Clear")
                return True
            if step == 0:
                self.key("/")
        self.key("Ctrl+a"); self.key("Delete")
        return False

    def settings_find(self, label):
        """The sidebar of Settings lists some thirty pages and the state reports the buttons on the screen, so a page below the fold is not in it. Returns the sidebar button
        for LABEL: the list as it is, else with LABEL typed into the search box (the page is then the one match). The search text is left in the box: the caller clears it
        with `settings_clear_search` once it has tapped the page (Q1, 2026-11-21: eight wave-2 scenarios skipped with 'no button in this build')."""
        st = self._fresh()
        b = self._side_button(label, st)
        if b or not st or st.app.lower() != "settings":
            return b
        self._empty_search()
        self.text(label)
        return self._side_button(label)

    def click_sidebar(self, label):
        """A Settings page in the sidebar (x < 320). The same words can also be a chip on the Overview page, which makes
        `dev input click` refuse them as ambiguous; the sidebar button is tapped by its place instead. A page below the fold is found through the search box."""
        b = self._side_button(label)
        searched = False
        if not b:
            b = self.settings_find(label)
            searched = b is not None
        if b:
            self.tap(*b.centre, label=label)
            if searched:
                self.settings_clear_search()
            return None
        return self.click(label)

    def tap_text(self, text, shot=None):
        """Tap the centre of a text. First the shell's own state (exact places), then OCR of a screenshot (TSV words)
        scaled to the screen size from `dev state`."""
        st = self._fresh()
        if st is None:
            raise DevError("no screen state")
        b = st.button(text)
        if b and not b.secret:
            return self.tap(*b.centre, label=b.label)
        for x, y, t in st.lines:
            if t.lower() == text.lower() and not DANGEROUS_LABELS.search(t):
                return self.tap(x + 20, y + 12, label=t)
        shot = shot or self.screenshot("find-" + text)
        box = shot.find(text)
        if not box:
            raise DevError("text %r not found on the screen" % text)
        cx, cy = (box[0] + box[2]) // 2, (box[1] + box[3]) // 2
        x, y = scale_point(cx, cy, shot.size(), (st.width, st.height))
        return self.tap(x, y, label=text)

    # -- waiting and asserting
    def wait_for(self, app=None, page=None, text=None, timeout=15, interval=0.8):
        """Wait until the state matches (app/page exactly, case-insensitive; text as a regex over the state's text)."""
        end = time.time() + timeout
        st = None
        while True:
            st = self.try_state()
            if st and (app is None or st.app.lower() == app.lower()) and (page is None or st.page.lower() == page.lower()) \
                    and (text is None or st.has_text(text)):
                return st
            if time.time() >= end:
                raise DevError("timed out waiting for app=%r page=%r text=%r (saw app=%r page=%r)" % (app, page, text, st and st.app, st and st.page))
            time.sleep(interval)

    def go_home(self):
        """Back to Home without ever pressing Esc on Home: the top bar's home button, else Esc only while another app is in front."""
        for _ in range(4):
            st = self.state()
            if st.app.lower() == "home":
                return st
            home = st.button("home")
            if home:
                self.click("home")
            else:
                self.key("esc")  # the guard refuses this on Home; here another app is in front
            time.sleep(0.8)
        return self.state()


# --------------------------------------------------------------------------------------------------
# a scenario run: checks, shots, restore steps

class Test:
    """What a scenario function receives: the device, helpers that record checks, and the restore stack."""

    def __init__(self, dev, name, out_dir):
        self.dev, self.name, self.out_dir = dev, name, out_dir
        self.checks, self.shots, self.notes = [], [], []
        # F-DEV-33: the rows the next checks are evidence for (None: every row the scenario declares with `proves:`)
        self.rows = None
        self._restores = []
        dev.scenario_dir = out_dir
        dev.counter = 0

    # shots
    def shot(self, label, state=None):
        s = self.dev.screenshot(label, state)
        self.shots.append(s)
        return s

    def note(self, text):
        self.notes.append(text)

    # checks
    def check(self, name, ok, detail=""):
        c = {"name": name, "ok": bool(ok), "detail": str(detail)}
        if getattr(self, "rows", None) is not None:  # a Test built without __init__ (older unit tests) has no rows
            c["rows"] = list(self.rows)
        self.checks.append(c)
        return bool(ok)

    def skipped_check(self, name, why):
        c = {"name": name, "ok": True, "skipped": True, "detail": "skipped: " + why}
        if getattr(self, "rows", None) is not None:  # a Test built without __init__ (older unit tests) has no rows
            c["rows"] = list(self.rows)
        self.checks.append(c)

    def for_rows(self, *rows):
        """F-DEV-33: the checks from here on are evidence for these rows only (`t.for_rows()` with none: for every declared row again)."""
        bad = [r for r in rows if not ROW_ID.match(r)]
        if bad:
            raise CheckFailed("not a row id: %s" % ", ".join(bad))
        self.rows = list(rows) if rows else None

    # F-DEV-26: checks on the text the device itself reports, whole (no OCR)
    def assert_text_exact(self, text, name=None, state=None):
        """Some text of the screen IS `text`, whole (a line, a control's name or a control's value; spaces at the ends do not count)."""
        st = state or self.dev.state()
        want = text.strip()
        ok = any(t.strip() == want for t in st.dump)
        near = [t for t in st.dump if want.lower() in t.lower()][:3]
        return self.check(name or "text is exactly %r" % want, ok, "found" if ok else ("not on the screen; nearest: %s" % near if near else "not on the screen"))

    def assert_focus_value(self, value, role=None, name=None, state=None):
        """The focused control holds exactly `value` (and, when given, has this role and this name)."""
        st = state or self.dev.state()
        f = st.focus
        label = "focus holds %r" % value + (" (%s)" % role if role else "") + (" in %r" % name if name else "")
        if f is None:
            return self.check(label, False, "the state names no focused control" + ("" if st.has_widgets else " (this image has no focus in `dev state`)"))
        ok = f["value"] == value and (role is None or f["role"] == role) and (name is None or f["name"] == name)
        return self.check(label, ok, "focus: %s %r = %r" % (f["role"], f["name"], f["value"]))

    def assert_text(self, shot, pattern, name=None):
        """The pattern (regex) appears in the OCR text of the shot, or else in the state's text."""
        name = name or "text %r" % pattern
        if shot.path is None:
            st = shot.state
            if st is None:
                self.skipped_check(name, "no picture and no state")
                return True
            blob = st.text() + "\n" + "\n".join(b.label for b in st.buttons)   # a private app hides its text; its button names stay
            m = re.search(pattern, blob, re.I)
            return self.check(name + " (state text and button names, no picture on this run)", m is not None, ("found %r" % m.group(0)[:60]) if m else "not in the state text or the button names")
        if not HAVE_TESSERACT:
            st = shot.state
            if st is not None:
                m = re.search(pattern, st.text(), re.I)
                return self.check(name + " (state text, no OCR)", m is not None, ("found %r" % m.group(0)[:60]) if m else "not in the state text")
            self.skipped_check(name, "no tesseract")
            return True
        text = shot.ocr_text()
        if re.search(pattern, text, re.I) is not None:
            return self.check(name, True, "OCR: " + text[:160].replace("\n", " | "))
        # small text on a big screen is often missed by OCR: the state's own text of the same moment is the second witness (docstring above)
        st = shot.state
        if st is not None:
            m = re.search(pattern, st.text() + "\n" + "\n".join(b.label for b in st.buttons), re.I)
            if m is not None:
                return self.check(name, True, "state text or button label (OCR missed it): found %r" % m.group(0)[:60])
        return self.check(name, False, "OCR: " + text[:160].replace("\n", " | "))

    def assert_not_blank(self, shot, name="screenshot is not blank"):
        if not HAVE_PIL or shot.path is None:
            self.skipped_check(name, "no PIL" if not HAVE_PIL else "no picture on this run (KI-9564)")
            return True
        stats = blank_stats(image_pixels(shot.image))
        return self.check(name, not is_blank(stats), "mean luminance %.0f, std %.1f, %d colours" % stats)

    def assert_contrast(self, shot, region, minimum, name=None):
        """region = (left, top, right, bottom) in screenshot pixels."""
        name = name or "contrast of region %s >= %.1f" % (region, minimum)
        if not HAVE_PIL or shot.path is None:
            self.skipped_check(name, "no PIL" if not HAVE_PIL else "no picture on this run (KI-9564)")
            return True
        r = region_contrast(image_pixels(shot.image, region))
        return self.check(name, r >= minimum, "ratio %.2f (minimum %.1f)" % (r, minimum))

    def assert_text_contrast(self, shot, phrase, minimum, name=None, pad=6):
        """Find the phrase (OCR box, else its place in the state) and check the contrast of the box around it."""
        name = name or "contrast of %r >= %.1f" % (phrase, minimum)
        if not HAVE_PIL or shot.path is None:
            self.skipped_check(name, "no PIL" if not HAVE_PIL else "no picture on this run (KI-9564)")
            return True
        box = shot.find(phrase) if HAVE_TESSERACT else None
        if not box and shot.state is not None:
            ln = shot.state.line(re.escape(phrase))
            if ln:
                x, y, t = ln
                iw, ih = shot.size()
                sx = iw / float(shot.state.width or iw)
                box = (int(x * sx), int(y * sx), int((x + 14 * len(phrase)) * sx), int((y + 34) * sx))
        if not box:
            return self.check(name, False, "text %r not found on the screen" % phrase)
        iw, ih = shot.size()
        region = (max(0, box[0] - pad), max(0, box[1] - pad), min(iw, box[2] + pad), min(ih, box[3] + pad))
        r = region_contrast(image_pixels(shot.image, region))
        return self.check(name, r >= minimum, "ratio %.2f (minimum %.1f) at %s" % (r, minimum, region))

    def assert_line_contrast(self, shot, pattern, minimum, name=None, min_x=300, pad=6):
        """Contrast of the state line matching `pattern` (content area: x >= min_x, so the sidebar's twin is skipped).
        The box is estimated from the line's place and length; the background is the commonest tone, so a roomy box is fine."""
        name = name or "contrast of %r >= %.1f" % (pattern, minimum)
        if not HAVE_PIL or shot.path is None:
            self.skipped_check(name, "no PIL" if not HAVE_PIL else "no picture on this run (KI-9564)")
            return True
        st = shot.state
        ln = None
        if st is not None:
            for x, y, t in st.lines:
                if x >= min_x and re.search(pattern, t, re.I):
                    ln = (x, y, t)
                    break
        if not ln:
            return self.check(name, False, "no line matching %r in the state" % pattern)
        iw, ih = shot.size()
        sx = iw / float(st.width or iw)
        x, y, t = ln
        box = (int(x * sx) - pad, int(y * sx) - pad, int(min(st.width, x + min(900, 14 * len(t))) * sx) + pad, int((y + 34) * sx) + pad)
        box = (max(0, box[0]), max(0, box[1]), min(iw, box[2]), min(ih, box[3]))
        r = region_contrast(image_pixels(shot.image, box))
        return self.check(name, r >= minimum, "ratio %.2f (minimum %.1f) for %r at %s" % (r, minimum, t[:30], box))

    def assert_no_overflow(self, st, name="nothing is cut off or outside the screen"):
        # only the sideways direction counts: a page taller than the screen scrolls, its lower lines are not cut off
        bad = [b.label for b in st.buttons if b.x < 0 or b.x + b.w > st.width + 2]
        bad += ["text@%d,%d" % (x, y) for x, y, _ in st.lines if x < 0 or x >= st.width]
        return self.check(name, not st.cut and not bad, "cut=%s outside=%s" % (st.cut, bad[:5]))

    def assert_scrollbar_found(self, shot, strip=40):
        """The thumb the detector finds in the right-hand strip of the shot, or None (no check is recorded)."""
        iw, ih = shot.size()
        img = shot.image.crop((max(0, iw - strip), 0, iw, ih)).convert("RGB")
        data = list(img.getdata())
        sw = img.size[0]
        step = max(1, ih // 400)
        return find_scrollbar([data[y * sw:(y + 1) * sw] for y in range(0, ih, step)])

    def assert_scrollbar(self, shot, present=True, name=None, strip=40):
        """A scrollbar thumb is (or is not) visible in the right-hand strip of the screenshot. A page with more lines than the screen shows
        one; a short page must not."""
        name = name or ("a scrollbar is shown" if present else "no scrollbar is shown")
        if not HAVE_PIL or shot.path is None:
            self.skipped_check(name, "no PIL" if not HAVE_PIL else "no picture on this run (KI-9564)")
            return None
        iw, ih = shot.size()
        box = (max(0, iw - strip), 0, iw, ih)
        img = shot.image.crop(box).convert("RGB")
        data = list(img.getdata())
        sw = img.size[0]
        step = max(1, ih // 400)
        rows = [data[y * sw:(y + 1) * sw] for y in range(0, ih, step)]
        found = find_scrollbar(rows)
        return self.check(name, (found is not None) == present, "thumb %s" % (found,))

    def differs(self, a, b, minimum=0.5):
        """Mean absolute pixel difference between two shots (0..255)."""
        if not HAVE_PIL or a.path is None or b.path is None:
            return None
        d = ImageChops.difference(a.image.convert("RGB"), b.image.convert("RGB"))
        return sum(ImageStat.Stat(d).mean) / 3.0

    # restore
    def on_restore(self, fn, label=""):
        self._restores.append((label, fn))

    def run_restores(self):
        errs = []
        while self._restores:
            label, fn = self._restores.pop()
            try:
                fn()
                self.notes.append("restored %s" % (label or "state"))
            except Exception as e:  # noqa: BLE001 - restore failures are reported, not hidden
                errs.append("restore %s failed: %s" % (label, e))
                self.check("restore " + (label or "state"), False, str(e))
        return errs


# --------------------------------------------------------------------------------------------------
# scenario registry

SCENARIOS = {}


ROW_ID = re.compile(r"^F-[A-Z][A-Z0-9]*-[0-9]+[a-z]?$")


def parse_rows(text):
    """F-DEV-33: the row ids of a `proves:` header (`F-SDK-8623, F-DEV-28`); raises ValueError for anything that is not one."""
    rows = [r for r in re.split(r"[,\s]+", (text or "").strip()) if r]
    bad = [r for r in rows if not ROW_ID.match(r)]
    if bad:
        raise ValueError("not a row id: %s" % ", ".join(bad))
    out = []
    for r in rows:
        if r not in out:
            out.append(r)
    return out


def shot_scale(env, width):
    """F-DEV-27: how many times smaller a developer picture is asked for: the forced value (1 to 8) when given, else 2 on a screen wider than 2600 pixels, else 1."""
    try:
        forced = int(env) if env else 0
    except ValueError:
        forced = 0
    if 1 <= forced <= 8:
        return forced
    return 2 if width > 2600 else 1


def scenario(name, devices=("real", "qemu"), needs_signin=True, start_app="Home", restore="none (read-only)", doc="", proves=()):
    def deco(fn):
        SCENARIOS[name] = {"name": name, "fn": fn, "devices": tuple(devices), "needs_signin": needs_signin,
                           "start_app": start_app, "restore": restore, "doc": doc or (fn.__doc__ or "").strip(),
                           "proves": parse_rows(" ".join(proves) if not isinstance(proves, str) else proves)}
        return fn
    return deco


def run_scenario(dev, sc, out_root):
    """Run one scenario; returns the result dict. The restore steps run in a finally, whatever the checks said."""
    out_dir = os.path.join(out_root, sc["name"])
    t = Test(dev, sc["name"], out_dir)
    res = {"name": sc["name"], "status": "pass", "reason": "", "started": time.strftime("%Y-%m-%d %H:%M:%S"), "restore": sc["restore"]}
    t0 = time.time()
    try:
        st = dev.state()
        if dev.kind not in sc["devices"]:
            raise Skip("scenario supports %s only" % "/".join(sc["devices"]))
        if st.app.lower() not in ("home", "settings"):
            raise Skip("not run: %r is in front (signed out or someone is using the device)" % st.app)
        if st.app.lower() == "settings":
            st = dev.go_home()
        if st.app.lower() != "home":
            raise Skip("could not reach Home (app %r)" % st.app)
        sc["fn"](t)
    except Skip as e:
        res["status"], res["reason"] = "skipped", str(e)
    except Refused as e:
        res["status"], res["reason"] = "error", "guard refused: %s" % e
    except (DevError, CheckFailed, OSError) as e:
        res["status"], res["reason"] = "error", "%s: %s" % (type(e).__name__, e)
    except Exception as e:  # noqa: BLE001 - a bug in a scenario must not stop the run
        res["status"], res["reason"] = "error", "%s: %s" % (type(e).__name__, e)
    finally:
        errs = t.run_restores()
        try:
            dev.go_home()
        except Exception as e:  # noqa: BLE001
            errs.append("could not return to Home: %s" % e)
    if res["status"] == "pass":
        failed = [c for c in t.checks if not c["ok"]]
        if failed:
            res["status"], res["reason"] = "fail", "; ".join("%s (%s)" % (c["name"], c["detail"][:80]) for c in failed[:4])
        elif errs:
            res["status"], res["reason"] = "fail", "; ".join(errs)
    res["duration"] = round(time.time() - t0, 1)
    res["checks"], res["notes"] = t.checks, t.notes
    res["proves"] = list(sc.get("proves") or [])
    res["shots"] = [{"file": os.path.relpath(s.path, out_root) if s.path else "", "label": s.label, "index": s.index,
                     "ocr": s.ocr_text()[:1500] if (HAVE_TESSERACT and res["status"] != "skipped") else ""} for s in t.shots]
    return res


# --------------------------------------------------------------------------------------------------
# the report

def _thumb_data_uri(path, width=480):
    try:
        if HAVE_PIL:
            im = Image.open(path).convert("RGB")
            im.thumbnail((width, width * 10))
            import io
            buf = io.BytesIO()
            im.save(buf, "JPEG", quality=70)
            return "data:image/jpeg;base64," + base64.b64encode(buf.getvalue()).decode()
        return "data:image/png;base64," + base64.b64encode(open(path, "rb").read()).decode()
    except OSError:
        return ""


# --------------------------------------------------------------------------------------------------
# F-DEV-33: evidence per row

def row_evidence(result):
    """One scenario may prove many rows (`proves: F-A-1, F-B-2`). Returns {row: record}: for every declared row the runs that touched it,
    each with its own checks (a check made under `for-row` counts for those rows only; every other check counts for every declared row).
    The verdict of a run for a row: `pass` when it has at least one real check and none failed, `fail` when one failed, `error` or `skipped`
    as the scenario ended, `no-check` when no real check of the run belongs to the row. This is evidence to read; it changes no number."""
    out = {}
    for sc in result.get("scenarios", []):
        for row in sc.get("proves") or []:
            checks = [c for c in sc.get("checks", []) if "rows" not in c or row in c["rows"]]
            real = [c for c in checks if not c.get("skipped")]
            failed = [c for c in real if not c["ok"]]
            if sc["status"] in ("skipped", "error") and not failed:
                verdict = sc["status"]
            elif failed:
                verdict = "fail"
            elif not real:
                verdict = "no-check"
            elif sc["status"] == "fail":
                # the scenario failed on something that is not this row's (another row's check, a restore): this row's own checks passed
                verdict = "pass"
            else:
                verdict = "pass"
            rec = out.setdefault(row, {"row": row, "machine": result.get("device", ""), "kind": result.get("kind", ""),
                                       "client": result.get("client_version", ""), "date": (result.get("started") or "")[:10],
                                       "note": "Evidence from the device UI runner. It does not change FEATURES.md: a person reads it and decides.",
                                       "runs": []})
            rec["runs"].append({"scenario": sc["name"], "started": sc.get("started", ""), "status": sc["status"], "reason": sc.get("reason", ""),
                                "verdict": verdict, "passed": len(real) - len(failed), "failed": len(failed),
                                "skipped_checks": len(checks) - len(real), "restore": sc.get("restore", ""),
                                "checks": [{"name": c["name"], "result": "skipped" if c.get("skipped") else ("pass" if c["ok"] else "fail"), "detail": c.get("detail", "")} for c in checks],
                                "shots": [s.get("file", "") for s in sc.get("shots", []) if s.get("file")]})
    for rec in out.values():
        verdicts = [r["verdict"] for r in rec["runs"]]
        rec["verdict"] = "fail" if "fail" in verdicts else "error" if "error" in verdicts else "pass" if "pass" in verdicts else verdicts[0] if verdicts else "no-check"
    return out


def write_evidence(result, out_root):
    """Write `evidence/<ROW>.json` for every row a scenario of this run declared, and `evidence/index.md` (one line a row). Returns the folder, or None when no scenario declares a row."""
    ev = row_evidence(result)
    if not ev:
        return None
    folder = os.path.join(out_root, "evidence")
    os.makedirs(folder, exist_ok=True)
    lines = ["# Row evidence: %s (%s), %s" % (result.get("device", ""), result.get("kind", ""), result.get("started", "")), "",
             "Evidence only. Nothing here changes FEATURES.md; the lead reads each file and raises a row by hand.", "",
             "| Row | Verdict | Scenario | Checks passed | Checks failed | File |", "|---|---|---|---|---|---|"]
    for row in sorted(ev):
        rec = ev[row]
        with open(os.path.join(folder, row + ".json"), "w") as f:
            json.dump(rec, f, indent=2, sort_keys=True)
        for r in rec["runs"]:
            lines.append("| %s | %s | %s | %d | %d | %s.json |" % (row, r["verdict"], r["scenario"], r["passed"], r["failed"], row))
    with open(os.path.join(folder, "index.md"), "w") as f:
        f.write("\n".join(lines) + "\n")
    return folder


def write_json(result, path):
    with open(path, "w") as f:
        json.dump(result, f, indent=2, sort_keys=True)


def write_report(result, html_path, root):
    """One self-contained HTML file: summary table, then per scenario its checks and its shots (thumbnail + OCR text)."""
    e = html.escape
    counts = {}
    for s in result["scenarios"]:
        counts[s["status"]] = counts.get(s["status"], 0) + 1
    color = {"pass": "#1a7f37", "fail": "#cf222e", "error": "#cf222e", "skipped": "#9a6700"}
    out = ["<!doctype html><html lang=en><meta charset=utf-8><meta name=viewport content='width=device-width,initial-scale=1'>",
           "<title>Device UI test report</title><style>body{font:15px system-ui,sans-serif;margin:16px;max-width:1200px;background:#fff;color:#111}"
           "table{border-collapse:collapse}td,th{border:1px solid #ccc;padding:4px 8px;text-align:left;vertical-align:top}"
           ".b{color:#fff;padding:1px 8px;border-radius:9px;font-size:13px}.shots{display:flex;flex-wrap:wrap;gap:12px}"
           ".shot{width:480px}.shot img{width:100%;border:1px solid #888}pre{white-space:pre-wrap;font-size:12px;background:#f4f4f4;padding:6px;max-height:140px;overflow:auto}"
           "@media(prefers-color-scheme:dark){body{background:#111;color:#eee}td,th{border-color:#555}pre{background:#222}}</style>"]
    out.append("<h1>Device UI test report</h1><p>Device <b>%s</b> (%s), started %s, client %s</p>" % (
        e(result.get("device", "")), e(result.get("kind", "")), e(result.get("started", "")), e(result.get("client_version", ""))))
    out.append("<p>%s</p>" % e(", ".join("%d %s" % (n, k) for k, n in sorted(counts.items()))))
    if result.get("notes"):
        out.append("<p>%s</p>" % e(" ".join(result["notes"])))
    out.append("<table><tr><th>Scenario<th>Result<th>Time<th>Why / failed checks</tr>")
    for s in result["scenarios"]:
        out.append("<tr><td><a href='#%s'>%s</a><td><span class=b style='background:%s'>%s</span><td>%ss<td>%s</tr>" % (
            e(s["name"]), e(s["name"]), color.get(s["status"], "#555"), e(s["status"]), s.get("duration", ""), e(s.get("reason", ""))))
    out.append("</table>")
    for s in result["scenarios"]:
        out.append("<h2 id='%s'>%s <span class=b style='background:%s'>%s</span></h2>" % (e(s["name"]), e(s["name"]), color.get(s["status"], "#555"), e(s["status"])))
        if s.get("reason"):
            out.append("<p>%s</p>" % e(s["reason"]))
        out.append("<p>Restore: %s</p>" % e(s.get("restore", "")))
        if s.get("checks"):
            out.append("<table><tr><th>Check<th>Result<th>Detail</tr>")
            for c in s["checks"]:
                tag = "skipped" if c.get("skipped") else ("pass" if c["ok"] else "FAIL")
                out.append("<tr><td>%s<td>%s<td>%s</tr>" % (e(c["name"]), tag, e(c["detail"])))
            out.append("</table>")
        if s.get("notes"):
            out.append("<p>%s</p>" % e("; ".join(s["notes"])))
        out.append("<div class=shots>")
        for sh in s.get("shots", []):
            uri = _thumb_data_uri(os.path.join(root, sh["file"])) if sh["file"] else ""
            out.append("<div class=shot><b>%02d %s</b><br><img src='%s' alt='%s'><pre>%s</pre></div>" % (sh["index"], e(sh["label"]), uri, e(sh["label"]), e(sh.get("ocr", ""))))
        out.append("</div>")
    out.append("</html>")
    with open(html_path, "w") as f:
        f.write("\n".join(out))


def wait_button(dev, label, timeout=12.0):
    """The button with this label once it is on the screen (a slow board needs seconds to draw a group's tiles), or None after the time."""
    end = time.time() + timeout
    while True:
        b = dev.state().button(label)
        if b or time.time() >= end:
            return b
        time.sleep(1.0)
