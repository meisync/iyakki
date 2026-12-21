// Node tests of the phone's per-computer menu (F-MOB-154, D-MOB-MENU-1): the rules that need no page. The gear and the Settings page are gone, so
// every control of that page is in the computer's menu or on the first screen: these tests say which, and that nothing was lost.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
const require = createRequire(import.meta.url);
const M = require('../app/computermenu.js');
const VP = require('../app/vpnprofiles.js');

const C = { id: 1, name: 'HP', direct: ['iyakki-7a40ba.local:8443', '192.168.1.20:8443', '10.0.0.5:8443', 'hp.lan:8443'], vpn: ['10.99.0.4:8443'], pin: 'ab'.repeat(32), view: 'mobile' };
const state = () => VP.emptyState();

test('the face is one short line: how it connects, no Reached, no addresses', () => {
  assert.equal(M.face({ way: 'Direct', reached: 'directly' }), 'Connects: Direct');
});

test('the menu keeps every option of the old Settings page, none lost', () => {
  const ids = M.sections({ c: C, vpn: state(), watching: { available: true, on: false } }).map((s) => s.id);
  assert.deepEqual(ids, ['name', 'details', 'openas', 'tiles', 'connection', 'watching', 'forget']);
});

test('Details holds every address, the fingerprint start and how it opens', () => {
  const d = M.sections({ c: C, vpn: state(), watching: { available: false } }).find((s) => s.id === 'details');
  assert.ok(d.facts.some((f) => f[0] === 'Host name' && f[1] === 'HP'), 'the host name stays under Details');
  const text = d.facts.map((f) => f.join(': ')).join('\n');
  for (const a of [...C.direct, ...C.vpn]) assert.ok(text.includes(a), a);
  assert.ok(text.includes('abababab'));
  assert.ok(text.includes('through the VPN'));
});

test('Open as is a radio list of two, the saved one picked', () => {
  const o = (view) => M.sections({ c: { ...C, view }, vpn: state(), watching: { available: false } }).find((s) => s.id === 'openas');
  assert.deepEqual(o('screen').choices.map((x) => [x.value, x.picked]), [['mobile', false], ['screen', true]]);
  assert.deepEqual(o('mobile').choices.map((x) => [x.value, x.picked]), [['mobile', true], ['screen', false]]);
  assert.deepEqual(o('mobile').choices.map((x) => x.label), ['Mobile view', 'Remote screen']);
});

test('Connection: Direct and each WireGuard profile; the use choice only with a profile', () => {
  let s = state();
  const none = M.sections({ c: C, vpn: s, watching: { available: false } }).find((x) => x.id === 'connection');
  assert.deepEqual(none.choices.map((x) => x.label), ['Direct (no VPN)']);
  assert.equal(none.choices[0].picked, true);
  assert.deepEqual(none.use, []);
  const add = VP.addProfile(s, { name: 'Home', type: 'wireguard', text: 'x' });
  s = add.state || add;
  const withP = M.sections({ c: VP.setComputerChoice(C, VP.computerProfiles(s)[0].id, 'always'), vpn: s, watching: { available: false } }).find((x) => x.id === 'connection');
  assert.deepEqual(withP.choices.map((x) => x.label), ['Direct (no VPN)', 'Home']);
  assert.equal(withP.choices[1].picked, true);
  assert.deepEqual(withP.use.map((x) => [x.label, x.picked]), [['When connecting', false], ['Always on', true]]);
});

test('Watching: off and on, and the agent notice entry, only where the shell has them', () => {
  const w = (watching) => M.sections({ c: C, vpn: state(), watching }).map((s) => s.id);
  assert.ok(!w({ available: false }).includes('watching'));
  const on = M.sections({ c: C, vpn: state(), watching: { available: true, on: true, line: 'Watching: watching' } }).find((s) => s.id === 'watching');
  assert.deepEqual(on.choices.map((x) => [x.label, x.picked]), [['Off', false], ['Tell me when an agent needs me', true]]);
  const off = M.sections({ c: C, vpn: state(), watching: { available: true, on: false } }).find((s) => s.id === 'watching');
  assert.deepEqual(off.choices.map((x) => x.picked), [true, false]);
});

test('Forget asks first, with the computer named', () => {
  const f = M.sections({ c: C, vpn: state(), watching: { available: false } }).find((s) => s.id === 'forget');
  assert.equal(f.ask, 'Forget HP?', 'one question, no explanation');
  assert.deepEqual(f.buttons, ['Forget', 'Cancel']);
});

