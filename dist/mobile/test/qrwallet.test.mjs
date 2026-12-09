// Node tests of the phone QR wallet's pure rules (F-MOB-156, D-MOB-QRWALLET-1): name cleaning and suggestion, the limits, the newest-first list,
// rename and delete, the lock timing (60 s and background), and the refusal to save without a screen lock. No page and no Keystore here.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
const W = createRequire(import.meta.url)('../app/qrwallet.js');

test('a name is trimmed, squeezed and cut at 40 characters; an empty one falls back to the first words of the text', () => {
  assert.equal(W.cleanName('  Wi-Fi   home \n', 'x'), 'Wi-Fi home');
  assert.equal(W.cleanName('a'.repeat(80), 'x').length, 40);
  assert.equal(W.cleanName('   ', 'WIFI:S:Home;T:WPA;P:secret;;'), 'WIFI:S:Home;T:WPA;P:secret;;'.slice(0, 30));
  assert.equal(W.cleanName('', 'one two three four five six'), 'one two three four');
  assert.equal(W.cleanName('', ''), 'QR code');
});

test('the suggestion uses the first four words and at most 30 characters', () => {
  assert.equal(W.suggestName('https://example.com/a/very/long/address/that/goes/on'), 'https://example.com/a/very/lon');
  assert.equal(W.suggestName('Ticket for the show tonight'), 'Ticket for the show');
});

test('the limits: 100 items, text up to 4096 bytes (counted as UTF-8), no empty text', () => {
  assert.equal(W.MAX_ITEMS, 100);
  assert.equal(W.MAX_BYTES, 4096);
  assert.equal(W.canAdd([], 'hi').ok, true);
  assert.equal(W.canAdd([], '').ok, false);
  assert.equal(W.canAdd([], 'a'.repeat(4096)).ok, true);
  assert.equal(W.canAdd([], 'a'.repeat(4097)).ok, false);
  assert.equal(W.canAdd([], 'é'.repeat(2049)).ok, false); // 4098 bytes
  const full = Array.from({ length: 100 }, (_, i) => ({ id: 'i' + i, name: 'n', text: 't', at: i }));
  const r = W.canAdd(full, 'hi');
  assert.equal(r.ok, false);
  assert.match(r.error, /100/);
});

test('the list is newest first, ids are unique, rename cleans, delete removes one', () => {
  let l = W.add([], 'First', 'a', 1000);
  l = W.add(l, 'Second', 'b', 2000);
  l = W.add(l, '', 'Ticket for the show tonight', 2000);
  assert.deepEqual(l.map((x) => x.name), ['Ticket for the show', 'Second', 'First']);
  assert.equal(new Set(l.map((x) => x.id)).size, 3);
  const l2 = W.rename(l, l[1].id, '  Wi-Fi   home ');
  assert.equal(l2.find((x) => x.id === l[1].id).name, 'Wi-Fi home');
  assert.equal(l[1].name, 'Second'); // the old list is not changed
  assert.equal(W.remove(l2, l[0].id).length, 2);
  assert.equal(W.remove(l2, 'nope').length, 3);
  assert.equal(W.rename(l, 'nope', 'x').length, 3);
});

test('a stored list that is damaged reads as what can be read', () => {
  assert.deepEqual(W.parse('not json'), []);
  assert.deepEqual(W.parse(''), []);
  assert.deepEqual(W.parse('{"v":1,"items":[{"id":"a","name":"n","text":"t","at":5},{"x":1},7]}').map((x) => x.id), ['a']);
  assert.equal(JSON.parse(W.serialize([{ id: 'a', name: 'n', text: 't', at: 5 }])).v, 1);
});

test('the wallet locks after 60 s, when the app goes to the background, and never stays open without an unlock', () => {
  assert.equal(W.AUTO_LOCK_MS, 60000);
  assert.equal(W.shouldLock({ unlockedAt: 0, now: 1000, hidden: false, lastActive: 1000 }), false);
  assert.equal(W.shouldLock({ unlockedAt: 0, now: 61000, hidden: false, lastActive: 0 }), true);
  assert.equal(W.shouldLock({ unlockedAt: 0, now: 61000, hidden: false, lastActive: 50000 }), false); // activity restarts the 60 s
  assert.equal(W.shouldLock({ unlockedAt: 0, now: 1000, hidden: true, lastActive: 1000 }), true);
  assert.equal(W.shouldLock({ unlockedAt: null, now: 1000, hidden: false, lastActive: 0 }), true);
});

test('saving is refused with one short line when the phone has no screen lock', () => {
  assert.deepEqual(W.saveGate(true), { ok: true });
  const g = W.saveGate(false);
  assert.equal(g.ok, false);
  assert.match(g.message, /screen lock/i);
  assert.ok(g.message.length < 90);
});

test('a thumbnail is drawn only after the unlock', () => {
  assert.equal(W.showThumb(true), true);
  assert.equal(W.showThumb(false), false);
});

