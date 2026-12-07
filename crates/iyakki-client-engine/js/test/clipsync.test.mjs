// Node tests of the page's clipboard list (F-MOB-10): fake sockets, a fake clipboard, a fake clock, no browser.
import { test } from "node:test";
import assert from "node:assert/strict";
import { createClipSync, sentence, CONSENT, MAX_TEXT, POLL_MS } from "../clipsync.js";

function rig(extra = {}) {
  const sent = [], toasts = [], written = [];
  const phone = { text: "" }, mem = { v: null }, timers = [];
  const f = createClipSync({
    send: (o) => sent.push(o), toast: (m) => toasts.push(m),
    readPhone: async () => phone.text, writePhone: async (t) => { phone.text = t; written.push(t); },
    store: { get: () => mem.v, set: (v) => { mem.v = v; } },
    timer: { set: (fn, ms) => { timers.push({ fn, ms }); return timers.length; }, clear: (h) => { timers[h - 1] = null; } },
    ...extra,
  });
  f.setCaps(["picture", "clipboard.sync"]);
  return { f, sent, toasts, written, phone, mem, timers };
}
const tick = () => new Promise((r) => setTimeout(r, 0));

test("nothing is asked of a computer that did not agree to the clipboard list", async () => {
  const { f, sent } = rig();
  f.setCaps(["picture"]);
  assert.equal(f.refresh(), false); assert.equal(f.offer("x"), false); assert.equal(f.take(1), false); assert.equal(f.setOnComputer(1), false);
  assert.deepEqual(sent, []);
});

test("the phone's text goes across only on a press, with the set flag the person chose", () => {
  const { f, sent } = rig();
  assert.equal(f.offer("hello"), true);
  assert.deepEqual(sent[0], { t: "clip_offer", text: "hello", set: false });
  f.offer("again", true);
  assert.deepEqual(sent[1], { t: "clip_offer", text: "again", set: true });
  assert.equal(f.offer(""), false); assert.equal(f.offer("a".repeat(MAX_TEXT + 1)), false);
  assert.equal(sent.length, 2, "an empty or too big text is stopped here, with a sentence");
  assert.match(f.state.state, /too big/);
});

test("the computer's list is asked for, shown and an item is taken or used by number", () => {
  const { f, sent } = rig();
  f.refresh();
  assert.deepEqual(sent[0], { t: "clip_list" });
  assert.equal(f.onMessage({ t: "clip_items", items: [{ id: 4, bytes: 5, preview: "hello", from: "computer" }] }), true);
  assert.equal(f.state.items.length, 1);
  f.take(4); f.setOnComputer(4);
  assert.deepEqual(sent.slice(1), [{ t: "clip_get", id: 4 }, { t: "clip_set", id: 4 }]);
  assert.equal(f.onMessage({ t: "file_list" }), false, "another family of messages is not this module's");
});

test("a text from the computer is written to the phone's clipboard, and a refusal is said in words", async () => {
  const { f, written, toasts } = rig();
  f.onMessage({ t: "clip_item", id: 4, text: "from the desk" });
  await tick(); await tick();
  assert.deepEqual(written, ["from the desk"]);
  f.onMessage({ t: "clip_err", code: "card_declined", message: "x" });
  assert.match(f.state.state, /said no/);
  assert.ok(toasts.some((t) => /said no/.test(t)));
  for (const c of ["not_granted", "no_card", "too_big", "empty", "not_text", "not_found", "capability_missing", "unsupported", "role_denied", "revoked"]) assert.ok(sentence({ code: c }).length > 20, c);
  assert.match(sentence({ code: "weird", message: "odd" }), /odd/);
});

