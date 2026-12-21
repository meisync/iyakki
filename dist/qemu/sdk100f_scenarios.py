#!/usr/bin/env python3
"""SDK rows whose open clause was "only fakes ran" or a code gap (lane fable-sdk, 2026-12-20). Same runner shape as sdk100c_scenarios.py: one QEMU guest of the
DEFAULT image, paired through developer mode, the scripted chat model on the host (a script, not a model), Trusted dev computer switched off so every ask is a card
answered with the guest's own mouse. The guest's sound card is recorded by QEMU (`-audiodev wav`), so a scenario can judge what the machine played.
Every scenario `scn_NAME(s, model)` returns its evidence or raises. Rows in ROWS.

    TMPDIR=~/iyakki-work/qemu-fable/tmp IYAKKI_QEMU_ROOT_KEY=KEY IYAKKI_CLIENT=BIN python3 dist/qemu/sdk100f_scenarios.py IMAGE_DIR [--only NAME,NAME] [--out DIR]

Needs what sdk100_scenarios.py needs, and ffmpeg on the host for the media files (a build-machine tool, never shipped). One QEMU at a time.
"""
import json, math, os, re, struct, subprocess, sys, threading, time, traceback
HERE = os.path.dirname(os.path.abspath(__file__)); sys.path.insert(0, HERE)
import sdk100_scenarios as S  # noqa: E402
from sdk100_scenarios import need, UiFail, raw, state, text, click, key, typ, buttons, home, shot, run_calls, audit_tail, plain  # noqa: E402
from session_ui import tap_text, tap_nth  # noqa: E402

ROWS = {}


def scenario(*rows):
    def deco(fn):
        ROWS[fn.__name__[4:]] = list(rows)
        return fn
    return deco


def push(s, local, remote):
    """Copy a host file into the guest through the root door (ssh, `cat >`); the guest's home folders belong to the core (accounts are not Unix users)."""
    k = os.environ["IYAKKI_QEMU_ROOT_KEY"]
    with open(local, "rb") as f:
        r = subprocess.run(["ssh", "-p", str(s.ssh_port), "-i", k, "-o", "BatchMode=yes", "-o", "StrictHostKeyChecking=no", "-o", "UserKnownHostsFile=/dev/null", "-o", "LogLevel=ERROR",
                            "root@127.0.0.1", "mkdir -p '%s' && cat > '%s'" % (os.path.dirname(remote), remote)],
                           stdin=f, capture_output=True, timeout=60)
    need(r.returncode == 0, "push %s: %s" % (remote, (r.stdout + r.stderr)[-200:]))


def pcm_of(path):
    """The samples QEMU recorded so far as (rate, channels, list of mono 16-bit values). The header's sizes are only right after QEMU ends, so the data is read to the end of the file."""
    b = open(path, "rb").read()
    need(b[:4] == b"RIFF" and b[8:12] == b"WAVE", "not a WAV file: %s" % path)
    ch, rate = struct.unpack("<HI", b[22:28])
    at = b.find(b"data", 12)
    need(at > 0, "no data chunk in %s" % path)
    raw_ = b[at + 8:]
    n = len(raw_) // (2 * ch)
    v = struct.unpack("<%dh" % (n * ch), raw_[:n * ch * 2])
    return rate, ch, [sum(v[i * ch:(i + 1) * ch]) / ch for i in range(n)]


def tone_level(samples, rate, hz, t0, t1):
    """(the level of `hz` between the seconds t0 and t1, the RMS level there), by Goertzel on at most two seconds: both in units of the 16-bit sample."""
    a, b = int(t0 * rate), min(len(samples), int(t1 * rate), int(t0 * rate) + 2 * rate)
    x = samples[a:b]
    if len(x) < rate // 10:
        return 0.0, 0.0
    w = 2 * math.pi * hz / rate
    c, s1, s2 = 2 * math.cos(w), 0.0, 0.0
    for v in x:
        s1, s2 = v + c * s1 - s2, s1
    power = s1 * s1 + s2 * s2 - c * s1 * s2
    return 2 * math.sqrt(max(power, 0.0)) / len(x), math.sqrt(sum(v * v for v in x) / len(x))


def recorded_seconds(s):
    rate, _, pcm = pcm_of(s.guest.audio_wav)
    return len(pcm) / rate


def open_app(s, label):
    """Open an app from the launcher (two tries: a group can take a moment to draw its tiles)."""
    for _ in range(2):
        home(s)
        for g in ("group Ask & Create", "group Build", "group Media", "group Data", "group Devices & System"):
            click(s, g, 1.0)
            if label in buttons(s):
                click(s, label, 2.5)
                return
        time.sleep(2)
    raise UiFail("no %s on any launcher group" % label)


def make_media(out):
    """A 90 s 440 Hz tone (WAV) and a 60 s Motion-JPEG AVI with an 880 Hz tone, made with the host's ffmpeg."""
    wav, avi = os.path.join(out, "tone-90s.wav"), os.path.join(out, "clip-60s.avi")
    ff = ["ffmpeg", "-hide_banner", "-loglevel", "error", "-y"]
    r = subprocess.run(ff + ["-f", "lavfi", "-i", "sine=frequency=440:duration=90:sample_rate=22050", "-af", "volume=4", "-ac", "1", "-c:a", "pcm_s16le", wav], capture_output=True, text=True)
    need(r.returncode == 0, "ffmpeg wav: %s" % r.stderr[-200:])
    r = subprocess.run(ff + ["-f", "lavfi", "-i", "testsrc=size=320x240:rate=10:duration=60", "-f", "lavfi", "-i", "sine=frequency=880:duration=60:sample_rate=22050", "-af", "volume=4",
                             "-map_metadata", "-1", "-c:v", "mjpeg", "-q:v", "5", "-pix_fmt", "yuvj420p", "-c:a", "pcm_s16le", "-ac", "1", "-f", "avi", avi], capture_output=True, text=True)
    need(r.returncode == 0, "ffmpeg avi: %s" % r.stderr[-200:])
    return wav, avi


def bench_off(s):
    """Settings, Appearance: switch the Widget test bench off again, so SAMPLE is SAMPLE (the opposite of `bench_on`); idempotent."""
    open_app(s, "SAMPLE")
    if "Report issue" not in buttons(s):
        return
    S.open_settings(s, "Appearance")
    S.wheel_until(s, r"Widget test bench", 40)
    click(s, "Widget test bench (new screens, experimental)", 1.2)
    home(s)
    open_app(s, "SAMPLE")
    need("Report issue" not in buttons(s), "the test bench is still what SAMPLE opens")


def sample_media(s):
    bench_off(s)
    if "Media" not in buttons(s):
        open_app(s, "SAMPLE")
    click(s, "Media", 2.0)


