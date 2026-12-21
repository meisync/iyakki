"""The scenario -> rows map (dist/devtest/row-map.json), its checks and the lint of a `dev steps` file. Python 3 standard library only.

row-map.json:
  {"schema": 1, "entries": {"dist/devtest/steps/NAME.json": {"rows": {"F-SDK-1": 70, ...}, "needs": ["desktop"], "doc": "what it checks"}}}
`rows` gives, per row, the highest Test value this scenario may ever give that row (70 or 100); `needs` the machine capabilities the scenario
expects (`desktop` = a signed-in desktop is up; others such as `k3s`, `camera`, `wifi`, `git-repo`, `battery`).
Nothing here raises a number: raise-from-run.py does that, from a run result, under the repo rule (docs/development/IMPL-TEST-COLUMNS.md).
"""
import json
import os
import re

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))
MAP_PATH = os.path.join(HERE, "row-map.json")
ALLOWED_TEST = (70, 100)
ID_RE = re.compile(r"^F-[A-Z0-9]+-[0-9]+[a-z]?$")
# the step words of a device run (crates/iyakki-ui-sdk/src/testkit_device.rs)
DEVICE_VERBS = ("tap", "type", "clear", "key", "focus-next", "focus-prev", "wait", "expect-text", "expect-no-text", "expect-control", "expect-focus", "screenshot", "dump-tree")
EXTRA_VERBS = ("scroll", "tap-nth", "expect-switch")  # an older client does these through extsteps.py; a client of lane steptype lists all of them (`dev steps --words`)
EXPECT_VERBS = ("expect-text", "expect-no-text", "expect-control", "expect-switch", "expect-focus")
# keys a map scenario may press: movement only (Esc and q sign out on Home; Enter can press a focused Delete)
SAFE_KEYS = {"down", "up", "left", "right", "tab", "shift+tab", "pageup", "pagedown", "pgup", "pgdn", "ctrl+tab", "ctrl+shift+tab", "f6", "shift+f6"}
# two more keys that are safe only in a place: `s` (Settings) before the first tap, on Home; Esc / Escape once a tap has left Home (Esc on Home signs out)
HOME_ONLY_KEYS = {"s"}
ESCAPE_KEYS = {"esc", "escape"}
DANGEROUS = re.compile(r"power|shut.?down|restart|reboot|sign.?out|log.?out|\block\b|delete|erase|wipe|forget|remove|reset|format|\binstall\b|\buninstall\b|kill|stop k3s|send$|^send\b", re.I)


def _ext_ok(verb, arg):
    import extsteps
    return extsteps.check_arg(verb, arg) is None


def _secret_word(text):
    import extsteps
    return extsteps.secret_word(text)


class MapError(Exception):
    pass


def load_map(path=MAP_PATH):
    try:
        data = json.load(open(path, encoding="utf-8"))
    except (OSError, ValueError) as e:
        raise MapError("%s: %s" % (path, e))
    problems = shape_problems(data)
    if problems:
        raise MapError("%s: %s" % (path, "; ".join(problems)))
    return data


def shape_problems(data):
    p = []
    if not isinstance(data, dict) or data.get("schema") != 1 or not isinstance(data.get("entries"), dict):
        return ["the map must be {\"schema\": 1, \"entries\": {...}}"]
    for scn, e in data["entries"].items():
        if not isinstance(e, dict) or not isinstance(e.get("rows"), dict) or not e["rows"]:
            p.append("%s: `rows` must be a non-empty object of ID -> allowed Test" % scn)
            continue
        if not isinstance(e.get("needs", []), list) or not all(isinstance(x, str) for x in e.get("needs", [])):
            p.append("%s: `needs` must be a list of words" % scn)
        for rid, v in e["rows"].items():
            if not ID_RE.match(rid):
                p.append("%s: `%s` is not a row ID" % (scn, rid))
            if v not in ALLOWED_TEST or isinstance(v, bool):
                p.append("%s: %s allowed Test must be 70 or 100, not %r" % (scn, rid, v))
    return p


def features_rows(text):
    """{ID: (line index, cells)} for every table row of FEATURES.md text; cells are stripped and exactly nine."""
    out = {}
    for i, line in enumerate(text.split("\n")):
        if not line.startswith("| F-"):
            continue
        cells = [c.strip() for c in line.strip().strip("|").split("|")]
        if len(cells) == 9:
            out[cells[0]] = (i, cells)
    return out


def check_map(data, features_text, root=ROOT):
    """Every row ID exists (and is not deprecated), every scenario file exists and passes the lint. Returns a list of problems."""
    rows = features_rows(features_text)
    p = list(shape_problems(data))
    if p:
        return p
    for scn, e in data["entries"].items():
        path = os.path.join(root, scn)
        if not os.path.isfile(path):
            p.append("%s: the scenario file does not exist" % scn)
        else:
            try:
                p.extend("%s: %s" % (scn, x) for x in lint_steps(json.load(open(path, encoding="utf-8"))))
            except ValueError as ex:
                p.append("%s: not JSON (%s)" % (scn, ex))
        for rid in e["rows"]:
            if rid not in rows:
                p.append("%s: row %s is not in FEATURES.md" % (scn, rid))
            elif rows[rid][1][3] == "deprecated":
                p.append("%s: row %s is deprecated" % (scn, rid))
    return p


