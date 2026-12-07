#!/usr/bin/env python3
"""machines-run: the run kit of the real two-machine test of the Machines switcher (F-FLEET-23).

It walks the checklist of docs/development/MULTI-MACHINE-SWITCH-PLAN.md (section 6, steps 1 to 8; how to run it: section 7) between two PAIRED
developer devices: the master (the computer with the screen the person sits at) and the host (the computer that is shown).

What the kit does itself (only with --go, and only things that are safe and read the screen): `dev info`, `dev state`, `dev screenshot` of both
computers, opening the SAMPLE app and its Machines tab, waiting for the screen to say what a step expects, timing, the report.
What the kit NEVER does: press an owner-only card or switch (Allow, Deny, Show ..., Share this screen, Stop sharing ...), type a password or any
text into the shown computer, sign in, unpair, restart. Those are the PERSON's steps: the kit prints them and waits. (The device refuses a key
or tap from a paired computer on a hard-ask card anyway; the kit does not even try.)

Without --go nothing is sent to any device: the checklist is printed with what the kit would do and what the person must do.

Standard library only (and devui.py beside this file). The pure parts are tested by dist/devtest/tests/test_machines_run.py.
"""
import argparse
import json
import os
import re
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import devui  # noqa: E402

DEFAULT_MASTER = "macmini-disk"
DEFAULT_HOST = "lenovo-ssd"

# Buttons only the person presses. The kit refuses to click anything that matches, whatever asks it to.
OWNER_ONLY = re.compile(r"^(allow|deny|approve|refuse|yes|no|ok|show\b.*|share this screen|stop sharing this screen|sign in|unlock|pair|leave|remove.*)$", re.I)
# What the kit may click by itself: getting to the page, reading the list again.
KIT_MAY_CLICK = ("Machines", "Try again")


def click_refusal(label):
    """None when the kit may press `label` by itself, else the reason it does not."""
    l = label.strip()
    if OWNER_ONLY.match(l):
        return "%r is the person's own press (an approval, a switch or a card): the kit never presses it" % label
    if l not in KIT_MAY_CLICK:
        return "%r is not one of the buttons the kit presses (%s)" % (label, ", ".join(KIT_MAY_CLICK))
    return devui.tap_refusal(l, None)


def has_button(st, label):
    return st is not None and st.button(label) is not None


def find_button(st, pattern):
    """The first button whose label matches the regex, or None."""
    if st is None:
        return None
    for b in st.buttons:
        if re.search(pattern, b.label, re.I):
            return b
    return None


def saw(st, pattern):
    """A button label or a line of the screen matches."""
    return st is not None and (find_button(st, pattern) is not None or st.has_text(pattern))


def scan_for(canary, texts):
    """Where the canary string appears: the names of the texts (logs) that hold it. An empty list is the pass."""
    if not canary or len(canary) < 6:
        raise ValueError("the canary must be at least 6 characters, and never a password")
    return [name for name, body in texts if canary in body]


def image_number(info_text):
    """The version line of `dev info` (what goes into the F-FLEET-19..22 notes), or '' when there is none."""
    for line in info_text.splitlines():
        if re.search(r"\b(version|image|build)\b", line, re.I):
            return line.strip()
    return ""


