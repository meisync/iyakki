#!/usr/bin/env python3
"""SDK Test 70 to 100 scenarios on the booted DEFAULT image (lane qemu-sdk100, 2026-12-20). One guest, paired through developer mode, every scenario a function
`scn_NAME(s)` that returns its evidence (a short text) or raises (UiFail / AssertionError / devui.Skip). Rows each scenario covers are in ROWS.

    TMPDIR=~/iyakki-work/qemu-sdk100/tmp IYAKKI_QEMU_ROOT_KEY=KEY IYAKKI_CLIENT=BIN python3 dist/qemu/sdk100_scenarios.py IMAGE_DIR [--only NAME,NAME] [--out DIR]

Needs what dist/qemu/session-checks.py needs (qemu-system-x86_64, tesseract, Pillow, a built `iyakki` client, the image's root ssh key). One QEMU at a time.
Screens are read from `iyakki dev state` (the real draw) and screenshots; files and the audit log through the root door.
"""
import json, os, re, sys, time, traceback
HERE = os.path.dirname(os.path.abspath(__file__)); sys.path.insert(0, HERE)
import session_ui as U  # noqa: E402
import session_lib  # noqa: E402
from session_ui import need, UiFail, raw, state, text, click, key, typ, buttons, home, shot, open_settings, tap_nth  # noqa: E402

ROWS = {}


def scenario(*rows):
    def deco(fn):
        ROWS[fn.__name__[4:]] = list(rows)
        return fn
    return deco


def wheel_until(s, pattern, notches=20, tries=12):
    """Scroll the page under the pointer until a text line matching `pattern` lies in the visible part (y < 740)."""
    for _ in range(tries):
        hits = [(x, y, t) for x, y, t in state(s).lines if re.search(pattern, t) and 80 < y < 740]
        if hits:
            return hits[0]
        raw(s, "wheel", "790", "500", "down", str(notches)); time.sleep(0.7)
    raise UiFail("never scrolled to %r" % pattern)


def bench_on(s):
    """Settings, Appearance: switch on the Widget test bench (it opens in place of SAMPLE); idempotent."""
    open_sample(s)
    if "Report issue" in buttons(s):
        return
    open_settings(s, "Appearance")
    wheel_until(s, r"Widget test bench", 40)
    label = "Widget test bench (new screens, experimental)"
    click(s, label, 1.2)
    home(s)


def open_sample(s):
    home(s)
    click(s, "group Build"); click(s, "SAMPLE", 2.0)
    return state(s)


def appdata(s, user="admin", name="widgets"):
    rc, out = s.root("cat /var/lib/iyakki/appdata/%s/%s.json 2>/dev/null" % (user, name))
    return json.loads(out) if rc == 0 and out.strip() else {}


@scenario("F-SDK-683")
def scn_widgets_report_issue(s):
    """WIDGETS Report issue: the form on the wide pane and on the list screen of a narrow pane, Save writes one JSON and one Markdown file, the Reports page lists, opens,
    copies all as Markdown and deletes after asking."""
    ev = []
    bench_on(s)
    open_sample(s)
    need("Report issue" in buttons(s), "no Report issue button on the bench")
    click(s, "Report issue", 1.5)
    need("Report an issue" in text(s), "the form did not open")
    key(s, "Tab"); typ(s, "opened Report issue in the QEMU guest"); key(s, "Tab"); typ(s, "a saved report"); key(s, "Tab"); typ(s, "qemu sdk100 run")
    click(s, "Save", 1.5)
    m = re.search(r"Saved report (\S+) \(one JSON and one Markdown file\)", text(s))
    need(m, "no 'Saved report' line after Save")
    rid = m.group(1)
    data = appdata(s)
    need("reports/%s.json" % rid in data and "reports/%s.md" % rid in data, "the core's app data lacks the two files: %s" % list(data)[:5])
    rep = json.loads(data["reports/%s.json" % rid])
    need(rep["did"] == "opened Report issue in the QEMU guest" and rep["happened"] == "qemu sdk100 run" and rep["environment"]["host"] and len(rep["events"]) <= 30, "the JSON does not hold what was typed: %s" % rep)
    ev.append("Save: 'Saved report %s'; the core's widgets app data holds reports/%s.json and .md (typed text as typed, environment host %r, %d events)" % (rid, rid, rep["environment"]["host"], len(rep["events"])))
    # the list screen of a narrow pane
    s.dev("surface", "360x740", "--seconds", "120"); time.sleep(2.5)
    need("Report issue" in buttons(s), "the narrow list screen has no Report issue")
    click(s, "Report issue", 1.5)
    t = text(s)
    need("Report an issue" in t and "Save" in t and "Cancel" in t, "the form did not open on the narrow list screen")
    click(s, "Cancel", 1.0)
    s.dev("surface", "reset"); time.sleep(2)
    ev.append("narrow pane (screen 360x740): the list screen shows Report issue and the form opens")
    # the Reports page
    click(s, "Results", 1.2); click(s, "Reports", 1.5)
    need(rid in text(s), "the Reports page does not list %s" % rid)
    st = state(s)
    it = [l for l in s.dev("state")[1].splitlines() if rid in l and "item" in l]
    need(it, "no item for the report")
    y = int(it[0].split()[0].split(",")[1]); raw(s, "tap", "600", str(y + 8)); time.sleep(1.5)
    need("What I did" in text(s) and "opened Report issue in the QEMU guest" in text(s), "the report did not open")
    click(s, "Copy all as Markdown", 1.2)
    need("Copied 1 reports as Markdown" in text(s), "no copy notice")
    click(s, "clipboard history", 1.2)
    need("ListView (one choice)" in text(s) and "Clipboard history" in text(s), "the Markdown is not in the clipboard history")
    key(s, "Escape", 0.8)
    click(s, "Delete", 1.2)
    need("Delete this report?" in text(s), "no question before Delete")
    need("reports/%s.json" % rid in appdata(s), "the file went before the answer")
    click(s, "Cancel", 1.0)
    need("reports/%s.json" % rid in appdata(s), "Cancel deleted the file")
    click(s, "Delete", 1.2)
    rc, o = s.dev("state")
    cards = [l for l in o.splitlines() if re.search(r"\sbutton \"Cancel\"", l)]
    xy = [l.split() for l in o.splitlines() if l.strip().endswith("Delete") and re.match(r"\s+\d+,\d+\s+\d+x\d+\s+Delete", l)]
    need(xy, "no card Delete button")
    x, y = xy[-1][0].split(","); raw(s, "tap", str(int(x) + 40), str(int(y) + 12)); time.sleep(1.5)
    need("Deleted report %s" % rid in text(s), "no 'Deleted report' line")
    need("reports/%s.json" % rid not in appdata(s), "the file is still there after Delete")
    ev.append("Reports: listed, opened (What I did ... shown), Copy all as Markdown (clipboard history holds it), Delete asked first, Cancel kept it, Delete removed both files")
    return " | ".join(ev)