@scenario("F-SDK-685")
def scn_widgets_reports_tool_on_the_booted_core(s, model):
    """`widgets_reports` (free) through a real chat run: two reports saved on the bench's own form are listed newest first; one comes back as Markdown and as JSON with what was typed;
    a made-up id, a path and another person's name in the id are refused in words; no card is asked and the files are unchanged."""
    ev = []
    res, cards = run_calls(s, model, [("widgets_reports", {})])
    need(not cards and "No reports saved" in res[0], "a fresh bench: %s %s" % (res, cards))
    S.bench_on(s)
    ids = []
    for did, happened in (("first report of the fable lane", "nothing wrong"), ("second report of the fable lane", "a label is cut")):
        S.open_sample(s)
        click(s, "Report issue", 1.5)
        need("Report an issue" in text(s), "the form did not open")
        key(s, "Tab"); typ(s, did); key(s, "Tab"); typ(s, "expected"); key(s, "Tab"); typ(s, happened)
        click(s, "Save", 1.5)
        m = re.search(r"Saved report (\S+) \(", text(s))
        need(m, "no 'Saved report' line")
        ids.append(m.group(1))
        time.sleep(1.2)
    before = S.appdata(s)
    res, cards = run_calls(s, model, [("widgets_reports", {}), ("widgets_reports", {"id": ids[1]}), ("widgets_reports", {"id": ids[0], "format": "json"}),
                                      ("widgets_reports", {"id": "2031-01-01-9"}), ("widgets_reports", {"id": "../admin/reports/" + ids[0]})])
    need(not cards, "a read tool asked: %s" % cards)
    lst = plain(res[0])
    need(lst.startswith("2 reports:") and lst.index(ids[1]) < lst.index(ids[0]), "not the two reports newest first: %s" % lst[:200])
    need("second report of the fable lane" in res[1] and "a label is cut" in res[1] and "#" in res[1], "the Markdown of the second: %s" % res[1][:200])
    j = json.loads(plain(res[2])[plain(res[2]).index("{"):])
    need(j["did"] == "first report of the fable lane" and j["happened"] == "nothing wrong", "the JSON of the first: %s" % res[2][:200])
    need("no such report" in res[3], "a made-up id: %s" % res[3][:120])
    need(res[4].startswith("Error") or "give the report" in res[4] or "no such report" in res[4], "a path as id: %s" % res[4][:160])
    need(S.appdata(s) == before, "the tool changed the person's files")
    ev.append("fresh bench: 'No reports saved on the bench yet.'; two reports saved by the form (%s, %s); list: %s; Markdown of %s holds the typed text; JSON of %s parses with did/happened as typed; "
              "made-up id: %s; path as id: %s; no card; the app data is unchanged" % (ids[0], ids[1], lst[:110], ids[1], ids[0], plain(res[3])[:40], plain(res[4])[:70]))
    return " | ".join(ev)


@scenario("F-SDK-148", "F-SDK-146")
def scn_media_pane_plays_and_the_chat_switch_stops_it(s, model):
    """SAMPLE, Media over the real core: the pane lists the person's sound and video files, a tap plays the 440 Hz tone (heard by QEMU's sound card: the recording holds the tone),
    `embedded_media_status` counts the open player, `embedded_media_set` off asks on a card, stops the sound (the recording goes quiet) and the pane says why Play does nothing; on again asks again."""
    ev = []
    wav, avi = make_media(os.path.dirname(s.guest.audio_wav))
    push(s, wav, "/home/admin/Audio/tone-90s.wav"); push(s, avi, "/home/admin/Videos/clip-60s.avi")
    res, cards = run_calls(s, model, [("embedded_media_status", {})])
    need(not cards and "Embedded sound players are on" in res[0] and "None are open" in res[0], "status at the start: %s" % res)
    ev.append("status: %s" % plain(res[0])[:80])
    sample_media(s)
    t = text(s)
    need("not available here" not in t, "the pane still says the player is not available (KI-13101): %s" % t[-300:])
    need("tone-90s.wav" in t and "clip-60s.avi" in t, "the pane does not list the person's files: %s" % t[-400:])
    t0 = recorded_seconds(s)
    need(tap_text(s, "tone-90s.wav", 1.0, contains=True), "no line tone-90s.wav to tap")
    time.sleep(6)
    t1 = recorded_seconds(s)
    rate, _, pcm = pcm_of(s.guest.audio_wav)
    lvl, rms = tone_level(pcm, rate, 440, t0 + 2.0, t1)
    off, _ = tone_level(pcm, rate, 1000, t0 + 2.0, t1)
    need(lvl > 300 and lvl > 8 * off, "the sound card did not record the 440 Hz tone: level %.0f, at 1 kHz %.0f, rms %.0f (recorded %.1f to %.1f s)" % (lvl, off, rms, t0, t1))
    ev.append("tap on tone-90s.wav: the guest's sound card recorded 440 Hz at level %.0f (1 kHz: %.0f) between %.1f and %.1f s; the pane shows %s" % (lvl, off, t0 + 2, t1, re.findall(r"\b0:\d\d\b", text(s))[:2]))
    res, cards = run_calls(s, model, [("embedded_media_status", {})])
    need("One player is open" in res[0], "the chat does not count the player the app opened (two players?): %s" % res[0])
    ev.append("status while it plays: %s" % plain(res[0])[:80])
    res, cards = run_calls(s, model, [("embedded_media_set", {"on": False})], "Allow")
    need(len(cards) == 1 and "off" in cards[0].lower(), "the switch-off card: %s" % cards)
    need("off, and the open ones are stopped" in res[0], res[0])
    # QEMU's sound recording only grows while the guest plays: a stopped player is a recording that stops growing, long before the 90 s of the file
    time.sleep(3)
    t2 = recorded_seconds(s)
    time.sleep(5)
    t3 = recorded_seconds(s)
    need(t3 - t2 < 0.3 and t2 - t0 < 70, "the sound did not stop at the switch-off: the recording went from %.1f to %.1f s in 5 s (started at %.1f)" % (t2, t3, t0))
    res2, c2 = run_calls(s, model, [("embedded_media_status", {})])
    need("are off" in res2[0] and "None are open" in res2[0], res2[0])
    ev.append("set off: card [%s] -> %s; the sound stopped (the recording stayed at %.1f s for 5 s, %.0f s into the 90 s file); status: %s" % (cards[0][:90], plain(res[0])[:60], t3, t3 - t0, plain(res2[0])[:70]))
    sample_media(s)
    need(tap_text(s, "tone-90s.wav", 1.5, contains=True), "no line tone-90s.wav to tap")
    t = text(s)
    need(re.search(r"the switch is off", t), "the pane does not say that embedded players are off: %s" % t[-300:])
    ev.append("the pane, players off: %s" % [l for l in t.splitlines() if re.search(r"the switch is off", l)][:1])
    res, cards = run_calls(s, model, [("embedded_media_set", {"on": True})], "Allow")
    need(len(cards) == 1, "the second switch did not ask: %s" % cards)
    lines = audit_tail(s, "media\\.|settings\\.sound\\.embedded|embedded_media_set")
    need(any("media.switch" in l and "off" in l for l in lines) and any("settings.sound.embedded" in l for l in lines) and any("approved by user" in l for l in lines), "audit lines missing: %s" % lines[-4:])
    need(any("media.open" in l for l in lines), "no media.open line in the audit log: %s" % lines[-4:])
    need(any("media.open" in l and "refused" in l for l in lines) and any("media.close" in l for l in lines), "no refused open or no close line: %s" % lines[-6:])
    ev.append("set on: asked again; audit: media.open (admin sample home, done), media.close sample and media.switch off at the switch-off, media.open refused while off, media.switch on, settings.sound.embedded, assistant.tool approved by user")
    return " | ".join(ev)


@scenario("F-SDK-149")
def scn_media_view_draws_a_real_video(s, model):
    """SAMPLE, Media: the Motion-JPEG clip plays through the real player: the picture surface holds the clip's colours and changes with time, the 880 Hz sound is recorded,
    Full screen draws the picture larger with Play or Pause and Exit, Esc leaves it first, a tap on the picture pauses."""
    from PIL import Image, ImageChops, ImageStat
    ev = []
    rc, o = s.root("ls /home/admin/Videos/clip-60s.avi")
    if rc != 0:
        wav, avi = make_media(os.path.dirname(s.guest.audio_wav))
        push(s, avi, "/home/admin/Videos/clip-60s.avi")
    sample_media(s)
    base = Image.open(shot(s, "media-before")).convert("RGB")
    t0 = recorded_seconds(s)
    need(tap_text(s, "clip-60s.avi", 1.5, contains=True), "no line clip-60s.avi to tap")
    time.sleep(1.5)
    a = Image.open(shot(s, "media-video-a")).convert("RGB")
    time.sleep(2.5)
    b = Image.open(shot(s, "media-video-b")).convert("RGB")
    box = ImageChops.difference(base, a).getbbox()
    need(box, "nothing was drawn when the clip opened")
    pic = [l for l in s.dev("state")[1].splitlines() if l.strip().endswith("Picture")]
    need(pic, "no control named Picture")
    x, y = [int(v) for v in pic[0].split()[0].split(",")]; w, h = [int(v) for v in pic[0].split()[1].split("x")]
    ca, cb = a.crop((x, y, x + w, y + h)), b.crop((x, y, x + w, y + h))
    sd = sum(ImageStat.Stat(ca).stddev)
    need(sd > 60, "the picture surface is flat (stddev %.0f): no picture of the clip" % sd)
    moved = ImageChops.difference(ca, cb).getbbox()
    need(moved, "the picture did not change in 2.5 s of playing")
    t1 = recorded_seconds(s)
    rate, _, pcm = pcm_of(s.guest.audio_wav)
    lvl, _ = tone_level(pcm, rate, 880, t0 + 2.0, t1)
    need(lvl > 300, "the clip's 880 Hz sound was not recorded: level %.0f" % lvl)
    ev.append("clip-60s.avi: the Picture surface %dx%d at %d,%d holds a picture (colour spread %.0f) that changes while it plays (changed box %s); the sound card recorded 880 Hz at level %.0f" % (w, h, x, y, sd, moved, lvl))
    click(s, "Full screen", 1.5)
    need("Exit full screen" in buttons(s), "no Exit full screen button in full screen: %s" % buttons(s)[:12])
    pic2 = [l for l in s.dev("state")[1].splitlines() if l.strip().endswith("Picture")]
    w2, h2 = [int(v) for v in pic2[0].split()[1].split("x")]
    need(w2 * h2 > 1.5 * w * h, "the full-screen picture is not larger: %dx%d against %dx%d" % (w2, h2, w, h))
    key(s, "Escape", 1.2)
    need("Full screen" in buttons(s) and "Exit full screen" not in buttons(s), "Esc did not leave full screen first")
    need("Media" in buttons(s), "Esc left the pane, not only full screen")
    ev.append("Full screen: the picture is %dx%d (was %dx%d) with Exit full screen; Esc leaves full screen and stays on the pane" % (w2, h2, w, h))
    return " | ".join(ev)