# The checklist: (number, title, what the kit does, what the person does, what the kit then looks for).
STEPS = [
    (1, "Pair group, the host role, the list",
     "reads `dev info` and the screen of both computers; opens SAMPLE and its Machines tab on both; screenshots",
     ["Both computers are in one pair group (Settings, Fleet (experimental): create on one, join with the code on the other, approve). Skip when they already are.",
      "On the HOST: in SAMPLE, Machines, press `Share this screen` (your own press is the yes; it is the chat tool `machine_host on`). Each master still needs your Allow once."],
     "the master lists the host with a `Show <host>` button; the host shows `Stop sharing this screen`"),
    (2, "Show the host: the card on the master, the approval on the host, the first picture",
     "waits for the host's card, times the first picture, screenshots both",
     ["On the MASTER: press `Show <host>` and then `Allow` on the card.",
      "On the HOST: a card names the master and its fingerprint. Compare the fingerprint with Settings, Fleet on the master, then press `Allow` AT THE HOST.",
      "On the MASTER: if the picture has not come by itself, press `Show <host>` and `Allow` once more."],
     "the master draws the region `Screen of <host>` (the host's own screen; its sign-in screen when nobody is signed in there)"),
    (3, "Type the host's password on the master's keyboard",
     "screenshots both; later (step 4) scans the logs of both for the test string",
     ["On the MASTER (the host's sign-in screen is shown): type the host account's name, Tab, its password, Enter. The kit never types it.",
      "Check by eye: the password box shows dots on both screens; the host signs in; the master then shows the host's desktop."],
     "the host's screen is no longer its sign-in screen (the host's state names an app or Home)"),
    (4, "Type and click in an app on the host; come back with Control + Alt + Home",
     "checks the master is back on its own list; scans `dev logs --system` of both for the test string",
     ["On the MASTER: click into a plain text field of an app on the host (never a password box) and type the test string the kit printed.",
      "Hold Shift, press Control + Alt + Home. The master's own screen must return at once; on the host no key may stay held (type there: no capitals)."],
     "the master shows `Show <host>` again and no `Screen of <host>`; the test string is in no log line of either computer"),
    (5, "The switcher: Control + Alt + S, the small preview",
     "screenshots the master with the list open",
     ["On the MASTER: press `Show <host>`, `Allow`, then Control + Alt + S: the list opens over the view with a small live picture of the host.",
      "Leave the list open for a few seconds, then close it by pressing `Back to this computer`."],
     "the list is on the master's screen while the host is shown (the button `Back to this computer` is there)"),
    (6, "Pull the host's network cable for 10 seconds",
     "watches the master's screen for the words of a lost link, then for the picture's return; times both",
     ["On the MASTER: show the host again (`Show <host>`, `Allow`).",
      "Pull the HOST's network cable (or switch its Wi-Fi off). Within about 6 seconds the master must say in words that the host is not answering and keep the last picture.",
      "While it is pulled: press a key, then Control + Alt + Home, then show the host again. The master must never hang.",
      "Plug the cable back in. The picture must come back by itself (or after `Try again`)."],
     "the master says the host is not answering or could not be reached, then draws `Screen of <host>` again"),
    (7, "Unpair",
     "checks the master's list no longer offers the host",
     ["On the MASTER (Settings, Fleet): remove the host from the group, or on the HOST leave the group. Answer the card yourself."],
     "the master has no `Show <host>` button and no `Screen of <host>`"),
    (8, "Record",
     "writes report.md and results.json with the machine names, the image lines of `dev info` and the times it measured",
     ["Copy the lines the kit prints into the notes of F-FLEET-19 to F-FLEET-23 in FEATURES.md. Only a run where every step passed lets F-FLEET-23 take Test 100."],
     ""),
]


def plan_text(master, host):
    out = ["Machines switcher, real run: master = %s, host = %s" % (master, host), ""]
    for n, title, kit, person, expect in STEPS:
        out.append("Step %d. %s" % (n, title))
        out.append("  the kit: " + kit)
        for p in person:
            out.append("  YOU:     " + p.replace("<host>", host))
        if expect:
            out.append("  then:    " + expect.replace("<host>", host))
        out.append("")
    out.append("The kit never presses: Allow, Deny, Show ..., Share this screen, Stop sharing this screen; it never types into the shown computer.")
    return "\n".join(out)