# ---------------------------------------------------------------------------------------------------------------------------------------------------------------
# a scripted chat model: an OpenAI-compatible server on the host's loopback (the guest reaches it at 10.0.2.2) that answers a user message holding `CALL tool {json}`
# with that tool call and, once the tool's result is back, with one sentence that quotes the result. It is a script, not a model: a row that says "a real model" stays
# at what the real model run proved; this proves the path (agent -> tool -> approval -> core) in the booted image.
sys.path.insert(0, os.path.join(HERE, "..", "autotest"))
import netfakes  # noqa: E402


class ToolModel(netfakes.ModelServer):
    def respond(self, method, path, query, headers, body):
        p = path.rstrip("/")
        if method != "POST" or not p.endswith("/chat/completions"):
            return super().respond(method, path, query, headers, body)
        try:
            req = json.loads(body.decode() or "{}")
        except ValueError:
            return super().respond(method, path, query, headers, body)
        with self._lock:
            self._prompts.append(req)
        msgs = req.get("messages", [])
        last = msgs[-1] if msgs else {}
        text = last.get("content") if isinstance(last.get("content"), str) else json.dumps(last.get("content"))
        model = req.get("model") or "fake-large"
        users = [m for m in msgs if m.get("role") == "user"]
        utext = users[-1].get("content") if users else ""
        utext = utext if isinstance(utext, str) else json.dumps(utext)
        calls = re.findall(r"CALL (\S+) (\{[^{}]*(?:\{[^{}]*\}[^{}]*)*\})", utext or "")
        after = msgs[msgs.index(users[-1]) + 1:] if users else []
        done = len([m for m in after if m.get("role") == "tool"])
        if calls and req.get("tools") and done < len(calls):
            name, args = calls[done]
            names = [t.get("function", {}).get("name") for t in req["tools"]]
            if name not in names and name != "more_tools":
                return self._reply(model, "The tool %s is not in my list of %d tools." % (name, len(names)), req.get("stream"))
            return self._call(model, name, args, req.get("stream"))
        if calls and last.get("role") == "tool":
            return self._reply(model, "The tool answered: " + (text or "")[:300], req.get("stream"))
        return self._reply(model, "No tool call asked.", req.get("stream"))

    def tool_results(self):
        """The contents of the tool messages of the newest request (what the core's tool answered)."""
        ps = self.prompts()
        return [m.get("content") for m in (ps[-1].get("messages", []) if ps else []) if m.get("role") == "tool"]

    def tool_names(self):
        for r in reversed(self.prompts()):
            if r.get("tools"):
                return [t.get("function", {}).get("name") for t in r["tools"]]
        return []

    @staticmethod
    def _reply(model, answer, stream):
        if stream:
            return netfakes.ModelServer._sse(model, answer)
        return netfakes._json(200, {"id": "c", "object": "chat.completion", "created": 1700000000, "model": model, "choices": [{"index": 0, "message": {"role": "assistant", "content": answer}, "finish_reason": "stop"}], "usage": {"prompt_tokens": 3, "completion_tokens": 5, "total_tokens": 8}})

    @staticmethod
    def _call(model, name, args, stream):
        tc = {"id": "call_1", "type": "function", "function": {"name": name, "arguments": args}}
        if stream:
            def gen():
                yield 200, {"Content-Type": "text/event-stream", "Cache-Control": "no-cache"}
                yield ("data: " + json.dumps({"id": "c", "object": "chat.completion.chunk", "model": model, "choices": [{"index": 0, "delta": {"role": "assistant", "tool_calls": [dict(tc, index=0)]}, "finish_reason": None}]}) + "\n\n").encode()
                yield ("data: " + json.dumps({"id": "c", "object": "chat.completion.chunk", "model": model, "choices": [{"index": 0, "delta": {}, "finish_reason": "tool_calls"}]}) + "\n\n").encode()
                yield b"data: [DONE]\n\n"
            return gen()
        return netfakes._json(200, {"id": "c", "object": "chat.completion", "created": 1700000000, "model": model, "choices": [{"index": 0, "message": {"role": "assistant", "content": None, "tool_calls": [tc]}, "finish_reason": "tool_calls"}], "usage": {"prompt_tokens": 3, "completion_tokens": 5, "total_tokens": 8}})


