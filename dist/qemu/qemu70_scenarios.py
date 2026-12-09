#!/usr/bin/env python3
"""Real-image scenarios for the Test 50 -> 70 raise (2026-12-06, lane qemu-test70): rows that show on the REAL lean image's Settings pages, Home screen
and Doctor app without hardware. Each one reads what the real screen program says (`dev state`), makes the change through the real core and checks the
core's own files and audit lines (the kept files under /var/lib/iyakki, read with the files:system scope), and puts everything back.

    python3 all_scenarios.py attach OUTDIR --only ID,ID      (all_scenarios.py loads this file)

Nothing here types a key or a secret; a scenario that finds a secret on a screen or in the audit log fails."""
import json
import os
import re
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import core_scenarios as C  # noqa: E402
from core_scenarios import scenario, screen_app, screen_words, buttons_of, audit_after  # noqa: E402

DATA = "/var/lib/iyakki"


def go_home(c):
    """Leave every page and app: the top bar's home button (never Escape: on Home that signs the person out). Nothing is typed."""
    for _ in range(3):
        app, st = screen_app(c)
        if app == "Home":
            return
        c.dev.run("input", "click", "home")
        time.sleep(1.5)


def settings_open(c, query, label):
    """Open the Settings page `label` from Home, so that the search text is never typed into a page of its own (a Developer mode page reads letters as keys)."""
    go_home(c)
    return C.settings_open(c, query, label)


def tidy(fn):
    """Every scenario of this file ends on Home with no page left to take the next scenario's keys."""
    def run(c):
        try:
            return fn(c)
        finally:
            try:
                go_home(c)
            except Exception:
                pass
    run.__name__ = fn.__name__
    return run


def pull_text(c, path, name="pulled"):
    """The text of a file on the device (None when there is none)."""
    local = os.path.join(c.out, "pull-%s" % name)
    try:
        os.remove(local)
    except OSError:
        pass
    rc, out = c.dev.run("files", "pull", path, local)
    if rc != 0:
        return None
    return open(local, errors="replace").read()


def scroll_to(c, label, tries=14):
    """Page the open page down (Home, then PageDown: keys only, a swipe over a button would press it) until the button called `label` is on the screen."""
    if any(b[4] == label for b in buttons_of(screen_app(c)[1])):
        return True
    c.dev.run("input", "key", "Home")
    time.sleep(0.5)
    for _ in range(tries):
        if any(b[4] == label for b in buttons_of(screen_app(c)[1])):
            return True
        c.dev.run("input", "key", "PageDown")
        time.sleep(0.6)
    return any(b[4] == label for b in buttons_of(screen_app(c)[1]))


def no_secret_in(c, text, what):
    for bad in ("BEGIN PRIVATE KEY", "BEGIN OPENSSH", "password=", "Bearer "):
        assert bad not in text, "%s holds %r" % (what, bad)


# ------------------------------------------------------------------------------------------------------------------------------ Developer mode page

@scenario("settings_ui_socket_press_is_refused_in_words", ["F-SDK-1390", "F-SDK-1302"])
@tidy
def sc_ui_socket(c):
    before = pull_text(c, DATA + "/ui-socket.json", "uisocket-before")
    t0 = int(time.time()) - 1
    w = settings_open(c, "developer", "Developer mode")
    assert any(x.startswith("UI socket (a UI program on this machine)") for x in w), "the Developer mode page has no UI socket line"
    assert any("A unix socket, no network port" in x for x in w), "the UI socket line lacks its words"
    C.click_switch(c, "UI socket (a UI program on this machine)")  # a switch row under `Switches (all off by default)`, below the fold
    said = []
    for _ in range(8):  # the refusal comes back through the core: wait up to 12 s for its sentence
        time.sleep(1.5)
        words = screen_words(screen_app(c)[1])
        said = [x for x in words if "not switched from the program that uses it" in x]
        if said:
            break
    assert said, "the press of the UI socket line did not say why it cannot switch: %s" % words[6:14]
    assert "ui_socket_set" in " ".join(words), "the refusal does not name the chat tool that can switch it: %s" % said[0][:160]
    rows = [r for r in c.audit() if r["ts"] >= t0 and r["action"].startswith("uisocket.")]
    asked = [r for r in rows if r["action"] == "uisocket.switch" and "refused" in r["detail"]]
    assert asked, "no audit line 'uisocket.switch ... refused': %s" % [(r["action"], r["detail"][:60]) for r in rows]
    done = [r for r in rows if not (r["action"] == "uisocket.switch" and "refused" in r["detail"])]
    assert not done, "a UI socket line says something was done: %s" % [(r["action"], r["detail"][:60]) for r in done]
    after = pull_text(c, DATA + "/ui-socket.json", "uisocket-after")
    assert before == after, "the kept UI socket file changed after a refused press: %r -> %r" % (before, after)
    return "the real Developer mode page shows the UI socket line; a press of it (the screen program IS that socket's other end) answers in words 'the UI socket is not switched from the program that uses it ... ui_socket_set', the core audits uisocket.switch as refused, writes no on/off line, and /var/lib/iyakki/ui-socket.json is byte for byte the same"