class Run:
    def __init__(self, master, host, out_dir, client=None, wait=180, ask=input):
        self.m = devui.Device(master, run_dir=out_dir, client=client)
        self.h = devui.Device(host, run_dir=out_dir, client=client)
        self.host_name = host
        # the host's name as the master's list shows it (read in step 1; the device name until then)
        self.label = host
        self.info = {}
        self.out = out_dir
        self.wait = wait
        self.ask = ask
        self.results = []
        self.times = {}
        self.canary = "zq7-machines-%d" % (int(time.time()) % 100000)
        self.notes = []
        os.makedirs(out_dir, exist_ok=True)
        for d, who in ((self.m, "master"), (self.h, "host")):
            d.scenario_dir = os.path.join(out_dir, who)

    # -- small helpers
    def say(self, text):
        print(text, flush=True)

    def person(self, n, lines):
        self.say("")
        self.say("=" * 78)
        self.say("STEP %d: YOUR PART (the kit waits; it presses none of this)" % n)
        for l in lines:
            self.say("  * " + l.replace("<host>", self.label))
        self.say("=" * 78)

    def record(self, n, name, ok, detail=""):
        self.results.append({"step": n, "check": name, "ok": bool(ok) if ok is not None else None, "detail": detail})
        self.say("  [%s] step %d: %s%s" % ("PASS" if ok else ("----" if ok is None else "FAIL"), n, name, (" (" + detail + ")") if detail else ""))

    def shot(self, dev, label):
        try:
            return dev.screenshot(label).path
        except devui.DevError as e:
            self.notes.append("screenshot %s of %s failed: %s" % (label, dev.name, e))
            return None

    def until(self, dev, what, cond, timeout=None):
        """Poll the screen state of `dev` until `cond(state)`; returns (state, seconds) or (None, seconds) after the time."""
        t0 = time.time()
        end = t0 + (timeout or self.wait)
        while True:
            st = dev.try_state()
            if st is not None and cond(st):
                return st, time.time() - t0
            if time.time() >= end:
                self.say("  ... gave up waiting for: %s (%d s)" % (what, int(time.time() - t0)))
                return None, time.time() - t0
            time.sleep(0.7)

    def kit_click(self, dev, label):
        why = click_refusal(label)
        if why:
            raise devui.Refused(why)
        dev.click(label)

    def open_machines(self, dev):
        """SAMPLE, tab Machines. Anything that does not work is said and left to the person: never guessed."""
        try:
            dev.run(["run", "sample"], retries=0)
            st, _ = self.until(dev, "the SAMPLE app on %s" % dev.name, lambda s: "sample" in s.app.lower(), timeout=20)
            if st is None:
                raise devui.DevError("SAMPLE did not come to the front")
            if not saw(st, r"^(Try again|Share this screen|Stop sharing this screen)$"):
                self.kit_click(dev, "Machines")
            return True
        except (devui.DevError, devui.Refused) as e:
            self.say("  the kit could not open SAMPLE, Machines on %s (%s): open it by hand, then press Enter here" % (dev.name, e))
            self.ask("")
            return False

    # -- the steps
    def step1(self):
        info = {}
        for d in (self.m, self.h):
            try:
                info[d.name] = d.info()
            except devui.DevError as e:
                self.record(1, "%s answers `dev info`" % d.name, False, str(e))
                return False
            self.record(1, "%s answers `dev info`" % d.name, True, image_number(info[d.name]))
            st = d.try_state()
            self.record(1, "%s shows a screen the kit can read" % d.name, st is not None, st.app if st else "no state: is the screen locked, or developer mode off?")
            self.shot(d, "start")
        self.info = info
        self.person(1, STEPS[0][3])
        self.ask("Press Enter when both are done (or already true) ")
        self.open_machines(self.m)
        self.open_machines(self.h)
        st, _ = self.until(self.h, "the host shares its screen", lambda s: has_button(s, "Stop sharing this screen"), timeout=60)
        self.record(1, "the host has taken the role (its page offers `Stop sharing this screen`)", st is not None)
        st, _ = self.until(self.m, "the master lists the host as up", lambda s: find_button(s, r"^Show ") is not None, timeout=60)
        b = find_button(st, r"^Show ") if st else None
        self.label = b.label[len("Show "):] if b else self.host_name
        self.record(1, "the master offers to show the host", b is not None, b.label if b else "no `Show ...` button: is the host up and in the group?")
        self.shot(self.m, "list")
        self.shot(self.h, "host-page")
        return b is not None

    def viewing(self, st):
        return find_button(st, r"^Screen of ") is not None

    def step2(self):
        self.person(2, STEPS[1][3])
        t0 = time.time()
        st, _ = self.until(self.h, "the card on the host", lambda s: has_button(s, "Allow") and has_button(s, "Deny") or self.viewing(self.m.try_state()), timeout=self.wait)
        self.record(2, "the host shows a card (or the view was approved before)", st is not None)
        self.shot(self.h, "host-card")
        st, secs = self.until(self.m, "the first picture on the master", self.viewing)
        self.times["first_picture_after_step_start_s"] = round(time.time() - t0, 1)
        self.record(2, "the master draws the host's screen", st is not None, "%.0f s after the step began (your presses included)" % (time.time() - t0))
        self.shot(self.m, "master-shows-host")
        self.shot(self.h, "host-while-shown")
        hst = self.h.try_state()
        self.record(2, "the host's own page says who sees it (look at its screenshot)", None, hst.app if hst else "")
        return st is not None

    def step3(self):
        self.person(3, STEPS[2][3])
        self.ask("Press Enter after the host signed in (or was signed in already) ")
        hst = self.h.try_state()
        signed_in = hst is not None and not devui.SIGNED_OUT_APPS.search(hst.app)
        self.record(3, "the host is signed in", signed_in, hst.app if hst else "no state")
        self.shot(self.m, "after-sign-in-master")
        self.shot(self.h, "after-sign-in-host")
        return True

    def logs(self, dev):
        try:
            return dev.run(["logs", "--system"], timeout=60)
        except devui.DevError as e:
            self.notes.append("`dev logs --system` of %s failed: %s" % (dev.name, e))
            return None

    def step4(self):
        self.say("")
        self.say("The test string for this run (NOT a password; type it into a plain text field on the host): %s" % self.canary)
        self.person(4, STEPS[3][3])
        t0 = time.time()
        st, _ = self.until(self.m, "the master's own list after Control + Alt + Home", lambda s: not self.viewing(s) and find_button(s, r"^Show ") is not None)
        self.record(4, "Control + Alt + Home brought the master's own screen back", st is not None)
        texts = []
        for d in (self.m, self.h):
            body = self.logs(d)
            if body is not None:
                texts.append((d.name, body))
        if len(texts) == 2:
            hits = scan_for(self.canary, texts)
            self.record(4, "the test string is in no system log line of either computer", not hits, ("found in " + ", ".join(hits)) if hits else "")
        else:
            self.record(4, "the test string is in no system log line of either computer", None, "a log could not be read: not checked")
        self.times["back_wait_s"] = round(time.time() - t0, 1)
        self.shot(self.m, "back-on-master")
        return st is not None

    def step5(self):
        self.person(5, STEPS[4][3])
        st, _ = self.until(self.m, "the list over the shown host", lambda s: has_button(s, "Back to this computer"))
        self.record(5, "the switcher is open while the host is shown", st is not None)
        self.shot(self.m, "switcher")
        self.ask("Press Enter after you closed the list with `Back to this computer` ")
        return st is not None

    def step6(self):
        self.person(6, STEPS[5][3][:2])
        lost = r"not answering|could not be reached|did not take the input|ended on that computer"
        t0 = time.time()
        st, secs = self.until(self.m, "the master saying the host is not answering", lambda s: s.has_text(lost) or (not self.viewing(s) and saw(s, lost)), timeout=self.wait)
        self.times["lost_said_after_s"] = round(secs, 1)
        self.record(6, "the master says in words that the host is not answering", st is not None, "%.0f s after the kit began to watch" % secs)
        self.shot(self.m, "link-lost")
        ok_state = self.m.try_state() is not None
        self.record(6, "the master's own screen still answers while the link is dead", ok_state)
        self.person(6, STEPS[5][3][2:])
        st, secs = self.until(self.m, "the picture coming back", self.viewing, timeout=self.wait)
        self.times["picture_back_after_s"] = round(secs, 1)
        self.record(6, "the host's picture is back", st is not None, "%.0f s" % secs)
        self.shot(self.m, "link-back")
        return st is not None

    def step7(self):
        self.person(7, STEPS[6][3])
        st, _ = self.until(self.m, "the master's list without the host", lambda s: find_button(s, r"^Show ") is None and not self.viewing(s))
        self.record(7, "the master no longer offers or shows the host", st is not None)
        self.shot(self.m, "unpaired")
        return st is not None

    def step8(self):
        passed = [r for r in self.results if r["ok"] is True]
        failed = [r for r in self.results if r["ok"] is False]
        open_ = [r for r in self.results if r["ok"] is None]
        lines = ["# Machines switcher: real run", "", "master `%s`, host `%s`, %s" % (self.m.name, self.h.name, time.strftime("%Y-%m-%d %H:%M")), ""]
        for name, text in self.info.items():
            lines.append("* %s: %s" % (name, image_number(text) or "(no version line in `dev info`)"))
        lines += ["", "Times the kit measured (seconds, your presses included): " + json.dumps(self.times), ""]
        for r in self.results:
            lines.append("* step %d: %s: %s%s" % (r["step"], r["check"], {True: "PASS", False: "FAIL", None: "LOOK"}[r["ok"]], (" (" + r["detail"] + ")") if r["detail"] else ""))
        lines += ["", "Notes: " + ("; ".join(self.notes) if self.notes else "none"), "",
                  "%d passed, %d failed, %d for a person to look at. F-FLEET-23 may take Test 100 only when every step passed AND a person saw each `YOU` part work." % (len(passed), len(failed), len(open_))]
        with open(os.path.join(self.out, "report.md"), "w") as f:
            f.write("\n".join(lines) + "\n")
        with open(os.path.join(self.out, "results.json"), "w") as f:
            json.dump({"master": self.m.name, "host": self.h.name, "times": self.times, "results": self.results, "notes": self.notes}, f, indent=1)
        self.say("")
        self.say("\n".join(lines))
        self.say("")
        self.say("Report: %s" % os.path.join(self.out, "report.md"))
        return not failed


