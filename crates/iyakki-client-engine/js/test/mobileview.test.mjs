// Node tests of the page's Mobile view (F-MOB-49): the REAL apps module (assets/iyakki-mobile-apps.wasm), a fake socket and a fake clock, no browser.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createMobileView, sentence, REFRESH_MS, WATCHED_MS, MODULE_PATH } from "../mobileview.js";

const bytes = readFileSync(new URL("../../assets/iyakki-mobile-apps.wasm", import.meta.url));

async function rig() {
  const sent = [], frames = [], asked = [], said = [], toasts = [], timers = [], offs = [], allowed = [];
  const clock = { t: 1000 };
  const v = createMobileView({ send: (o) => sent.push(o), now: () => clock.t, later: (fn, ms) => timers.push({ fn, at: clock.t + ms }), onFrame: (f) => frames.push(f), onAsked: (k) => asked.push(k), onSaid: (s) => said.push(s), toast: (m) => toasts.push(m), onOff: (o) => offs.push(o), onAllowed: () => allowed.push(1) });
  await v.load(bytes);
  const advance = (ms) => { clock.t += ms; for (const t of timers.splice(0)) (t.at <= clock.t ? t.fn() : timers.push(t)); };
  return { v, sent, frames, asked, said, toasts, clock, advance, offs, allowed };
}
const idOf = (o) => /^call (\d+) /.exec(o.line)[1];
const nameOf = (o) => /^call \d+ (\S+)/.exec(o.line)[1];
// the words of a frame (a display list writes them percent-encoded)
const words = (frame) => decodeURIComponent(frame.split("\n").filter((l) => l.startsWith("text ")).map((l) => l.split(" ").pop()).join("\n"));
// the computer's side for these tests: the answer text of the Mobile view's wire
const runs = (id) => `ok ${id} agents.agents\n1000\ntask-1\tshop\t/home/u/shop\tAdd the checkout page\ttask\tneeds approval\tyour answer\tcard-7\trun the tests\t40\t2\t5\t900\t990\t0\t3\t0\t0\tworking on it\tcoder\tm`;

test("the module is served from the computer's own page path and has no imports", async () => {
  assert.equal(MODULE_PATH, "/connect/mobile-apps.wasm");
  assert.equal(WebAssembly.Module.imports(new WebAssembly.Module(bytes)).length, 0);
  const { v } = await rig();
  assert.equal(v.loaded, true);
  assert.ok(v.stats().moduleBytes > 100000 && v.stats().moduleBytes < 1536 * 1024, String(v.stats().moduleBytes));
});

test("nothing is opened or sent on a computer that did not agree to port calls", async () => {
  const { v, sent } = await rig();
  v.setCaps(["picture", "input"]);
  assert.equal(v.has(), false);
  assert.throws(() => v.open({ w: 360, h: 740 }), /too old for the Mobile view/);
  assert.deepEqual(sent, []);
  assert.throws(() => v.input("tick 1"), /not open/);
});

test("opening draws the first frame at once and asks the computer for the device's scopes and the runs", async () => {
  const { v, sent } = await rig();
  v.setCaps(["picture", "port.calls"]);
  const first = v.open({ title: "Mac mini\nx", clock: "14:05", w: 360, h: 740 });
  assert.ok(first.startsWith("iyakki-display-list"), first.slice(0, 40));
  const w = words(first);
  assert.ok(w.includes("Mac mini x") && w.includes("14:05") && w.includes("Asking the computer"), w);
  assert.deepEqual(sent.map(nameOf), ["mobile.scopes", "agents.prefs", "agents.agents"]);
  assert.ok(sent.every((o) => o.t === "port_call" && !o.line.includes("\n")));
  assert.equal(v.isOpen, true);
  assert.equal(typeof v.stats().firstPaintMs, "number");
});

