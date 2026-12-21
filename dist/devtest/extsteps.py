"""Extra step words for a device run, done by the runner itself over the paired-device calls when the client is an older one. A client of lane
steptype (2026-12-16) and later does all of them itself (`iyakki dev steps --words` lists its words, `crates/iyakki-ui-sdk/src/testkit_device.rs`
is the one place they belong): `run-rows.py` then hands it the whole file, and this module is only the path for older clients. Python 3 standard
library only.

  {"scroll": "down 5 over Overview"}       the mouse wheel, N notches (1 to 50, default 3), at the middle of the control named after `over`, or `at X,Y`
                                            (default: the screen middle); the page list of Settings is at 150,500
  {"tap-nth": "Details#2"}                  tap the 2nd (1-based, top to bottom, then left to right) control named exactly `Details`
  {"expect-switch": "Tabular figures=off"}  the switch (or check box) named exactly so shows `off` (or `on`)

  {"type": "text"}      into the focused plain text field (`dev input text`); refused on Home, over an approval or power card, with no field in focus
                        and in any secret, password, vault, key or token field, where the text is never printed (the step shows as `type [hidden]`)
  {"clear": "field"}    empty the focused field (End, then one Backspace per character, then a check); refused where `type` is
  {"expect-focus": "Title"}   the focused control is named so; {"focus-next": ""} / {"focus-prev": "2"} press Tab / Shift+Tab (1 to 20 times)

A file with one of these is cut into pieces: the plain steps between go to `dev steps` unchanged, each extra step is done here, and the pieces are
joined into one report in the same words as `dev steps` ("N. PASS tap X", "PASS: N steps"), so run-rows.py reads it as before (KI-27501, KI-27003).
Nothing here types, sends a key or reads a secret: a control whose state says `secret` is refused for tap-nth.
"""
import json
import os
import re
import tempfile
import time

EXT_VERBS = ("scroll", "tap-nth", "expect-switch", "type", "clear", "expect-focus", "focus-next", "focus-prev")
# the words an up to date client lists with `steps --words` (the whole file is then its own)
NATIVE_WORDS = ("tap", "tap-nth", "type", "clear", "key", "focus-next", "focus-prev", "scroll", "wait", "expect-text", "expect-no-text", "expect-control",
                "expect-switch", "expect-focus", "screenshot", "dump-tree")
SECRET_WORDS = ("secret", "password", "passwd", "passphrase", "vault", "key", "token", "credential", "recovery", "pin code")
FIELD_ROLES = ("field", "text", "edit", "search", "input", "area")
APPROVAL = re.compile(r"^(approve|allow|allow once|always allow|deny|decline)$", re.I)
DANGEROUS_WORDS = re.compile(r"\b(power|poweroff|shutdown|restart|reboot|signout|logout|lock|delete|erase|wipe|forget|remove|reset|format|install|uninstall|kill)\b|\b(sign|log|shut) (out|down)\b", re.I)
SCROLL_RE = re.compile(r"^(up|down|left|right)(?:\s+(\d{1,2}))?(?:\s+over\s+(.+)|\s+at\s+(\d{1,4}),(\d{1,4}))?$", re.I)
NTH_RE = re.compile(r"^(.*\S)#(\d{1,2})$")
SWITCH_RE = re.compile(r"^(.*\S)=(on|off)$")


def secret_word(name):
    n = (name or "").lower()
    return any(w in n for w in SECRET_WORDS)


def dangerous(label):
    return DANGEROUS_WORDS.search(label or "") is not None


def client_has_words(call):
    """True when the client lists every step word itself (`steps --words`), so it can run the whole file."""
    try:
        code, out, _ = call(["steps", "--words"], 30)
    except Exception:
        return False
    return code == 0 and set(NATIVE_WORDS) <= set((out or "").split())


def text_refusal(st):
    """(why, secret) when text must not go into the focused control of this `dev state --json` object, else None."""
    app = str(st.get("app", "")).strip().lower()
    if app in ("home", ""):
        return "the screen is Home: text there is a string of one-key shortcuts", False
    labels = [str(b.get("label", "")).strip() for b in st.get("buttons", [])]
    texts = " ".join(str(l.get("text", "")) for l in st.get("lines", [])).lower()
    if any(APPROVAL.match(l) for l in labels) or "approval needed" in texts or "approval request" in texts or "power menu" in texts:
        return "an approval or power card is open: answer it on the device", False
    f = st.get("focus")
    if st.get("focused_secret") or (isinstance(f, dict) and "password" in str(f.get("role", ""))):
        return "the focused field is secret (password, vault, key or token): a step never types into it", True
    if not isinstance(f, dict):
        return "no text field has the focus", False
    if secret_word(f.get("name")) or secret_word(app):
        return "the focused field is secret (password, vault, key or token): a step never types into it", True
    if not any(r in str(f.get("role", "")) for r in FIELD_ROLES):
        return "the focus is on a %s, not on a text field" % f.get("role", "control"), False
    return None


