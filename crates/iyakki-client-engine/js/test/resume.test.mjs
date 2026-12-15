// Node tests of "Keep this phone signed in" (D-CONN-1): a fake keys module, a fake socket, no browser.
import { test } from "node:test";
import assert from "node:assert/strict";
import { createResume, sentence, untilText, VAULT_LOCKED, VAULT_CHIP, VAULT_UNLOCK_WORDS, WORDS } from "../resume.js";

const T1 = "a1".repeat(32), T2 = "b2".repeat(32);

function rig({ withStorage = true, saved = null } = {}) {
  const sent = [], toasts = [], kept = [], refused = [], unlocked = [], vaultRefused = [], disk = { v: saved };
  const keys = withStorage
    ? { storageAvailable: () => true, loadTicket: async () => disk.v, saveTicket: async (r) => { disk.v = { ...r }; }, forgetTicket: async () => { disk.v = null; } }
    : { storageAvailable: () => true };
  const r = createResume({ keys, send: (o) => { sent.push(o); return true; }, onKept: (k) => kept.push(k), onRefused: (x) => refused.push(x), onUnlocked: () => unlocked.push(1), onUnlockRefused: (x) => vaultRefused.push(x), toast: (m) => toasts.push(m) });
  return { r, sent, toasts, kept, refused, disk, unlocked, vaultRefused };
}
const tick = () => new Promise((res) => setTimeout(res, 0));
const kept = (o) => JSON.stringify({ t: "ticket_kept", ...o });

test("a host that cannot keep a ticket (the window program) offers nothing and sends nothing", async () => {
  const { r, sent } = rig({ withStorage: false });
  assert.equal(r.available(), false);
  assert.equal(await r.load(), false);
  assert.equal(r.trySignIn(), false);
  r.afterPassword(true);
  assert.deepEqual(sent, []);
});

test("without a saved ticket the sign-in step asks the person (no message is sent)", async () => {
  const { r, sent } = rig();
  assert.equal(await r.load(), false);
  assert.equal(r.trySignIn(), false);
  assert.deepEqual(sent, []);
});

test("a saved ticket is shown once per connection instead of asking, and never sent twice on one socket", async () => {
  const { r, sent } = rig({ saved: { ticket: T1, until: 2000000000 } });
  assert.equal(await r.load(), true);
  assert.equal(r.trySignIn(), true);
  assert.deepEqual(sent, [{ t: "ticket_sign_in", ticket: T1 }]);
  assert.equal(r.trySignIn(), false, "a refused ticket falls back to the form, it is not tried in a loop");
  r.reset();
  assert.equal(r.trySignIn(), true, "a new connection may try again");
});

test("a saved value that does not look like a ticket is ignored", async () => {
  const { r } = rig({ saved: { ticket: "hunter2", until: 5 } });
  assert.equal(await r.load(), false);
  assert.equal(r.has(), false);
});

test("a ticket the computer hands over is kept on the device and replaces the old one every time (rotation)", async () => {
  const { r, disk, kept: k } = rig({ saved: { ticket: T1, until: 1 } });
  await r.load();
  assert.equal(r.onText(kept({ ticket: T2, until: 2000000500, resumed: true })), true);
  await tick();
  assert.deepEqual(disk.v, { ticket: T2, until: 2000000500 });
  assert.deepEqual(k, [{ until: 2000000500, resumed: true }]);
  assert.equal(r.resumed(), true);
});

test("the ticket never appears in a toast, a status or the callbacks", async () => {
  const { r, toasts, kept: k, refused } = rig({ saved: { ticket: T1, until: 1 } });
  await r.load();
  r.onText(kept({ ticket: T2, until: 5, resumed: false }));
  r.onText(JSON.stringify({ t: "ticket_refused", code: "ticket_replayed", message: "x" }));
  await tick();
  const all = JSON.stringify([toasts, k, refused]);
  assert.ok(!all.includes(T1) && !all.includes(T2), all);
});