test('the first screen reaches every global control without the gear', () => {
  const g = M.globalEntries();
  for (const k of ['scan', 'address', 'find', 'vpn', 'paste', 'qr', 'clipboard', 'files', 'radio', 'mode']) assert.ok(g[k], k);
  assert.equal(g.mode, 'VPN screen: Connect choice');
  assert.ok(!Object.values(g).includes('gear'));
});

test('a failed connect names the next step when the phone is on Wi-Fi', () => {
  const s = 'The computer did not answer (4 addresses tried). Is it on, and on this network?';
  assert.equal(M.failureWords(s, { wifi: true }), s + ' Try Find computers.');
  assert.equal(M.failureWords(s, { wifi: false }), s);
  const other = 'The VPN to home is off. Turn it on, then try again.';
  assert.equal(M.failureWords(other, { wifi: true }), other);
});

// F-MOB-154 (D-MOB-MENU-1, owner 2026-12-07): the menu is a sheet: fixed header with the name, body edited as a draft, fixed footer Save / Cancel.
const W = { available: true, on: false };
test('cleanName trims, collapses blanks, caps at 40 characters, plain text only', () => {
  assert.equal(M.cleanName('  Home PC  '), 'Home PC');
  assert.equal(M.cleanName('a\n\tb   c'), 'a b c');
  assert.equal(M.cleanName('x'.repeat(60)).length, 40);
  assert.equal(M.cleanName('   '), '');
  assert.equal(M.cleanName(undefined), '');
  assert.equal(M.cleanName('<b>Hi</b>\u0000'), '<b>Hi</b>', 'kept as text; the page sets textContent only');
});

test('nameOf: the custom name if set, else the host name, else the first address, else Computer', () => {
  assert.equal(M.nameOf({ ...C, custom: 'Kitchen' }), 'Kitchen');
  assert.equal(M.nameOf({ ...C, custom: '   ' }), 'HP');
  assert.equal(M.nameOf(C), 'HP');
  assert.equal(M.nameOf({ direct: ['1.2.3.4:8443'] }), '1.2.3.4:8443');
  assert.equal(M.nameOf({}), 'Computer');
});

test('a computer without a custom name behaves as before: nothing changed, nothing to save', () => {
  const d = M.draftOf(C, W);
  assert.equal(M.isDirty(C, d, state()), false);
  assert.deepEqual(M.save(C, d, state()), { computer: C, watching: null, changed: false });
});

test('the draft is edited without touching the saved computer', () => {
  const d = M.draftOf(C, W);
  const d2 = M.edit(d, { name: 'Kitchen', view: 'screen' });
  assert.equal(C.custom, undefined);
  assert.equal(C.view, 'mobile');
  assert.equal(d2.c.custom, 'Kitchen');
  assert.equal(d2.c.view, 'screen');
  assert.equal(M.isDirty(C, d2, state()), true);
});

test('the sections of a draft show the drafted choices (radio rows follow the draft)', () => {
  const d = M.edit(M.draftOf(C, W), { view: 'screen' });
  const s = M.sections({ c: d.c, vpn: state(), watching: { available: true, on: d.watching } });
  assert.deepEqual(s.find((x) => x.id === 'openas').choices.map((x) => x.picked), [false, true]);
  assert.equal(s.find((x) => x.id === 'name').value, '');
});

test('Save applies all at once: name, view, connection and watching', () => {
  let v = state();
  const add = VP.addProfile(v, { name: 'Home', type: 'wireguard', text: 'x' });
  v = add.state || add;
  const id = VP.computerProfiles(v)[0].id;
  let d = M.draftOf(C, W);
  d = M.edit(d, { name: '  Kitchen  ', view: 'screen', connection: { profile: id, mode: 'always' }, watching: true });
  assert.equal(M.isDirty(C, d, v), true);
  const r = M.save(C, d, v);
  assert.equal(r.changed, true);
  assert.equal(r.computer.custom, 'Kitchen');
  assert.equal(r.computer.view, 'screen');
  assert.deepEqual(VP.computerChoice(r.computer, v), { profile: id, mode: 'always' });
  assert.equal(r.watching, 'on');
  assert.equal(r.computer.id, C.id);
  assert.equal(r.computer.name, 'HP', 'the host name is never overwritten');
});

test('Save with an empty name goes back to the host name', () => {
  const named = { ...C, custom: 'Kitchen' };
  const d = M.edit(M.draftOf(named, W), { name: '   ' });
  assert.equal(M.isDirty(named, d, state()), true);
  const r = M.save(named, d, state());
  assert.equal(r.computer.custom, undefined);
  assert.equal(M.nameOf(r.computer), 'HP');
});