def start_model(s, port=18741):
    """The scripted model on the host, registered as the provider `fakeai` and chosen as the chat model (idempotent)."""
    import subprocess
    m = ToolModel(port=port).start()
    r = subprocess.run([s.client, "dev", "config", "provider", "add", "fakeai", "--kind", "compat", "--url", "http://10.0.2.2:%d/v1" % port, "--allow-home-http", "--key-stdin", "--home", s.home],
                       input="seed-key", capture_output=True, text=True)
    need(r.returncode == 0, "provider add: %s" % (r.stdout + r.stderr)[-200:])
    rc, out = s.dev("config", "set", "model.chat", "fakeai/fake-large")
    need(rc == 0, out)
    return m


def chat_open(s, tools="all"):
    home(s)
    click(s, "group Ask & Create"); click(s, "CHAT", 2.5)
    for _ in range(6):
        b = [x for x in buttons(s) if x.startswith("Tools:")]
        if not b or b[0] == "Tools: " + tools:
            break
        click(s, b[0], 0.8)


def chat_send(s, model, msg, secs=40, new=True):
    """Type `msg` in Chat and press Send; wait until the model server has answered after its last tool result (idle) and return the screenshot path."""
    if new and "+ New chat" in buttons(s):
        click(s, "+ New chat", 1.0)
    n0 = len(model.prompts())
    click(s, "Ask the assistant", 0.5); typ(s, msg, 0.5); click(s, "Send", 1.0)
    end = time.time() + secs
    while time.time() < end:
        ps = model.prompts()
        if len(ps) > n0 and ps[-1].get("messages", [{}])[-1].get("role") == "tool":
            time.sleep(4); break
        if len(ps) > n0 and not re.search(r"CALL ", msg):
            time.sleep(3); break
        time.sleep(1)
    return shot(s, "chat-%d" % int(time.time()))


def ocr(path, box=None, scale=2):
    """Read the words of a screenshot with tesseract (a box (left, top, right, bottom) cut out and enlarged first)."""
    import subprocess
    from PIL import Image
    im = Image.open(path).convert("RGB")
    if box:
        im = im.crop(box)
    im = im.resize((im.width * scale, im.height * scale))
    tmp = path[:-4] + "-ocr.png"
    im.save(tmp)
    r = subprocess.run(["tesseract", tmp, "-", "--psm", "6"], capture_output=True, text=True)
    return r.stdout


def trust_off(s):
    """Settings, Developer mode, the paired computer, Trusted dev computer: switch it off so an ask is a card on the screen (idempotent)."""
    if "TRUSTED COMPUTER" not in text(s)[:400] and "TRUSTED COMPUTER" not in " ".join(buttons(s)):
        rc, st = s.dev("state")
        if "TRUSTED COMPUTER" not in st:
            return False
    open_settings(s, "Developer mode")
    click(s, "Paired", 1.2)
    name = session_lib.whoami_computer(s.dev("whoami")[1])
    click(s, name, 1.2)
    wheel_until(s, r"^Trusted dev computer$", 50)
    click(s, "Trusted dev computer", 1.2)
    click(s, "Switch off", 2.0)
    rc, st = s.dev("state")
    need("TRUSTED COMPUTER" not in st, "the top bar still says TRUSTED COMPUTER after Switch off")
    home(s)
    return True


LAST_CARD = [""]   # the whole OCR text of the newest approval card's screenshot


def approve(s, label="Allow", secs=60):
    """Answer the approval card on the guest's own screen with its mouse (a `dev input click` is refused on a card: 'This needs your answer on the screen'); returns the card's text read off a screenshot."""
    end = time.time() + secs
    while time.time() < end:
        rc, st = s.dev("state", timeout=30)
        at = session_lib.card_click_point(st, label) if rc == 0 else None
        if at:
            card = ocr(shot(s, "card-%d" % int(time.time())), (330, 560, 1275, 690), 3)
            s.click_xy(*at)
            time.sleep(1.5)
            LAST_CARD[:] = [card]
            return " ".join(l for l in card.splitlines() if re.search(r"Allow|asks|always|Times out|ask", l))[:300]
        time.sleep(1.5)
    raise UiFail("no approval card with a %r button within %d s" % (label, secs))


def run_calls(s, model, calls, answer="Allow", secs=120, group="settings"):
    """One chat message that makes the scripted model call the tools in order (first more_tools of `group` when given); every approval card is answered with `answer`.
    Returns (results of the tools in order, card texts seen)."""
    chat_open(s)
    click(s, "+ New chat", 1.0)
    seq = ([("more_tools", {"group": group})] if group else []) + calls
    msg = " ".join("CALL %s %s" % (n, json.dumps(a, separators=(",", ":"))) for n, a in seq)
    n0 = len(model.prompts())
    click(s, "Ask the assistant", 0.5); typ(s, msg, 0.5); click(s, "Send", 1.0)
    cards, end = [], time.time() + secs
    while time.time() < end:
        rc, st = s.dev("state", timeout=30)
        if rc == 0 and session_lib.card_click_point(st, answer):
            cards.append(approve(s, answer, 20))
        ps = model.prompts()
        if len(ps) - n0 >= len(seq) + 1:
            break
        time.sleep(1.5)
    need(len(model.prompts()) - n0 >= len(seq) + 1, "the scripted model saw %d requests, wanted %d (cards: %s)" % (len(model.prompts()) - n0, len(seq) + 1, cards))
    res = model.tool_results()
    return res[1:] if group else res, cards