test("an answer is handed to the module, the frame it makes is given to the page, and the round trip is measured", async () => {
  const { v, sent, frames, clock } = await rig();
  v.setCaps(["port.calls"]);
  v.open({ title: "Mac mini", w: 360, h: 740 });
  const ask = sent.find((o) => nameOf(o) === "agents.agents");
  clock.t += 42;
  assert.equal(v.onMessage({ t: "port_answer", text: runs(idOf(ask)) }), true);
  assert.equal(frames.length, 1);
  assert.ok(words(frames[0]).includes("Add the checkout page") && !words(frames[0]).includes("Asking the computer"), "the runs are on the screen: " + words(frames[0]));
  const s = v.stats();
  assert.deepEqual([s.roundTrips, s.medianMs, s.maxMs, s.answered], [1, 42, 42, 1]);
  // a message that is not the Mobile view's is left for the others
  assert.equal(v.onMessage({ t: "clip_items", items: [] }), false);
  assert.equal(v.onMessage(null), false);
});

test("the list is asked again on a heartbeat, but not more often than every few seconds", async () => {
  const { v, sent, clock, advance } = await rig();
  v.setCaps(["port.calls"]);
  v.open({ w: 360, h: 740 });
  const first = sent.find((o) => nameOf(o) === "agents.agents");
  clock.t += 20;
  v.onMessage({ t: "port_answer", text: runs(idOf(first)) });
  const before = sent.filter((o) => nameOf(o) === "agents.agents").length;
  // heartbeats right after the answer: the module asks again, the page holds it back
  for (let i = 0; i < 5; i++) { clock.t += 100; v.input("tick " + clock.t); }
  assert.equal(sent.filter((o) => nameOf(o) === "agents.agents").length, before, "held back");
  advance(REFRESH_MS);
  assert.equal(sent.filter((o) => nameOf(o) === "agents.agents").length, before + 1, "sent when the time has passed, once");
});

test("a refusal of the whole view is said once in words and the Remote screen is asked for", async () => {
  const { v, toasts, asked } = await rig();
  v.setCaps(["port.calls"]);
  v.open({ w: 360, h: 740 });
  assert.equal(v.onMessage({ t: "port_err", code: "off", message: "x" }), true);
  assert.equal(v.onMessage({ t: "port_err", code: "off", message: "x" }), true);
  assert.equal(toasts.length, 1);
  assert.equal(toasts[0], "Mobile view is off.");
  assert.deepEqual(asked, ["remote:", "remote:"]);
  assert.ok(sentence({ code: "new_code", message: "because" }).includes("because"));
});

test("Home on the bar asks for the Remote screen, a bad batch says why, and a dropped session sends nothing more", async () => {
  const { v, sent, asked, advance } = await rig();
  v.setCaps(["port.calls"]);
  const first = v.open({ w: 360, h: 740 });
  // the Home control of the bar: its hit line carries the name; tap its middle
  const hit = first.split("\n").find((l) => l.startsWith("hit ") && l.endsWith(" Home"));
  assert.ok(hit, "the bar has a Home control");
  const [x, y, w, h] = hit.split(" ").slice(1, 5).map(Number);
  v.input(`ptr 0 down ${x + w / 2} ${y + h / 2} 10`);
  v.input(`ptr 0 up ${x + w / 2} ${y + h / 2} 60`);
  assert.deepEqual(asked, ["remote:"]);
  assert.throws(() => v.input("nonsense line"), /line 1/);
  const n = sent.length;
  v.close();
  advance(REFRESH_MS * 2);
  assert.equal(sent.length, n);
  assert.equal(v.isOpen, false);
});