test('watching off is reported only when it was on', () => {
  const on = M.draftOf(C, { available: true, on: true });
  assert.equal(M.save(C, M.edit(on, { watching: false }), state()).watching, 'off');
  assert.equal(M.save(C, M.edit(M.draftOf(C, W), { watching: false }), state()).watching, null);
});

test('Cancel discards: the saved computer is unchanged and a fresh draft is clean', () => {
  const d = M.edit(M.draftOf(C, W), { name: 'Kitchen', view: 'screen' });
  assert.equal(M.isDirty(C, d, state()), true);
  const fresh = M.draftOf(C, W);
  assert.equal(M.isDirty(C, fresh, state()), false);
  assert.equal(C.custom, undefined);
});

test('leaving asks "Discard changes?" only when something changed', () => {
  const clean = M.draftOf(C, W);
  assert.equal(M.leaveAsk(C, clean, state()), '');
  assert.equal(M.leaveAsk(C, M.edit(clean, { name: 'X' }), state()), 'Discard changes?');
  assert.equal(M.leaveAsk(C, M.edit(clean, { name: '   ' }), state()), '', 'blank stays no custom name: no change');
  assert.equal(M.leaveAsk({ ...C, custom: 'A' }, M.edit(M.draftOf({ ...C, custom: 'A' }, W), { name: ' A ' }), state()), '', 'a name that cleans to the same text is no change');
});

test('the custom name shows on the face, in the header, in the forget question and in banners', () => {
  const k = { ...C, custom: 'Kitchen' };
  const s = M.sections({ c: k, vpn: state(), watching: { available: false } });
  assert.equal(s.find((x) => x.id === 'forget').ask, 'Forget Kitchen?');
  assert.equal(s.find((x) => x.id === 'name').value, 'Kitchen');
  assert.equal(M.header(k), 'Kitchen');
  assert.equal(M.header(C), 'HP');
  assert.equal(M.barName(k), 'Kitchen');
  assert.equal(M.barName({ ...C, custom: 'k'.repeat(60) }).length, 40);
  assert.equal(M.bannerName(k), 'Kitchen');
});

test('the Name section is first and its limit is 40', () => {
  const n = M.sections({ c: C, vpn: state(), watching: { available: false } })[0];
  assert.equal(n.id, 'name');
  assert.equal(n.max, 40);
  assert.equal(M.MAX_NAME, 40);
});

// F-MOB-181, F-MOB-188: the phone's tiles (the workspace browser and the feature browser) are an EXPERIMENTAL setting of each computer, off by default.
test('Phone tiles is a labelled experimental setting, off unless chosen, and only offered with the Mobile view', () => {
  const t = (c) => M.sections({ c, vpn: state(), watching: { available: false } }).find((s) => s.id === 'tiles');
  const off = t(C);
  assert.match(off.title, /experimental/i);
  assert.deepEqual(off.choices.map((x) => [x.value, x.picked]), [['off', true], ['on', false]]);
  assert.deepEqual(t({ ...C, tiles: true }).choices.map((x) => [x.value, x.picked]), [['off', false], ['on', true]]);
  assert.equal(t({ ...C, view: 'screen' }), undefined, 'the Remote screen has no tiles');
});

test('choosing the tiles is a draft that Save keeps and Cancel drops, and only true or false is ever stored', () => {
  let d = M.draftOf(C, null);
  d = M.edit(d, { tiles: true });
  assert.equal(M.isDirty(C, d, state()), true);
  assert.equal(M.save(C, d, state()).computer.tiles, true);
  const back = M.edit(d, { tiles: false });
  assert.equal(M.isDirty(C, back, state()), false, 'back to the stored value is no change');
  assert.equal(M.edit(M.draftOf(C, null), { tiles: 'yes please' }).c.tiles, true);
  const on = { ...C, tiles: true };
  assert.equal(M.save(on, M.edit(M.draftOf(on, null), { tiles: false }), state()).computer.tiles, false);
});

test('the page is asked for the tiles only for the Mobile view with the setting on', () => {
  assert.equal(M.tilesParam({ ...C, tiles: true }, true), 'tiles=1');
  assert.equal(M.tilesParam(C, true), '');
  assert.equal(M.tilesParam({ ...C, tiles: true }, false), '', 'a panel or the Remote screen never asks for it');
  assert.equal(M.tilesParam({ ...C, tiles: 'on' }, true), '', 'only true counts');
});