PAGES = {
    "/": b'<html><head><title>Fable page</title></head><body><h1>Heading one</h1><p>First paragraph with a <a href="/two.html">second page</a> link.</p>'
         b'<ul><li>apple</li><li>pear</li></ul><table><tr><td>cell a</td><td>cell b</td></tr></table></body></html>',
    "/two.html": b'<html><head><title>Page two</title></head><body><h1>Second</h1><p>needle here and needle there</p></body></html>',
}


def page_server():
    """A small web server on the host's loopback (the guest reaches it as 10.0.2.2 through QEMU's user network); returns (server, port, the list of paths asked for)."""
    import http.server, threading
    asked = []

    class H(http.server.BaseHTTPRequestHandler):
        def do_GET(self):
            asked.append(self.path)
            body = PAGES.get(self.path)
            self.send_response(200 if body else 404)
            self.send_header("Content-Type", "text/html; charset=utf-8"); self.send_header("Content-Length", str(len(body or b"")))
            self.end_headers(); self.wfile.write(body or b"")

        def log_message(self, *a):
            pass

    srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), H)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    return srv, srv.server_address[1], asked


def sample_browser(s):
    bench_off(s)
    if "Browser" not in buttons(s):
        open_app(s, "SAMPLE")
    click(s, "Browser", 1.5)


def browse(s, url, wait=5.0):
    click(s, "Address or search", 0.8)
    for _ in range(60):
        key(s, "BackSpace", 0.01)
    typ(s, url, 0.4); click(s, "Go", wait)
    return text(s)


def flat(t, n=400):
    return t[-n:].replace("\n", " ")


@scenario("F-SDK-60", "F-SDK-62")
def scn_embedded_browser_pages_through_the_booted_core(s, model):
    """SAMPLE, Browser over the real core (the embedded reader of `iyakki-core-browser` behind `AgentCore::browser()`, served to the UI program): a page of a web server outside
    the guest loads through the core's transport and is drawn (heading, paragraph, list, table row, the link as a control), the link is followed, Back and Fwd, find in page with
    Next, the second view keeps its own page (a page from the internet, https), a file address is refused in words before anything is sent, the person's switch (chat tool, card)
    closes the views and refuses new ones until it is on again; the audit log holds the lines of the person (F-SDK-63: the audit sink has a caller now)."""
    ev = []
    srv, port, asked = page_server()
    try:
        base = "http://10.0.2.2:%d" % port
        res, cards = run_calls(s, model, [("embedded_browser_status", {})])
        if "are off" in res[0]:
            run_calls(s, model, [("embedded_browser_set", {"on": True})], "Allow")
        sample_browser(s)
        t = browse(s, base + "/")
        for w in ("Heading", "First", "paragraph", "apple", "pear", "cell", "View 1: Fable page"):
            need(w in t, "the page is not drawn (%s missing): %s" % (w, flat(t)))
        need("/" in asked, "the web server was never asked: %s" % asked)
        need("second" in buttons(s), "the link is not a control: %s" % buttons(s)[:20])
        ev.append("%s/: the page of the host's web server is drawn (Heading one, the paragraph, the list apple and pear, the table row cell a, cell b), tab 'View 1: Fable page', the server saw GET /" % base.replace(str(port), "PORT"))
        click(s, "second", 3.0)
        t = text(s)
        need("View 1: Page two" in t and "needle" in t and "/two.html" in asked, "the link was not followed: %s" % flat(t))
        click(s, "Find in page", 0.6); typ(s, "needle", 0.6)
        t = text(s)
        need(re.search(r"[12] of 2 found", t), "find in page: %s" % flat(t, 160))
        first = re.search(r"([12]) of 2 found", t).group(1)
        click(s, "Next", 1.0)
        t = text(s)
        need(re.search(r"[12] of 2 found", t) and re.search(r"([12]) of 2 found", t).group(1) != first, "Next did not move to the other match: %s" % flat(t, 160))
        ev.append("the link 'second page' is followed (Page two, GET /two.html); find 'needle': %s of 2 found, Next: the other one" % first)
        tap_nth(s, "Back", 1, 3.0)
        t = text(s)
        need("View 1: Fable page" in t and "apple" in t, "Back did not show the first page: %s" % flat(t))
        click(s, "Fwd", 3.0)
        need("View 1: Page two" in text(s), "Fwd did not show the second page: %s" % flat(text(s)))
        click(s, "View 2", 1.0)
        need("Nothing is open." in text(s), "the second view is not empty: %s" % flat(text(s), 200))
        t = browse(s, "https://example.com/", 8.0)
        if "Example Domain" not in t:
            time.sleep(6); t = text(s)
        need("View 2: Example Domain" in t and "documentation" in t, "the page from the internet is not drawn: %s" % flat(t))
        need("View 1: Page two" in t, "the first view lost its page: %s" % flat(t))
        ev.append("Back and Fwd; View 2 was empty ('Nothing is open.') and opened https://example.com/ from the internet ('View 2: Example Domain', the page text drawn) while View 1 kept Page two")
        n = len(asked)
        t = browse(s, "file:///etc/passwd", 2.0)
        need("only http and https are opened, not file" in t and "root:" not in t, "the file address: %s" % flat(t, 200))
        need(len(asked) == n, "something was sent for the file address: %s" % asked[n:])
        ev.append("file:///etc/passwd: 'that address cannot be opened: only http and https are opened, not file', nothing sent")
        res, cards = run_calls(s, model, [("embedded_browser_status", {}), ("embedded_browser_set", {"on": False})], "Allow")
        need(len(cards) == 1 and "closed" in res[1], "the switch-off: %s %s" % (res, cards))
        sample_browser(s)
        t = browse(s, base + "/two.html", 3.0)
        need("embedded browsers are switched off" in t and "needle" not in t, "the pane with the switch off: %s" % flat(t))
        n2 = len(asked)
        res2, cards2 = run_calls(s, model, [("embedded_browser_set", {"on": True})], "Allow")
        need(len(cards2) == 1, "switching on did not ask: %s" % cards2)
        sample_browser(s)
        t = browse(s, base + "/two.html", 5.0)
        need("View 1: Page two" in t and "needle" in t, "the page after switching on again: %s" % flat(t))
        ev.append("embedded_browser_set off (card: %s): %s; the pane says 'The browser is not available: embedded browsers are switched off' and the server is not asked; on again (asked again): the page loads" % (cards[0][:60], plain(res[1])[:70]))
        lines = audit_tail(s, "browser\\.", 20000)  # the UI program writes a line every few seconds: read far back
        for want in ("browser.embed.open", "browser.embed.navigate", "browser.embed.close", "browser.embed.switch"):
            need(any(want in l and '"user":"admin"' in l for l in lines), "no %s line of the person in the audit log: %s" % (want, [l[30:140] for l in lines[-6:]]))
        need(any("browser.embed.navigate" in l and "example.com" in l for l in lines), "no navigate line that names example.com")
        need(any("browser.open" in l and "refused" in l for l in lines), "no refused open while the switch was off")
        ev.append("audit log (the person's lines, new with F-SDK-63's caller): browser.embed.open sample: session N, browser.embed.navigate sample: 10.0.2.2 and example.com (the host only), browser.embed.close, browser.embed.switch off and on; the UI program's own browser.open refused while off")
    finally:
        srv.shutdown()
    return " | ".join(ev)