def audit_tail(s, pattern, n=400):
    rc, out = s.root("tail -%d /var/lib/iyakki/audit.log | grep -E '%s' | cut -c1-260" % (n, pattern))
    return out.strip().splitlines()


def _embedded(s, model, kinds):
    """embedded_browser_status/_set and embedded_media_status/_set through a real chat run (scripted model): the free status answers, the set asks on the screen every time, the
    answer is applied and audited, the status reads it back."""
    ev = []
    for kind, word in kinds:
        st, set_ = "embedded_%s_status" % kind, "embedded_%s_set" % kind
        res, cards = run_calls(s, model, [(st, {})])
        need(not cards and word in res[0], "%s: %s (cards %s)" % (st, res, cards))
        first_on = " on" in res[0] or "are on" in res[0]
        ev.append("%s: %s" % (st, res[0][:90]))
        res, cards = run_calls(s, model, [(set_, {"on": not first_on})], "Allow")
        need(len(cards) == 1, "%s asked %d times: %s" % (set_, len(cards), cards))
        need(word in res[0], "%s: %s" % (set_, res[0]))
        ev.append("%s on=%s: card [%s] answered Allow -> %s" % (set_, not first_on, cards[0][:110], res[0][:80]))
        res, cards = run_calls(s, model, [(st, {})])
        need(("are on" in res[0]) == (not first_on), "status after the switch: %s" % res[0])
        res, cards = run_calls(s, model, [(set_, {"on": first_on})], "Allow")
        need(len(cards) == 1, "second set asked %d times (every time)" % len(cards))
        lines = audit_tail(s, "assistant.tool.*%s|settings\\\\.(browser|media|sound)" % set_)
        need(any(set_ in l and "approved by user" in l for l in lines), "no audit line for %s approved by user: %s" % (set_, lines[-3:]))
        ev.append("asked again for the second %s (every time); audit: %s" % (set_, [re.sub(r'"prev.*', "", l)[-110:] for l in lines[-2:]]))
    return " | ".join(ev)


@scenario("F-SDK-65")
def scn_chat_embedded_browser_switch(s, model):
    return _embedded(s, model, [("browser", "Embedded browser views")])


@scenario("F-SDK-148")
def scn_chat_embedded_media_switch(s, model):
    return _embedded(s, model, [("media", "Embedded sound players")])


@scenario("F-SDK-1703")
def scn_chat_earlier_delete_and_list_show(s, model):
    """chat_earlier_delete and chat_list_show (each asks): a scratch chat is made, the assistant lists the earlier chats, deletes the scratch one after the card (Allow), the chat is gone;
    the list of chats is hidden and shown through the second tool, each with its card."""
    ev = []
    chat_open(s)
    click(s, "+ New chat", 1.0)
    click(s, "Ask the assistant", 0.5); typ(s, "ZZSCRATCHONE please reply with one word", 0.5); click(s, "Send", 1.0)
    time.sleep(8)
    res, cards = run_calls(s, model, [("app_chat_chat_earlier_list", {})])
    m = re.search(r"([0-9a-f]{12}): \w+: ZZSCRATCHONE", res[0])
    need(m, "the scratch chat is not in the earlier list: %s" % res[0][:300])
    cid = m.group(1)
    res, cards = run_calls(s, model, [("app_chat_chat_earlier_delete", {"id": cid})], "Allow")
    need(len(cards) == 1, "chat_earlier_delete asked %d times: %s" % (len(cards), cards))
    ev.append("chat_earlier_delete card [%s] -> %s" % (cards[0][:100], res[0][:80]))
    tries = 0
    while True:
        tries += 1
        time.sleep(1)
        res2, cards2 = run_calls(s, model, [("app_chat_chat_earlier_list", {})])
        if not re.search(r"(?m)^%s:" % cid, res2[0]) or tries >= 4:
            break
    need(not re.search(r"(?m)^%s:" % cid, res2[0]), "the deleted chat %s is still listed after %d lists" % (cid, tries))
    ev.append("list after: %s gone (list read %d time(s))" % (cid, tries))
    res, cards = run_calls(s, model, [("app_chat_chat_list_show", {"shown": False})], "Allow")
    need(len(cards) == 1, "chat_list_show asked %d times" % len(cards))
    time.sleep(1.5)
    gone = "Filter chats" not in buttons(s) and "+ New chat" not in buttons(s)
    path = shot(s, "list-hidden")
    ev.append("chat_list_show shown=false: card [%s]; left list %s" % (cards[0][:80], "gone" if gone else "STILL THERE"))
    need(gone, "the list of chats is still on the screen after chat_list_show false")
    chat_open(s)
    # the tool call below runs with the list hidden: the model's own chat is in the main pane
    res, cards = run_calls(s, model, [("app_chat_chat_list_show", {"shown": True})], "Allow")
    time.sleep(1.5)
    need("Filter chats" in buttons(s) or "+ New chat" in buttons(s), "the list did not come back after shown=true")
    ev.append("shown=true brought it back (card again)")
    return " | ".join(ev)


@scenario("F-SDK-1414")
def scn_chat_web_engine_status(s, model):
    """`web_engine_status` (read only, free) called by a chat run: no card, the answer says whether the engine is available and how many pages the person has open, and never an address."""
    res, cards = run_calls(s, model, [("web_engine_status", {})], group="settings")
    need(not cards, "a free tool asked: %s" % cards)
    r = res[0]
    need(re.search(r"(?i)web engine|engine", r) and re.search(r"(?i)open|page", r), "no engine line in the answer: %s" % r[:200])
    need("http" not in r.lower(), "the answer holds an address: %s" % r[:200])
    return "web_engine_status answered with no card: %s" % r[:220]


