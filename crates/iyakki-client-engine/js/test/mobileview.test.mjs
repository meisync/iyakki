// Node tests of the page's Mobile view (F-MOB-49): the REAL apps module (assets/iyakki-mobile-apps.wasm), a fake socket and a fake clock, no browser.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createMobileView, sentence, REFRESH_MS, MODULE_PATH } from "../mobileview.js";

const bytes = readFileSync(new URL("../../assets/iyakki-mobile-apps.wasm", import.meta.url));

async function rig() {
  const sent = [], frames = [], asked = [], said = [], toasts = [], timers = [];
  const clock = { t: 1000 };
  const v = createMobileView({ send: (o) => sent.push(o), now: () => clock.t, later: (fn, ms) => timers.push({ fn, at: clock.t + ms }), onFrame: (f) => frames.push(f), onAsked: (k) => asked.push(k), onSaid: (s) => said.push(s), toast: (m) => toasts.push(m) });
  await v.load(bytes);
  const advance = (ms) => { clock.t += ms; for (const t of timers.splice(0)) (t.at <= clock.t ? t.fn() : timers.push(t)); };
  return { v, sent, frames, asked, said, toasts, clock, advance };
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
  assert.ok(toasts[0].includes("not switched on for this device") && toasts[0].includes("mobile_view") && toasts[0].includes("Remote screen"));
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
