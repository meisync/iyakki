// Node tests of the phone's VPN profile list (F-MOB-19, F-MOB-126): the list state, the add form's validation words, the move of the old single
// kept profile into the list, the per-computer choice (profile + mode) and what a delete does to the computers that used it. Fake keys only.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
const V = createRequire(import.meta.url)('../app/vpnprofiles.js');

const K1 = 'A'.repeat(43) + '=';
const K2 = 'B'.repeat(43) + '=';
const wg = (over = {}) => {
  const o = { priv: 'PrivateKey = ' + K1, addr: 'Address = 10.0.0.2/32', pub: 'PublicKey = ' + K2, end: 'Endpoint = vpn.example.org:51820', ips: 'AllowedIPs = 10.0.0.0/24', ...over };
  return `[Interface]\n${[o.priv, o.addr].filter(Boolean).join('\n')}\n\n[Peer]\n${[o.pub, o.end, o.ips].filter(Boolean).join('\n')}\n${o.extra || ''}`;
};
const OVPN = 'client\nremote vpn.example.org 1194\ndev tun\n';
const kv = (init = {}) => { const m = { ...init }; return { get: (k) => m[k] || '', set: (k, v) => { m[k] = v; }, m }; };

test('a good WireGuard profile is accepted and says where it connects', () => {
  const r = V.parseProfile('wireguard', wg());
  assert.equal(r.ok, true);
  assert.deepEqual(r.errors, []);
  assert.equal(r.endpoint, 'vpn.example.org:51820');
});
test('missing PrivateKey is told in plain words', () => {
  const r = V.parseProfile('wireguard', wg({ priv: '' }));
  assert.equal(r.ok, false);
  assert.match(r.errors[0], /no PrivateKey/);
});
test('a PrivateKey that is not a key is refused and the key is never repeated', () => {
  const r = V.parseProfile('wireguard', wg({ priv: 'PrivateKey = hunter2-not-a-key' }));
  assert.equal(r.ok, false);
  assert.ok(r.errors.some((e) => /PrivateKey is not a valid key/.test(e)));
  assert.ok(!JSON.stringify(r).includes('hunter2'));
});
test('a bad endpoint is told: no port, port out of range, spaces', () => {
  for (const e of ['Endpoint = vpn.example.org', 'Endpoint = vpn.example.org:99999', 'Endpoint = vpn example.org:51820', 'Endpoint = :51820']) {
    const r = V.parseProfile('wireguard', wg({ end: e }));
    assert.equal(r.ok, false, e);
    assert.match(r.errors.join(' '), /Endpoint/, e);
  }
  assert.equal(V.parseProfile('wireguard', wg({ end: 'Endpoint = [2001:db8::1]:51820' })).ok, true);
});
test('missing Address, PublicKey, Endpoint, AllowedIPs, or no [Interface] each have their own sentence', () => {
  assert.match(V.parseProfile('wireguard', wg({ addr: '' })).errors.join(' '), /no Address/);
  assert.match(V.parseProfile('wireguard', wg({ pub: '' })).errors.join(' '), /no PublicKey/);
  assert.match(V.parseProfile('wireguard', wg({ end: '' })).errors.join(' '), /no Endpoint/);
  assert.match(V.parseProfile('wireguard', wg({ ips: '' })).errors.join(' '), /no AllowedIPs/);
  assert.match(V.parseProfile('wireguard', 'hello').errors.join(' '), /\[Interface\]/);
  assert.match(V.parseProfile('wireguard', '   ').errors.join(' '), /empty/);
});
test('an OpenVPN file pasted as WireGuard (and the reverse) is named', () => {
  assert.match(V.parseProfile('wireguard', OVPN).errors.join(' '), /OpenVPN/);
  assert.match(V.parseProfile('openvpn', wg()).errors.join(' '), /WireGuard/);
});
test('commands are counted and never run; unknown lines are counted, not fatal', () => {
  const r = V.parseProfile('wireguard', wg({ extra: '', priv: 'PrivateKey = ' + K1 + '\nPostUp = echo hi\nPreDown = true\nColour = red' }));
  assert.equal(r.ok, true);
  assert.equal(r.commands, 2);
  assert.equal(r.unknown, 1);
  assert.match(r.notes.join(' '), /2 lines? that run commands.*never run/);
  assert.match(r.notes.join(' '), /1 line.*not know/);
  assert.ok(!r.notes.join(' ').includes('echo hi'));
});
test('a second [Peer] is refused in words', () => {
  assert.match(V.parseProfile('wireguard', wg() + '\n[Peer]\nPublicKey = ' + K2 + '\n').errors.join(' '), /one server/);
});
test('OpenVPN needs a remote; commands are counted', () => {
  assert.equal(V.parseProfile('openvpn', OVPN).ok, true);
  assert.equal(V.parseProfile('openvpn', OVPN).endpoint, 'vpn.example.org:1194');
  assert.match(V.parseProfile('openvpn', 'client\ndev tun\n').errors.join(' '), /remote/);
  const r = V.parseProfile('openvpn', OVPN + 'up /etc/up.sh\nscript-security 2\n');
  assert.equal(r.commands, 2);
});
test('names: required, trimmed, at most 40, unique without regard to case', () => {
  const list = [{ id: 'p1', name: 'Home' }];
  assert.match(V.checkName('  ', list), /name/i);
  assert.match(V.checkName('home', list), /already/);
  assert.equal(V.checkName('home', list, 'p1'), '');
  assert.match(V.checkName('x'.repeat(41), list), /40/);
  assert.equal(V.checkName(' Work ', list), '');
});
test('the form is valid only with a good name and a good config (Create stays off until then)', () => {
  const s = V.emptyState();
  assert.equal(V.validateForm({ type: 'wireguard', name: '', text: wg() }, s).ok, false);
  assert.equal(V.validateForm({ type: 'wireguard', name: 'Home', text: '' }, s).ok, false);
  assert.equal(V.validateForm({ type: 'wireguard', name: 'Home', text: wg() }, s).ok, true);
  assert.equal(V.validateForm({ type: 'openvpn', name: 'Work', text: OVPN }, s).ok, true);
  assert.equal(V.validateForm({ type: 'other', name: 'Work', text: OVPN }, s).ok, false);
});
test('add, rename, pick the active one, replace the config, remove', () => {
  let s = V.emptyState();
  let r = V.addProfile(s, { type: 'wireguard', name: 'Home', text: wg() });
  s = r.state;
  assert.equal(s.profiles.length, 1);
  assert.equal(s.active, r.id, 'the first profile becomes the active one');
  r = V.addProfile(s, { type: 'openvpn', name: 'Work', text: OVPN });
  s = r.state;
  assert.equal(s.active, s.profiles[0].id, 'a later one does not steal the choice');
  assert.notEqual(s.profiles[0].id, s.profiles[1].id);
  s = V.renameProfile(s, s.profiles[1].id, 'Office');
  assert.equal(s.profiles[1].name, 'Office');
  s = V.setActive(s, s.profiles[1].id);
  assert.equal(s.active, s.profiles[1].id);
  assert.equal(V.mirrorText(s), '', 'an OpenVPN profile is not given to the tunnel');
  s = V.setActive(s, '');
  assert.equal(s.active, '');
  s = V.setActive(s, s.profiles[0].id);
  assert.equal(V.mirrorText(s), wg());
  s = V.replaceConfig(s, s.profiles[0].id, wg({ end: 'Endpoint = other.example.org:1' }));
  assert.match(V.mirrorText(s), /other\.example\.org/);
  s = V.removeProfile(s, s.profiles[0].id);
  assert.equal(s.profiles.length, 1);
  assert.equal(s.active, '', 'removing the active one leaves None');
  assert.equal(V.mirrorText(s), '');
});
test('ids are never reused after a delete', () => {
  let s = V.addProfile(V.emptyState(), { type: 'wireguard', name: 'A', text: wg() }).state;
  const first = s.profiles[0].id;
  s = V.removeProfile(s, first);
  const again = V.addProfile(s, { type: 'wireguard', name: 'A', text: wg() });
  assert.notEqual(again.id, first);
});
test('save and load keep the list; the list has the secret only in the private store, the public view has none', () => {
  const k = kv();
  let s = V.addProfile(V.emptyState(), { type: 'wireguard', name: 'Home', text: wg() }).state;
  V.save(k, s);
  assert.equal(k.m.vpn, wg(), 'the run copy for the tunnel');
  const back = V.load(k);
  assert.equal(back.profiles[0].name, 'Home');
  assert.equal(back.active, s.active);
  const view = JSON.stringify(V.publicView(back));
  assert.ok(!view.includes(K1) && !view.includes('PrivateKey'));
});
test('the old single kept profile becomes "WireGuard" on first load, once', () => {
  const k = kv({ vpn: wg() });
  const s = V.load(k);
  assert.equal(s.profiles.length, 1);
  assert.equal(s.profiles[0].name, 'WireGuard');
  assert.equal(s.profiles[0].type, 'wireguard');
  assert.equal(s.active, s.profiles[0].id);
  assert.equal(V.load(k).profiles.length, 1, 'a second load does not add another');
  assert.ok(k.m.vpnprofs, 'the list was saved at once');
});
test('an old kept OpenVPN profile becomes "OpenVPN" and is not active', () => {
  const s = V.load(kv({ vpn: OVPN }));
  assert.equal(s.profiles[0].name, 'OpenVPN');
  assert.equal(s.profiles[0].type, 'openvpn');
  assert.equal(s.active, '');
});
test('nothing kept: an empty list; garbage in the store: an empty list, not a crash', () => {
  assert.deepEqual(V.load(kv()).profiles, []);
  assert.deepEqual(V.load(kv({ vpnprofs: '{nope' })).profiles, []);
});
test('rows: None first, a radio per profile, plain state lines', () => {
  let s = V.addProfile(V.emptyState(), { type: 'wireguard', name: 'Home', text: wg() }).state;
  s = V.addProfile(s, { type: 'openvpn', name: 'Work', text: OVPN }).state;
  const now = 1000000;
  let rows = V.rows(s, { state: 'off' }, 0, now);
  assert.deepEqual(rows.map((r) => r.name), ['None', 'Home', 'Work']);
  assert.deepEqual(rows.map((r) => r.selected), [false, true, false]);
  assert.equal(rows[1].line, 'Off');
  assert.equal(rows[1].typeLabel, 'WireGuard');
  assert.equal(rows[2].typeLabel, 'OpenVPN');
  assert.match(rows[2].line, /OpenVPN app/);
  rows = V.rows(s, { state: 'up', tx: 1048576, rx: 204800 }, now - 130000, now);
  assert.equal(rows[1].line, 'Connected 2 min, 1.2 MB');
  assert.equal(rows[0].line, '');
  rows = V.rows(s, { state: 'connecting' }, 0, now);
  assert.equal(rows[1].line, 'Connecting...');
  rows = V.rows(s, { state: 'error', message: 'No answer' }, 0, now);
  assert.match(rows[1].line, /^Problem: No answer/);
  s = V.setActive(s, '');
  assert.deepEqual(V.rows(s, { state: 'off' }, 0, now).map((r) => r.selected), [true, false, false]);
});
test('only the active profile shows the live state', () => {
  let s = V.addProfile(V.emptyState(), { type: 'wireguard', name: 'A', text: wg() }).state;
  s = V.addProfile(s, { type: 'wireguard', name: 'B', text: wg() }).state;
  const rows = V.rows(s, { state: 'up', tx: 10, rx: 10 }, 0, 100000);
  assert.match(rows[1].line, /^Connected/);
  assert.equal(rows[2].line, 'Off');
});
test('switch: on only with an active WireGuard profile; the words', () => {
  let s = V.emptyState();
  assert.equal(V.switchState(s, { state: 'off' }).enabled, false);
  s = V.addProfile(s, { type: 'wireguard', name: 'A', text: wg() }).state;
  assert.deepEqual(V.switchState(s, { state: 'off' }), { enabled: true, on: false, label: 'Off' });
  assert.deepEqual(V.switchState(s, { state: 'up' }), { enabled: true, on: true, label: 'On' });
  assert.equal(V.switchState(s, { state: 'connecting' }).on, true);
});