def parse_steps(text):
    """`1-8`, `2,3`, `4` -> a sorted list of step numbers within 1 to 8."""
    out = set()
    for part in text.split(","):
        part = part.strip()
        if not part:
            continue
        if "-" in part:
            a, b = part.split("-", 1)
            out.update(range(int(a), int(b) + 1))
        else:
            out.add(int(part))
    bad = [n for n in out if n < 1 or n > len(STEPS)]
    if bad:
        raise ValueError("there are steps 1 to %d, not %s" % (len(STEPS), bad))
    return sorted(out)


def main(argv=None):
    ap = argparse.ArgumentParser(description="The real two-machine run of the Machines switcher (F-FLEET-23): the kit does the safe parts and tells you yours.")
    ap.add_argument("--master", default=DEFAULT_MASTER, help="the paired device name of the master (default %s)" % DEFAULT_MASTER)
    ap.add_argument("--host", default=DEFAULT_HOST, help="the paired device name of the host (default %s)" % DEFAULT_HOST)
    ap.add_argument("--out", default=os.path.expanduser("~/iyakki-work/machines-run/%s" % time.strftime("%Y%m%d-%H%M")), help="where screenshots and the report go (outside the repository)")
    ap.add_argument("--steps", default="1-8", help="which steps, like 1-8 or 2,6 (step 1 is always run first: it finds the host's name on the master)")
    ap.add_argument("--client", default=None, help="the iyakki client (default: $IYAKKI_CLIENT or target/release/iyakki)")
    ap.add_argument("--wait", type=int, default=180, help="seconds the kit waits for each thing you do")
    ap.add_argument("--go", action="store_true", help="really talk to the two devices; without it the checklist is only printed")
    a = ap.parse_args(argv)
    try:
        steps = parse_steps(a.steps)
    except ValueError as e:
        print("machines-run: %s" % e, file=sys.stderr)
        return 2
    if a.master == a.host:
        print("machines-run: the master and the host are two different computers", file=sys.stderr)
        return 2
    print(plan_text(a.master, a.host))
    if not a.go:
        print("\nNothing was sent to any device. Run again with --go when the owner said so and both computers run the same build.")
        return 0
    run = Run(a.master, a.host, a.out, client=a.client, wait=a.wait)
    ok = run.step1()
    if not ok:
        run.say("\nStep 1 did not pass: the later steps need it. Fix what the lines above say and run again.")
        run.step8()
        return 1
    for n in steps:
        if n in (1, 8):
            continue
        try:
            getattr(run, "step%d" % n)()
        except (devui.DevError, devui.Refused) as e:
            run.record(n, "the step could be run", False, str(e))
    return 0 if run.step8() else 1


if __name__ == "__main__":
    sys.exit(main())