def has_ext(steps):
    return any(isinstance(s, dict) and len(s) == 1 and next(iter(s)) in EXT_VERBS for s in steps or [])


def check_arg(verb, arg):
    """None when the argument is well formed, else the problem in words."""
    if verb in ("focus-next", "focus-prev"):
        if arg is None or str(arg).strip() == "":
            return None
        return None if re.match(r"^\d{1,2}$", str(arg).strip()) and 1 <= int(str(arg).strip()) <= 20 else "%s takes nothing or a count of 1 to 20" % verb
    if not isinstance(arg, str) or not arg.strip():
        return "`%s` needs a non-empty text" % verb
    a = arg.strip()
    if verb == "scroll":
        m = SCROLL_RE.match(a)
        if not m:
            return "scroll needs `up|down|left|right [NOTCHES] [over LABEL | at X,Y]`, not %r" % a
        if m.group(2) is not None and not 1 <= int(m.group(2)) <= 50:
            return "scroll takes 1 to 50 notches (the client's limit)"
    elif verb == "tap-nth":
        m = NTH_RE.match(a)
        if not m or int(m.group(2)) < 1:
            return "tap-nth needs `LABEL#N` with N from 1, not %r" % a
    elif verb == "expect-switch":
        if not SWITCH_RE.match(a):
            return "expect-switch needs `NAME=on` or `NAME=off`, not %r" % a
    elif verb in ("focus-next", "focus-prev"):
        return None
    return None


def _state(call):
    code, out, err = call(["state", "--json"], 60)
    if code != 0:
        return None, "the screen state could not be read: %s" % ((err or out).strip()[:200])
    try:
        return json.loads(out), None
    except ValueError:
        return None, "the screen state is not JSON"


def _centre(o):
    return o["x"] + o["w"] // 2, o["y"] + o["h"] // 2


def _key(call, name):
    code, out, err = call(["input", "key", name], 60)
    return code == 0, ("" if code == 0 else (err or out).strip()[:200])