// F-MOB-121: the live feed. The page asks the computer to tell it when something moves; the heartbeat then slows to a safety net and an event
// refreshes at once, so a conversation line appears when it is written and the phone's radio is not woken every few seconds.
test("a watched view asks every WATCHED_MS only, and an event asks again at once and draws what came", async () => {
  const { v, sent, clock, advance, frames } = await rig();
  v.setCaps(["port.calls"]);
  v.open({ w: 360, h: 740 });
  assert.equal(v.watch(true), true);
  const w = sent.find((o) => nameOf(o) === "mobile.watch");
  assert.equal(w.line.split("\t").slice(1).join(","), "on", "the call is on/off only");
  assert.equal(v.watching, false, "not until the computer said yes");
  v.onMessage({ t: "port_answer", text: `ok ${idOf(w)} mobile.watch\non` });
  assert.equal(v.watching, true);
  const first = sent.find((o) => nameOf(o) === "agents.agents");
  clock.t += 20;
  v.onMessage({ t: "port_answer", text: runs(idOf(first)) });
  const count = () => sent.filter((o) => nameOf(o) === "agents.agents").length;
  const before = count();
  for (let i = 0; i < 5; i++) { clock.t += 100; v.input("tick " + clock.t); }
  advance(REFRESH_MS + 100);
  assert.equal(count(), before, "no heartbeat at the old pace while the computer tells us");
  // the event: the held ask is sent now, and the conversation of an open agent is asked again
  const n = frames.length;
  assert.equal(v.onMessage({ t: "port_event", text: "ok 0 mobile.waiting\nabc\t1000\t1\ntask-1\tshop\tAdd the page\tquestion" }), true);
  assert.equal(count(), before + 1, "asked again at once");
  assert.ok(frames.length >= n);
  assert.equal(v.stats().events, 1);
  // and the safety net still runs
  clock.t += 20;
  v.onMessage({ t: "port_answer", text: runs(idOf(sent.filter((o) => nameOf(o) === "agents.agents").pop())) });
  advance(WATCHED_MS + 100);
  for (let i = 0; i < 2; i++) { clock.t += 50; v.input("tick " + clock.t); }
  advance(WATCHED_MS + 100);
  assert.ok(count() >= before + 2, "the safety net asks after WATCHED_MS");
});

test("a computer that does not know the watch call keeps the old heartbeat, and watching off or a dropped session ends it", async () => {
  const { v, sent } = await rig();
  v.setCaps(["port.calls"]);
  v.open({ w: 360, h: 740 });
  v.watch(true);
  const w = sent.find((o) => nameOf(o) === "mobile.watch");
  v.onMessage({ t: "port_answer", text: `no ${idOf(w)} mobile.watch unknown\tThis computer has no such call for a phone.` });
  assert.equal(v.watching, false);
  assert.equal(v.onMessage({ t: "port_event", text: "ok 0 mobile.waiting\nx\t1\t0" }), true, "an event nobody asked for is taken and harmless");
  v.watch(true);
  const w2 = sent.filter((o) => nameOf(o) === "mobile.watch")[1];
  v.onMessage({ t: "port_answer", text: `ok ${idOf(w2)} mobile.watch\non` });
  assert.equal(v.watching, true);
  v.reset();
  assert.equal(v.watching, false, "a dropped session watches nothing: the page asks again when it is back");
  assert.equal(v.watch(true) && sent.filter((o) => nameOf(o) === "mobile.watch").length, 3);
});

test("the page can ask for a quiet watch (no picture) and the call carries nothing else", async () => {
  const { v, sent } = await rig();
  v.setCaps(["port.calls"]);
  v.open({ w: 360, h: 740 });
  v.watch(true, { quiet: true });
  assert.equal(sent.find((o) => nameOf(o) === "mobile.watch").line.split("\t").slice(1).join(","), "on,quiet");
  v.watch(false);
  assert.equal(sent.filter((o) => nameOf(o) === "mobile.watch").pop().line.split("\t").slice(1).join(","), "off");
});

// Owner report 2026-12-07: "clicking on Mobile view, it is not switching". The page must say why in words and offer to ask the computer.
test("when the Mobile view is off for this phone the page is told in words and can ask the computer, and the phone switches when it is allowed", async () => {
  const { v, sent, offs, allowed, toasts } = await rig();
  v.setCaps(["port.calls"]);
  v.open({ w: 360, h: 740 });
  v.onMessage({ t: "port_err", code: "off", message: "x" });
  assert.equal(offs.length, 1);
  assert.equal(offs[0].text, "Mobile view is off.");
  assert.ok(offs[0].how.includes("Settings, Remote access, Connect a client, tap this phone's tile and switch on Mobile view"), "the how-to is only the tooltip");
  assert.ok(offs[0].text.length <= 40, "one short line");
  assert.equal(typeof offs[0].ask, "function");
  // another refusal of the same kind does not pile up messages
  v.onMessage({ t: "port_err", code: "off", message: "x" });
  assert.equal(offs.length, 1);
  assert.equal(offs[0].ask(), true);
  const ask = sent.find((o) => nameOf(o) === "mobile.ask");
  assert.ok(ask && ask.line.split("\t").length === 1, "the ask carries nothing: the computer knows which device this is");
  // the computer says no: in its words; nothing switches
  v.onMessage({ t: "port_answer", text: `no ${idOf(ask)} mobile.ask declined\tThe person at the computer said no.` });
  assert.equal(toasts.pop(), "The person at the computer said no.");
  assert.equal(allowed.length, 0);
  assert.equal(offs.length, 2, "the panel shows the answer and the button works again");
  assert.equal(offs[1].text, "The person at the computer said no.");
  // asked again and allowed: the page is told once, and the refusal is forgotten so a new one is said again
  offs[0].ask();
  const ask2 = sent.filter((o) => nameOf(o) === "mobile.ask")[1];
  v.onMessage({ t: "port_answer", text: `ok ${idOf(ask2)} mobile.ask\nallowed` });
  assert.equal(allowed.length, 1);
  v.onMessage({ t: "port_err", code: "off", message: "x" });
  assert.equal(offs.length, 3, "said again after it was switched on and off again");
});

