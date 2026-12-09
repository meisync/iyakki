// Node tests of the phone's computer list (OWNER-BUGS #16, KI-5947, F-MOB-154): one entry per fingerprint, however many addresses reach it.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
const L = createRequire(import.meta.url)('../app/computerlist.js');

const FP = 'ab'.repeat(32);
const found = (addr, name) => ({ id: 'addr:' + addr, name, signer: '', pin: FP, direct: [addr], vpn: [] });

test('owner steps: Find adds the machine under two addresses, the list has one tile that keeps both', () => {
  let list = L.add([], found('iyakki-7a40ba.local:8443', 'iyakki'));
  list = L.add(list, found('iyakki:8443', 'iyakki'));
  assert.equal(list.length, 1);
  assert.deepEqual([...list[0].direct].sort(), ['iyakki-7a40ba.local:8443', 'iyakki:8443']);
});

test('adding a known fingerprint merges and keeps the link and the custom name', () => {
  let list = L.add([], { ...found('10.0.0.5:8443', 'hp'), linked: true, custom: 'Desk' });
  list = L.add(list, found('hp.local:8443', 'hp'));
  assert.equal(list.length, 1);
  assert.equal(list[0].linked, true);
  assert.equal(list[0].custom, 'Desk');
  assert.equal(list[0].direct[0], '10.0.0.5:8443');
});

test('duplicates already on a phone merge on load, the one with the link survives', () => {
  const a = found('iyakki:8443', 'iyakki');
  const b = { ...found('iyakki-7a40ba.local:8443', 'iyakki'), linked: true };
  const list = L.dedupe([a, b, { id: 'x', name: 'other', pin: 'cd'.repeat(32), direct: ['o:8443'], vpn: [] }]);
  assert.equal(list.length, 2);
  const m = list.find((c) => c.pin === FP);
  assert.equal(m.linked, true);
  assert.equal(m.direct.length, 2);
});

test('entries without a fingerprint stay apart unless they have the same id', () => {
  const list = L.dedupe([{ id: 'link:a', direct: ['a:1'], vpn: [] }, { id: 'link:b', direct: ['b:1'], vpn: [] }]);
  assert.equal(list.length, 2);
  assert.equal(L.add(list, { id: 'link:a', direct: ['a:1', 'c:1'], vpn: [] }).length, 2);
});

test('Forget removes only that computer; the link of the other stays', () => {
  const other = { ...found('o:8443', 'o'), pin: 'cd'.repeat(32), linked: true };
  const mine = { ...found('iyakki:8443', 'iyakki'), linked: true };
  const p = L.forgetPlan([mine, other], mine);
  assert.deepEqual(p.list, [other]);
  assert.equal(p.list[0].linked, true);
  assert.deepEqual(p.shell, [['iyakki:8443', FP]]);
});

test('Forget never clears stored state another entry still needs (same address or fingerprint)', () => {
  const a = { id: 'a', name: 'a', pin: '', direct: ['same:8443', 'a:8443'], vpn: [], linked: true };
  const b = { id: 'b', name: 'b', pin: '', direct: ['same:8443'], vpn: [], linked: true };
  const p = L.forgetPlan([a, b], a);
  assert.deepEqual(p.shell, [['a:8443', '']]);
  assert.equal(p.list[0].linked, true);
  const c = { ...found('x:1', 'c'), id: 'c' };
  const d = { ...found('y:1', 'd'), id: 'd', linked: true };
  assert.deepEqual(L.forgetPlan([c, d], c).shell, [], 'a twin by fingerprint keeps the device key');
  assert.equal(L.forgetPlan([c, d], c).list[0].linked, true);
});

test('after the twin is forgotten the linked computer is still linked (no "no link")', () => {
  const twin = found('iyakki:8443', 'iyakki');
  const linked = { ...found('iyakki-7a40ba.local:8443', 'iyakki'), linked: true };
  const p = L.forgetPlan([twin, linked], twin);
  assert.equal(p.list.length, 1);
  assert.equal(p.list[0].linked, true);
  // the shell keys the relay port, the sign-in storage and the device key by the fingerprint (MainActivity.portKey), so a twin shares them:
  // Forget of the other tile must not call shell.forget at all (that call was what left the twin with "no link")
  assert.deepEqual(p.shell, []);
});