// ---- the computer's choice
test('a computer with no setting is Direct; the old Off reads as Direct', () => {
  const s = V.addProfile(V.emptyState(), { type: 'wireguard', name: 'WireGuard', text: wg() }).state;
  assert.deepEqual(V.computerChoice({ id: 'c' }, s), { profile: '', mode: 'off' });
  assert.deepEqual(V.computerChoice({ id: 'c', vpnuse: 'off' }, s), { profile: '', mode: 'off' });
});
test('an old "when connecting"/"always" with no profile id reads as the migrated WireGuard profile', () => {
  const s = V.load(kv({ vpn: wg() }));
  const id = s.profiles[0].id;
  assert.deepEqual(V.computerChoice({ id: 'c', vpnuse: 'when' }, s), { profile: id, mode: 'when' });
  assert.deepEqual(V.computerChoice({ id: 'c', vpnuse: 'always' }, s), { profile: id, mode: 'always' });
  assert.deepEqual(V.computerChoice({ id: 'c', vpnuse: 'when' }, V.emptyState()), { profile: '', mode: 'off' }, 'no profile at all: Direct');
});
test('setting a profile keeps the old fields and adds the profile id; Direct maps to Off', () => {
  const s = V.addProfile(V.emptyState(), { type: 'wireguard', name: 'Home', text: wg() }).state;
  const id = s.profiles[0].id;
  const c = V.setComputerChoice({ id: 'c', name: 'n', direct: ['a'], vpn: [] }, id, '');
  assert.equal(c.vpnprofile, id);
  assert.equal(c.vpnuse, 'when', 'the second choice starts at When connecting');
  assert.equal(c.name, 'n');
  assert.equal(V.setComputerChoice(c, id, 'always').vpnuse, 'always');
  const d = V.setComputerChoice(c, '', 'always');
  assert.equal(d.vpnuse, 'off');
  assert.equal(d.vpnprofile, '');
});
test('only WireGuard profiles are offered to a computer', () => {
  let s = V.addProfile(V.emptyState(), { type: 'wireguard', name: 'Home', text: wg() }).state;
  s = V.addProfile(s, { type: 'openvpn', name: 'Work', text: OVPN }).state;
  assert.deepEqual(V.computerProfiles(s).map((p) => p.name), ['Home']);
});
test('a computer pointing at a profile that is gone reads as Direct', () => {
  const s = V.emptyState();
  assert.deepEqual(V.computerChoice({ id: 'c', vpnuse: 'when', vpnprofile: 'p9' }, s), { profile: '', mode: 'off' });
});
test('delete of a profile in use: those computers fall back to Direct and a notice names them', () => {
  const list = [{ id: 'a', name: 'Desk', vpnuse: 'when', vpnprofile: 'p1' }, { id: 'b', name: 'Lab', vpnuse: 'always', vpnprofile: 'p2' }, { id: 'c', name: 'Pi' }];
  const r = V.fallBack(list, 'p1');
  assert.deepEqual(r.names, ['Desk']);
  assert.equal(r.computers.find((c) => c.id === 'a').vpnuse, 'off');
  assert.equal(r.computers.find((c) => c.id === 'a').vpnprofile, '');
  assert.equal(r.computers.find((c) => c.id === 'b').vpnprofile, 'p2');
  assert.equal(V.deleteNotice('Home', ['Desk']), 'Deleted Home. Desk now connects directly.');
  assert.equal(V.deleteNotice('Home', ['Desk', 'Lab']), 'Deleted Home. Desk and Lab now connect directly.');
  assert.equal(V.deleteNotice('Home', []), 'Deleted Home.');
  assert.equal(V.usedBy(list, 'p2').length, 1);
});
test('the tunnel is shared: a computer of another profile is refused while one is running', () => {
  let s = V.addProfile(V.emptyState(), { type: 'wireguard', name: 'A', text: wg() }).state;
  s = V.addProfile(s, { type: 'wireguard', name: 'B', text: wg() }).state;
  const [a, b] = s.profiles.map((p) => p.id);
  assert.equal(V.tunnelConflict(s, b, { state: 'off' }), '');
  assert.equal(V.tunnelConflict(s, a, { state: 'up' }), '');
  assert.match(V.tunnelConflict(s, b, { state: 'up' }), /A is on.*Stop it first/);
});
test('the add form hands a pasted or uploaded text the same way and an upload is capped', () => {
  assert.equal(V.uploadProblem({ size: 70000 }), 'This file is too big to be a VPN profile.');
  assert.equal(V.uploadProblem({ size: 500 }), '');
  assert.equal(V.guessType('wg0.conf', wg()), 'wireguard');
  assert.equal(V.guessType('home.ovpn', OVPN), 'openvpn');
  assert.equal(V.guessType('x.txt', OVPN), 'openvpn');
});
test('the stored list holds no key outside the profile text', () => {
  const s = V.addProfile(V.emptyState(), { type: 'wireguard', name: 'Home', text: wg() }).state;
  const view = V.publicView(s);
  assert.equal(view.profiles[0].text, undefined);
  assert.equal(view.profiles[0].hasKey, true);
  assert.equal(V.keyLine(s, s.profiles[0].id), 'PrivateKey: stored, hidden');
});