def do_step(call, verb, arg):
    """(ok, note) of one extra step."""
    bad = check_arg(verb, arg)
    if bad:
        return False, bad
    a = (arg or "").strip() if isinstance(arg, str) or arg is None else str(arg).strip()
    if verb in ("focus-next", "focus-prev"):
        for _ in range(int(a or 1)):
            ok, note = _key(call, "Tab" if verb == "focus-next" else "BackTab")
            if not ok:
                return False, note
        return True, ""
    st, why = _state(call)
    if st is None:
        return False, why
    if verb in ("type", "clear"):
        refusal = text_refusal(st)
        if refusal:
            return False, refusal[0]
        if verb == "type":
            code, out, err = call(["input", "text", arg], 60)
            return (code == 0), ("" if code == 0 else (err or out).strip()[:200].replace(arg, "[text]"))
        held = len(str((st.get("focus") or {}).get("value", "")))
        if held:
            ok, note = _key(call, "End")
            for _ in range(min(held, 400) if ok else 0):
                ok, note = _key(call, "Backspace")
                if not ok:
                    break
            if not ok:
                return False, note
            after, why = _state(call)
            for _ in range(6):  # the screen shows the last key a moment later
                if not str(((after or {}).get("focus") or {}).get("value", "")):
                    break
                time.sleep(0.2)
                after, why = _state(call)
            left = len(str(((after or {}).get("focus") or {}).get("value", "")))
            if left:
                return False, "the field still holds %d character(s) after %d Backspace(s)" % (left, min(held, 400))
        return True, ""
    if verb == "expect-focus":
        f = st.get("focus")
        if not isinstance(f, dict):
            return False, "nothing has the focus"
        if st.get("focused_secret") or "password" in str(f.get("role", "")) or secret_word(f.get("name")):
            return False, "the focus is on a secret field: its name is not checked"
        if f.get("name") == a:
            return True, ""
        return False, "the focus is on `%s` (%s), not `%s`" % (f.get("name", ""), f.get("role", ""), a)
    if verb == "scroll":
        m = SCROLL_RE.match(a)
        direction, n, anchor = m.group(1).lower(), int(m.group(2) or 3), m.group(3)
        if m.group(4):
            x, y = int(m.group(4)), int(m.group(5))
        elif anchor:
            hits = [b for b in st.get("buttons", []) if b.get("label") == anchor.strip()] + [w for w in st.get("widgets", []) if w.get("name") == anchor.strip()]
            if not hits:
                return False, "no control named `%s` to scroll over" % anchor.strip()
            x, y = _centre(hits[0])
        else:
            sw, sh = (st.get("screen") or [1280, 800])[:2]
            x, y = sw // 2, sh // 2
        code, out, err = call(["input", "wheel", str(x), str(y), direction, str(n)], 60)
        return (code == 0), ("" if code == 0 else (err or out).strip()[:200])
    if verb == "tap-nth":
        label, n = NTH_RE.match(a).group(1), int(NTH_RE.match(a).group(2))
        hits = sorted((b for b in st.get("buttons", []) if b.get("label") == label), key=lambda b: (b["y"], b["x"]))
        if len(hits) < n:
            return False, "%d control(s) named `%s`, no %s one" % (len(hits), label, n)
        if hits[n - 1].get("secret"):
            return False, "`%s` is a secret field: not tapped" % label
        x, y = _centre(hits[n - 1])
        code, out, err = call(["input", "tap", str(x), str(y)], 60)
        return (code == 0), ("" if code == 0 else (err or out).strip()[:200])
    # expect-switch
    m = SWITCH_RE.match(a)
    name, want = m.group(1), m.group(2).lower()
    ws = [w for w in st.get("widgets", []) if w.get("name") == name and w.get("role") in ("switch", "checkbox")]
    if not ws:
        return False, "no switch named `%s`; the switches here: %s" % (name, ", ".join("`%s`" % w["name"] for w in st.get("widgets", []) if w.get("role") in ("switch", "checkbox")) or "none")
    w0 = ws[0]
    said = str(w0.get("value", "")).strip().lower()
    if "flags" in w0:  # the checked flag is the device's own answer; a value that says otherwise is not clear
        checked = "checked" in (w0.get("flags") or [])
        if (said == "on" and not checked) or (said == "off" and checked):
            return False, "the value `%s` and the checked state of `%s` disagree: the device's own answer is not clear" % (said, name)
        got = "on" if checked else "off"
    else:
        got = said
    return (got == want), ("" if got == want else "`%s` shows %r, not %r" % (name, got, want))


def run_file(call, steps, odir, timeout=600):
    """Like call(["steps", FILE, "-o", odir]) for a file with extra words: (exit code, report text, error text)."""
    pieces, cur = [], []
    for s in steps:
        if isinstance(s, dict) and len(s) == 1 and next(iter(s)) in EXT_VERBS:
            if cur:
                pieces.append(("plain", cur))
                cur = []
            pieces.append(("ext", s))
        else:
            cur.append(s)
    if cur:
        pieces.append(("plain", cur))
    lines, n, failed, err = [], 0, 0, ""
    os.makedirs(odir, exist_ok=True)
    for kind, item in pieces:
        if kind == "ext":
            (verb, arg), = item.items()
            ok, note = do_step(call, verb, arg)
            n += 1
            failed += 0 if ok else 1
            # a text refused for a secret field is never printed
            shown = "[hidden]" if verb in ("type", "clear") and not ok and "secret" in note else arg
            lines.append("%d. %s %s %s%s" % (n, "PASS" if ok else "FAIL", verb, shown, "" if ok else " (%s)" % note))
            continue
        with tempfile.NamedTemporaryFile("w", suffix=".json", delete=False, dir=odir) as f:
            json.dump({"steps": item}, f)
            path = f.name
        try:
            code, out, e = call(["steps", path, "-o", odir], timeout)
        finally:
            os.unlink(path)
        err += e or ""
        got = re.findall(r"^\s*\d+\. (PASS|FAIL) (.*)$", out or "", re.M)
        if not got:
            n += 1
            failed += 1
            lines.append("%d. FAIL steps (%s)" % (n, ((e or out or "no report").strip()[:200])))
        for status, rest in got:
            n += 1
            failed += status == "FAIL"
            lines.append("%d. %s %s" % (n, status, rest))
    lines.append(("PASS: %d steps" % n) if failed == 0 else ("FAIL: %d of %d steps" % (failed, n)))
    return (0 if failed == 0 else 1), "\n".join(lines) + "\n", err