// ---- expiry (owner request 2026-12-08, OWNER-BUGS 34)
const T0 = Date.UTC(2026, 11, 8, 10, 0, 0);

test('expiryFrom adds hours and days exactly, months and years by the calendar, and refuses bad input with a short word', () => {
  assert.deepEqual(W.expiryFrom(T0, 3, 'hours'), { ok: true, at: T0 + 3 * 3600000 });
  assert.deepEqual(W.expiryFrom(T0, 2, 'days'), { ok: true, at: T0 + 2 * 86400000 });
  assert.equal(W.expiryFrom(T0, 1, 'months').at, Date.UTC(2027, 0, 8, 10, 0, 0));
  assert.equal(W.expiryFrom(T0, 2, 'years').at, Date.UTC(2028, 11, 8, 10, 0, 0));
  assert.equal(W.expiryFrom(Date.UTC(2027, 0, 31), 1, 'months').at, Date.UTC(2027, 1, 28)); // no spill into March
  assert.equal(W.expiryFrom(T0, '5', 'days').ok, true); // text from a number field
  for (const [n, u] of [[0, 'days'], [1000, 'days'], [1.5, 'days'], [-1, 'days'], ['', 'days'], ['x', 'days'], [3, 'weeks'], [3, '']]) {
    const r = W.expiryFrom(T0, n, u);
    assert.equal(r.ok, false, String([n, u]));
    assert.ok(r.error.length < 40);
  }
  assert.equal(W.expiryFrom(T0, 999, 'years').ok, true);
});

test('isExpired is true at and after the time, never for a card without an expiry', () => {
  assert.equal(W.isExpired({ expiresAt: T0 }, T0), true);
  assert.equal(W.isExpired({ expiresAt: T0 }, T0 - 1), false);
  assert.equal(W.isExpired({ id: 'a' }, T0), false);
  assert.equal(W.isExpired({ expiresAt: null }, T0), false);
});

test('purgeExpired drops only expired cards and returns the same list when nothing is expired', () => {
  const l = [{ id: 'a', expiresAt: T0 - 1 }, { id: 'b' }, { id: 'c', expiresAt: T0 + 5 }, { id: 'd', expiresAt: T0 }];
  const r = W.purgeExpired(l, T0);
  assert.deepEqual(r.items.map((x) => x.id), ['b', 'c']);
  assert.equal(r.removed, 2);
  const keep = [{ id: 'b' }, { id: 'c', expiresAt: T0 + 5 }];
  const r2 = W.purgeExpired(keep, T0);
  assert.equal(r2.removed, 0);
  assert.equal(r2.items, keep);
});

test('expiryLabel is short: Expires in N unit, the biggest unit that fits, Expired, or empty', () => {
  assert.equal(W.expiryLabel({}, T0), '');
  assert.equal(W.expiryLabel({ expiresAt: T0 - 1 }, T0), 'Expired');
  assert.equal(W.expiryLabel({ expiresAt: T0 + 3 * 86400000 }, T0), 'Expires in 3 days');
  assert.equal(W.expiryLabel({ expiresAt: T0 + 86400000 }, T0), 'Expires in 1 day');
  assert.equal(W.expiryLabel({ expiresAt: T0 + 5 * 3600000 }, T0), 'Expires in 5 hours');
  assert.equal(W.expiryLabel({ expiresAt: T0 + 3600000 }, T0), 'Expires in 1 hour');
  assert.equal(W.expiryLabel({ expiresAt: T0 + 60000 }, T0), 'Expires in 1 hour'); // rounds up, never "0 hours"
  assert.equal(W.expiryLabel({ expiresAt: T0 + 90 * 86400000 }, T0), 'Expires in 3 months');
  assert.equal(W.expiryLabel({ expiresAt: T0 + 800 * 86400000 }, T0), 'Expires in 2 years');
});

test('add takes an optional expiresAt, setExpiry sets or clears it, old lists without the field load and stay without it', () => {
  const l = W.add([], 'A', 'a', 1000, T0 + 5);
  assert.equal(l[0].expiresAt, T0 + 5);
  assert.equal('expiresAt' in W.add([], 'B', 'b', 1000)[0], false);
  const s = W.setExpiry(l, l[0].id, T0 + 99);
  assert.equal(s[0].expiresAt, T0 + 99);
  assert.equal(l[0].expiresAt, T0 + 5); // old list unchanged
  assert.equal('expiresAt' in W.setExpiry(l, l[0].id, null)[0], false);
  const p = W.parse('{"v":1,"items":[{"id":"a","name":"n","text":"t","at":5},{"id":"b","name":"n","text":"t","at":6,"expiresAt":77},{"id":"c","name":"n","text":"t","at":7,"expiresAt":"soon"}]}');
  assert.equal(p.length, 3);
  assert.equal('expiresAt' in p[0], false);
  assert.equal(p[1].expiresAt, 77);
  assert.equal('expiresAt' in p[2], false); // a damaged value reads as no expiry
});
