#!/usr/bin/env python3
"""The QEMU session check of F-SDK-2902 against the LEAN image (written 2026-12-04): drives the guest's screen through the QEMU monitor socket only (sendkey, mouse, screendump),
with no root door and no developer mode. Steps: make the first administrator account by keys (when the welcome card is up) or sign in (when the sign-in card is up), go Home, press Tab
until the tile PDF is on the screen, open it, screendump, and judge the picture by OCR (tesseract): the SDK app's own words must be on it.

    lean_screen_proof.py WDIR USER PASSWORD OUTDIR

WDIR is the folder holding mon.sock (the QEMU monitor). Writes OUTDIR/screen-*.png and OUTDIR/screen-proof.json; exit 0 only when the PDF viewer's words were read from the screendump.
NOT covered: an assistant calling an app tool (needs a scripted model, F-SDK-2902's other half) and a real hardware screen."""
import json
import os
import socket
import subprocess
import sys
import time

KEYS = {" ": "spc", "-": "minus", ".": "dot", "_": "shift-minus", "@": "shift-2"}


def key_for(ch):
    return KEYS.get(ch, ("shift-" + ch.lower()) if ch.isupper() else ch)


def judge_pdf_screen(text):
    """The PDF viewer (an SDK app on the screen program) is on screen when its own heading and one of its own sentences are in the OCR text. Returns (ok, reason)."""
    low = " ".join(text.lower().split())
    if "pdf viewer" not in low:
        return False, "the heading 'PDF viewer' is not on the screen"
    if "no pdf files in downloads yet" not in low and "open a pdf from the list" not in low:
        return False, "none of the viewer's own sentences is on the screen"
    return True, "the heading 'PDF viewer' and the viewer's own sentence were read from the screendump"


def screen_kind(text):
    """What the OCR text of a screendump shows: welcome (first account card), signin, home (tiles) or other."""
    low = " ".join(text.lower().split())
    if "create the administrator account" in low:
        return "welcome"
    if "an os for agents" in low or "click a field or press tab" in low:
        return "signin"
    if "talk to the" in low and "ask your files" in low:
        return "home"
    return "other"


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

    def key(self, k, pause=0.25):
        self.cmd("sendkey " + k, pause)

    def type(self, text):
        for ch in text:
            self.key(key_for(ch), 0.12)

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
        return png, r.stdout


def main(argv):
    if len(argv) != 5:
        print(__doc__)
        return 2
    wdir, user, password, out = argv[1:]
    os.makedirs(out, exist_ok=True)
    g = Guest(wdir, out)
    steps = []
    png, text = g.shot("screen-0-start")
    kind = screen_kind(text)
    steps.append("start screen: " + kind)
    if kind == "welcome":
        g.type(user); g.key("tab"); g.type(password); g.key("tab"); g.type(password); g.key("ret")
        time.sleep(20)
    elif kind == "signin":
        g.type(password); g.key("ret")
        time.sleep(12)
    png, text = g.shot("screen-1-after-account")
    kind = screen_kind(text)
    steps.append("after account step: " + kind)
    if kind != "home":
        g.click(875, 20)  # the Home icon of an open app's top bar
        time.sleep(3)
        png, text = g.shot("screen-1b-home")
        kind = screen_kind(text)
        steps.append("after the Home icon: " + kind)
    ok, why = False, "the home screen was not reached (%s)" % kind
    if kind == "home":
        for i in range(8):
            g.key("tab", 0.6)
            time.sleep(1.2)
            png, text = g.shot("screen-2-tabs")
            if " pdf " in (" " + " ".join(text.lower().split()) + " ") and "read, search, copy" in text.lower():
                steps.append("tile PDF found after %d Tab presses" % (i + 1))
                break
        else:
            steps.append("tile PDF not found in 8 Tab presses")
        g.key("right"); g.key("right")
        png, text = g.shot("screen-3-tile-selected")
        g.key("ret")
        time.sleep(6)
        png, text = g.shot("screen-4-pdf-app")
        ok, why = judge_pdf_screen(text)
    res = {"date": time.strftime("%Y-%m-%d %H:%M:%S"), "ok": ok, "why": why, "steps": steps, "screendump": png, "ocr": text[:600]}
    json.dump(res, open(os.path.join(out, "screen-proof.json"), "w"), indent=1)
    print(("PASS " if ok else "FAIL ") + why)
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv))