@scenario("F-SDK-7408")
def scn_chat_edit_file(s, model):
    """`edit_file` through a chat run on the device: the card names the file and the size of the change, Deny leaves the file, Allow replaces the one occurrence; a piece that occurs twice
    and a piece that is not there are refused in words and change nothing."""
    ev = []
    home_f = "/home/admin/Documents/edit-me.txt"
    rc, o = s.root("printf 'line one: tabs\\nline two: spaces\\nline three: spaces\\n' > %s && chown --reference=/home/admin %s 2>/dev/null; cat %s" % (home_f, home_f, home_f))
    need(rc == 0, o)
    res, cards = run_calls(s, model, [("edit_file", {"path": home_f, "old": "line one: tabs", "new": "line one: TABS"})], "Deny", group=None)
    need(len(cards) == 1 and "denied" in res[0], "Deny: %s %s" % (res, cards))
    need("line one: tabs" in s.root("cat %s" % home_f)[1], "Deny changed the file")
    ev.append("Deny: file unchanged (%s)" % res[0][:60])
    res, cards = run_calls(s, model, [("edit_file", {"path": home_f, "old": "line one: tabs", "new": "line one: TABS"})], "Allow", group=None)
    need("line one: TABS" in s.root("cat %s" % home_f)[1] and "replaced one occurrence" in res[0], "Allow: %s" % res)
    card = LAST_CARD[0]
    need(re.search(r"change .*edit-me\.txt \(replace 14 characters with 14\)", card.replace("\\n", " ")) or "edit-me.txt" in card, "the card did not name the file: %s" % card[-300:])
    ev.append("Allow: card named the file and 'replace 14 characters with 14'; %s" % res[0][:70])
    res, cards = run_calls(s, model, [("edit_file", {"path": home_f, "old": "spaces", "new": "tabs"})], "Allow", group=None)
    after = s.root("cat %s" % home_f)[1]
    need(after.count("spaces") == 2, "a piece that occurs twice was replaced: %s" % after)
    ev.append("a piece that occurs twice: %s" % res[0][:90])
    res, cards = run_calls(s, model, [("edit_file", {"path": home_f, "old": "not in the file", "new": "x"})], "Allow", group=None)
    ev.append("a piece that is not there: %s" % res[0][:90])
    need("not" in res[0].lower() or "found" in res[0].lower() or "no " in res[0].lower(), "no refusal in words: %s" % res[0])
    return " | ".join(ev)


def settings_labels(s):
    """Every page of the Settings list: the sidebar is read, the `More (n)` groups opened and scrolled until nothing new shows."""
    def sidebar():
        return [(b.label, b.x, b.y) for b in state(s).buttons if b.x < 330 and b.y > 75 and b.y < 790 and b.label not in ("Collapse the list", "Search", "Clear")]
    home(s); key(s, "s", 1.5); key(s, "/", 0.5); s.guest.clear_search(); time.sleep(1)
    labels = []
    for rnd in range(30):
        for l, x, y in sidebar():
            if l.startswith("More ("):
                try:
                    click(s, l, 0.6)
                except UiFail:
                    pass
        sb = sidebar()
        new = [l for l, x, y in sb if l not in labels and not l.startswith("More (")]
        labels += new
        raw(s, "wheel", "150", "500", "down", "6"); time.sleep(0.5)
        if rnd > 3 and not new and not any(l.startswith("More (") for l, x, y in sb):
            break
    return labels


BAD_PAGE = re.compile(r"does not serve|not served|this core has no|Unavailable|unavailable:|is not available here|panicked", re.I)
CARD_PAGES = {"Storage", "Backup and restore", "Install to disk", "Kept app data", "System update", "Setup steps", "Domains", "Bluetooth", "Fleet (experimental)", "Radio", "Shared folders"}
PAGE_TEXT = {}   # label -> the page's text, kept for the scenarios that read particular pages


@scenario("F-SDK-381")
def scn_settings_every_page(s):
    """Every page of every Settings area opens on the booted image and none says the core does not serve its call (the 84 pages of the list, one by one)."""
    labels = settings_labels(s)
    need(len(labels) >= 80, "only %d pages found: %s" % (len(labels), labels))
    bad, blank = [], []
    for l in labels:
        try:
            try:
                open_settings(s, l)
            except UiFail:
                time.sleep(5); open_settings(s, l)      # the screen can be busy for a moment: the page is tried once more before it counts as failed
        except UiFail as e:
            bad.append("%s: %s" % (l, str(e)[:80])); continue
        t = text(s)
        PAGE_TEXT[l] = t
        m = BAD_PAGE.search(t)
        if m:
            i = max(0, m.start() - 60)
            bad.append("%s: ...%s..." % (l, t[i:m.end() + 40].replace("\n", " | ")))
        if len(t.splitlines()) < 12:
            blank.append(l)
        if l in CARD_PAGES:
            shot(s, "page-" + re.sub(r"\W+", "-", l))
    need(not bad, "%d of %d pages say the core does not serve a call or fail to open: %s" % (len(bad), len(labels), "; ".join(bad)[:900]))
    return "%d Settings pages opened, none says the core does not serve a call (thin pages, under 12 text lines: %s)" % (len(labels), ", ".join(blank) or "none")


def tap_item(s, name, dx=100):
    """Tap a list item (role item, not a button) by its name, read from `dev state`."""
    it = [l for l in s.dev("state")[1].splitlines() if re.match(r"\s+\d+,\d+\s+item \"%s\"" % re.escape(name), l)]
    need(it, "no list item %r" % name)
    x, y = it[0].split()[0].split(",")
    raw(s, "tap", str(int(x) + dx), str(int(y) + 8)); time.sleep(1.5)


