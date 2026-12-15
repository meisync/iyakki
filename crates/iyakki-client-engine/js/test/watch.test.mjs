// Node tests of the phone's background watcher page code (F-MOB-122/123): fake socket, fake bridge, no browser.
import { test } from "node:test";
import assert from "node:assert/strict";
import { createWatch, readWaiting, writeWaiting, sentence, SNOOZE_SECONDS, MAX_REPLY, readDigest, digestLine } from "../watch.js";

function rig() {
  const sent = [], told = [], waiting = [], said = [];
  const bridge = { state: (k, t) => told.push([k, t]), waiting: (j) => waiting.push(j), said: (t) => said.push(t) };
  const w = createWatch({ bridge, send: (o) => { sent.push(o); return true; } });
  return { w, sent, told, waiting, said };
}
const idOf = (o) => Number(/^call (\d+) /.exec(o.line)[1]);
const SUMMARY = "ok 0 mobile.waiting\nabc\t1000\t2\ntask-1\tshop\tAdd the checkout page\tapproval\ntask-4\tshop\tPick a colour\\tfor it\tquestion";

test("a computer without port calls cannot be watched, and the app is told in words", () => {
  const { w, told, sent } = rig();
  w.setCaps(["picture"]);
  assert.equal(w.onLive(), false);
  assert.equal(told[0][0], "unsupported");
  assert.equal(sent.length, 0);
});

test("going live asks for a quiet watch; the yes starts the watching state, a refusal says why in words", () => {
  const { w, sent, told } = rig();
  w.setCaps(["picture", "port.calls"]);
  assert.equal(w.onLive(), true);
  assert.equal(sent[0].t, "port_call");
  assert.match(sent[0].line, /^call 1 mobile\.watch\ton\tquiet$/);
  w.onMessage({ t: "port_answer", text: "ok 1 mobile.watch\non" });
  assert.deepEqual(told.pop(), ["watching", ""]);
  assert.equal(w.watching, true);
  const r = rig();
  r.w.setCaps(["port.calls"]); r.w.onLive();
  r.w.onMessage({ t: "port_err", code: "off", message: "x" });
  assert.equal(r.told.pop()[0], "off");
  const q = rig();
  q.w.setCaps(["port.calls"]); q.w.onLive();
  q.w.onMessage({ t: "port_answer", text: "no 1 mobile.watch scope\tThis phone may not read your work on this computer." });
  assert.deepEqual(q.told.pop(), ["refused", sentence("scope")]);
});

test("an event becomes a small object for the app: workspace and title and kind, never anything else", () => {
  const { w, waiting } = rig();
  w.setCaps(["port.calls"]); w.onLive();
  assert.equal(w.onMessage({ t: "port_event", text: SUMMARY }), true);
  assert.equal(waiting[0], "1000\t2\ntask-1\tshop\tAdd the checkout page\tapproval\ntask-4\tshop\tPick a colour\\tfor it\tquestion");
  assert.deepEqual(readWaiting(SUMMARY).items[1], { id: "task-4", ws: "shop", title: "Pick a colour\tfor it", kind: "question" });
  assert.equal(writeWaiting({ now: 5, count: 0, items: [] }), "5\t0");
  assert.equal(readWaiting("ok 3 agents.agents\n1"), null, "another answer is not a summary");
  assert.equal(w.onMessage({ t: "clip_items" }), false);
  assert.equal(w.onMessage({ t: "port_event", text: "garbage" }), true);
  assert.equal(waiting.length, 1);
});

test("a reply is one agents.tell with the words escaped, never an approval, and the outcome is told", () => {
  const { w, sent, said } = rig();
  w.setCaps(["port.calls"]); w.onLive();
  assert.equal(w.reply("task-4", "blue\twith tab\nand line"), true);
  const call = sent.pop();
  assert.equal(call.line, "call 2 agents.tell\ttask-4\tblue\\twith tab\\nand line");
  assert.ok(!call.line.includes("agents.answer"));
  w.onMessage({ t: "port_answer", text: "ok 2 agents.tell\nSent to task-4." });
  assert.deepEqual(said, ["Sent."]);
  // refused shapes: a run id with odd characters, empty words
  assert.equal(w.reply("task-4; rm", "x"), false);
  assert.equal(w.reply("task-4", "   "), false);
  assert.equal(w.reply("task-4", "x".repeat(MAX_REPLY * 2)) && sent.pop().line.length < MAX_REPLY + 60, true, "bounded");
  w.onMessage({ t: "port_answer", text: "no 3 agents.tell scope\tThis phone may not write to agents on this computer." });
  assert.equal(said.pop(), "The computer did not take the reply.");
});