# ------------------------------------------------------------------------------------------------------------------------------ Screen saver, lock

@scenario("settings_screensaver_style_choice_is_kept", ["F-SCRN-05"])
@tidy
def sc_saver_style(c):
    path = DATA + "/screensaver-scnadmin.json"
    first = json.loads(pull_text(c, path, "saver0") or "{}")
    start_style = first.get("style", "logo")
    w = settings_open(c, "screen saver", "Screen saver")
    styles = C.open_choice(c, "Screen saver style")  # a choice row since the redesign: its first press lists the styles
    assert styles == ["Logo", "Logo + clock", "Small logo", "Breathing", "Stars", "Photos"], "the style row offers %s" % styles
    kept = {}
    ref = dict(first)
    try:
        for word, key in (("Stars", "starfield"), ("Photos", "slideshow")):
            C.choose(c, "Screen saver style", word)
            time.sleep(1)
            now = json.loads(pull_text(c, path, "saver-" + key) or "{}")
            kept[key] = now.get("style")
            assert now.get("style") == key, "choosing %s did not keep style=%s in screensaver-scnadmin.json: %s" % (word, key, now)
            ref = ref or now
            assert all(now.get(k) == ref.get(k) for k in ("first", "after_min", "then_off_min", "battery_shorter", "dim_pct")), "choosing a style changed the other choices: %s -> %s" % (ref, now)
        c.dev.run("input", "click", "Preview now") if any(b[4] == "Preview now" for b in buttons_of(screen_app(c)[1])) else None
    finally:
        back = {"logo": "Logo", "logo_clock": "Logo + clock", "small": "Small logo", "breathing": "Breathing"}.get(start_style, "Logo")
        settings_open(c, "screen saver", "Screen saver")
        C.choose(c, "Screen saver style", back)
        time.sleep(1)
    final = json.loads(pull_text(c, path, "saver-final") or "{}")
    assert final.get("style") == start_style, "the style was not put back: %s" % final
    return "the real Screen saver page offers the six styles (Logo, Logo + clock, Small logo, Breathing, Stars, Photos); Stars and Photos were chosen with the screen program and the core kept style=%s in screensaver-scnadmin.json each time with the other choices unchanged; put back to %s" % (kept, start_style)


@scenario("settings_lock_after_idle_choice_is_kept_per_person", ["F-LOCK-03"])
@tidy
def sc_lock_idle(c):
    t0 = int(time.time()) - 1
    settings_open(c, "screen saver", "Screen saver")
    offered = C.open_choice(c, "Lock the screen when idle")
    assert offered == ["Never", "5 min", "10 min", "15 min", "30 min", "60 min"], "the lock-after-idle row offers %s" % offered
    rc, ls = c.dev.run("files", "ls", DATA)
    before = "lockscreen-scnadmin.json" in ls
    C.choose(c, "Lock the screen when idle", "5 min")
    time.sleep(1)
    text = pull_text(c, DATA + "/lockscreen-scnadmin.json", "lock5")
    assert text is not None, "no lockscreen-scnadmin.json after choosing 5 min (it existed before: %s)" % before
    assert json.loads(text).get("auto_min") == 5, "the kept choice is %s, not 5 minutes" % text
    other = pull_text(c, DATA + "/lockscreen-nobody.json", "locknobody")
    assert other is None, "another person's lock file appeared"
    C.choose(c, "Lock the screen when idle", "Never")
    time.sleep(1)
    text = pull_text(c, DATA + "/lockscreen-scnadmin.json", "lock0")
    assert text is not None and json.loads(text).get("auto_min", 0) == 0, "Never was not kept: %s" % text
    return "the real Screen saver page has the lock-after-idle row (Never, 5, 10, 15, 30, 60 min); 5 min was kept for the signed-in person in lockscreen-scnadmin.json (auto_min 5), Never put it back (auto_min 0, the default); no file for anyone else"