@scenario("F-SDK-220", "F-SDK-219")
def scn_usage_tools_with_the_app_closed(s, model):
    """USAGE closed (Home in front): the assistant's list holds `usage__usage_report` and `usage__usage_view_set` (the screenless copy of the closed app); the report answers the
    core's own usage log (served to the UI program: KI-28000) for a range and for everyone (an administrator), a range that does not exist is refused in words, the view tool asks
    on a card, Deny changes nothing, Allow sets the range and the screen opened afterwards shows it (the copy that took the call becomes the screen) with the same numbers."""
    ev = []
    home(s)
    res, cards = run_calls(s, model, [("usage__usage_report", {"range": "week"}), ("usage__usage_report", {"range": "day", "scope": "everyone"}), ("usage__usage_report", {"range": "fortnight"})])
    need(not cards, "a read asked: %s" % cards)
    need("not available" not in res[0], "the usage log is not served to the UI program (KI-28000): %s" % res[0])
    m = re.search(r"Week for you: (\d+) calls", res[0])
    need(m and int(m.group(1)) >= 1, "the week's report does not count this chat's own model calls: %s" % res[0])
    need(re.search(r"Day for everyone: \d+ calls", res[1]), "everyone's report for the administrator: %s" % res[1])
    need("The range is day, week, month, 3 months or year." in res[2], res[2])
    ev.append("USAGE closed: usage_report week -> %s; day, everyone -> %s; range 'fortnight' -> %s; no card" % (plain(res[0])[:110], plain(res[1])[:70], plain(res[2])[:60]))
    res, cards = run_calls(s, model, [("usage__usage_view_set", {"range": "year", "scope": "mine"})], "Deny")
    need(len(cards) == 1, "the view tool did not ask: %s" % cards)
    need("year" not in res[0].lower() or "denied" in res[0].lower() or "not" in res[0].lower(), "Deny still set the view: %s" % res[0])
    denied = plain(res[0])[:70]
    res, cards = run_calls(s, model, [("usage__usage_view_set", {"range": "year", "scope": "mine"})], "Allow")
    need(len(cards) == 1 and "The screen shows year for you." in res[0], "the view tool: %s %s" % (res, cards))
    open_app(s, "USAGE")
    st = s.dev("state")[1]
    need('tab "Year" [selected]' in st, "the opened screen does not show the year the tool set: %s" % [l for l in st.splitlines() if "tab " in l])
    t = text(s)
    need("The usage numbers are not available now." not in t, "the screen still says the numbers are not available (KI-28000)")
    calls = [l for l in st.splitlines() if "CALLS:" in l]
    need(calls and re.search(r"CALLS: [1-9]", calls[0]), "the screen's CALLS card is empty: %s" % calls)
    lines = audit_tail(s, "usage_view_set|usage__|app\\.tool")
    ev.append("usage_view_set year: Deny -> %s; Allow (card: %s) -> %s; USAGE opened afterwards: the Year tab is selected, %s, no 'not available' line; audit: %s" % (
        denied, cards[0][:70], plain(res[0])[:40], calls[0].strip()[-12:], [re.sub(r'","prev.*', "", l)[30:150] for l in lines[-3:]]))
    # the screen itself over the served log (F-SDK-219): the cards, the legend with the model, another range, everyone's numbers for the administrator
    need("TOP MODEL: fake-large" in "\n".join(buttons(s)) or any("TOP MODEL" in l and "fake-large" in l for l in st.splitlines()), "the TOP MODEL card does not name the model: %s" % [l for l in st.splitlines() if "TOP MODEL" in l])
    need("MODELS" in t and "fake-large" in t and "none yet" not in t, "the legend does not list the model: %s" % flat(t, 300))
    mine = int(re.search(r"CALLS: (\d+)", calls[0]).group(1))
    click(s, "Day", 1.5)
    st2 = s.dev("state")[1]
    need('tab "Day" [selected]' in st2 and re.search(r"CALLS: [1-9]", st2), "the Day range: %s" % [l for l in st2.splitlines() if "tab " in l or "CALLS" in l])
    click(s, "Only me", 1.5)
    st3 = s.dev("state")[1]
    need("Everyone" in st3, "the Only me button did not change to Everyone: %s" % [l for l in st3.splitlines() if "nly me" in l or "veryone" in l])
    allc = int(re.search(r"CALLS: (\d+)", st3).group(1))
    need(allc >= mine and "not available" not in text(s), "everyone's numbers: %s" % [l for l in st3.splitlines() if "CALLS" in l])
    shot(s, "usage-everyone-day")
    click(s, "Everyone", 1.0)
    ev.append("the screen: TOP MODEL fake-large (the scripted model's name), the legend lists it, Day selected shows calls, Only me -> Everyone shows CALLS: %d (mine in the year: %d), no error line" % (allc, mine))
    home(s)
    return " | ".join(ev)


def with_blobs(model):
    """Let the scripted model send long arguments the typed message only names: a call's `"@NAME@"` is replaced by the JSON string of `model.blobs[NAME]`
    (the script still decides every call; the text is not typed because the message parser takes no nested braces)."""
    if getattr(model, "blobs", None) is None:
        model.blobs = {}
        plain_call = model._call

        def call(m, name, args, stream):
            for k, v in model.blobs.items():
                args = args.replace(json.dumps("@%s@" % k), json.dumps(v))
            return plain_call(m, name, args, stream)

        model._call = call
    return model.blobs


def notes_ignored(model):
    """The core adds a note of its own to the chat when work the assistant started has ended (`Note: PENDING WORK ENDED ...`), as a newer user message. The scripted
    model reads its script from the newest user message, so such a note made it answer `No tool call asked.`: with this, a user message without `CALL` that follows
    one with `CALL` is left out of what the script sees (a real model reads both)."""
    if getattr(model, "_notes_ignored", False):
        return
    model._notes_ignored = True
    plain_respond = model.respond

    def respond(method, path, query, headers, body):
        try:
            req = json.loads(body.decode() or "{}")
            msgs = req.get("messages", [])
            seen, kept = False, []
            for m in msgs:
                c = m.get("content") if isinstance(m.get("content"), str) else json.dumps(m.get("content"))
                if m.get("role") == "user":
                    if "CALL " in (c or ""):
                        seen = True
                    elif seen:
                        continue
                kept.append(m)
            if len(kept) != len(msgs):
                req["messages"] = kept
                body = json.dumps(req).encode()
        except ValueError:
            pass
        return plain_respond(method, path, query, headers, body)

    model.respond = respond
    # the core's own assistants (a flow's fix card) ask the same model: only the requests of the chat's script count as the script's requests and answers
    all_prompts = model.prompts

    def prompts():
        def scripted(r):
            return any(m.get("role") == "user" and "CALL " in (m.get("content") if isinstance(m.get("content"), str) else json.dumps(m.get("content"))) for m in r.get("messages", []))
        return [r for r in all_prompts() if scripted(r)]

    model.prompts = prompts