// ---- F-MOB-152 (D-MOB-AUTOVPN-1): the Automatic way starts the app's own tunnel by itself when no direct address answers
const withProfile = (name = 'VPN Home') => { const s = V.addProfile(V.emptyState(), { type: 'wireguard', name, text: wg() }).state; return { s, id: s.profiles[0].id }; };
const pc = (over = {}) => ({ id: 'c1', name: 'Desk', direct: ['192.168.1.5:8443'], vpn: ['10.8.0.2:8443'], ...over });

test('Automatic with a picked WireGuard profile tries direct first and starts the tunnel only if nothing answers', () => {
  const { s, id } = withProfile();
  const p = V.connectPlan({ mode: 'auto', computer: pc(), state: s, tunnel: { state: 'off' } });
  assert.deepEqual([p.action, p.profile], ['direct-then-tunnel', id]);
});
test('Only directly never starts the tunnel; Only through the VPN always does', () => {
  const { s, id } = withProfile();
  assert.equal(V.connectPlan({ mode: 'direct', computer: pc(), state: s, tunnel: { state: 'off' } }).action, 'as-is');
  const p = V.connectPlan({ mode: 'vpn', computer: pc(), state: s, tunnel: { state: 'off' } });
  assert.deepEqual([p.action, p.profile], ['tunnel-first', id]);
});
test('the computer own setting wins over the global choice', () => {
  const { s, id } = withProfile();
  const c = V.setComputerChoice(pc(), id, 'when');
  assert.equal(V.connectPlan({ mode: 'direct', computer: c, state: s, tunnel: { state: 'off' } }).action, 'tunnel-first');
  assert.equal(V.connectPlan({ mode: 'auto', computer: c, state: s, tunnel: { state: 'off' } }).action, 'tunnel-first');
});
test('nothing is started without a WireGuard profile, without VPN addresses, or when a tunnel already runs', () => {
  const none = V.emptyState();
  assert.equal(V.connectPlan({ mode: 'auto', computer: pc(), state: none, tunnel: { state: 'off' } }).action, 'as-is');
  const { s } = withProfile();
  assert.equal(V.connectPlan({ mode: 'auto', computer: pc({ vpn: [] }), state: s, tunnel: { state: 'off' } }).action, 'as-is');
  assert.equal(V.connectPlan({ mode: 'auto', computer: pc(), state: s, tunnel: { state: 'up' } }).action, 'as-is');
  const o = V.addProfile(V.emptyState(), { type: 'openvpn', name: 'O', text: OVPN }).state;
  assert.equal(V.connectPlan({ mode: 'vpn', computer: pc(), state: o, tunnel: { state: 'off' } }).action, 'as-is');
});
test('Android permission is asked right after a profile is picked and at the connect step, never twice', () => {
  const a = V.permissionStep('profile-picked', false, 'wireguard');
  assert.equal(a.ask, true);
  assert.match(a.words, /Android will ask once to allow this app's VPN/);
  assert.equal(V.permissionStep('connect', false, 'wireguard').ask, true);
  assert.equal(V.permissionStep('profile-picked', true, 'wireguard').ask, false);
  assert.equal(V.permissionStep('connect', true, 'wireguard').ask, false);
  assert.equal(V.permissionStep('profile-picked', false, 'openvpn').ask, false);
});
test('the tunnel stops after an auto-started session unless something else needs it', () => {
  assert.equal(V.stopAfterSession({ auto: true, alwaysOn: false, manual: false }), 'stop');
  assert.equal(V.stopAfterSession({ auto: true, alwaysOn: true, manual: false }), 'keep');
  assert.equal(V.stopAfterSession({ auto: true, alwaysOn: false, manual: true }), 'keep');
  assert.equal(V.stopAfterSession({ auto: false, alwaysOn: false, manual: false }), 'keep');
});
test('a computer says how it will connect: Direct, VPN Home or Automatic', () => {
  const { s, id } = withProfile();
  assert.equal(V.connectWay({ mode: 'auto', computer: pc(), state: s }), 'Automatic');
  assert.equal(V.connectWay({ mode: 'auto', computer: pc(), state: V.emptyState() }), 'Direct');
  assert.equal(V.connectWay({ mode: 'direct', computer: pc(), state: s }), 'Direct');
  assert.equal(V.connectWay({ mode: 'vpn', computer: pc(), state: s }), 'VPN Home');
  assert.equal(V.connectWay({ mode: 'auto', computer: V.setComputerChoice(pc(), id, 'always'), state: s }), 'VPN Home, always on');
  assert.equal(V.connectWay({ mode: 'auto', computer: V.setComputerChoice(pc(), id, 'when'), state: s }), 'VPN Home');
});
test('the VPN screen says what happens under a picked profile', () => {
  const { s } = withProfile('Office');
  assert.match(V.autoLine(s, 'auto'), /Computers that are not reachable at home connect through this VPN automatically/);
  assert.match(V.autoLine(s, 'direct'), /only directly/i);
  assert.equal(V.autoLine(V.emptyState(), 'auto'), '');
  assert.match(V.startingLine('Office'), /^Starting VPN Office\.\.\./);
  assert.match(V.timeoutLine('Office'), /did not answer in a minute/);
});

// ---- the VPN screen's one action: Connect and find computers (only computers paired before or added by address, never a scan of the VPN subnet)
const PIN = 'a'.repeat(64);
const PIN2 = 'b'.repeat(64);
test('find through the VPN: the computers to look at are those with a VPN address and a saved fingerprint', () => {
  const list = [pc({ id: 'a', name: 'Desk', pin: PIN }), pc({ id: 'b', name: 'Lab', pin: PIN, vpn: [] }), pc({ id: 'c', name: 'Old', pin: '' })];
  const t = V.vpnFindTargets(list);
  assert.deepEqual(t.look.map((x) => [x.id, x.addrs]), [['a', ['10.8.0.2:8443']]]);
  assert.deepEqual(t.noVpnAddress, ['Lab']);
  assert.deepEqual(t.noFingerprint, ['Old']);
});
test('find through the VPN: only an answer with the saved fingerprint counts; another certificate is never trusted', () => {
  const list = [pc({ id: 'a', name: 'Desk', pin: PIN }), pc({ id: 'b', name: 'Lab', pin: PIN }), pc({ id: 'd', name: 'Den', pin: PIN })];
  const r = V.vpnFindResult(list, { a: [PIN], b: [''], d: [PIN2] });
  assert.deepEqual(r.reachable.map((x) => x.name), ['Desk']);
  assert.deepEqual(r.notAnswering, ['Lab', 'Den']);
  assert.deepEqual(r.otherCertificate, ['Den']);
  assert.equal(r.reachable[0].addr, '10.8.0.2:8443');
});
test('find through the VPN: the words say reachable, not answering, and that only paired computers can be found', () => {
  const list = [pc({ id: 'a', name: 'Desk', pin: PIN }), pc({ id: 'b', name: 'Lab', pin: PIN })];
  const w = V.vpnFindWords(V.vpnFindResult(list, { a: [PIN], b: [''] }));
  assert.ok(w.includes('Reachable through this VPN: Desk'));
  assert.ok(w.includes('Not answering: Lab'));
  assert.match(w.join(' '), /Only computers that were paired before or added by address can be found this way/);
  const none = V.vpnFindWords(V.vpnFindResult([], {}));
  assert.match(none.join(' '), /No computer is saved yet/);
  assert.match(none.join(' '), /Add by VPN address/);
});
test('find through the VPN: the first step needs a picked WireGuard profile, or says to pick or add one', () => {
  const { s } = withProfile('Office');
  assert.equal(V.vpnFindStart(s).ok, true);
  assert.equal(V.vpnFindStart(s).profile, s.profiles[0].id);
  const none = V.vpnFindStart(V.emptyState());
  assert.equal(none.ok, false);
  assert.match(none.words, /Add a WireGuard profile with the \+/);
  const o = V.addProfile(V.emptyState(), { type: 'openvpn', name: 'O', text: OVPN }).state;
  assert.match(V.vpnFindStart(o).words, /WireGuard/);
  const unpicked = V.setActive(s, '');
  assert.match(V.vpnFindStart(unpicked).words, /Pick a profile/);
});
