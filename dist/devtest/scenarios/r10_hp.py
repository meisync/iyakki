"""Round 10 device scenarios (lane hp-t7, HP Pavilion 16 on a 1920x1200 screen, no model on this machine): families of rows that no lane had run yet.
Families: app events heard live (SAMPLE, Events), the GIT app on a local clone (table, repository page, async reads), LAB at three sizes.
Nothing is installed, saved, sent or changed for good; a setting that is changed is changed back at once. Loaded by builtin_scenarios.load_python_scenarios."""
import re
import time

import devui
from devui import Skip, scenario


def group_tile(t, group, tile):
    t.dev.go_home()
    if t.dev.state().button("group " + group):
        t.dev.click("group " + group)
        time.sleep(1.2)
    if not devui.wait_button(t.dev, tile):
        raise Skip("no %s tile in the group %s" % (tile, group))
    t.dev.click(tile)
    time.sleep(2.5)


def heard(st):
    """The numbered lines of the Heard list of SAMPLE, Events: [(number, text, late)] in the order they are drawn."""
    out = []
    for _, _, tx in st.lines:
        m = re.match(r"#(\d+) (.*?)( \(late\))?$", tx.strip())
        if m:
            out.append((int(m.group(1)), m.group(2), bool(m.group(3))))
    return out


def open_events(t):
    group_tile(t, "Build", "SAMPLE")
    t.dev.wait_for(app="SAMPLE", timeout=15)
    t.dev.click("Events")
    time.sleep(2.0)
    return t.dev.state()


@scenario("r10-app-events-heard-live", devices=("real",), restore="time.seconds is put back to false; Home",
          proves=("F-SDK-212", "F-SDK-212b"),
          doc="SAMPLE, Events: leaving SAMPLE for another app and coming back is heard as `app sample background`, `app calendar background` and a new `app sample foreground` with numbers that follow each other; a changed setting is heard as `setting time.seconds` once for each change.")
def app_events_live(t):
    st = open_events(t)
    t.shot("events-start", st)
    h0 = heard(st)
    t.check("events: the Heard list holds numbered lines and the newest is SAMPLE in the front (`app sample foreground`)", bool(h0) and h0[-1][1] == "app sample foreground", "%r" % h0[-3:])
    n0 = h0[-1][0] if h0 else 0
    t.on_restore(lambda: t.dev.run(["config", "set", "time.seconds", "false"]), "time.seconds false")
    t.dev.run(["config", "set", "time.seconds", "true"])
    time.sleep(3.0)
    st1 = t.dev.state()
    h1 = heard(st1)
    t.shot("events-setting-on", st1)
    t.check("events: a setting changed on the device is heard once (`setting time.seconds`)", sum(1 for n, tx, _ in h1 if n > n0 and tx == "setting time.seconds") == 1, " | ".join("%d %s" % (n, tx) for n, tx, _ in h1 if n > n0))
    t.dev.run(["config", "set", "time.seconds", "false"])
    time.sleep(3.0)
    h2 = heard(t.dev.state())
    t.check("events: the change back is heard as a second line (two `setting time.seconds` after the start)", sum(1 for n, tx, _ in h2 if n > n0 and tx == "setting time.seconds") == 2, " | ".join("%d %s" % (n, tx) for n, tx, _ in h2 if n > n0))
    n1 = h2[-1][0]
    group_tile(t, "Ask & Create", "CALENDAR")
    t.dev.wait_for(app="Calendar", timeout=15)
    time.sleep(1.0)
    st = open_events(t)
    t.shot("events-after-round-trip", st)
    h3 = [x for x in heard(st) if x[0] > n1]
    names = [tx for _, tx, _ in h3]
    t.check("lifecycle: SAMPLE sent to the back is heard (`app sample background`)", "app sample background" in names, "%r" % names)
    t.check("lifecycle: CALENDAR sent to the back is heard (`app calendar background`)", "app calendar background" in names, "%r" % names)
    t.check("lifecycle: coming back is heard last as `app sample foreground`", bool(names) and names[-1] == "app sample foreground", "%r" % names)
    nums = [n for n, _, _ in h3]
    t.check("lifecycle: the numbers follow each other with no gap and none twice", bool(nums) and nums == list(range(nums[0], nums[0] + len(nums))), "%r" % nums)
    t.check("lifecycle: what happened while SAMPLE was away is marked late (the two background lines)", bool(h3) and all(late for _, tx, late in h3 if tx.endswith("background")), " ".join("%d%s%s" % (n, tx.replace("app ", "").replace(" background", "-bg").replace(" foreground", "-fg"), "L" if l else "") for n, tx, l in h3))
    t.dev.go_home()