test("each refusal is said in plain words, and the ones that end the ticket also forget it here", async () => {
  for (const code of ["ticket_unknown", "ticket_expired", "ticket_changed", "ticket_replayed", "ticket_off"]) {
    const { r, refused, disk } = rig({ saved: { ticket: T1, until: 9 } });
    await r.load();
    r.onText(JSON.stringify({ t: "ticket_refused", code, message: "m" }));
    await tick();
    assert.equal(refused[0].text, WORDS[code]);
    assert.match(refused[0].text, /password/i, "it says what to do");
    assert.equal(disk.v, null, code);
    assert.equal(r.has(), false);
  }
  const { r, refused, disk } = rig({ saved: { ticket: T1, until: 9 } });
  await r.load();
  r.onText(JSON.stringify({ t: "ticket_refused", code: "not_by_password", message: "m" }));
  await tick();
  assert.deepEqual(disk.v, { ticket: T1, until: 9 }, "a refusal of the ask does not take the old ticket away");
  assert.equal(refused[0].code, "not_by_password");
});

test("after a password sign-in with the box ticked the page asks to be kept; unticked, it asks nothing and ends an old ticket", async () => {
  const a = rig();
  await a.r.load();
  a.r.afterPassword(true);
  assert.deepEqual(a.sent, [{ t: "keep" }]);
  const b = rig();
  await b.r.load();
  b.r.afterPassword(false);
  assert.deepEqual(b.sent, [], "never asks on its own");
  const c = rig({ saved: { ticket: T1, until: 9 } });
  await c.r.load();
  c.r.afterPassword(false);
  await tick();
  assert.deepEqual(c.sent, [{ t: "keep_off" }]);
  assert.equal(c.disk.v, null, "unticking ends it on the computer and forgets it here");
});

test("Disconnect and a sign-out by the computer forget the ticket", async () => {
  const a = rig({ saved: { ticket: T1, until: 9 } });
  await a.r.load();
  await a.r.signOut();
  assert.deepEqual(a.sent, [{ t: "keep_off" }]);
  assert.equal(a.disk.v, null);
  const b = rig({ saved: { ticket: T1, until: 9 } });
  await b.r.load();
  await b.r.ended();
  assert.equal(b.disk.v, null);
  assert.deepEqual(b.sent, [], "the computer already ended it: nothing to tell it");
});

test("only the ticket messages are taken; every other text goes on to the engine", () => {
  const { r } = rig();
  for (const t of ['{"t":"signed_in","person":"ann"}', '{"t":"pong","ts":1}', "not json", '{"t":"port_answer","text":"x"}']) assert.equal(r.onText(t), false, t);
  assert.equal(r.onText('{"t":"ticket_off"}'), true);
  assert.equal(r.onText('{"t":"ticket_kept" broken'), true, "a damaged ticket message is swallowed, not passed to the engine");
});

test("the words about the locked vault say what does not work and what to do", () => {
  assert.match(VAULT_LOCKED, /vault stays locked/);
  assert.match(VAULT_LOCKED, /sign in on the computer with your password/);
  assert.match(VAULT_LOCKED, /cannot answer approval cards: answer them on the computer/);
  assert.equal(sentence({ code: "nonsense", message: "why" }), "The computer refused: why");
  assert.match(untilText(1800000000, "en-GB"), /2027/);
  assert.equal(untilText(0), "");
});

// Owner report 2026-12-07 (OWNER-BUGS 17, KI-5953): the "Vault locked" chip opens a prompt; the password goes only in the unlock message.
test("unlock sends the password once in one message, an empty one sends nothing, and the answers are told in two words", async () => {
  const { r, sent, unlocked, vaultRefused } = rig();
  assert.equal(r.unlock(""), false);
  assert.deepEqual(sent, []);
  assert.equal(r.unlock("pw-1"), true);
  assert.deepEqual(sent, [{ t: "unlock_vault", password: "pw-1" }]);
  assert.equal(r.onText('{"t":"vault_refused","code":"wrong_password","message":"Wrong password"}'), true);
  assert.deepEqual(vaultRefused, [{ code: "wrong_password", text: "Wrong password" }]);
  assert.equal(r.onText('{"t":"vault_unlocked"}'), true);
  assert.equal(unlocked.length, 1);
});

test("the vault words never carry the password and an unknown refusal says the computer's words", async () => {
  const { r, vaultRefused } = rig();
  assert.equal(VAULT_UNLOCK_WORDS.wrong_password, "Wrong password");
  r.onText('{"t":"vault_refused","code":"new_code","message":"because"}');
  assert.equal(vaultRefused[0].text, "because");
  assert.equal(r.onText("not ours"), false);
});

test("the chip says only Vault locked, with the long explanation as its tooltip", () => {
  assert.equal(VAULT_CHIP, "Vault locked");
  assert.ok(VAULT_LOCKED.length > VAULT_CHIP.length);
});