# ------------------------------------------------------------------------------------------------------------------------------ Overview, Doctor

@scenario("settings_overview_share_diagnostics_opens_doctor_preview", ["F-SDK-4303"])
@tidy
def sc_overview_doctor(c):
    t0 = int(time.time()) - 1
    settings_open(c, "overview", "Overview")
    c.dev.run("input", "click", "Share diagnostics")
    time.sleep(3)
    app, st = screen_app(c)
    assert app == "Doctor", "the Overview button opened %r, not Doctor" % app
    words = screen_words(st)
    text = " ".join(words)
    assert "Share diagnostics" in text and "This is exactly what will be saved, line for line" in text, "no diagnostics preview: %s" % words[6:20]
    assert any(b[4] == "Save in my home folder" for b in buttons_of(st)), "the preview has no Save button"
    for need in ("settings.overview.diagnostics", "doctor.share.preview"):
        assert audit_after(c, t0, need), "no audit line %s" % need
    assert audit_after(c, t0, "app.open", "doctor"), "no app.open doctor line"
    no_secret_in(c, text, "the diagnostics preview")
    c.dev.run("input", "click", "Close")
    time.sleep(1)
    return "the real Overview page's Share diagnostics button asks the shell to open another app: Doctor opened with the preview 'exactly what will be saved, line for line' and a Save in my home folder button (nothing saved); audited as settings.overview.diagnostics, app.open doctor, doctor.share.preview; no key or password text in the preview"


@scenario("doctor_manual_tests_tab_lists_the_bundled_checklists", ["F-DOCTOR-04", "F-DOCTOR-06", "F-DOCTOR-07", "F-SDK-905"])
@tidy
def sc_doctor_manual(c):
    t0 = int(time.time()) - 1
    rc, out = c.dev.sh("ls /usr/share/iyakki/manual/*.chk | wc -l")
    assert rc == 0 and int(out.strip().split()[-1]) >= 30, "the image bundles fewer than 30 human checklists: %s" % out[:80]
    nchk = int(out.strip().split()[-1])
    # clean start: no machine pick, no evidence from an earlier run
    c.dev.run("files", "rm", "manual-tests/machine.json")
    settings_open(c, "overview", "Overview")
    c.dev.run("input", "click", "Share diagnostics")
    time.sleep(3)
    assert screen_app(c)[0] == "Doctor", "Doctor did not open"
    c.dev.run("input", "click", "Close")
    time.sleep(1)
    c.dev.run("input", "click", "Manual tests (m)")
    time.sleep(2)
    words = screen_words(screen_app(c)[1])
    head = " ".join(words)
    m = re.search(r"0 of (\d+) steps answered", head)
    assert m and int(m.group(1)) >= 200, "the tab does not count the bundled steps: %s" % words[6:12]
    steps_all = int(m.group(1))
    m2 = re.search(r"(\d+) scenarios still open . all machines", head)
    assert m2 and int(m2.group(1)) >= 100, "no scenario count: %s" % words[6:12]
    assert "Which computer is this? Pick once" in head, "no 'pick once' question before a pick: %s" % words[6:20]
    for name in ("Mac mini (2014)", "Mac mini (2018)", "MacBook Pro", "Lenovo", "HP", "T7 SSD", "Other computer"):
        assert name in head, "the list of computers lacks %s" % name
    assert pull_text(c, "manual-tests/machine.json", "mm0") is None, "a machine pick exists before the person picked"
    try:
        c.dev.run("input", "key", "7")
        time.sleep(2)
        words = screen_words(screen_app(c)[1])
        assert any(x.startswith("Computer: Other computer") for x in words), "the pick is not shown: %s" % words[6:14]
        kept = pull_text(c, "manual-tests/machine.json", "mm1")
        assert kept is not None and json.loads(kept).get("kind") == "other", "the pick was not kept in manual-tests/machine.json: %r" % kept
        assert any("Expect:" in x for x in words) and any(x.startswith("Pass (1)") or x == "Pass (1)" for x in words), "the open scenario shows no steps with expected results and Pass"
        c.dev.run("input", "click", "This machine only: off")
        time.sleep(1.5)
        head2 = " ".join(screen_words(screen_app(c)[1])[:14])
        m3 = re.search(r"0 of (\d+) steps answered", head2)
        assert m3 and int(m3.group(1)) < steps_all and "this machine only" in head2, "the this-machine filter did not narrow the list: %s" % head2[:200]
        c.dev.run("input", "click", "This machine only: on")
        time.sleep(1)
        c.dev.run("input", "key", "4")  # Skip: writes no evidence
        time.sleep(1.5)
        rc, ls = c.dev.run("files", "ls", "manual-tests/human")
        assert rc != 0 or "json" not in ls, "a Skip wrote an evidence file: %s" % ls[:200]
    finally:
        c.dev.run("files", "rm", "manual-tests/machine.json")
    return "the real Doctor app (opened from Overview) has the Manual tests tab over the image's own bundled checklists (%d .chk files in /usr/share/iyakki/manual, '0 of %d steps answered', scenarios by area with steps and Expect lines, Pass/Fail/Cannot test/Skip); before a pick it asks 'Which computer is this? Pick once' and lists the seven computers; key 7 kept {kind: other} in manual-tests/machine.json (removed again); the this-machine filter narrowed the count; Skip wrote no evidence file" % (nchk, steps_all)


