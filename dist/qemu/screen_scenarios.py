#!/usr/bin/env python3
"""Screen scenarios on the REAL release-candidate lean image (written 2026-12-04, lane scn-screen).

One boot, many scenarios: boots a PRIVATE COPY of the lean stick image in QEMU/KVM (UEFI, monitor socket), makes the first administrator account by keys (or signs in),
then for each scenario opens an app from Home by keys, sends a short key walk, takes a screendump, reads it with tesseract, judges distinctive words, goes back to Home.

    screen_scenarios.py run IMAGE WDIR OUTDIR [--only ID,ID] [--user NAME --password PW] [--port 18453] [--attach]   boot a copy of IMAGE, run the scenarios, write OUTDIR/results.json
    screen_scenarios.py list                                                                               print the scenarios

What a PASS means: a distinctive word that only that app's screen can show was read from the real program's screendump AFTER the key walk (the walk's keys changed the picture).
A screen that only has the app's name is never accepted (every scenario names words that are not in the tile label). Words are OCR: matching is on lowercase letters and digits.
Not covered: hardware (camera, sound, touch, Bluetooth, GPU), network services, a real model, a real account of another system."""
import json
import os
import re
import shutil
import socket
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from scenarios_defs import HOME_GROUPS, SCENARIOS  # noqa: E402

KEYS = {" ": "spc", "-": "minus", ".": "dot", "_": "shift-minus", "@": "shift-2", "/": "slash", ",": "comma", ":": "shift-semicolon", ";": "semicolon", "=": "equal", "+": "shift-equal",
        "{": "shift-bracket_left", "}": "shift-bracket_right", '"': "shift-apostrophe", "[": "bracket_left", "]": "bracket_right", "'": "apostrophe", "(": "shift-9", ")": "shift-0",
        "*": "shift-8", "#": "shift-3", "$": "shift-4", "%": "shift-5", "&": "shift-7", "!": "shift-1", "?": "shift-slash", "<": "shift-comma", ">": "shift-dot", "\\": "backslash",
        "|": "shift-backslash", "~": "shift-grave_accent", "`": "grave_accent", "^": "shift-6"}


def key_for(ch):
    return KEYS.get(ch, ("shift-" + ch.lower()) if ch.isupper() else ch)


def norm(text):
    """Lowercase, letters and digits only, words separated by one space (OCR noise in punctuation does not matter)."""
    return " ".join(re.sub(r"[^a-z0-9]+", " ", text.lower()).split())


def judge_words(text, all_of=(), any_of=(), none_of=(), has=()):
    """The screen text must hold every word of all_of, at least one of any_of (when given), none of none_of, and every piece of `has` (letters and digits of the text with the
    spaces taken out, for strings that OCR splits, such as base64). Returns (ok, found, reason)."""
    n = " " + norm(text) + " "
    compact = n.replace(" ", "")
    found = [w for w in list(all_of) + list(any_of) if (" " + norm(w) + " ") in n]
    found += [h for h in has if norm(h).replace(" ", "") in compact]
    missing = [w for w in all_of if w not in found] + [h for h in has if h not in found]
    if missing:
        return False, found, "missing words: " + ", ".join(missing)
    if any_of and not any(w in found for w in any_of):
        return False, found, "none of these words was on the screen: " + ", ".join(any_of)
    bad = [w for w in none_of if (" " + norm(w) + " ") in n]
    if bad:
        return False, found, "words that must not be on the screen were: " + ", ".join(bad)
    return True, found, "all expected words were read from the screendump"


def screen_kind(text):
    low = norm(text)
    if "create the administrator account" in low:
        return "welcome"
    if "an os for agents" in low or "click a field or press tab" in low:
        return "signin"
    if "choose tab group" in low or ("talk to the" in low and "ask your files" in low) or "tab group" in low and "enter open" in low:
        return "home"
    return "other"


def expand_date_words(words, now=None):
    """Replaces {month_year}, {next_month_year} and {today_long} in the expected words by the date of `now` (a time.struct_time in UTC, default the current time), in English, lowercase."""
    t = now or time.gmtime()
    months = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"]
    days = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"]
    ny, nm = (t.tm_year + 1, 0) if t.tm_mon == 12 else (t.tm_year, t.tm_mon)
    table = {"{month_year}": "%s %d" % (months[t.tm_mon - 1], t.tm_year), "{next_month_year}": "%s %d" % (months[nm], ny),
             "{today_long}": "%s %d %s" % (days[t.tm_wday], t.tm_mday, months[t.tm_mon - 1])}
    out = []
    for w in words:
        for k, v in table.items():
            w = w.replace(k, v)
        out.append(w)
    return out