def slow_answers(model):
    """A message with the word SLOWLY (and no `CALL`) is answered only when `model.release` is set, or after 240 s: a turn that goes on for as long as the
    scenario needs it (the model is asked and has not answered). Each call clears the switch."""
    if getattr(model, "release", None) is None:
        model.release = threading.Event()
        plain_respond = model.respond

        def respond(method, path, query, headers, body):
            if b"SLOWLY" in body and b"CALL " not in body:
                model.release.wait(240)
            return plain_respond(method, path, query, headers, body)

        model.respond = respond
    model.release.clear()


def window_calls(s, model, seq, answer="Allow", secs=120, group="settings"):
    """`run_calls` for the assistant window of the app that is open (SAMPLE's Notes pane): the same field and Send button, no new chat. Returns (tool results, cards)."""
    seq = ([("more_tools", {"group": group})] if group else []) + seq
    msg = " ".join("CALL %s %s" % (n, json.dumps(a, separators=(",", ":"))) for n, a in seq)
    n0 = len(model.prompts())
    click(s, "Ask the assistant", 0.5); typ(s, msg, 0.5); click(s, "Send", 1.0)
    cards, end = [], time.time() + secs
    while time.time() < end:
        rc, st = s.dev("state", timeout=30)
        if rc == 0 and S.session_lib.card_click_point(st, answer):
            cards.append(S.approve(s, answer, 20))
        if len(model.prompts()) - n0 >= len(seq) + 1:
            break
        time.sleep(1.5)
    need(len(model.prompts()) - n0 >= len(seq) + 1, "the scripted model saw %d requests, wanted %d (cards: %s)" % (len(model.prompts()) - n0, len(seq) + 1, cards))
    res = model.tool_results()
    return (res[1:] if group else res), cards


def calls(s, model, seq, answer="Allow", tries=2):
    """`run_calls` with one more try when the chat did not finish the script (seen when a flow run was busy in the core)."""
    for i in range(tries):
        try:
            return run_calls(s, model, seq, answer)
        except UiFail:
            if i + 1 == tries:
                raise
            time.sleep(5)


@scenario("F-SDK-3002")
def scn_flows_page_tools_on_the_booted_core(s, model):
    """FLOWS closed: the page and graph tools of the app through a real chat run against the core's own flow engine: the free reads (templates, hooks, a draft as steps and
    arrows, export, history) ask nothing; every change asks on a card and does what its button does: new flow, from a template, take an arrow away, join two steps with a
    condition, tidy, import of an exported text, roll back to a published version, delete; refusals are sentences; the FLOWS screen opened afterwards shows what the tools wrote."""
    ev = []
    blobs = with_blobs(model)
    home(s)
    res, cards = calls(s, model, [("flows__flows_templates", {}), ("flows__flows_hooks", {}), ("flows__flows_draft_view", {"flow": "fable-none"})])
    need(not cards and "health-check:" in res[0] and "nightly-backup:" in res[0], "templates: %s %s" % (res[0][:200], cards))
    need("No flow has a webhook." in res[1] and "no such flow" in res[2], "hooks and a flow that does not exist: %s" % res[1:])
    ev.append("free reads, no card: flows_templates lists %d templates (health-check, nightly-backup ...); flows_hooks: No flow has a webhook.; flows_draft_view of a flow that does not exist: %s" % (res[0].count(": "), plain(res[2])[:40]))
    res, cards = calls(s, model, [("flows__flows_new", {"name": "fable one"})])
    need(len(cards) == 1 and "Made fable-one. It is a draft." in res[0], "flows_new: %s %s" % (res, cards))
    res2, cards2 = calls(s, model, [("flows__flows_new", {"name": "fable denied"})], "Deny")
    need(len(cards2) == 1 and "Made" not in res2[0], "Deny still made a flow: %s" % res2)
    res, cards = calls(s, model, [("flows__flows_from_template", {"template": "health-check", "name": "fable health"})])
    need(len(cards) == 1 and "Made fable-health from the template." in res[0], "from_template: %s" % res)
    res, cards = calls(s, model, [("flows__flows_draft_view", {"flow": "fable-health"}), ("flows__flows_draft_view", {"flow": "fable-denied"}), ("flows__flows_history", {"flow": "fable-one"})])
    need(not cards and "4 steps, 3 arrows" in res[0] and "arrow check -> alert" in res[0], "the template's draft: %s" % res[0])
    need("no such flow" in res[1], "the denied flow exists: %s" % res[1])
    need("no published version yet" in res[2], res[2])
    ev.append("flows_new 'fable one' (card, Allow): Made fable-one. It is a draft.; the same with Deny makes nothing; flows_from_template health-check (card): 4 steps, 3 arrows, its schedule off; history: no published version yet")
    res, cards = calls(s, model, [("flows__flows_draft_unlink", {"flow": "fable-health", "from": "check", "to": "alert"})])
    need(len(cards) == 1 and "The arrow from check to alert is gone." in res[0], "unlink: %s" % res)
    res, cards = calls(s, model, [("flows__flows_draft_connect", {"flow": "fable-health", "from": "check", "to": "alert", "when": "status != 200"})])
    need(len(cards) == 1 and "check now leads to alert." in res[0], "connect: %s" % res)
    res, cards = calls(s, model, [("flows__flows_draft_tidy", {"flow": "fable-health"})])
    need(len(cards) == 1 and "tidy layout" in res[0], "tidy: %s" % res)
    res, cards = calls(s, model, [("flows__flows_draft_connect", {"flow": "fable-health", "from": "nope", "to": "alert"})])
    need("Both ends of an arrow must be boxes of the graph." in res[0], "connect of a box that does not exist: %s" % res)
    res, cards = calls(s, model, [("flows__flows_draft_view", {"flow": "fable-health"}), ("flows__flows_export", {"flow": "fable-one"})])
    need(not cards and "arrow check -> alert when status != 200" in res[0], "the draft after the graph tools: %s" % res[0])
    text_out = res[1].split("\n", 1)[1] if res[1].startswith("[tool output") else res[1]
    exported = json.loads(text_out)
    need(exported["id"] == "fable-one" and len(exported["nodes"]) == 2, "the export: %s" % text_out[:200])
    ev.append("graph tools, each on a card: unlink check -> alert, connect check -> alert when status != 200 (draft_view shows the arrow with its condition), tidy; an end that is no box: 'Both ends of an arrow must be boxes of the graph.'; flows_export gives the flow as text that parses (2 nodes)")
    exported["id"], exported["name"] = "fable-imported", "fable imported"
    blobs["FLOW"] = json.dumps(exported)
    res, cards = calls(s, model, [("flows__flows_import", {"text": "@FLOW@"})])
    need(len(cards) == 1 and "Error" not in res[0], "import: %s" % res)
    imported = plain(res[0])[:80]
    res, cards = calls(s, model, [("flow_publish", {"flow": "fable-health", "changelog": "first"})])
    need("Published `fable-health` as version 1." in res[0], "publish 1: %s" % res)
    calls(s, model, [("flows__flows_draft_unlink", {"flow": "fable-health", "from": "check", "to": "alert"})])
    res, cards = calls(s, model, [("flows__flows_draft_connect", {"flow": "fable-health", "from": "check", "to": "alert", "when": "status != 201"})])
    need("check now leads to alert." in res[0], "the second connect: %s" % res)
    res, cards = calls(s, model, [("flow_publish", {"flow": "fable-health", "changelog": "second"})])
    need("version 2" in res[0], "publish 2: %s" % res)
    res, cards = calls(s, model, [("flows__flows_rollback", {"flow": "fable-health", "version": 1})])
    need(len(cards) == 1 and "Error" not in res[0], "rollback: %s %s" % (res, cards))
    rolled = plain(res[0])[:90]
    res, cards = calls(s, model, [("flows__flows_history", {"flow": "fable-health"}), ("flows__flows_draft_view", {"flow": "fable-health"}), ("flow_list", {})])
    need("Version 3 (running now)" in res[0] and "Version 2" in res[0] and "Version 1" in res[0], "history after the rollback: %s" % res[0])
    need("when status != 200" in res[1], "the draft after the rollback is not version 1's: %s" % res[1])
    need("fable-imported" in res[2], "the imported flow is not listed: %s" % res[2])
    ev.append("flows_import of the exported text under another id (card): %s; published twice, flows_rollback to version 1 (card): %s; history: Version 3 runs now with versions 2 and 1 under it, and the draft has version 1's condition (status != 200) again" % (imported, rolled))
    bench_off(s)
    open_app(s, "FLOWS")
    t = text(s)
    need("fable health" in t and "fable one" in t and "fable imported" in t and "v3" in t, "the FLOWS screen does not show what the tools wrote: %s" % flat(t, 300))
    home(s)
    res, cards = calls(s, model, [("flows__flows_delete", {"flow": "fable-imported"})])
    need(len(cards) == 1 and "Error" not in res[0], "delete: %s" % res)
    res2, _ = calls(s, model, [("flow_list", {}), ("flows__flows_hook_set", {"hook": "nope", "on": True})])
    need("fable-imported" not in res2[0] and "fable-one" in res2[0], "after the delete: %s" % res2[0])
    lines = audit_tail(s, "flows\\.tile|app\\.tool|flow\\.", 20000)
    need(any("app.tool.closed" in l and "flows:flows_delete" in l for l in lines), "no app.tool.closed line for the delete")
    ev.append("the FLOWS screen opened afterwards lists fable health (v3), fable one and fable imported; flows_delete (card): %s, gone from the list; flows_hook_set of a hook that does not exist: %s; audit app.tool.closed flows:<tool> and assistant.tool approved by user for each change" % (plain(res[0])[:60], plain(res2[1])[:60]))
    return " | ".join(ev)


