#!/usr/bin/env python3
"""SDK rows run against a REAL core, shell and UI program: a QEMU guest of the gate image (dist/devtest/core/guest_repl.py), lane qsdkB 2026-12-18.

Rows: F-SDK-233 (the media keys of the Radio app), F-SDK-802 and F-SDK-807 (the person's skin text read by the real shell: good, refused, contrast),
F-SDK-9954 (install progress, failure in words and Cancel on the agent's card in Settings, Agents).
Every check is `check_NAME(ctx)` that returns an evidence line or raises AssertionError; a failed check is reported and the next still runs.
The guest needs the network for the Radio and the agent install checks (QEMU user networking is enough); the agent check downloads Anthropic's own build
at the click (as a person would) and cancels it; on a QEMU guest without `-cpu host` the downloaded program does not start and the card says so (that
failure is the second half of the check). The skin checks write one file into the guest's data folder over the root door and take it away at the end.
Run with the snippet at the bottom (dropped as cmd.py in the guest repl): ctx = Ctx(s, P); run_all(ctx).
Rules kept: `dev state` before input, never Esc or q on Home, no swipe in Settings, no vault, key, update or migration card.
"""
import json, re, time

SKIN = "/var/lib/iyakki/themes/admin/skin-admin.css"
GOOD = (":root { --brand: #b79cff; --lit: 1.5; }\ntheme { name: Dusk2; base: dark; accent: var(--brand); }\n"
        "skin { base: futuristic; glow: 1; transitions: on; pair: cyan, magenta; controls: material; state_layer: 8, 12, 14; }\n"
        "button.primary:hover { glow: 0.6; radius: 8; fill: linear(to right, accent+10, accent-10); }\n"
        "card { fill: radial(card+6, card-4); }\n@media (max-width: 480) { card { radius: 4; } }\n")
BAD = "theme { name: Bad; base: dark; accent: #zzz; }\nbutton.primary:hover { glow: 9; }\n"
DIM = "theme { name: Dim; base: dark; text: #202020; muted: #222222; card: #1b1b1b; }\n"


def need(cond, msg):
    if not cond:
        raise AssertionError(msg)


class Ctx:
    def __init__(self, s, P):
        self.s, self.P = s, P

    def dev(self, *a, timeout=60):
        rc, out = self.s.dev(*a, timeout=timeout)
        return rc, out

    def state(self):
        rc, out = self.dev("state")
        need(rc == 0, "dev state: " + out[-200:])
        return out

    def click(self, label, wait=1.0):
        rc, out = self.dev("input", "click", label)
        need(rc == 0, "click %r: %s" % (label, out.strip()[-160:]))
        time.sleep(wait)

    def home(self):
        for _ in range(4):
            st = self.state()
            if st.startswith("app: Home"):
                if "Not now" in st:
                    self.click("Not now")
                return
            self.click("home")

    def open_settings_page(self, page):
        import session_ui as U
        U.open_settings(self.s, page)
        return self.state()

    def put_skin(self, text):
        need(self.s.root("mkdir -p /var/lib/iyakki/themes/admin")[0] == 0, "mkdir")
        cmd = "printf '%b' '" + text.replace("\\", "\\\\").replace("\n", "\\n").replace("'", "") + "' > " + SKIN + "; chmod 600 " + SKIN
        need(self.s.root(cmd)[0] == 0, "write the skin file")

    def skin_line(self):
        st = self.open_settings_page("Appearance")
        i = st.find("Skin file")
        need(i >= 0, "Settings, Appearance shows no Skin file line")
        return " | ".join(re.sub(r"^\s*\d+,\d+\s+", "", l) for l in st[i:].splitlines()[:5] if "buttons" not in l)


def media_status(st):
    m = re.findall(r"^\s*376,(?:82|99|127)\s+(.*)$", st, re.M)
    return m