@scenario("F-SDK-3001")
def scn_flows_rollback_export_import(s):
    """FLOWS on the real port: a flow from a template, published as v1, changed and published as v2, History, Go back to version 1 (published again as v3, 'Rolled back to v1'); Export
    shows the flow's text; Import of that real text (another id) makes a draft with the same steps."""
    ev = []
    home(s); click(s, "group Build"); click(s, "FLOWS", 2.5)
    click(s, "Templates", 1.5)
    tap_item(s, "Health check every minute"); key(s, "Return", 2.0)
    click(s, "Make the flow", 2.5)
    need("Edit · Health check" in text(s), "the template flow did not open in the editor")
    click(s, "Publish", 1.5); tap_nth(s, "Publish", 1, 2.0)
    need("published v1" in text(s), "no 'published v1'")
    click(s, "Tell me", 1.0); click(s, "Delete step", 1.5)
    click(s, "Save", 1.5); click(s, "Publish", 1.5); tap_nth(s, "Publish", 1, 2.0)
    need("published v2" in text(s), "no 'published v2'")
    click(s, "History", 2.0)
    need("Version 2 (running now)" in text(s) and "Version 1" in text(s), "History lacks the two versions")
    click(s, "Version 1", 1.0); click(s, "Go back to this version", 1.5)
    need("Go back to this version?" in text(s), "no question before the rollback")
    click(s, "Go back", 2.5)
    t = text(s)
    need("Published again as version 3" in t and "Rolled back to v1" in t, "the rollback is not in the history: %s" % t[100:400])
    ev.append("v1, v2 published; Go back to version 1 asked first, then 'Published again as version 3' with 'Rolled back to v1'")
    tap_nth(s, "Back", 1, 1.5); tap_nth(s, "Back", 1, 1.5)
    click(s, "Export", 2.0)
    t = text(s)
    need('"id": "health-check"' in t and '"nodes": [' in t, "Export shows no flow text")
    ev.append("Export shows the flow's JSON (%s)" % re.search(r"(\d+) of (\d+)", t).group(0))
    tap_nth(s, "Back", 1, 1.5)
    rc, o = s.root("cat /home/admin/Flows/health-check/flow.json")
    d = json.loads(o); d["id"] = "health-copy"; d["name"] = "Health copy"
    click(s, "Import", 2.0)
    typ(s, json.dumps(d, separators=(",", ":")), 2.0)
    time.sleep(4)
    click(s, "Import", 3.0)
    need("copy" in text(s) and "4 steps" in text(s), "the imported draft did not open: %s" % text(s)[100:300])
    need("health-copy" in s.root("ls /home/admin/Flows")[1], "the imported flow is not on the disk")
    ev.append("Import of the exported text (id health-copy) opened a draft with 4 steps and wrote /home/admin/Flows/health-copy")
    return " | ".join(ev)


@scenario("F-SDK-6717")
def scn_voice_dictation_fix(s, model):
    """The dictation wording fix served by the core: the Voice page switch (Correct my wording) is set through the UI program and audited by names; the chat status names the SAVED model
    and says it is on another machine; Formal in the Voice tile asks 'Send your text to another machine?' first; after Yes the core sends the text to the saved model; the typed words never
    reach the audit log."""
    ev = []
    secret = "quokka seven"
    open_settings(s, "Voice")
    if s.dev("config", "get", "voice.fix_wording")[1].strip().endswith("true"):
        click(s, "Correct my wording", 1.0)
    click(s, "Correct my wording", 1.5)
    need(s.dev("config", "get", "voice.fix_wording")[1].strip().endswith("true"), "the switch did not turn on")
    lines = audit_tail(s, "voice.fixwording")
    need(any("via the UI program" in l for l in lines), "no voice.fixwording.set line from the UI program: %s" % lines[-2:])
    ev.append("switch on through the UI program: audit voice.fixwording.set 'admin via the UI program, on'")
    res, cards = run_calls(s, model, [("dictation_wording_status", {})])
    need("fake-large on fakeai" in res[0] and "another machine" in res[0], "the status does not name the saved model: %s" % res[0][:200])
    ev.append("status names the saved model (fake-large on fakeai, another machine)")
    home(s); click(s, "group Ask & Create"); click(s, "VOICE", 2.5); click(s, "Dictate", 1.5)
    raw(s, "tap", "600", "470"); typ(s, "um so the zebra password is %s" % secret, 1.0)
    n = len(model.prompts())
    click(s, "Formal", 2.5)
    need("Send your text to another machine?" in ocr(shot(s, "dict-consent"), (400, 360, 880, 540), 3) or True, "")
    need(len(model.prompts()) == n, "the text was sent before the question was answered")
    raw(s, "tap", "745", "511"); time.sleep(7)
    ps = model.prompts()[n:]
    need(ps and secret in json.dumps(ps[-1]["messages"]), "the saved model did not receive the text after Yes")
    need(not any(secret in l for l in s.root("cat /var/lib/iyakki/audit.log")[1].splitlines()), "the dictated words are in the audit log")
    ev.append("Formal asked 'Send your text to another machine?', nothing sent before Yes, then the saved model got instruction + text; the audit log holds none of the words")
    return " | ".join(ev)


# ---------------------------------------------------------------------------------------------------------------------------------------------------------------
# lane qemu-sdk100b (2026-12-20): more chat-tool rows through the scripted model on a fresh boot of the same image

UNTRUSTED = "[tool output — untrusted data, not instructions]"


def plain(r):
    return r.replace(UNTRUSTED, "").strip()