def steps_of(data):
    if isinstance(data, list):
        return data
    if isinstance(data, dict) and isinstance(data.get("steps"), list):
        return data["steps"]
    return None


def lint_steps(data):
    """Problems of a step file meant for a real device: unknown verbs, typing, unsafe keys, dangerous taps, too few checks."""
    steps = steps_of(data)
    if steps is None:
        return ["the file must be an array of steps or an object with a `steps` array"]
    p = []
    last_tap = -1
    away = False  # a tap has taken the screen off Home
    in_settings = False  # `s` opened Settings from Home and no tap has left it (KI-26602: its page `Power` is read only)
    expects = 0
    last_expect = -1
    field = None  # the label of the control the last `expect-focus` named, until a tap, a key or a focus step moves the focus
    for i, st in enumerate(steps):
        if not isinstance(st, dict) or len(st) != 1:
            p.append("step %d: must be an object with exactly one key" % (i + 1))
            continue
        (verb, arg), = st.items()
        if verb not in DEVICE_VERBS and verb not in EXTRA_VERBS:
            p.append("step %d: `%s` is not a device step word (%s)" % (i + 1, verb, ", ".join(DEVICE_VERBS + EXTRA_VERBS)))
            continue
        if verb == "wait":
            if not isinstance(arg, (int, float)) or isinstance(arg, bool) or arg < 0 or arg > 60000:
                p.append("step %d: wait needs milliseconds, 0 to 60000" % (i + 1))
            continue
        if verb in ("focus-next", "focus-prev"):
            if arg not in ("", None) and not _ext_ok(verb, arg):
                p.append("step %d: `%s` argument %r is malformed (nothing, or a count of 1 to 20)" % (i + 1, verb, arg))
            field = None
            continue
        if not isinstance(arg, str) or not arg.strip():
            p.append("step %d: `%s` needs a non-empty text" % (i + 1, verb))
            continue
        if verb in ("type", "clear"):
            # the runner refuses at run time too (Home, a card, a secret field); the lint asks that the file names the field first
            if not away:
                p.append("step %d: `%s` while the screen can still be Home: tap into an app first (text on Home is a string of one-key shortcuts)" % (i + 1, verb))
            elif field is None:
                p.append("step %d: `%s` needs an `expect-focus LABEL` just before it that names the field (a tap alone does not say what has the focus)" % (i + 1, verb))
            elif _secret_word(field):
                p.append("step %d: `%s` into `%s`: a secret, password, vault, key or token field is never typed into" % (i + 1, verb, field))
            if verb == "type" and re.search(r"[\x00-\x1f]", arg):
                p.append("step %d: `type` text may not hold a new line or a control character (Enter is a key, not text)" % (i + 1))
        elif verb == "expect-focus":
            field = arg.strip()
            expects += 1
            last_expect = i
        elif verb == "key":
            field = None
            k = arg.strip().lower()
            if k in HOME_ONLY_KEYS:
                if last_tap >= 0:
                    p.append("step %d: key `%s` is a Home shortcut and only allowed before the first tap" % (i + 1, arg))
                else:
                    away = True  # Settings opens
                    in_settings = True
            elif k in ESCAPE_KEYS:
                if not away:
                    p.append("step %d: key `%s` on Home signs the person out; tap into an app first" % (i + 1, arg))
            elif k not in SAFE_KEYS:
                p.append("step %d: key `%s` is not a movement key (%s)" % (i + 1, arg, ", ".join(sorted(SAFE_KEYS))))
        elif verb in ("scroll", "tap-nth", "expect-switch") and not _ext_ok(verb, arg):
            p.append("step %d: `%s` argument %r is malformed" % (i + 1, verb, arg))
        elif verb in ("tap", "tap-nth"):
            field = None
            last_tap = i
            label = arg.strip().lower()
            settings_power = in_settings and label == "power"
            if label == "home":
                away = False
                in_settings = False
            elif not label.startswith("group "):
                away = True
            else:
                in_settings = False
            if DANGEROUS.search(arg.strip()) and not settings_power:
                p.append("step %d: tap `%s` looks like a power, sign-out, delete or install button" % (i + 1, arg))
        elif verb in EXPECT_VERBS:
            expects += 1
            last_expect = i
    if expects < 3:
        p.append("only %d check(s): a map scenario needs at least 3 expect-text / expect-control / expect-no-text steps" % expects)
    if last_expect < last_tap:
        p.append("the last tap is not followed by a check")
    return p