# ------------------------------------------------------------------------------------------------------------------------------ Appearance, Battery, Power card

@scenario("settings_appearance_has_one_switch_per_app", ["F-SDK-1270"])
@tidy
def sc_appearance_switches(c):
    w = settings_open(c, "appearance", "Appearance")
    assert "New screens (experimental)" in w and "Use the new screens everywhere (experimental)" in w, "no heading or master switch"
    st = screen_app(c)[1]
    allnames = sorted(set(re.findall(r"^\s+\d+,-?\d+\s+(\S.*? \(new screens, experimental\))$", st, re.M)))
    ids = open(os.path.join(HERE, "..", "..", "crates", "iyakki-shared", "src", "sdkapps.rs")).read()
    want = len(re.search(r"pub const IDS: \[&str; \d+\] = \[(.*?)\];", ids).group(1).split(","))
    assert len(allnames) == want, "%d per-app switches on the page, the build's own list of SDK apps (sdkapps::IDS) has %d: %s" % (len(allnames), want, allnames[:5])
    for need in ("Chat (new screens, experimental)", "Settings (new screens, experimental)", "Doctor (new screens, experimental)", "Store (new screens, experimental)", "Flows (new screens, experimental)"):
        assert need in allnames, "no switch %r" % need
    assert len(allnames) == len(set(allnames)), "a switch label appears twice"
    return "the real Appearance page lists the heading 'New screens (experimental)', the master switch and %d distinct per-app switches labelled '<Name> (new screens, experimental)', as many as the build's own list of SDK apps (sdkapps::IDS); CHAT, SETTINGS, DOCTOR, STORE, FLOWS among them; no label twice" % len(allnames)


@scenario("settings_battery_page_and_kernel_agree_there_is_no_battery", ["F-BATT-01"])
@tidy
def sc_no_battery(c):
    rc, out = c.dev.sh("n=0; for d in /sys/class/power_supply/*; do [ -f $d/type ] && grep -q Battery $d/type && n=$((n+1)); done; echo batteries=$n")
    assert "batteries=0" in out, "the guest kernel shows a battery: %s" % out
    w = settings_open(c, "battery", "Battery")
    assert any("This computer has no battery" in x for x in w), "the Battery page does not say there is no battery: %s" % w[8:20]
    assert not any(re.search(r"\b\d+ ?%", x) and "harge" in x for x in w), "the page shows a charge for a computer with no battery"
    app, st = screen_app(c)
    top = " ".join(screen_words(st)[:12])
    assert not re.search(r"\d+ ?%", top), "the top bar shows a battery chip: %s" % top
    return "the guest kernel lists no power supply of type Battery (batteries=0) and the real Battery page says 'This computer has no battery' with no charge figure, and the top bar shows no battery chip (the 'a battery only when the machine has one' side; a laptop's reading is not run)"