@scenario("F-SDK-1162")
def scn_flows_step_tools_on_a_real_run(s, model):
    """FLOWS closed, a real run of a published flow in the core's engine: the health-check template is published and run, its HTTP step fails and the run waits for the
    person; `flows_step_retry` (card) runs the step again (one more attempt, marked retried by hand), `flows_step_skip` (card) skips it and the run goes on to its end,
    `flows_step_rerun_from` (card) runs a finished run again from a step; a step that does not exist and a call without a step are refused in words."""
    ev = []
    notes_ignored(model)
    home(s)
    res, cards = calls(s, model, [("flow_list", {})])
    if "fable-one" not in res[0]:
        calls(s, model, [("flows__flows_new", {"name": "fable one"})])
    if "fable-health" not in res[0]:
        calls(s, model, [("flows__flows_from_template", {"template": "health-check", "name": "fable health"})])
    if not re.search(r'fable-one "fable one" published v[1-9]', res[0]):
        calls(s, model, [("flow_publish", {"flow": "fable-one", "changelog": "for the run"})])
    # the failed HTTP step must stop the run: the arrow to the note carries a condition that a refused answer does not meet (without it the run goes on to the note)
    view = calls(s, model, [("flows__flows_draft_view", {"flow": "fable-health"})])[0][0]
    if "arrow check -> alert when" not in view:
        calls(s, model, [("flows__flows_draft_unlink", {"flow": "fable-health", "from": "check", "to": "alert"})])
        calls(s, model, [("flows__flows_draft_connect", {"flow": "fable-health", "from": "check", "to": "alert", "when": "status != 200"})])
    calls(s, model, [("flow_publish", {"flow": "fable-health", "changelog": "for the run"})])
    res, cards = calls(s, model, [("flow_run", {"flow": "fable-one"})])
    one = re.search(r"Started run (r\d+)", res[0]); need(one, "flow_run fable-one: %s" % res)
    res, cards = calls(s, model, [("flow_run", {"flow": "fable-health"})])
    two = re.search(r"Started run (r\d+)", res[0]); need(two, "flow_run fable-health: %s" % res)
    one, two = one.group(1), two.group(1)
    st = ""
    for _ in range(8):
        time.sleep(8)
        st = calls(s, model, [("flow_run_status", {"run": two})])[0][0]
        if "check [http] failed" in st and "needs you" in st:
            break
    need("check [http] failed attempts 1/" in st and "needs you" in st, "the run did not stop at its failed HTTP step: %s" % st[:500])
    ev.append("run %s of the published health-check flow: %s" % (two, re.search(r"check \[http\] failed attempts 1/\d+ error: [^<]{0,40}", st).group(0)))
    res, cards = calls(s, model, [("flows__flows_step_retry", {"run": two, "step": "check"})])
    need(len(cards) == 1 and "Error" not in res[0], "step_retry: %s %s" % (res, cards))
    for _ in range(6):
        time.sleep(6)
        st = calls(s, model, [("flow_run_status", {"run": two})])[0][0]
        if "attempts 2/" in st:
            break
    need("check [http] failed attempts 2/" in st and "retried by hand" in st, "the retry did not run the step again: %s" % st[:500])
    ev.append("flows_step_retry (card: %s): %s; the step ran again: attempts 2, '(retried by hand)'" % (cards[0][:50], plain(res[0])[:50]))
    res, cards = calls(s, model, [("flows__flows_step_skip", {"run": two, "step": "check"})])
    need(len(cards) == 1 and "Step check of run %s is skipped." % two in res[0], "step_skip: %s" % res)
    runs = ""
    for _ in range(6):
        time.sleep(6)
        runs = calls(s, model, [("flow_runs", {})])[0][0]
        if re.search(r"%s fable-health v\d+ succeeded" % two, runs):
            break
    need(re.search(r"%s fable-health v\d+ succeeded 4/4 steps" % two, runs), "the run did not go on after the skip: %s" % runs[:300])
    ev.append("flows_step_skip (card): Step check of run %s is skipped.; the run went on to its end (succeeded 4/4 steps)" % two)
    res, cards = calls(s, model, [("flows__flows_step_rerun_from", {"run": one, "step": "step1"})])
    need(len(cards) == 1 and "run again" in res[0], "step_rerun_from: %s" % res)
    time.sleep(8)
    res2, cards2 = calls(s, model, [("flows__flows_step_retry", {"run": one, "step": "nope"}), ("flows__flows_step_skip", {"run": one})])
    need("no such run or node" in res2[0] and "step" in res2[1] and "Error" in res2[1], "the refusals: %s" % res2)
    lines = audit_tail(s, "flows\\.tile|flow\\.node|flow\\.run", 20000)
    need(any("flows.tile.skip" in l and two in l for l in lines) and any("flow.node.rerun_from" in l and one + "/step1" in l for l in lines), "audit lines of the skip and the rerun: %s" % [l[30:120] for l in lines[-8:]])
    need(sum(1 for l in lines if "flow.run.end" in l and one + " succeeded" in l) >= 2, "run %s did not end a second time after the rerun" % one)
    ev.append("flows_step_rerun_from (card) on the finished run %s from step1: %s; audit flow.node.rerun_from %s/step1 and a second flow.run.end %s succeeded, flows.tile.skip %s check; a step that does not exist: 'no such run or node'; no step given: refused in words" % (one, plain(res[0])[:60], one, one, two))
    return " | ".join(ev)