TZ_NOT_NOW = (1116, 764)  # "Not now" of the first-run card at the bottom right of the 1280x800 screen


def tz_prompt_present(text):
    """The first-run card 'Set the time zone from the network?' is on the screen (it covers the bottom right corner, where SAMPLE's Deny and Full buttons are)."""
    return "set the time zone from the network" in norm(text)


def open_keys(cur_group, tile):
    """The key walk that opens TILE from Home when the launcher shows group number cur_group (Home remembers the group): Tab to the group, Home (first tile), Right to the tile, Enter.
    Returns (keys, group number the launcher is on afterwards)."""
    for gi, (_, tiles) in enumerate(HOME_GROUPS):
        if tile in tiles:
            tabs = (gi - cur_group) % len(HOME_GROUPS)
            return " ".join(["tab"] * tabs + ["home"] + ["right"] * tiles.index(tile) + ["ret"]), gi
    raise KeyError(tile)


def detect_group(text):
    """Which Home group the launcher shows, from the tile labels in the OCR text of the Home screen (None when none of the marker tiles is read)."""
    n = " " + norm(text) + " "
    for gi, marker in enumerate(["chat", "mcp", "cameras", "usage", "users"]):
        if " " + marker + " " in n:
            return gi
    return None


def parse_keys(spec):
    """A key walk is one string: space separated tokens; 'k:NAME' (or a bare name from the key table below) is one key, 't:text' types text (underscore is a space), 'w:SECONDS' waits, 'c:X,Y' clicks the screen point.
    Returns a list of (kind, value)."""
    out = []
    for tok in spec.split():
        if tok.startswith("t:"):
            out.append(("type", tok[2:].replace("_", " ")))
        elif tok.startswith("w:"):
            out.append(("wait", float(tok[2:])))
        elif tok.startswith("c:"):
            x, y = tok[2:].split(",")
            out.append(("click", (int(x), int(y))))
        else:
            name = tok[2:] if tok.startswith("k:") else tok
            out.append(("key", key_for(name) if len(name) == 1 else name))
    return out


class Guest:
    def __init__(self, wdir, out):
        self.w, self.out = wdir, out
        self.m = socket.socket(socket.AF_UNIX)
        self.m.connect(os.path.join(wdir, "mon.sock"))
        self.m.settimeout(3)
        self.cmd("")

    def cmd(self, c, pause=0.3):
        self.m.sendall((c + "\n").encode())
        time.sleep(pause)
        try:
            return self.m.recv(65536).decode("latin1")
        except OSError:
            return ""

    def key(self, k, pause=0.35):
        self.cmd("sendkey " + k, pause)

    def type(self, text):
        for ch in text:
            self.key(key_for(ch), 0.12)

    def walk(self, spec):
        for kind, v in parse_keys(spec):
            if kind == "key":
                self.key(v)
            elif kind == "type":
                self.type(v)
            elif kind == "click":
                self.click(*v)
            else:
                time.sleep(v)

    def click(self, x, y):
        self.cmd("mouse_move -3000 -3000")
        self.cmd("mouse_move %d %d" % (x, y))
        time.sleep(0.3)
        self.cmd("mouse_button 1", 0.15)
        self.cmd("mouse_button 0", 0.3)

    def shot(self, name):
        ppm = os.path.join(self.out, name + ".ppm")
        png = os.path.join(self.out, name + ".png")
        self.cmd("screendump " + ppm, 1.0)
        subprocess.run("pnmtopng %s > %s" % (ppm, png), shell=True, check=True, stderr=subprocess.DEVNULL)
        os.remove(ppm)
        r = subprocess.run(["tesseract", png, "-", "--psm", "11"], capture_output=True, text=True)
        big = png[:-4] + "-x2.pgm"
        subprocess.run("pngtopnm %s | ppmtopgm | pnmscale 2 > %s" % (png, big), shell=True, check=True, stderr=subprocess.DEVNULL)
        r2 = subprocess.run(["tesseract", big, "-", "--psm", "11"], capture_output=True, text=True)
        subprocess.run("pnminvert %s | pnmnorm > %s" % (big, big + ".inv"), shell=True, check=True, stderr=subprocess.DEVNULL)
        r3 = subprocess.run(["tesseract", big + ".inv", "-", "--psm", "11"], capture_output=True, text=True)
        os.remove(big)
        os.remove(big + ".inv")
        return png, r.stdout + "\n" + r2.stdout + "\n" + r3.stdout


