// Node tests of what waits on each saved computer (F-MOB-28): the watcher's state lines carry a count; the list shows it only while it is live.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
const W = createRequire(import.meta.url)('../app/waitcount.js');

const FP = 'cd'.repeat(32);
const comp = (addr, pin) => ({ id: 'addr:' + addr, name: 'x', pin, direct: [addr], vpn: [] });
const text = (...lines) => ['granted', ...lines].join('\n');

test('a watching computer shows its count, found by address and fingerprint', () => {
  const st = W.parse(text('mini.local:8443\t' + FP + '\twatching\t3', 'hp:8443\t\twatching\t0'));
  assert.equal(st.perm, 'granted');
  assert.equal(W.waitingFor(st, comp('mini.local:8443', FP)), 3);
  assert.equal(W.waitingFor(st, comp('hp:8443', '')), 0);
});

test('a count that is not live is not shown: reconnecting, signed out, off and an old line without a count all read as none', () => {
  const st = W.parse(text('a:1\t\treconnecting\t5', 'b:1\t\tsignin\t2', 'c:1\t\twatching', 'd:1\t\twatching\tmany'));
  for (const a of ['a:1', 'b:1', 'c:1', 'd:1', 'unknown:1']) assert.equal(W.waitingFor(st, comp(a, '')), 0, a);
});

test('odd input never throws and counts are bounded and never negative', () => {
  assert.equal(W.waitingFor(W.parse(null), comp('a:1', '')), 0);
  assert.equal(W.waitingFor(W.parse(''), comp('a:1', '')), 0);
  const st = W.parse(text('a:1\t\twatching\t-4', 'b:1\t\twatching\t99999'));
  assert.equal(W.waitingFor(st, comp('a:1', '')), 0);
  assert.equal(W.waitingFor(st, comp('b:1', '')), 999);
});

test('a paused computer (open on the phone now) still shows the last count it told', () => {
  const st = W.parse(text('a:1\t\tpaused\t2'));
  assert.equal(W.waitingFor(st, comp('a:1', '')), 2);
});