def check_radio_media_keys_on_the_real_player(ctx):
    """F-SDK-233: Enter plays a station through the real player; MediaNext changes the station, MediaPlayPause pauses and resumes."""
    ctx.home(); ctx.click("group Media"); ctx.click("RADIO", 3)
    st = ctx.state(); need(st.startswith("app: Radio"), "Radio did not open: " + st[:80])
    ctx.dev("input", "key", "Enter"); time.sleep(6)
    a = media_status(ctx.state()); need(a and "ON AIR" in a[0], "no station on air after Enter: %s" % a)
    ctx.dev("input", "key", "MediaNext"); time.sleep(5)
    b = media_status(ctx.state()); need(b and "ON AIR" in b[0] and b[1] != a[1], "MediaNext did not change the station: %s -> %s" % (a, b))
    ctx.dev("input", "key", "MediaPlayPause"); time.sleep(4)
    c = media_status(ctx.state()); need("PAUSED" in c[0], "MediaPlayPause did not pause: %s" % c)
    ctx.dev("input", "key", "MediaPlayPause"); time.sleep(4)
    d = media_status(ctx.state()); need("ON AIR" in d[0], "MediaPlayPause did not resume: %s" % d)
    ctx.home()
    return "Radio: %r on air, MediaNext -> %r, MediaPlayPause paused then on air again" % (a[1], b[1])


def check_skin_text_is_read_by_the_real_shell(ctx):
    """F-SDK-807 and F-SDK-802: a good text (variables, across and radial fills, media block, controls, state layer, theme accent) is `in use`;
    a text with two mistakes is refused with line and column; a text whose theme falls below 4.5 to 1 is refused with the ratio; no file says so."""
    try:
        ctx.put_skin(GOOD); good = ctx.skin_line(); need("in use" in good, "good text not in use: " + good)
        ctx.put_skin(BAD); bad = ctx.skin_line(); need("cannot be used" in bad and "line 2, column" in bad and "line 1, column 1" in bad, "bad text: " + bad)
        ctx.put_skin(DIM); dim = ctx.skin_line(); need("1.1:1" in dim and "4.5:1" in dim, "dim theme: " + dim)
        ctx.s.root("rm -f " + SKIN)
        none = ctx.skin_line(); need("no skin file" in none, "after removal: " + none)
    finally:
        ctx.s.root("rm -f " + SKIN)
    ctx.home()
    return "good: %s || bad: %s || dim: %s || none: %s" % (good[:90], bad[:200], dim[:200], none[:80])


def check_agent_install_progress_failure_and_cancel(ctx):
    """F-SDK-9954: Settings, Agents: Install asks, then the card shows `Installing` with a percent bar and Cancel; Cancel puts the card back to Not installed;
    a second run ends in `Problem` with the failure in words and Try again (a guest without host CPU passthrough cannot start the program)."""
    st = ctx.open_settings_page("Agents")
    need("Install Claude Code" in st or "Install" in st, "no Install button on the Agents page")
    ctx.click("Install Claude Code", 1.5); ctx.click("Install", 4)
    st = ctx.state(); need(re.search(r"\d+ %", st) and "Installing" in st, "no progress on the card: " + st[:300])
    pct = re.search(r"(\d+) %", st).group(1)
    ctx.dev("input", "tap", "433", "215"); time.sleep(4)
    st = ctx.state(); need("Not installed" in st and "Installing" not in st.split("buttons")[0].replace("Installing claude-code", ""), "Cancel did not put the card back: " + st[:300])
    ctx.click("Install Claude Code", 1.5); ctx.click("Install", 4)
    t0 = time.time(); st = ""
    while time.time() - t0 < 420:
        st = ctx.state()
        if "Problem" in st or "Installed" in st:
            break
        time.sleep(8)
    need("Problem" in st, "the install neither failed in words nor finished in 7 minutes (the first run only shows the cancel path)")
    ctx.click("Details Claude Code", 2); st = ctx.state()
    need("Install failed" in st and "Try again" in st, "no failure sentence or Try again: " + st[:300])
    ctx.home()
    return "progress seen at %s %%, Cancel back to Not installed, then `Install failed: ... does not start` with Try again" % pct


def run_all(ctx):
    res = []
    for name in sorted(k for k in globals() if k.startswith("check_")):
        try:
            ev = globals()[name](ctx); res.append((name, "PASS", ev)); ctx.P("PASS", name, ev)
        except BaseException as e:  # noqa: BLE001
            res.append((name, "FAIL", str(e))); ctx.P("FAIL", name, str(e))
    return res


if __name__ == "__main__":
    print(__doc__)