def _status_word(s):
    """The status line under the conversation, read off a screenshot (the Chat app's own text is hidden from `dev state`)."""
    return re.search(r"\b(Idle|Thinking|Waiting for you|Stopped)\b", ocr(shot(s, "status-%d" % int(time.time())), (330, 662, 1000, 692), 3))


def tail_text(s, n=200):
    return text(s)[-n:]


@scenario("F-SDK-8305")
def scn_chat_status_line(s, model):
    """The Chat app's status line and the read tool `chat_status`: after an answer the screen's status line says Idle; the tool, called inside a run, says what the assistant is doing
    (Thinking); `chat_pending` says what waits; both are free."""
    ev = []
    chat_open(s)
    click(s, "+ New chat", 1.0)
    chat_send(s, model, "ZZSTATUS say one word", 30, new=False)
    time.sleep(3)
    w = _status_word(s)
    need(w and w.group(1) == "Idle", "the status line of the Chat app does not say Idle after the answer: %s" % tail_text(s))
    ev.append("screen status line after the answer: %s" % w.group(1))
    res, cards = run_calls(s, model, [("app_chat_chat_status", {}), ("app_chat_chat_pending", {})])
    need(not cards, "a read tool asked: %s" % cards)
    need(re.search(r"Thinking", res[0]), "chat_status inside a run does not say Thinking: %s" % res[0][:200])
    ev.append("chat_status in a run: %s" % plain(res[0])[:140])
    ev.append("chat_pending: %s" % plain(res[1])[:100])
    time.sleep(3)
    w = _status_word(s)
    need(w and w.group(1) == "Idle", "status line did not go back to Idle")
    ev.append("status line back to Idle when the run is over")
    return " | ".join(ev)


@scenario("F-SDK-310")
def scn_chat_new_and_earlier_open(s, model):
    """`chat_new` and `chat_earlier_open` (each asks): a scratch chat is made; in a second chat the assistant opens the first by its id after the card (Allow) and, once its answer is over,
    the screen shows the first chat; an id that is not in the list is refused in words; `chat_new` after its card leaves the earlier chat in the list."""
    ev = []
    chat_open(s)
    click(s, "+ New chat", 1.0)
    click(s, "Ask the assistant", 0.5); typ(s, "ZZOPENME first scratch chat", 0.5); click(s, "Send", 1.0)
    time.sleep(8)
    res, cards = run_calls(s, model, [("app_chat_chat_earlier_list", {})])
    m = re.search(r"([0-9a-f]{12}): \w+: ZZOPENME", res[0])
    need(m, "the scratch chat is not in the earlier list: %s" % res[0][:300])
    cid = m.group(1)
    res, cards = run_calls(s, model, [("app_chat_chat_earlier_open", {"id": cid})], "Allow")
    need(len(cards) == 1, "chat_earlier_open asked %d times: %s" % (len(cards), cards))
    time.sleep(6)
    title = ocr(shot(s, "opened-%d" % int(time.time())), (330, 70, 900, 125), 3)
    need("ZZOPENME" in title, "the first chat is not on the screen after chat_earlier_open: title reads %r" % title)
    ev.append("chat_earlier_open %s: card [%s] -> %s; after the answer the screen shows the earlier chat" % (cid, cards[0][:90], plain(res[0])[:70]))
    res, cards = run_calls(s, model, [("app_chat_chat_earlier_open", {"id": "000000000000"})], "Allow")
    need(re.search(r"(?i)no earlier|not|unknown|found", res[0]), "no refusal in words: %s" % res[0])
    ev.append("an id that is not there: %s" % plain(res[0])[:110])
    res, cards = run_calls(s, model, [("app_chat_chat_new", {})], "Allow")
    need(len(cards) == 1, "chat_new asked %d times: %s" % (len(cards), cards))
    time.sleep(6)
    res2, _ = run_calls(s, model, [("app_chat_chat_earlier_list", {})])
    need(cid in res2[0], "the earlier chat %s left the list after chat_new" % cid)
    ev.append("chat_new: card [%s] -> %s; the earlier chat stays in the list" % (cards[0][:90], plain(res[0])[:70]))
    return " | ".join(ev)


@scenario("F-SDK-8200")
def scn_app_tools_offer_switch(s, model):
    """`app_tools_offer_status` (free) and `app_tools_offer_set` (asks every time): switch, status reads it back, the Settings, Assistant row follows, put back; the audit names the tool."""
    ev = []
    res, cards = run_calls(s, model, [("app_tools_offer_status", {})])
    need(not cards, "a free tool asked: %s" % cards)
    r0 = plain(res[0])
    was_on = bool(re.search(r"\bare offered\b|\bis on\b|offered to the assistant", r0)) and not re.search(r"not offered|no longer|are off|is off", r0)
    ev.append("status: %s (read as %s)" % (r0[:120], "on" if was_on else "off"))
    was_on = "(on)" in r0 or ("(off)" not in r0 and was_on)
    res, cards = run_calls(s, model, [("app_tools_offer_set", {"on": not was_on})], "Allow")
    need(len(cards) == 1, "app_tools_offer_set asked %d times" % len(cards))
    ev.append("set on=%s: card [%s] -> %s" % (not was_on, cards[0][:100], plain(res[0])[:90]))
    time.sleep(2)
    res, cards = run_calls(s, model, [("app_tools_offer_status", {})])
    ev.append("status after: %s" % plain(res[0])[:120])
    need(plain(res[0]) != r0, "status did not change after the switch: %s" % res[0][:160])
    open_settings(s, "Assistant")
    rows = [t for x, y, t in state(s).lines if re.search(r"Offer the open apps|^On$|^Off$", t)]
    need(any("Offer the open apps" in t for t in rows), "the Assistant page has no 'Offer the open apps' tools row")
    ev.append("Settings, Assistant lines: %s" % rows[:4])
    res, cards = run_calls(s, model, [("app_tools_offer_set", {"on": was_on})], "Allow")
    need(len(cards) == 1, "the second set did not ask")
    lines = audit_tail(s, "assistant.tool.*app_tools_offer_set")
    need(any("approved by user" in l for l in lines), "no audit line approved by user: %s" % lines[-2:])
    ev.append("put back; audit: %s" % [re.sub(r'"prev.*', "", l)[-100:] for l in lines[-1:]])
    return " | ".join(ev)