def boot(image, wdir, port):
    """Boots a private copy of the image (the caller passes the copy). Returns when the monitor socket is there."""
    shutil.rmtree(wdir, ignore_errors=True)
    os.makedirs(wdir)
    shutil.copy("/usr/share/OVMF/OVMF_VARS_4M.fd", wdir + "/vars.fd")
    args = ["qemu-system-x86_64", "-accel", "kvm", "-m", "3072", "-smp", "2", "-display", "none", "-vga", "std", "-no-reboot", "-pidfile", wdir + "/pid",
            "-drive", "if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd", "-drive", "if=pflash,format=raw,file=%s/vars.fd" % wdir,
            "-device", "qemu-xhci,id=x", "-drive", "if=none,id=d0,file=%s,format=raw" % image, "-device", "usb-storage,drive=d0,id=stick,bus=x.0,bootindex=0",
            "-netdev", "user,id=n0,hostfwd=tcp:127.0.0.1:%d-:8443,hostfwd=tcp:127.0.0.1:%d-:7979" % (port, port - 1464),
            "-device", "virtio-net-pci,netdev=n0", "-device", "usb-kbd,bus=x.0", "-device", "usb-mouse,bus=x.0",
            "-serial", "file:%s/serial.log" % wdir, "-monitor", "unix:%s/mon.sock,server,nowait" % wdir, "-daemonize"]
    subprocess.run(args, check=True)
    for _ in range(100):
        if os.path.exists(wdir + "/mon.sock"):
            return
        time.sleep(0.1)
    raise RuntimeError("no monitor socket")


def stop(wdir):
    try:
        os.kill(int(open(wdir + "/pid").read()), 15)
    except (OSError, ValueError):
        pass


def to_home(g, user, password, steps):
    """Waits for the first screen, makes the account or signs in, ends on Home. Returns True when Home was reached."""
    kind = "other"
    for _ in range(40):
        _, text = g.shot("boot-wait")
        kind = screen_kind(text)
        if kind != "other":
            break
        time.sleep(5)
    steps.append("start screen: " + kind)
    if kind == "welcome":
        g.type(user); g.key("tab"); g.type(password); g.key("tab"); g.type(password); g.key("ret")
        time.sleep(25)
    elif kind == "signin":
        g.type(password); g.key("ret")
        time.sleep(12)
    for _ in range(6):
        _, text = g.shot("after-account")
        kind = screen_kind(text)
        if kind == "home":
            break
        g.click(875, 20)  # the Home icon of an open app's top bar
        time.sleep(3)
    steps.append("after account: " + kind)
    return kind == "home"


def back_home(g):
    """Leaves whatever is open: F11 (Home), else the Home icon of the top bar, else Esc, then waits for the launcher words. Returns (reached Home, OCR text of the Home screen)."""
    for i in range(4):
        if i % 2 == 0:
            g.key("f11")
        else:
            g.click(875, 20)
        time.sleep(2.5)
        _, text = g.shot("back-home")
        if screen_kind(text) == "home":
            return True, text
        if i >= 1:
            g.key("esc")
            time.sleep(1)
    return False, ""