def page_back(t):
    """The Back button of the page itself (the left one); the top bar has another Back at the right."""
    st = t.dev.state()
    b = min((b for b in st.buttons if b.label == "Back"), key=lambda b: b.x)
    t.dev.tap(b.x + b.w // 2, b.y + b.h // 2, label="Back (page)")


def git_open(t):
    group_tile(t, "Build", "GIT")
    t.dev.wait_for(app="GIT", timeout=15)
    time.sleep(1.5)


@scenario("r10-git-local-clone-tour", devices=("real",), restore="the repository page is left with Back; Home; nothing is fetched, pulled, pushed or written",
          proves=("F-SDK-1181", "F-SDK-1184"),
          doc="GIT on a local clone (hp-demo): the clone table sorts by its header and filters by words, the repository page lists the files and draws the README as Markdown, the commits are read on a thread (`Reading the commits...` first, the list after), a commit shows its message and diff, branches, the empty Issues/PRs page and Info say what they are, Copy clone URL says in words that the clone has no remote.")
def git_tour(t):
    git_open(t)
    st = t.dev.state()
    if not st.button("hp-demo"):
        raise Skip("no local clone called hp-demo on this machine")
    t.shot("table", st)
    t.check("table: the clone table has Name, Description and Branch headers and the clone hp-demo", all(st.button(n) for n in ("Name", "Description", "Branch", "hp-demo")))
    a0 = st.search(r"Name ([▲▼])")
    t.dev.click("Name")
    time.sleep(1.0)
    a1 = t.dev.state().search(r"Name ([▲▼])")
    t.check("table: a click on the Name header turns the sort arrow round (%s then %s)" % (a0 and a0.group(1), a1 and a1.group(1)), bool(a0 and a1 and a0.group(1) != a1.group(1)))
    t.dev.click("Name")
    time.sleep(0.8)
    t.dev.click("field")
    time.sleep(0.8)
    t.dev.text("zzzz")
    time.sleep(1.0)
    z = t.dev.state()
    t.shot("filter-none", z)
    t.check("filter: a word no clone has shows no row (hp-demo is gone from the table)", z.button("hp-demo") is None, z.text()[:200])
    for _ in range(4):
        t.dev.key("BackSpace")
    t.dev.text("hp-d")
    time.sleep(1.0)
    y = t.dev.state()
    t.shot("filter-hp-d", y)
    t.check("filter: the word `hp-d` finds hp-demo again", y.button("hp-demo") is not None)
    for _ in range(4):
        t.dev.key("BackSpace")
    time.sleep(0.8)
    t.check("filter: cleared, the clone is listed again", t.dev.state().button("hp-demo") is not None)
    t.dev.click("hp-demo")
    time.sleep(2.5)
    r = t.dev.state()
    t.shot("files-and-readme", r)
    t.check("repository: the page has its tabs Files, Commits, Branches, Issues/PRs and Info", all(r.button(n) for n in ("Files", "Commits", "Branches", "Issues/PRs", "Info")))
    t.check("repository: Files lists a.txt and README.md with their sizes", r.search(r"a\.txt") is not None and r.search(r"README\.md") is not None and r.search(r"\d+ B") is not None)
    t.check("repository: the README is drawn as Markdown (list points, no marks # and **)", r.search(r"•") is not None and r.search(r"\*\*bold\*\*") is None and r.search(r"# HP") is None)
    t.check("repository: the README has a Source and a Copy button", r.search(r"\bSource\b") is not None and r.search(r"\bCopy\b") is not None)
    seen_reading = False
    for _ in range(5):
        t.dev.run(["input", "click", "Commits"], retries=0)   # no pause: the read lasts about a second
        c = t.dev.state()
        if c.search(r"Reading the commits"):
            seen_reading = True
            t.shot("commits-reading", c)
            t.check("commits: while the read runs the page still answers (the tabs are on it)", c.button("Commits") is not None and c.button("Files") is not None)
            break
        time.sleep(3.0)
        page_back(t)
        time.sleep(3.0)   # the answer of a read is forgotten after two seconds
        t.dev.click("hp-demo")
        time.sleep(1.2)
    t.check("commits: the first look at the commits says `Reading the commits...` before the list is there (read on a thread)", seen_reading)
    for _ in range(10):
        time.sleep(1.0)
        c2 = t.dev.state()
        if c2.button("first") is not None:
            break
    t.shot("commits", c2)
    t.check("commits: the list shows the commit `first` with its id and author", c2.button("first") is not None and c2.search(r"dcfec18\s+Tester") is not None, c2.text()[-300:])
    t.check("commits: the reading line is gone once the list is there", c2.search(r"Reading the commits") is None)
    t.dev.click("first")
    time.sleep(2.0)
    d = t.dev.state()
    t.shot("commit-diff", d)
    t.check("commit: a click on it shows its files changed and the diff (`diff --git`, `+# HP demo`)", d.search(r"2 file\(s\)") is not None and d.search(r"diff --git") is not None and d.search(r"\+# HP demo") is not None)
    t.dev.click("Branches")
    time.sleep(1.5)
    b = t.dev.state()
    t.shot("branches", b)
    t.check("branches: BRANCHES AND TAGS lists main as the default branch with its commit", b.search(r"BRANCHES AND TAGS") is not None and b.search(r"default") is not None and b.search(r"\bmain\b") is not None and b.search(r"dcfec18") is not None)
    t.dev.click("Issues/PRs")
    time.sleep(1.5)
    i = t.dev.state()
    t.shot("issues", i)
    t.check("issues: the page says it is read-only and that issues live on the host", i.search(r"read-only") is not None and i.search(r"live on the host") is not None)
    t.dev.click("Info")
    time.sleep(1.5)
    n = t.dev.state()
    t.shot("info", n)
    t.check("info: Name, Default branch and the place on this computer are told", n.search(r"Default branch") is not None and n.search(r"On this computer") is not None and n.search(r"hp-demo") is not None)
    t.dev.click("Copy clone URL")
    time.sleep(1.0)
    k = t.dev.state()
    t.shot("copy-clone-url", k)
    t.check("copy: Copy clone URL on a clone with no remote says so in words", k.search(r"no remote address") is not None)
    page_back(t)
    time.sleep(1.5)
    t.check("back: Back returns to the clone table", t.dev.state().button("hp-demo") is not None and t.dev.state().app == "GIT")
    t.dev.go_home()


@scenario("r10-lab-three-sizes", devices=("real",), restore="the test surface is given back; Home; nothing is generated or asked",
          proves=("F-SDK-1064", "F-SDK-7424"),
          doc="LAB (the SDK app) on a 360x740, an 800x480 and a 1280x720 surface and at the real size: the Picture, Vision and Video tabs, Generate and Save picture are drawn and named at every size, nothing is cut off, and with no model the screen says so in words. (The older tile is not on the image: no comparison with it.)")
def lab_three_sizes(t):
    group_tile(t, "Ask & Create", "LAB")
    t.dev.wait_for(app="Lab", timeout=15)
    time.sleep(1.5)
    t.on_restore(t.dev.reset_size, "dev surface reset")
    for sz in [(360, 740), (800, 480), (1280, 720), None]:
        if sz:
            t.dev.set_size(sz[0], sz[1], seconds=300)
        else:
            t.dev.reset_size()
        time.sleep(1.5)
        st = t.dev.state()
        tag = "%dx%d" % sz if sz else "real"
        t.shot("lab-picture-" + tag, st)
        t.check("%s: LAB is in front with its three tabs Picture, Vision and Video named" % tag, st.app == "Lab" and all(st.button(n) for n in ("Picture", "Vision", "Video")), "%r" % [b.label for b in st.buttons][:12])
        t.check("%s: the Picture tab has Generate and Save picture" % tag, st.button("Generate") is not None and st.button("Save picture") is not None, "%r" % [b.label for b in st.buttons][:16])
        t.assert_no_overflow(st, "%s: Picture tab: nothing is drawn outside the screen" % tag)
        t.check("%s: with no picture model the screen says so in words" % tag, st.search(r"model") is not None)
        t.dev.click("Vision")
        time.sleep(1.0)
        v = t.dev.state()
        t.shot("lab-vision-" + tag, v)
        t.check("%s: the Vision tab draws its own controls and stays inside the screen" % tag, v.search(r"Vision") is not None and not v.cut)
        t.dev.click("Video")
        time.sleep(1.0)
        w = t.dev.state()
        t.shot("lab-video-" + tag, w)
        t.check("%s: the Video tab says Choose a video and names the Frames" % tag, w.search(r"Choose a video") is not None and w.search(r"Frames") is not None)
        t.dev.click("Picture")
        time.sleep(0.8)
    t.dev.go_home()


def chooser_names(st):
    return [w.name for w in st.widgets if w.role == "item"]


@scenario("r10-voice-file-chooser-own-folder", devices=("real",), restore="the chooser is cancelled; Home; nothing is chosen, read or saved",
          proves=("F-SDK-9965",),
          doc="VOICE, Read aloud, Open file: the chooser lists only the person's own folders (no path to type), Choose and Up are off at the top, a folder is entered by one click and `..` goes back, the search box narrows the list, Cancel and Esc close it and nothing is read.")
def voice_chooser(t):
    group_tile(t, "Ask & Create", "VOICE")
    t.dev.wait_for(app="Voice", timeout=15)
    time.sleep(1.0)
    if not t.dev.state().button("Open file"):
        raise Skip("no Open file button in VOICE")
    t.dev.click("Open file")
    time.sleep(1.5)
    st = t.dev.state()
    t.shot("chooser-top", st)
    names = chooser_names(st)
    t.check("chooser: the top lists the person's own folders (Documents/, Downloads/, Audio/ ...) and no folder above them", "Documents/" in names and "Downloads/" in names and ".." not in names, "%r" % names)
    t.check("chooser: Up and Choose are off at the top (nothing is chosen, no way above the own folder)", (st.widget("Up") is not None and "disabled" in st.widget("Up").flags) and (st.widget("Choose") is not None and "disabled" in st.widget("Choose").flags))
    t.check("chooser: the Search field has the focus and there is no path field", any(w.role == "field" and w.name == "Search" for w in st.widgets) and sum(1 for w in st.widgets if w.role == "field") == 1)
    t.dev.click("Documents/")
    time.sleep(1.2)
    d = t.dev.state()
    t.shot("chooser-documents", d)
    dn = chooser_names(d)
    t.check("chooser: one click on Documents/ enters it (a `..` row and the breadcrumb Documents)", ".." in dn and d.widget("Documents", "button") is not None, "%r" % dn)
    if len(dn) > 1:
        probe = next((n for n in dn if n != ".."), None)
        word = re.sub(r"[^A-Za-z0-9]", "", probe)[:4].lower() if probe else ""
        if word:
            t.dev.text(word)
            time.sleep(1.0)
            s = t.dev.state()
            t.shot("chooser-search", s)
            sn = chooser_names(s)
            t.check("chooser: typing `%s` in Search keeps %s and the list is not longer" % (word, probe), probe in sn and len(sn) <= len(dn), "%r" % sn)
            for _ in range(len(word)):
                t.dev.key("BackSpace")
            time.sleep(0.8)
    t.dev.click("..")
    time.sleep(1.2)
    t.check("chooser: `..` goes back to the top", "Documents/" in chooser_names(t.dev.state()))
    t.dev.click("Cancel")
    time.sleep(1.2)
    c = t.dev.state()
    t.shot("after-cancel", c)
    t.check("chooser: Cancel closes it, VOICE stays in front and no text was read in", c.widget("Cancel") is None and c.app == "Voice")
    t.dev.click("Open file")
    time.sleep(1.2)
    t.dev.key("Esc")
    time.sleep(1.2)
    e = t.dev.state()
    t.check("chooser: Esc closes it too and VOICE is still in front", e.widget("Cancel") is None and e.app == "Voice")
    t.dev.go_home()


@scenario("r10-sample-files-own-folder", devices=("real",), restore="Home; the Allow my Documents offer is never pressed; nothing is made, renamed or deleted",
          proves=("F-SDK-9965",),
          doc="SAMPLE, Files: the app is handed its own folder (audio, cache, document, download, photo, settings, temp, video), not the person's home, and offers `Allow my Documents` as a separate yes that this scenario does not press.")
def sample_own_folder(t):
    group_tile(t, "Build", "SAMPLE")
    t.dev.wait_for(app="SAMPLE", timeout=15)
    t.dev.click("Files")
    time.sleep(2.0)
    st = t.dev.state()
    t.shot("sample-files", st)
    names = [b.label for b in st.buttons]
    t.check("own folder: the list is the app's own folder (audio/, cache/, document/, download/, photo/, temp/, video/)", all(n in names for n in ("audio/", "cache/", "document/", "download/", "photo/", "temp/", "video/")), "%r" % names)
    t.check("own folder: the person's home folders (Documents/, Downloads/, Desktop/) are not listed", not any(n in names for n in ("Documents/", "Downloads/", "Desktop/", "Pictures/")))
    t.check("own folder: reaching the person's Documents is a separate offer (`Allow my Documents`), not pressed here", "Allow my Documents" in names)
    t.dev.go_home()


@scenario("r10-radio-sdk-opens-and-browses", devices=("real",), restore="Tamil is chosen again; the search is emptied; nothing is played; Home",
          proves=("F-SDK-8702",),
          doc="RADIO (the SDK app is the only one): opens in standby with nothing playing, the language list with counts, the station list with names and addresses, the transport buttons are named, the language search narrows the list, another language shows its own stations; nothing is played.")
def radio_browse(t):
    group_tile(t, "Media", "RADIO")
    t.dev.wait_for(app="Radio", timeout=15)
    time.sleep(1.5)
    st = t.dev.state()
    t.shot("radio-open", st)
    t.check("radio: opens in standby and says nothing is playing", st.search(r"STANDBY") is not None and st.search(r"Nothing is playing") is not None)
    items = [w for w in st.widgets if w.role == "item"]
    t.check("radio: the language list has counts (Tamil, Telugu, English ...) and My stations", all(any(w.name == n for w in items) for n in ("My stations", "Tamil", "Telugu", "English")) and all(w.value.isdigit() for w in items[:6]), "%r" % [(w.name, w.value) for w in items[:5]])
    t.check("radio: the transport buttons Previous, Play or stop and Next are named, and Search and Keep are there", all(st.widget(n, "button") is not None for n in ("Previous", "Play or stop", "Next")) and st.search(r"Search \(/\)") is not None and st.search(r"Keep \(a\)") is not None)
    t.check("radio: the station list shows names with their stream addresses (https://)", st.search(r"https://\S+") is not None)
    t.check("radio: the volume is shown in percent", st.search(r"VOLUME \d+%") is not None)
    t.on_restore(lambda: None, "language Tamil is chosen again below")
    t.dev.click("Search languages")
    time.sleep(0.6)
    t.dev.text("tel")
    time.sleep(1.0)
    s = t.dev.state()
    t.shot("radio-search-tel", s)
    names = [w.name for w in s.widgets if w.role == "item"]
    t.check("radio: typing `tel` in the language search leaves Telugu and fewer languages than before", "Telugu" in names and len(names) < len(items) // 2, "%r" % names)
    for _ in range(3):
        t.dev.key("BackSpace")
    time.sleep(0.8)
    t.check("radio: emptied, the whole list is back", len([w for w in t.dev.state().widgets if w.role == "item"]) >= len(items) - 2)
    t.dev.click("Telugu")
    time.sleep(1.5)
    g = t.dev.state()
    t.shot("radio-telugu", g)
    t.check("radio: choosing Telugu shows its stations (`Telugu ·` above the list) and still plays nothing", g.search(r"Telugu\s+·") is not None and g.search(r"Nothing is playing") is not None)
    t.dev.click("Tamil")
    time.sleep(1.2)
    t.check("radio: Tamil is chosen again and the app is still in standby", t.dev.state().search(r"Tamil\s+·") is not None and t.dev.state().search(r"STANDBY") is not None)
    t.dev.go_home()


@scenario("r10-runs-full-screen-records", devices=("real",), restore="the search is emptied, the first run is picked again, the Runs tab; Home; nothing is deleted or copied",
          proves=("F-SDK-330",),
          doc="RUNS (the SDK full screen is the only one): the runs list with each run's state, the picked run's record with its verified-hash line and the You, Time and Failed lines, another run replaces the record, the search narrows the list and the count line follows, Jobs and Runs tabs switch. Nothing is deleted.")
def runs_full(t):
    group_tile(t, "Build", "RUNS")
    t.dev.wait_for(app="Runs", timeout=15)
    time.sleep(1.5)
    st = t.dev.state()
    runs = [w for w in st.widgets if w.role == "item"]
    if len(runs) < 2:
        raise Skip("fewer than two runs on this machine")
    t.shot("runs", st)
    t.check("runs: the list shows each run with its state (failed, ...)", all(w.value for w in runs[:3]), "%r" % [(w.name, w.value) for w in runs[:3]])
    t.check("runs: the picked run's record says its hash chain is verified and shows the You line and a Time line", st.search(r"record verified") is not None and st.search(r"You: ") is not None and st.search(r"Time: first token") is not None)
    t.check("runs: Copy transcript, Delete run, Refresh and Filter are on the screen (none pressed)", all(st.widget(n, "button") is not None for n in ("Copy transcript", "Delete run", "Refresh")) and any(b.label.startswith("Filter") for b in st.buttons))
    total = re.search(r"(\d+) of (\d+)", st.text())
    first, second = runs[0], runs[1]
    t.dev.click(second.name)
    time.sleep(1.2)
    s2 = t.dev.state()
    t.shot("second-run", s2)
    t.check("runs: picking another run replaces the record (its You line)", s2.search(r"You: " + re.escape(second.name)) is not None)
    t.dev.click("Search")
    time.sleep(0.5)
    word = second.name.split()[-1]
    t.dev.text(word)
    time.sleep(1.0)
    s3 = t.dev.state()
    t.shot("search", s3)
    left = [w for w in s3.widgets if w.role == "item"]
    m = re.search(r"(\d+) of (\d+)", s3.text())
    t.check("runs: the search `%s` narrows the list and the count line follows (%s)" % (word, m and m.group(0)), len(left) < len(runs) or (m and total and m.group(1) != total.group(1)) or len(runs) == 1, "%r %r" % ([w.name for w in left], m and m.group(0)))
    for _ in range(len(word)):
        t.dev.key("BackSpace")
    time.sleep(0.8)
    t.dev.click(first.name)
    time.sleep(1.0)
    t.dev.click("Jobs")
    time.sleep(1.5)
    j = t.dev.state()
    t.shot("jobs", j)
    t.check("jobs: the Jobs tab replaces the runs list (no Copy transcript button) and the Runs tab is still there", j.widget("Copy transcript", "button") is None and j.widget("Runs", "button") is not None)
    t.dev.click("Runs")
    time.sleep(1.0)
    t.check("runs: back on the Runs tab the list is there again", len([w for w in t.dev.state().widgets if w.role == "item"]) >= len(runs) - 0)
    t.dev.go_home()


@scenario("r10-chat-is-the-sdk-chat-by-default", devices=("real",), restore="Home; nothing is typed, sent or chosen",
          proves=("F-SDK-3506",),
          doc="CHAT from Ask & Create opens the SDK Chat by default (no switch pressed): its named controls (+ New chat, Chats, My documents, Agent, Approvals, Read aloud, Model, message field, Send) and the empty-state offer of a free model are on the screen; nothing is pressed.")
def chat_default_sdk(t):
    group_tile(t, "Ask & Create", "CHAT")
    t.dev.wait_for(app="Chat", timeout=15)
    time.sleep(1.5)
    st = t.dev.state()
    t.shot("chat-default", st)
    names = [b.label for b in st.buttons]
    want = ["+ New chat", "message field", "Send"]
    t.check("chat: the SDK Chat's controls are named on the screen (+ New chat, message field, Send)", all(n in names for n in want), "%r" % names[:20])
    t.check("chat: the switches say their state in their names (Agent, Approvals, Read aloud, My documents, Chats)", all(any(n.startswith(p) for n in names) for p in ("Agent:", "Approvals:", "Read aloud:", "My documents:", "Chats:")), "%r" % names[:20])
    t.check("chat: a Model chooser button is there", any(n.startswith("Model") for n in names))
    t.check("chat: with no model the page offers one (Try a free model) and sends nothing by itself", "Try a free model" in names)
    t.dev.go_home()