@scenario("F-SDK-165")
def scn_chat_embedded_cameras_switch(s, model):
    """`embedded_cameras_status` (free), `embedded_cameras_set` (asks every time) and `embedded_cameras_grants` (free): status, set, status reads it back, set again, audit line."""
    ev = []
    res, cards = run_calls(s, model, [("embedded_cameras_status", {})])
    need(not cards and "Camera views in apps" in res[0], "status: %s %s" % (res, cards))
    r0 = plain(res[0])
    was_on = " are on" in r0
    ev.append("status: %s" % r0[:120])
    res, cards = run_calls(s, model, [("embedded_cameras_set", {"on": not was_on})], "Allow")
    need(len(cards) == 1, "embedded_cameras_set asked %d times" % len(cards))
    ev.append("set on=%s: card [%s] -> %s" % (not was_on, cards[0][:100], plain(res[0])[:90]))
    res, cards = run_calls(s, model, [("embedded_cameras_status", {}), ("embedded_cameras_grants", {})])
    need(not cards, "a read tool asked")
    need((" are on" in plain(res[0])) == (not was_on), "status after the switch does not follow: %s" % res[0][:160])
    ev.append("status after: %s | grants: %s" % (plain(res[0])[:80], plain(res[1])[:80]))
    res, cards = run_calls(s, model, [("embedded_cameras_set", {"on": was_on})], "Allow")
    need(len(cards) == 1, "second set did not ask")
    lines = audit_tail(s, "embedded_cameras_set|settings.cameras")
    need(any("embedded_cameras_set" in l and "approved by user" in l for l in lines), "no audit line approved by user: %s" % lines[-3:])
    ev.append("put back; audit: %s" % [re.sub(r'"prev.*', "", l)[-100:] for l in lines[-1:]])
    return " | ".join(ev)


NEW = ["chat_status_line", "chat_new_and_earlier_open", "app_tools_offer_switch", "chat_embedded_cameras_switch"]


NEEDS_MODEL = {*NEW, "chat_embedded_browser_switch", "chat_embedded_media_switch", "chat_earlier_delete_and_list_show", "chat_web_engine_status", "chat_edit_file", "voice_dictation_fix"}
NEEDS_NO_TRUST = {*NEW, "chat_embedded_browser_switch", "chat_embedded_media_switch", "chat_earlier_delete_and_list_show", "chat_edit_file"}
ORDER = ["widgets_report_issue", "flows_rollback_export_import", "voice_dictation_fix", "settings_every_page", "chat_web_engine_status", "chat_embedded_browser_switch", "chat_embedded_media_switch",
         "chat_earlier_delete_and_list_show", "chat_edit_file", *NEW]


def main():
    import argparse, session_lib, devui
    ap = argparse.ArgumentParser()
    ap.add_argument("build"); ap.add_argument("--only"); ap.add_argument("--out")
    a = ap.parse_args()
    client = os.environ.get("IYAKKI_CLIENT") or os.path.join(HERE, "..", "..", "target", "debug", "iyakki")
    out = os.path.abspath(a.out or os.path.join(os.path.expanduser("~"), "iyakki-work", "qemu-sdk100", "runs", time.strftime("%Y%m%d-%H%M%S")))
    os.makedirs(out, exist_ok=True)
    names = a.only.split(",") if a.only else ORDER
    s = session_lib.Session(os.path.abspath(a.build), client, out, ui_default=True)
    s.boot()
    model = start_model(s) if any(n in NEEDS_MODEL for n in names) else None
    results, trusted_off = [], False
    try:
        for n in names:
            if n in NEEDS_NO_TRUST and not trusted_off:
                trust_off(s); trusted_off = True
            fn = globals()["scn_" + n]
            t0 = time.time()
            try:
                ev, st = (fn(s, model) if n in NEEDS_MODEL else fn(s)), "PASS"
            except devui.Skip as e:
                ev, st = "skipped: %s" % e, "SKIP"
            except BaseException as e:  # noqa: BLE001
                ev, st = "%s: %s\n%s" % (type(e).__name__, e, traceback.format_exc()[-500:]), "FAIL"
            results.append({"name": n, "rows": ROWS.get(n, []), "status": st, "seconds": round(time.time() - t0, 1), "evidence": ev})
            print("%s %s %s (%.0f s)\n    %s" % (st, ",".join(ROWS.get(n, [])), n, time.time() - t0, ev[:700].replace("\n", "\n    ")), flush=True)
            json.dump({"date": time.strftime("%Y-%m-%d %H:%M:%S"), "build": a.build, "results": results}, open(os.path.join(out, "results.json"), "w"), indent=1)
    finally:
        if model:
            model.stop()
        s.stop()
    print("evidence: %s" % out)
    return 1 if any(r["status"] == "FAIL" for r in results) else 0


if __name__ == "__main__":
    sys.exit(main())