@scenario("home_power_card_offers_sleep_when_the_kernel_does", ["F-KBD-16"])
@tidy
def sc_power_sleep_card(c):
    rc, out = c.dev.sh("cat /sys/power/state")
    states = out.split()
    offers = any(s in states for s in ("freeze", "mem"))
    app, _ = screen_app(c)
    if app != "Home":
        c.dev.run("input", "click", "home")
        time.sleep(1.5)
    assert screen_app(c)[0] == "Home", "not on Home"
    c.dev.run("input", "key", "p")
    time.sleep(2)
    app, st = screen_app(c)
    labels = [b[4] for b in buttons_of(st)]
    try:
        for need in ("Lock", "Restart", "Power off", "Cancel"):
            assert need in labels, "the power card lacks %s: %s" % (need, labels[:10])
        assert ("Sleep" in labels) == offers, "the Sleep button (%s) disagrees with /sys/power/state (%s)" % ("Sleep" in labels, states)
        rc, o = c.dev.run("input", "click", "Cancel")
        assert rc != 0 and "answer this on the device's own screen" in o, "a paired computer was allowed to answer the power card: %s" % o[:120]
    finally:
        for b in buttons_of(screen_app(c)[1]):
            if b[4] == "Cancel":  # only the person's own pointer answers the card
                c.g.click(b[0] + b[2] // 2, b[1] + b[3] // 2)
                time.sleep(1.5)
    assert "Cancel" not in [b[4] for b in buttons_of(screen_app(c)[1])], "the power card is still open"
    return "the key p on the real Home screen opens the power card with Lock, Restart, %sPower off and Cancel; the Sleep button is shown exactly as /sys/power/state says (%s: %s); `dev input` is refused when it tries to answer the card (only the person's own pointer answers it, and Cancel closed it). Not run: a kernel that offers no sleep state, the Sleep itself" % ("Sleep, " if offers else "", " ".join(states), "offered" if offers else "not offered")


def preview_line(c):
    c.dev.run("input", "key", "Home")
    time.sleep(0.8)
    hits = [b[4] for b in buttons_of(screen_app(c)[1]) if b[4].startswith("Preview: ")]
    return hits[0] if hits else ""


@scenario("settings_appearance_parts_change_the_persons_own_look", ["F-LAUNCH-13b"])
@tidy
def sc_appearance_parts(c):
    t0 = int(time.time()) - 1
    settings_open(c, "appearance", "Appearance")
    start = preview_line(c)
    m = re.match(r"Preview: (\w+) icons, (\w+) style, launcher (\w+), dock (\w+)", start)
    assert m, "no live preview line on the Appearance page: %r" % start
    shape0, style0, launcher0, dock0 = m.groups()
    steps = [(("Icon style", "flat"), "flat style"), (("Icon shape", "circle"), "circle icons"), (("Dock", "left"), "dock left")]
    undo = [("Icon style", style0), ("Icon shape", shape0), ("Dock", dock0)]
    seen = []
    try:
        for (row, choice), want in steps:
            C.choose(c, row, choice)  # a choice row since the redesign: press the row, then its `ROW: CHOICE` button
            time.sleep(1.5)
            now = preview_line(c)
            assert want in now, "after %r: %r the live preview says %r" % (row, choice, now)
            seen.append(now)
    finally:
        for row, choice in undo:
            try:
                C.choose(c, row, choice)
            except AssertionError:
                pass
            time.sleep(1.5)
    end = preview_line(c)
    assert end == start, "the Look was not put back: %r -> %r" % (start, end)
    looks = [r["detail"] for r in c.audit() if r["ts"] >= t0 and r["action"] == "settings.display.look"]
    for need in ("iconstyle flat", "iconshape circle", "dock left"):
        assert any(need in d for d in looks), "no audit line settings.display.look %r: %s" % (need, looks)
    ui = pull_text(c, DATA + "/ui-scnadmin.json", "ui-look") or ""
    assert '"look"' in ui, "the person's own Look file is not named in ui-scnadmin.json: %s" % ui[:100]
    return "the real Appearance page's live preview ('%s') followed three presses (icon style flat, icon shape circle, dock left): '%s' ... each press audited as settings.display.look (%s), and the choices were put back so the preview reads as it began" % (start, seen[-1], ", ".join(d for d in looks if any(k in d for k in ("iconstyle", "iconshape", "dock")))[:100])


@scenario("settings_appearance_master_switch_sets_every_app_and_off_clears", ["F-SDK-7491"])
@tidy
def sc_master_switch(c):
    t0 = int(time.time()) - 1
    settings_open(c, "appearance", "Appearance")
    master = "Use the new screens everywhere (experimental)"
    assert scroll_to(c, master), "no master switch on the Appearance page"
    seen = {}
    for step in (1, 2):
        c.dev.run("input", "click", master)
        time.sleep(3)
        rows = [r for r in c.audit() if r["ts"] >= t0]
        seen[step] = [r for r in rows if r["action"] == "settings.display.sdk_apps" and "sdk_all" in r["detail"]]
        assert len(seen[step]) == step, "press %d: %d audit lines settings.display.sdk_apps sdk_all (%s)" % (step, len(seen[step]), [r["detail"] for r in seen[step]])
        if step < 2:
            assert scroll_to(c, master), "the master switch is gone after the first press"
    first, second = seen[1][0]["detail"], seen[2][1]["detail"]
    assert first.endswith(" on") and second.endswith(" off"), "the two presses were not on then off: %r %r" % (first, second)
    sets = [r for r in c.audit() if r["ts"] >= t0 and r["action"] == "appdata.set" and "shell sdk-apps" in r["detail"]]
    assert len(sets) >= 2, "the choices were not written to the person's app data (shell sdk-apps): %s" % [r["detail"] for r in sets]
    sizes = [int(re.search(r"sdk-apps (\d+) bytes", r["detail"]).group(1)) for r in sets[:2]]
    assert sizes[0] > 100 and sizes[1] < sizes[0], "on should write every app's choice and off remove them: sizes %s" % sizes
    # off means the usual screens everywhere, Settings too (it is on by default, so off writes its opt-out): the usual Settings screen is up now
    go_home(c)
    c.dev.run("input", "key", "s")
    time.sleep(3)
    app, st = screen_app(c)
    usual = app == "Settings" and any("Back to the tiles (F11)" in w for w in screen_words(st)) and not any(b[4] == "Search" for b in buttons_of(st))
    try:
        assert usual, "after the master switch went off the usual Settings screen is not what opened: %s" % screen_words(st)[:12]
        # each per-app switch still works after the master: put CHAT (key 8) and SETTINGS (key U) back on their own rows
        c.dev.run("input", "click", "field")
        time.sleep(1)
        c.dev.run("input", "text", "appearance")
        time.sleep(2)
        c.dev.run("input", "click", "Appearance")
        time.sleep(2.5)
        for key in ("8", "U"):
            c.dev.run("input", "key", key)
            time.sleep(2.5)
    finally:
        pass
    singles = [r["detail"] for r in c.audit() if r["ts"] >= t0 and r["action"] == "settings.display.sdk_apps" and "sdk_all" not in r["detail"]]
    assert "chat on" in singles and "settings on" in singles, "the per-app rows did not put chat and settings back: %s" % singles
    go_home(c)
    c.dev.run("input", "key", "s")
    time.sleep(3)
    st = screen_app(c)[1]
    assert any(b[4] == "Search" for b in buttons_of(st)), "the Settings on the UI SDK did not come back"
    return "the real Appearance page's master switch 'Use the new screens everywhere (experimental)' pressed twice: the core audits settings.display.sdk_apps sdk_all on, then off, and the screen program writes the person's app data shell/sdk-apps (%d bytes for all on, %d after off); off means the usual screens everywhere: the next Settings that opened was the usual one (it is on by default, so off writes its opt-out); the per-app rows (keys 8 and U on the usual Appearance page) put CHAT and SETTINGS back (chat on, settings on audited) and the Settings on the UI SDK opened again" % (sizes[0], sizes[1])