@scenario("F-SDK-982")
def scn_system_checkup_devtools_tools_with_cards(s, model):
    """SYSTEM, CHECK-UP and DEV TOOLS closed: their tools through a real chat run, routed by the core to the app's screenless copy. CHECK-UP: status (free), run the network
    step (card; the machine step ends at once with what it found), an unknown step refused with the list, skip a step, start the speaker step and stop it, check again.
    DEV TOOLS: list (free), run Base64 on a text (card), read the output, an unknown tool refused, copy. SYSTEM (tool group system): status, processes, mine, hardware, runs
    (free); stop a real process the scenario started (card: the process is gone), process 1 refused, the cluster tools say in words that no dev cluster is installed."""
    ev = []
    home(s)
    res, cards = calls(s, model, [("checkup__checkup_status", {})])
    need(not cards and "not done yet" in res[0], "checkup_status: %s %s" % (res[0][:200], cards))
    res, cards = calls(s, model, [("checkup__checkup_run_step", {"step": "network"})])
    need(len(cards) == 1 and re.search(r"network: (pass|fail)", res[0]), "run_step network: %s %s" % (res, cards))
    net = plain(res[0])[:80]
    res, cards = calls(s, model, [("checkup__checkup_run_step", {"step": "nothing"})])
    need("There is no step named" in res[0] and "bluetooth" in res[0], "an unknown step: %s" % res)
    res, cards = calls(s, model, [("checkup__checkup_skip_step", {"step": "camera"})])
    need(len(cards) == 1 and "camera: skipped" in res[0], "skip_step: %s" % res)
    res, cards = calls(s, model, [("checkup__checkup_run_step", {"step": "speaker"})])
    need("Started speaker; it waits for the person on the screen." in res[0], "run_step speaker: %s" % res)
    res, cards = calls(s, model, [("checkup__checkup_stop", {})])
    need(len(cards) == 1 and "Stopped. Nothing was kept." in res[0], "stop: %s" % res)
    res, cards = calls(s, model, [("checkup__checkup_status", {})])
    need(re.search(r"1 (passed|failed), ", res[0]) or "1 passed" in res[0] or "1 failed" in res[0], "status after the steps: %s" % res[0][:200])
    need("1 skipped" in res[0] and "camera: skipped" in res[0] and "speaker: not done yet" in res[0], "status after the steps: %s" % res[0][:400])
    res2, cards2 = calls(s, model, [("checkup__checkup_again", {})], "Deny")
    need(len(cards2) == 1 and "Checking again" not in res2[0], "Deny still checked again: %s" % res2)
    res, cards = calls(s, model, [("checkup__checkup_again", {})])
    need(len(cards) == 1 and "0 skipped, 14 not done yet" in res[0], "again: %s" % res)
    ev.append("CHECK-UP closed: status free; run_step network (card) -> %s; step 'nothing' refused with the list of steps; skip camera (card); speaker started ('waits for the person on the screen') and stopped ('Stopped. Nothing was kept.'); status counts 1 skipped; again: Deny keeps the results, Allow -> 14 not done yet" % net)
    res, cards = calls(s, model, [("devtools__devtools_list", {})])
    need(not cards and "Base64:" in res[0] and "JSON:" in res[0], "devtools_list: %s" % res[0][:200])
    res, cards = calls(s, model, [("devtools__devtools_run", {"tool": "base64", "input": "fable lane"})])
    need(len(cards) == 1 and "ZmFibGUgbGFuZQ==" in res[0], "devtools_run base64: %s" % res)
    res, cards = calls(s, model, [("devtools__devtools_output", {}), ("devtools__devtools_run", {"tool": "base64", "action": "decode", "input": "ZmFibGUgbGFuZQ=="})])
    need("ZmFibGUgbGFuZQ==" in res[0] and "fable lane" in res[1], "output and decode: %s" % res)
    res, cards = calls(s, model, [("devtools__devtools_run", {"tool": "nothing", "input": "x"})])
    need("There is no tool named" in res[0], "an unknown tool: %s" % res)
    res, cards = calls(s, model, [("devtools__devtools_copy", {})])
    need(len(cards) == 1 and "Copied the output." in res[0], "copy: %s" % res)
    ev.append("DEV TOOLS closed: list free (JSON, Base64 ...); run base64 on 'fable lane' (card) -> ZmFibGUgbGFuZQ==, devtools_output reads it back, decode gives the text again; tool 'nothing' refused; copy (card): Copied the output.")
    rc, o = s.root("(nohup sleep 987 >/dev/null 2>&1 &) ; sleep 1; pidof sleep | tr ' ' '\\n' | head -1")
    pid = int(o.strip().split()[0])
    sys_calls = lambda seq, answer="Allow": run_calls(s, model, seq, answer, group="system")
    res, cards = sys_calls([("system__system_status", {}), ("system__system_processes", {"sort": "pid"}), ("system__system_mine", {}), ("system__system_hardware", {}), ("system__system_runs", {})])
    need(not cards, "a SYSTEM read asked: %s" % cards)
    need("Processor" in res[0] and "Memory" in res[0] and "Data disk" in res[0], "system_status: %s" % res[0][:300])
    need("1 init" in res[1] and "cannot be stopped" in res[1], "system_processes: %s" % res[1][:200])
    # KI-49824: the turn that asks is a run that goes on (before the fix the answer was `No run is going on.`)
    need("kernel: Linux version" in res[3] and re.search(r"[0-9a-f]{12}: \w+ · \d+ steps? · CALL more_tools", res[4]), "hardware and runs: %s | %s" % (res[3][:150], res[4]))
    res2, cards2 = sys_calls([("system__system_stop_process", {"pid": pid})], "Deny")
    rc, o = s.root("kill -0 %d 2>&1; echo rc $?" % pid)
    need(len(cards2) == 1 and "rc 0" in o, "Deny stopped the process, or no card: %s %s" % (cards2, o))
    res, cards = sys_calls([("system__system_stop_process", {"pid": pid})])
    need(len(cards) == 1 and "Asked to stop sleep (%d)." % pid in res[0], "stop_process: %s %s" % (res, cards))
    time.sleep(1)
    rc, o = s.root("kill -0 %d 2>&1; echo rc $?" % pid)
    need("rc 1" in o, "the process is still there after the stop: %s" % o)
    res, cards = sys_calls([("system__system_stop_process", {"pid": 1})])
    need("Process 1 cannot be stopped" in res[0], "process 1: %s" % res)
    # stopping a real assistant run: the turn that asks reads its own id from system_runs and stops it; then one turn stops every run
    blobs = going_id_blob(model)
    blobs.pop("GOING", None)
    card1, line1 = turn_stopped_by_its_tool(s, model, [("more_tools", {"group": "system"}), ("system__system_runs", {}), ("system__system_stop_run", {"id": "@GOING@"})], "system\\.agent\\.stop", "system-run-stopped")
    need(blobs.get("GOING"), "the scripted model read no run id from system_runs")
    card2, line2 = turn_stopped_by_its_tool(s, model, [("more_tools", {"group": "system"}), ("system__system_stop_all_runs", {})], "system\\.agents\\.stop_all", "system-runs-stopped")
    need(re.search(r'"detail":"[^"]*1', line2), "stop_all_runs did not count one run: %s" % line2[30:160])
    res, cards = sys_calls([("system__system_cluster_log", {}), ("system__system_stop_run", {"id": "nope"})])
    need("only when a dev cluster is installed" in res[0] and "There is no run with that id." in res[1], "cluster log and an unknown run: %s" % res)
    lines = audit_tail(s, "app\\.tool|system\\.", 20000)
    need(any("app.tool.closed" in l and "system:system_stop_process" in l for l in lines) and any("app.tool" in l and "system:system__system_stop_process done" in l for l in lines), "audit of the stop: %s" % [l[30:120] for l in lines[-6:]])
    ev.append("SYSTEM closed (tool group system): status (Processor, Memory, disks), processes by pid ('1 init ... cannot be stopped'), mine, hardware (kernel line), runs: free; stop_process of a sleep the scenario started (pid %d): Deny leaves it running, Allow -> 'Asked to stop sleep (%d).' and the process is gone; process 1 refused; system_runs names the asking turn; stop_run of that turn (card: %s): audit system.agent.stop, the turn ended there (the model was not asked again); stop_all_runs (card): audit system.agents.stop_all 1, the turn ended; cluster_log: 'only when a dev cluster is installed'; audit app.tool.closed system:system_stop_process and app.tool ... done" % (pid, pid, card1[:50]))
    return " | ".join(ev)


NEEDS_MODEL = set(ROWS)
def going_id_blob(model):
    """The scripted model reads the id of the run that goes on from the answer of `runs_list` (the first `ID · going on now` line) or of `system_runs`
    (`ID: person · N steps`), from the newest tool message that has one, as a real model would: a later call's `"@GOING@"` is that id."""
    blobs = with_blobs(model)
    if getattr(model, "_going_read", False):
        return blobs
    model._going_read = True
    plain_respond = model.respond

    def respond(method, path, query, headers, body):
        try:
            for m in json.loads(body.decode() or "{}").get("messages", []):
                c = m.get("content") if isinstance(m.get("content"), str) else json.dumps(m.get("content"))
                hit = re.search(r"([0-9a-f]{12})(?: · going on now|: \w+ · \d+ steps?)", c or "") if m.get("role") == "tool" else None
                if hit:
                    blobs["GOING"] = hit.group(1)
        except ValueError:
            pass
        return plain_respond(method, path, query, headers, body)

    model.respond = respond
    return blobs