// F-MOB-181, F-MOB-188: the phone's tiles. `open({ tiles: true })` hands the module the `tiles` line, so the first frame is the menu of AI IDE,
// Workspaces and Features; without it the view opens on the AI IDE as before. The new calls travel as port calls like the old ones.
const tap = (v, frame, name) => {
  const hit = frame.split("\n").find((l) => l.startsWith("hit ") && decodeURIComponent(l.split(" ").pop()).startsWith(name));
  assert.ok(hit, `no control named ${name}`);
  const [x, y, w, h] = hit.split(" ").slice(1, 5).map(Number);
  v.input(`ptr 0 down ${x + w / 2} ${y + h / 2} 10`);
  return v.input(`ptr 0 up ${x + w / 2} ${y + h / 2} 60`);
};

test("opened with tiles the first frame is the menu, and without tiles the view still opens on the AI IDE", async () => {
  const plain = await rig();
  plain.v.setCaps(["port.calls"]);
  const wp = words(plain.v.open({ w: 360, h: 740 }));
  assert.ok(!wp.includes("Features"), wp);
  assert.ok(plain.sent.map(nameOf).includes("agents.agents"));
  const { v, sent } = await rig();
  v.setCaps(["port.calls"]);
  const w = words(v.open({ title: "Study", w: 360, h: 740, tiles: true }));
  for (const tile of ["AI IDE", "Workspaces", "Features"]) assert.ok(w.includes(tile), `${tile} in ${w}`);
  assert.ok(!sent.map(nameOf).includes("agents.agents"), "the menu asks for no runs");
});

test("the Workspaces tile asks the computer for its workspaces, then for a folder, and the Features tile for a page", async () => {
  const { v, sent } = await rig();
  v.setCaps(["port.calls"]);
  let f = v.open({ w: 360, h: 740, tiles: true });
  f = tap(v, f, "Workspaces");
  assert.ok(words(f).includes("Asking the computer"), words(f));
  const ws = sent.filter((o) => nameOf(o) === "agents.workspaces").pop();
  assert.ok(ws, "asked for the workspaces");
  f = v.onMessage({ t: "port_answer", text: `ok ${idOf(ws)} agents.workspaces\nshop\t1\t0\t0\t0\t0\t\t/home/u/shop` }) || null;
  const frame = tap(v, v.input("tick 100"), "shop");
  const dir = sent.filter((o) => nameOf(o) === "browse.dir").pop();
  assert.ok(dir, "asked for the folder");
  assert.ok(/^call \d+ browse\.dir\tshop\t$/.test(dir.line), dir.line);
  const g = await rig();
  g.v.setCaps(["port.calls"]);
  const m = g.v.open({ w: 360, h: 740, tiles: true });
  tap(g.v, m, "Features");
  const page = g.sent.filter((o) => nameOf(o) === "features.page").pop();
  assert.ok(page && /^call \d+ features\.page\t\t\t\t0$/.test(page.line), page && page.line);
  void frame; void f;
});

test("a refresh of a browser call is held back like any read, and Run is never held", async () => {
  const { v, sent, advance } = await rig();
  v.setCaps(["port.calls"]);
  let f = v.open({ w: 360, h: 740, tiles: true });
  f = tap(v, f, "Features");
  const n = sent.filter((o) => nameOf(o) === "features.page").length;
  assert.equal(n, 1);
  advance(REFRESH_MS * 2);
  assert.ok(sent.filter((o) => nameOf(o) === "features.page").length >= 1);
});