test("snooze reads the inbox's own keeping and writes it back with the run until the core's clock plus an hour", () => {
  const { w, sent, said } = rig();
  w.setCaps(["port.calls"]); w.onLive();
  assert.equal(w.snooze("task-4", 1000), true);
  const read = sent.pop();
  assert.match(read.line, /^call 2 agents\.prefs$/);
  w.onMessage({ t: "port_answer", text: "ok 2 agents.prefs\ntask-9\ttask-8\ntask-4=500\ttask-7=9999\nshop" });
  const set = sent.pop();
  assert.equal(set.line, `call 3 agents.set_prefs\ttask-9\\ttask-8\ttask-7=9999\\ttask-4=${1000 + SNOOZE_SECONDS}\tshop`);
  w.onMessage({ t: "port_answer", text: "ok 3 agents.set_prefs" });
  assert.deepEqual(said, ["Snoozed for an hour."]);
});

test("a sign-in that needs the password, a fatal problem and an end are told to the app, once each", () => {
  const { w, told } = rig();
  w.signInNeeded(); w.problem("No link"); w.ended("revoked");
  assert.deepEqual(told.map((t) => t[0]), ["signin", "problem", "ended"]);
});

// F-MOB-14: the home screen's line for a computer, from `mobile.work_digest` (counts and names only), worded like the Rust `home_digest_line`.
test("the digest answer is read into counts and the home line is worded like the core's own", () => {
  const d = readDigest("ok 5 mobile.work_digest\n2\t1\t3\t1\t0\t450\t0\nshop\napi");
  assert.deepEqual(d, { running: 2, queued: 1, waiting: 3, blocked: 1, failed: 0, cents: 450, killed: false, kept: ["shop", "api"] });
  assert.equal(digestLine("Kitchen", d), "Kitchen: 3 waiting for you, 1 blocked, 2 running, 1 queued");
  assert.equal(digestLine("Kitchen", readDigest("ok 5 mobile.work_digest\n0\t0\t0\t0\t0\t0\t0")), "Kitchen: nothing in the background");
  assert.equal(digestLine("Kitchen", readDigest("ok 5 mobile.work_digest\n1\t0\t0\t0\t0\t0\t1")), "Kitchen: the kill switch is on, nothing runs");
  assert.equal(digestLine("A\tb\nc" + "x".repeat(60), readDigest("ok 1 mobile.work_digest\n0\t0\t1\t0\t0\t0\t0")).split(":")[0].length, 40, "the name is cut and carries no control character");
  assert.equal(readDigest("no 5 mobile.work_digest scope\tx"), null);
  assert.equal(readDigest("ok 3 agents.agents\n1"), null);
  assert.equal(readDigest(""), null);
});

test("asking for the digest is one call, the answer is handed to the app as a line, and a refusal says why and never as numbers", () => {
  const { w, sent } = rig();
  const got = [];
  w.setCaps(["port.calls"]);
  assert.equal(w.digest("Kitchen", (line, err) => got.push([line, err])), true);
  assert.match(sent.pop().line, /^call 1 mobile\.work_digest$/);
  w.onMessage({ t: "port_answer", text: "ok 1 mobile.work_digest\n0\t0\t2\t0\t0\t0\t0" });
  assert.deepEqual(got.pop(), ["Kitchen: 2 waiting for you", ""]);
  assert.equal(w.digest("Kitchen", (line, err) => got.push([line, err])), true);
  sent.pop();
  w.onMessage({ t: "port_answer", text: "no 2 mobile.work_digest scope\tThis phone may not read your work on this computer." });
  assert.deepEqual(got.pop(), ["", sentence("scope")]);
  // a computer without port calls is not asked
  const r = rig();
  r.w.setCaps(["picture"]);
  assert.equal(r.w.digest("Kitchen", () => {}), false);
  assert.equal(r.sent.length, 0);
});