test("keep in sync is off until switched on, remembers the switch, and shows the consent text", () => {
  const { f, mem, timers } = rig();
  assert.equal(f.state.sync, false);
  assert.equal(timers.length, 0, "no timer runs by default");
  f.setSync(true);
  assert.equal(mem.v, "1"); assert.equal(timers.length, 1); assert.equal(timers[0].ms, POLL_MS);
  assert.match(CONSENT, /password/); assert.match(CONSENT, /turn this off/);
  f.setSync(false);
  assert.equal(mem.v, "0"); assert.equal(timers[0], null, "the timer is stopped");
  const again = rig({ store: { get: () => "1", set: () => {} } });
  assert.equal(again.f.state.sync, true, "the switch is read back");
});

test("syncing sends a changed phone clipboard once, never an applied or already sent one, and takes a new computer item once", async () => {
  const { f, sent, phone, written } = rig();
  f.setSync(true);
  await tick(); // the round that starting makes
  phone.text = "copied on the phone";
  await f.tick();
  assert.deepEqual(sent.filter((m) => m.t === "clip_offer"), [{ t: "clip_offer", text: "copied on the phone", set: true }]);
  await f.tick();
  assert.equal(sent.filter((m) => m.t === "clip_offer").length, 1, "the same text is not sent again");
  // the computer shows a new item of its own: it is taken once, then written to the phone, and that is not sent back
  f.onMessage({ t: "clip_items", items: [{ id: 9, bytes: 3, preview: "abc", from: "computer" }] });
  f.onMessage({ t: "clip_items", items: [{ id: 9, bytes: 3, preview: "abc", from: "computer" }] });
  assert.equal(sent.filter((m) => m.t === "clip_get").length, 1, "taken once");
  f.onMessage({ t: "clip_item", id: 9, text: "abc" });
  await tick(); await tick();
  assert.deepEqual(written, ["abc"]);
  await f.tick();
  assert.equal(sent.filter((m) => m.t === "clip_offer").length, 1, "what was just put on the phone is not offered back");
  // an item that came from the phone itself is not taken
  f.onMessage({ t: "clip_items", items: [{ id: 10, bytes: 3, preview: "zzz", from: "phone" }] });
  assert.equal(sent.filter((m) => m.t === "clip_get").length, 1);
});

test("a page that is not in front does nothing while syncing, and a phone that refuses the read does not stop the list", async () => {
  const hidden = { visibilityState: "hidden", createElement: () => ({}) };
  const a = rig({ doc: hidden });
  a.f.setSync(true); a.sent.length = 0;
  await a.f.tick();
  assert.deepEqual(a.sent, []);
  const b = rig({ readPhone: async () => { throw new Error("not focused"); } });
  b.f.setSync(true); b.sent.length = 0;
  await b.f.tick();
  assert.deepEqual(b.sent, [{ t: "clip_list" }]);
});

test("reading the phone's clipboard says so when it is empty or refused", async () => {
  const { f, phone } = rig();
  assert.equal(await f.readNow(), "");
  assert.match(f.state.state, /no text/);
  phone.text = "x";
  assert.equal(await f.readNow(), "x");
  const r = rig({ readPhone: async () => { throw new Error("no"); } });
  await r.f.readNow();
  assert.match(r.f.state.state, /would not let/);
});

test("when the device will not let the page read its clipboard, a paste box takes the text and sends from there", async () => {
  const listeners = {};
  const paste = { hidden: true, value: "", addEventListener: (e, f) => { listeners[e] = f; } };
  const mk = () => ({ hidden: false, textContent: "", appendChild() {}, addEventListener() {} });
  const doc = { createElement: () => ({ append() {}, appendChild() {}, set onclick(v) {} }) };
  const ui = { row: mk(), list: mk(), state: mk(), phone: mk(), phoneBtns: mk(), paste };
  const sent = [];
  const f = createClipSync({ send: (o) => sent.push(o), readPhone: async () => { throw new Error("denied"); }, doc, ui });
  f.setCaps(["clipboard.sync"]);
  await f.readNow();
  assert.equal(paste.hidden, false, "the box appears");
  paste.value = "typed by hand"; listeners.input();
  f.offer(f.state.phone, false);
  assert.deepEqual(sent[0], { t: "clip_offer", text: "typed by hand", set: false });
});