def run_scenario(g, sc, outdir, state):
    """A scenario is a tile to open from Home (None: stay on Home) and a list of steps; each step is a key walk, a wait and words to read from the screendump afterwards.
    The scenario passes only when every step's words were read. state['group'] tracks which Home group the launcher is on. Returns the record."""
    steps_rec = []
    rec = {"id": sc["id"], "app": sc["app"], "tile": sc.get("tile"), "rows": sc.get("rows", []), "steps": steps_rec}
    reached, home_text = back_home(g)
    if not reached:
        rec.update(status="FAIL", reason="Home was not reachable before the scenario", png="")
        return rec
    if tz_prompt_present(home_text):
        g.click(*TZ_NOT_NOW)
        time.sleep(2)
    seen = detect_group(home_text)
    if seen is not None:
        state["group"] = seen
    ok_all, why_all, last_png = True, "every step's words were read from the screendump", ""
    walk0 = []
    if sc.get("tile"):
        keys, state["group"] = open_keys(state["group"], sc["tile"])
        walk0.append({"keys": keys, "wait": sc.get("open_wait", 4)})
        for st in sc["steps"]:
            walk0.append(st)
    else:
        walk0 = list(sc["steps"])
    for i, st in enumerate(walk0):
        is_open = bool(sc.get("tile")) and i == 0
        g.walk(st.get("keys", ""))
        time.sleep(st.get("wait", 4 if is_open else 2.0))
        if is_open and not (st.get("all") or st.get("any") or st.get("has")):
            continue
        png, text = g.shot("scn-%s-%d" % (sc["id"], i))
        last_png = png
        ok, found, why = judge_words(text, expand_date_words(st.get("all", ())), expand_date_words(st.get("any", ())), expand_date_words(st.get("none", ())), st.get("has", ()))
        steps_rec.append({"keys": st.get("keys", ""), "expected": list(st.get("all", [])) + list(st.get("any", [])) + list(st.get("has", [])), "found": found, "ok": ok, "png": png, "reason": why, "ocr": norm(text)[:700]})
        if not ok:
            ok_all, why_all = False, "step %d (%s): %s" % (i, st.get("keys", ""), why)
            break
    rec.update(status="PASS" if ok_all else "FAIL", reason=why_all, png=last_png)
    if sc.get("ki"):
        rec["ki"] = sc["ki"]  # a scenario that shows a recorded bug: FAIL is its expected result and does not fail the run
    return rec


def main(argv):
    if len(argv) >= 2 and argv[1] == "list":
        for s in SCENARIOS:
            print(s["id"], "|", s["app"], "|", s.get("tile"), "|", len(s["steps"]), "steps |", ",".join(s.get("rows", [])))
        return 0
    if len(argv) < 5 or argv[1] != "run":
        print(__doc__)
        return 2
    image, wdir, out = argv[2:5]
    opts = argv[5:]
    only = opts[opts.index("--only") + 1].split(",") if "--only" in opts else None
    user = opts[opts.index("--user") + 1] if "--user" in opts else "admin"
    password = opts[opts.index("--password") + 1] if "--password" in opts else "scn-Pass-2026"
    port = int(opts[opts.index("--port") + 1]) if "--port" in opts else 18453
    os.makedirs(out, exist_ok=True)
    attach = "--attach" in opts  # iterate on a guest that is already running (WDIR holds its mon.sock): no boot, no account step, never stopped
    work = os.path.join(out, "run.img")
    if not attach:
        if os.path.exists(work):
            os.remove(work)
        subprocess.run(["cp", "--sparse=always", image, work], check=True)
        subprocess.run(["truncate", "-s", "8G", work], check=True)
        boot(work, wdir, port)
    results, steps = [], []
    try:
        g = Guest(wdir, out)
        if attach:
            steps.append("attached to a running guest")
        elif not to_home(g, user, password, steps):
            print("FAIL: Home was not reached", steps)
            json.dump({"steps": steps, "results": []}, open(os.path.join(out, "results.json"), "w"), indent=1)
            return 1
        state = {"group": 0}
        for sc in SCENARIOS:
            if only and sc["id"] not in only:
                continue
            rec = run_scenario(g, sc, out, state)
            results.append(rec)
            print(rec["status"] + (" (known issue %s)" % rec["ki"] if rec.get("ki") and rec["status"] != "PASS" else ""), rec["id"], rec["app"], "-", rec["reason"], flush=True)
    finally:
        if not attach:
            stop(wdir)
    json.dump({"date": time.strftime("%Y-%m-%d %H:%M:%S"), "image": image, "steps": steps, "results": results}, open(os.path.join(out, "results.json"), "w"), indent=1)
    bad = [r for r in results if r["status"] != "PASS" and not r.get("ki")]
    print("%d scenarios, %d PASS, %d FAIL" % (len(results), len(results) - len(bad), len(bad)))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