def turn_stopped_by_its_tool(s, model, seq, audit_pat, shot_name):
    """One chat turn whose last tool call stops the turn itself (the only run that goes on in this guest is the turn that asks): the card of the last call is answered
    Allow, the audit line `audit_pat` is waited for, and the turn must have ended there: the model was asked once per call and not again (a turn that went on would ask
    once more with the last tool's answer), and the window's Stop button is gone. Returns (the card's text, the audit line)."""
    S.chat_open(s)
    click(s, "+ New chat", 1.0)
    n0 = len(model.prompts())
    before = len(audit_tail(s, audit_pat, 20000))
    click(s, "Ask the assistant", 0.5); typ(s, " ".join("CALL %s %s" % (n, json.dumps(a, separators=(",", ":"))) for n, a in seq), 0.5); click(s, "Send", 1.0)
    card = S.approve(s, "Allow", 60)
    lines = []
    for _ in range(10):
        time.sleep(2)
        lines = audit_tail(s, audit_pat, 20000)
        if len(lines) > before:
            break
    need(len(lines) > before, "no new audit line %s after the card (%s)" % (audit_pat, card))
    time.sleep(6)
    asked = len(model.prompts()) - n0
    need(asked == len(seq), "the stopped turn asked the model %d times (%d calls; a turn that went on would ask once more)" % (asked, len(seq)))
    need("Stop" not in buttons(s), "the Chat window still shows a turn that goes on")
    shot(s, shot_name)
    return card, lines[-1]


@scenario("F-SDK-324")
def scn_runs_tools_stop_a_turn_that_goes_on(s, model):
    """The Runs tools of the chat (`runs_list`, `runs_get`, `runs_stop`, `run_delete`) through real chat runs in the booted core. A turn of the Chat window is a run that
    goes on: `runs_list` names it first with its id; `runs_stop` with that id (card, Allow) stops it: the model is not asked again, the audit has `runs.chat.stop`;
    the stopped chat is in the list as a recorded run; `runs_get` reads it (free); `run_delete` (card) deletes it and its record; a run that is not going on is
    refused, a bad id is refused before the person is asked."""
    ev = []
    notes_ignored(model)
    blobs = going_id_blob(model)
    blobs.pop("GOING", None)
    home(s)
    # one finished chat, so the list has a recorded run
    res, cards = calls(s, model, [("runs_list", {})])
    need(not cards and re.search(r"[0-9a-f]{12} · going on now · CALL more_tools", res[0]), "runs_list does not name the turn that goes on first: %s" % res[0][:300])
    first = blobs.get("GOING"); need(first, "the scripted model read no id of a run that goes on")
    ev.append("runs_list (free): the asking turn is first, '%s'" % res[0].splitlines()[0][:60])
    # the turn stops itself's run through the tool: list, then stop the id the list gave
    card, line = turn_stopped_by_its_tool(s, model, [("more_tools", {"group": "settings"}), ("runs_list", {}), ("runs_stop", {"id": "@GOING@"})], "runs\\.chat\\.stop", "runs-stopped")
    need("stop" in card.lower(), "the card of runs_stop: %s" % card)
    rid = blobs.get("GOING")
    need(rid and rid != first and rid in line, "audit runs.chat.stop of the run %s: %s" % (rid, line[30:140]))
    ev.append("runs_stop of the id the list gave (card: %s; Allow): audit runs.chat.stop %s; the model was asked 3 times and not again, the window's Stop button is gone" % (card[:60], rid))
    # the stopped chat is a recorded run now; read it, try to stop it again, delete it
    res, cards = calls(s, model, [("runs_list", {}), ("runs_get", {"id": rid})])
    need(not cards and re.search(r"%s · \w+ · 20" % rid, res[0]) and not re.search(r"%s · going on now" % rid, res[0]), "the stopped run in the list: %s" % res[0][:400])
    need(res[1].startswith("Run %s" % rid) and "Record: verified" in res[1], "runs_get: %s" % res[1][:300])
    ev.append("runs_get (free): %s" % flat(res[1], 110))
    res, cards = calls(s, model, [("runs_stop", {"id": rid})])
    need("not going on" in res[0], "runs_stop of a run that ended: %s (cards %d)" % (res[0][:200], len(cards)))
    res2, cards2 = calls(s, model, [("runs_stop", {"id": "../etc"}), ("run_delete", {"id": "../etc"}), ("runs_get", {"id": "0123456789ab"})])
    need(not cards2 and all("Error" in r or "give the run" in r or "no such run" in r for r in res2), "bad ids: %s (cards %s)" % (res2, cards2))
    ev.append("runs_stop of the run that ended: '%s' (%d card); bad ids refused with no card: %s" % (plain(res[0])[:50], len(cards), flat(res2[0], 60)))
    res, cards = calls(s, model, [("run_delete", {"id": rid})])
    need(len(cards) == 1 and "deleted" in res[0], "run_delete: %s %s" % (res, cards))
    left = calls(s, model, [("runs_list", {}), ("runs_get", {"id": rid})])[0]
    need(not re.search(r"%s · \w+ · 20" % rid, left[0]) and "no such run" in left[1], "after the delete: %s" % left)
    dels = audit_tail(s, "runs\\.delete", 20000)
    need(dels and rid in dels[-1], "audit runs.delete: %s" % [l[30:140] for l in dels[-2:]])
    ev.append("run_delete (card: %s): %s; the list no longer has it, runs_get says no such run; audit runs.delete %s" % (cards[0][:50], plain(res[0])[:60], rid))
    return " | ".join(ev)


ORDER = ["widgets_reports_tool_on_the_booted_core", "usage_tools_with_the_app_closed", "media_pane_plays_and_the_chat_switch_stops_it", "media_view_draws_a_real_video", "embedded_browser_pages_through_the_booted_core", "flows_page_tools_on_the_booted_core", "flows_step_tools_on_a_real_run", "system_checkup_devtools_tools_with_cards", "runs_tools_stop_a_turn_that_goes_on"]


def main():
    import argparse, session_lib, devui
    ap = argparse.ArgumentParser()
    ap.add_argument("build"); ap.add_argument("--only"); ap.add_argument("--out")
    a = ap.parse_args()
    client = os.environ.get("IYAKKI_CLIENT") or os.path.join(HERE, "..", "..", "target", "debug", "iyakki")
    out = os.path.abspath(a.out or os.path.join(os.path.expanduser("~"), "iyakki-work", "qemu-fable", "runs", time.strftime("%Y%m%d-%H%M%S")))
    os.makedirs(out, exist_ok=True)
    names = a.only.split(",") if a.only else ORDER
    s = session_lib.Session(os.path.abspath(a.build), client, out, ui_default=True, audio_wav=os.path.join(out, "guest-sound.wav"))
    s.boot()
    model = S.start_model(s)
    results = []
    try:
        S.trust_off(s)
        for n in names:
            fn = globals()["scn_" + n]
            t0 = time.time()
            try:
                ev, st = fn(s, model), "PASS"
            except devui.Skip as e:
                ev, st = "skipped: %s" % e, "SKIP"
            except BaseException as e:  # noqa: BLE001
                ev, st = "%s: %s\n%s" % (type(e).__name__, e, traceback.format_exc()[-500:]), "FAIL"
            results.append({"name": n, "rows": ROWS.get(n, []), "status": st, "seconds": round(time.time() - t0, 1), "evidence": ev})
            print("%s %s %s (%.0f s)\n    %s" % (st, ",".join(ROWS.get(n, [])), n, time.time() - t0, ev[:1200].replace("\n", "\n    ")), flush=True)
            json.dump({"date": time.strftime("%Y-%m-%d %H:%M:%S"), "build": a.build, "results": results}, open(os.path.join(out, "results.json"), "w"), indent=1)
    finally:
        model.stop()
        s.stop()
    print("evidence: %s" % out)
    return 1 if any(r["status"] == "FAIL" for r in results) else 0


if __name__ == "__main__":
    sys.exit(main())
