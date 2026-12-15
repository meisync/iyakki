// The phone's list of VPN profiles (EXPERIMENTAL, F-MOB-19, F-MOB-126): plain functions with no page, no phone and no clock of their own, so a node test
// drives them (dist/mobile/test/vpnprofiles.test.mjs). The page (app.js) draws the screens and keeps the list in the app's private storage through the shell.
// A profile is { id, name, type: 'wireguard' | 'openvpn', text }. The text holds the key: it is never put in a message, a log or the public view of the list.
'use strict';
(function (root) {
  const MAX_NAME = 40, MAX_BYTES = 65536;
  const TYPES = { wireguard: 'WireGuard', openvpn: 'OpenVPN' };
  const WG_KNOWN = { interface: ['privatekey', 'address', 'dns', 'mtu', 'listenport', 'fwmark', 'table', 'preup', 'postup', 'predown', 'postdown', 'saveconfig'], peer: ['publickey', 'presharedkey', 'endpoint', 'allowedips', 'persistentkeepalive'] };
  const WG_COMMANDS = ['preup', 'postup', 'predown', 'postdown', 'saveconfig'];
  const OVPN_COMMANDS = ['up', 'down', 'route-up', 'route-pre-down', 'ipchange', 'tls-verify', 'auth-user-pass-verify', 'client-connect', 'client-disconnect', 'learn-address', 'plugin', 'script-security', 'management'];

  const plural = (n, one, many) => n + ' ' + (n === 1 ? one : many);
  const isKey = (v) => /^[A-Za-z0-9+/]{43}=$/.test(v);

  function endpointProblem(v) {
    let host, port;
    const m6 = /^\[([^\]]+)\]:(\d+)$/.exec(v);
    if (m6) { host = m6[1]; port = m6[2]; } else {
      const i = v.lastIndexOf(':');
      if (i < 0) return 'The Endpoint has no port: write it as host:port, for example vpn.example.org:51820.';
      host = v.slice(0, i); port = v.slice(i + 1);
    }
    if (!host || /\s/.test(host)) return 'The Endpoint is not a server name or address: write it as host:port, for example vpn.example.org:51820.';
    if (!/^\d+$/.test(port) || Number(port) < 1 || Number(port) > 65535) return 'The Endpoint port must be a number from 1 to 65535.';
    return '';
  }

  function parseWg(text) {
    const r = { errors: [], notes: [], commands: 0, unknown: 0, endpoint: '' };
    if (!/^\s*\[interface\]\s*$/im.test(text)) {
      r.errors.push(/^\s*remote\s/im.test(text) ? 'This looks like an OpenVPN profile, not WireGuard. Choose the type OpenVPN.' : 'This is not a WireGuard profile: it has no [Interface] section.');
      return r;
    }
    let section = '', peers = 0, priv = '', addr = false, pub = '', endpoint = null, ips = false, badLine = 0;
    for (const raw of text.split(/\r?\n/)) {
      const line = raw.split('#')[0].trim();
      if (!line) continue;
      if (line.startsWith('[') && line.endsWith(']')) {
        section = line.slice(1, -1).trim().toLowerCase();
        if (section === 'peer') peers++;
        else if (section !== 'interface') { r.unknown++; section = ''; }
        continue;
      }
      const eq = line.indexOf('=');
      if (eq < 0) { badLine++; continue; }
      const k = line.slice(0, eq).trim().toLowerCase(), v = line.slice(eq + 1).trim();
      if (!WG_KNOWN[section] || !WG_KNOWN[section].includes(k)) { r.unknown++; continue; }
      if (WG_COMMANDS.includes(k)) r.commands++;
      if (section === 'interface' && k === 'privatekey') priv = v;
      else if (section === 'interface' && k === 'address') addr = v.length > 0;
      else if (section === 'peer' && k === 'publickey') pub = v;
      else if (section === 'peer' && k === 'endpoint') endpoint = v;
      else if (section === 'peer' && k === 'allowedips') ips = v.length > 0;
    }
    if (badLine) r.errors.push(plural(badLine, 'line has', 'lines have') + ' no = in it, so it cannot be read.');
    if (!priv) r.errors.push('The profile has no PrivateKey in [Interface].');
    else if (!isKey(priv)) r.errors.push('The PrivateKey is not a valid key (it should be 44 characters ending in =).');
    if (!addr) r.errors.push('The profile has no Address in [Interface]: the tunnel would not know this phone\'s own address.');
    if (peers > 1) r.errors.push('This tunnel goes to one server; the profile has more than one [Peer].');
    else if (peers === 0) r.errors.push('The profile has no [Peer] section (the server).');
    if (peers >= 1) {
      if (!pub) r.errors.push('The profile has no PublicKey in [Peer].');
      else if (!isKey(pub)) r.errors.push('The PublicKey is not a valid key (it should be 44 characters ending in =).');
      if (endpoint === null) r.errors.push('The profile has no Endpoint in [Peer], so the phone does not know where to connect.');
      else { const p = endpointProblem(endpoint); if (p) r.errors.push(p); else r.endpoint = endpoint; }
      if (!ips) r.errors.push('The profile has no AllowedIPs in [Peer]: nothing would go through the tunnel.');
    }
    if (r.commands) r.notes.push(plural(r.commands, 'line that runs commands was', 'lines that run commands were') + ' found. IYAKKI counts them and never runs them.');
    if (r.unknown) r.notes.push(plural(r.unknown, 'line was', 'lines were') + ' not known to this tunnel and will be ignored.');
    return r;
  }

  function parseOvpn(text) {
    const r = { errors: [], notes: [], commands: 0, unknown: 0, endpoint: '' };
    if (/^\s*\[interface\]\s*$/im.test(text)) { r.errors.push('This looks like a WireGuard profile, not OpenVPN. Choose the type WireGuard.'); return r; }
    let port = '1194', remote = null, inside = '';
    for (const raw of text.split(/\r?\n/)) {
      const line = raw.trim();
      if (inside) { if (line.toLowerCase() === '</' + inside + '>') inside = ''; continue; }
      if (!line || line[0] === '#' || line[0] === ';') continue;
      const tag = /^<([a-z0-9-]+)>$/i.exec(line);
      if (tag) { inside = tag[1].toLowerCase(); continue; }
      const w = line.split(/\s+/);
      const word = w[0].replace(/^--/, '').toLowerCase();
      if (word === 'port' || word === 'rport') port = w[1] || port;
      else if (word === 'remote' && !remote && w[1]) remote = [w[1], w[2]];
      if (OVPN_COMMANDS.includes(word)) r.commands++;
    }
    if (!remote) r.errors.push('The profile has no remote line, so it does not say which server to connect to.');
    else r.endpoint = remote[0] + ':' + (remote[1] || port);
    if (r.commands) r.notes.push(plural(r.commands, 'line that runs commands was', 'lines that run commands were') + ' found. IYAKKI counts them and never runs them; the OpenVPN app may ask you.');
    return r;
  }

  function parseProfile(type, text) {
    text = String(text || '').replace(/^﻿/, '');
    const bad = (m) => ({ ok: false, errors: [m], notes: [], commands: 0, unknown: 0, endpoint: '' });
    if (!TYPES[type]) return bad('Choose the type of the profile.');
    if (!text.trim()) return bad('The profile is empty: paste it or upload the file.');
    if (text.length > MAX_BYTES) return bad('This is too big to be a VPN profile.');
    if (text.indexOf('\0') >= 0) return bad('This is not text, so it is not a VPN profile.');
    const r = type === 'wireguard' ? parseWg(text) : parseOvpn(text);
    r.ok = r.errors.length === 0;
    return r;
  }

  function checkName(name, profiles, ignoreId) {
    const n = String(name || '').trim();
    if (!n) return 'Give the profile a name.';
    if (n.length > MAX_NAME) return 'The name can be at most ' + MAX_NAME + ' letters.';
    if ((profiles || []).some((p) => p.id !== ignoreId && p.name.toLowerCase() === n.toLowerCase())) return 'A profile called ' + n + ' already exists. Choose another name.';
    return '';
  }

  function validateForm(f, state) {
    const nameError = checkName(f.name, state.profiles);
    const cfg = parseProfile(f.type, f.text);
    return { ok: !nameError && cfg.ok, nameError, errors: cfg.errors, notes: cfg.notes, endpoint: cfg.endpoint };
  }

  // ---- the list
  const emptyState = () => ({ profiles: [], active: '', next: 1 });
  const clone = (s) => ({ profiles: s.profiles.map((p) => ({ ...p })), active: s.active, next: s.next });
  const find = (s, id) => s.profiles.find((p) => p.id === id);

  function addProfile(state, f) {
    const s = clone(state);
    const id = 'p' + s.next;
    s.next++;
    s.profiles.push({ id, name: String(f.name).trim(), type: f.type, text: f.text });
    if (!s.active && f.type === 'wireguard') s.active = id;
    return { state: s, id };
  }
  function renameProfile(state, id, name) {
    const s = clone(state);
    const p = find(s, id);
    if (p) p.name = String(name).trim();
    return s;
  }
  function replaceConfig(state, id, text) {
    const s = clone(state);
    const p = find(s, id);
    if (p) p.text = text;
    return s;
  }
  function setActive(state, id) {
    const s = clone(state);
    s.active = id && find(s, id) ? id : '';
    return s;
  }
  function removeProfile(state, id) {
    const s = clone(state);
    s.profiles = s.profiles.filter((p) => p.id !== id);
    if (s.active === id) s.active = '';
    return s;
  }
  // what the tunnel service reads: the active WireGuard profile's text, or nothing
  function mirrorText(state) {
    const p = find(state, state.active);
    return p && p.type === 'wireguard' ? p.text : '';
  }
  function publicView(state) {
    return { active: state.active, profiles: state.profiles.map((p) => ({ id: p.id, name: p.name, type: p.type, hasKey: /privatekey|<key>|\bkey\b/i.test(p.text) })) };
  }
  function keyLine(state, id) {
    const p = find(state, id);
    return p && p.type === 'wireguard' && /privatekey/i.test(p.text) ? 'PrivateKey: stored, hidden' : '';
  }

  // ---- keeping it: one private entry for the list, one for the run copy the tunnel service reads
  function save(kv, state) {
    kv.set('vpnprofs', JSON.stringify(state));
    kv.set('vpn', mirrorText(state));
  }
  function load(kv) {
    let s = null;
    try {
      const j = JSON.parse(kv.get('vpnprofs') || 'null');
      if (j && Array.isArray(j.profiles)) {
        s = { profiles: j.profiles.filter((p) => p && typeof p.id === 'string' && typeof p.name === 'string' && TYPES[p.type] && typeof p.text === 'string'), active: String(j.active || ''), next: Number(j.next) || 1 };
        if (!find(s, s.active)) s.active = '';
        for (const p of s.profiles) { const n = Number(/^p(\d+)$/.exec(p.id) && /^p(\d+)$/.exec(p.id)[1]); if (n >= s.next) s.next = n + 1; }
      }
    } catch (e) { s = null; }
    if (s) return s;
    s = emptyState();
    if (kv.get('vpnprofs')) return s; // unreadable list: start empty, do not read the old key as a fresh profile
    const old = kv.get('vpn');
    if (old && old.trim()) {
      const type = /^\s*\[interface\]\s*$/im.test(old) ? 'wireguard' : 'openvpn';
      s = addProfile(s, { type, name: TYPES[type], text: old }).state;
      save(kv, s);
    }
    return s;
  }

  // ---- the rows of the list
  function duration(ms) {
    const m = Math.floor(ms / 60000);
    return m < 1 ? 'under 1 min' : m < 60 ? m + ' min' : Math.floor(m / 60) + ' h ' + (m % 60) + ' min';
  }
  function bytesText(n) {
    return n < 1024 ? n + ' B' : n < 1048576 ? (n / 1024).toFixed(1) + ' KB' : (n / 1048576).toFixed(1) + ' MB';
  }
  function liveLine(st, since, now) {
    switch (st.state) {
      case 'up': return 'Connected ' + duration(since ? now - since : 0) + ', ' + bytesText((st.tx || 0) + (st.rx || 0));
      case 'connecting': return 'Connecting...';
      case 'waiting': return 'Waiting for the server (traffic is held back)';
      case 'error': return 'Problem: ' + (st.message || 'the tunnel stopped');
      default: return 'Off';
    }
  }
  function rows(state, st, since, now) {
    const out = [{ id: '', name: 'None', typeLabel: '', line: '', selected: !state.active }];
    for (const p of state.profiles) {
      const sel = p.id === state.active;
      out.push({ id: p.id, name: p.name, typeLabel: TYPES[p.type], type: p.type, selected: sel, line: p.type === 'openvpn' ? 'Opens in the OpenVPN app' : sel ? liveLine(st || { state: 'off' }, since, now) : 'Off' });
    }
    return out;
  }
  function switchState(state, st) {
    const p = find(state, state.active);
    const enabled = !!p && p.type === 'wireguard';
    const on = enabled && !!st && (st.state === 'up' || st.state === 'connecting' || st.state === 'waiting');
    return { enabled, on, label: on ? 'On' : 'Off' };
  }
  function uploadProblem(f) {
    return f && f.size > MAX_BYTES ? 'This file is too big to be a VPN profile.' : '';
  }
  function guessType(fileName, text) {
    const n = String(fileName || '').toLowerCase();
    if (n.endsWith('.ovpn')) return 'openvpn';
    if (n.endsWith('.conf')) return 'wireguard';
    return /^\s*\[interface\]\s*$/im.test(text || '') ? 'wireguard' : /^\s*remote\s/im.test(text || '') ? 'openvpn' : 'wireguard';
  }

  // ---- a computer's choice: Direct, or one profile with "When connecting" / "Always on". Stored additively on the computer: vpnuse (as before) + vpnprofile.
  function computerProfiles(state) {
    return state.profiles.filter((p) => p.type === 'wireguard');
  }
  function computerChoice(c, state) {
    const use = c && (c.vpnuse === 'when' || c.vpnuse === 'always') ? c.vpnuse : 'off';
    if (use === 'off') return { profile: '', mode: 'off' };
    const wgs = computerProfiles(state);
    if (c.vpnprofile) {
      const p = wgs.find((x) => x.id === c.vpnprofile);
      return p ? { profile: p.id, mode: use } : { profile: '', mode: 'off' };
    }
    // set before the list existed: it meant the one kept profile, now the first WireGuard one (the migrated "WireGuard")
    const mine = wgs.find((p) => p.id === state.active) || wgs[0];
    return mine ? { profile: mine.id, mode: use } : { profile: '', mode: 'off' };
  }
  function setComputerChoice(c, profileId, mode) {
    if (!profileId) return { ...c, vpnuse: 'off', vpnprofile: '' };
    return { ...c, vpnprofile: profileId, vpnuse: mode === 'always' ? 'always' : 'when' };
  }
  function usedBy(computers, id) {
    return computers.filter((c) => c.vpnprofile === id && (c.vpnuse === 'when' || c.vpnuse === 'always'));
  }
  function fallBack(computers, id) {
    const names = [];
    const out = computers.map((c) => {
      if (c.vpnprofile !== id) return c;
      if (c.vpnuse === 'when' || c.vpnuse === 'always') names.push(c.name || (c.direct && c.direct[0]) || 'A computer');
      return { ...c, vpnuse: 'off', vpnprofile: '' };
    });
    return { computers: out, names };
  }
  function deleteNotice(name, names) {
    if (!names.length) return 'Deleted ' + name + '.';
    const who = names.length === 1 ? names[0] : names.slice(0, -1).join(', ') + ' and ' + names[names.length - 1];
    return 'Deleted ' + name + '. ' + who + ' now ' + (names.length === 1 ? 'connects' : 'connect') + ' directly.';
  }
  // one tunnel is shared by every computer; it holds one profile at a time
  function tunnelConflict(state, wantId, st) {
    const running = st && (st.state === 'up' || st.state === 'connecting' || st.state === 'waiting');
    if (!running || !state.active || state.active === wantId) return '';
    const p = find(state, state.active);
    return (p ? p.name : 'Another profile') + ' is on. Stop it first (VPN screen), or choose the same profile for this computer.';
  }

  // ---- F-MOB-152 (D-MOB-AUTOVPN-1): Automatic starts the app's own tunnel by itself when no direct address answers.
  const running = (st) => !!st && (st.state === 'up' || st.state === 'connecting' || st.state === 'waiting');
  function activeWireGuard(state) {
    const p = state.active ? find(state, state.active) : null;
    return p && p.type === 'wireguard' ? p : null;
  }
  // What to do before connecting: 'tunnel-first' (start it, wait, then look), 'direct-then-tunnel' (look directly; start it only if nothing answers) or 'as-is'
  // (today's way: the tunnel is used only when it is already up). A computer's own profile wins over the global choice.
  function connectPlan({ mode, computer, state, tunnel }) {
    const ch = computerChoice(computer, state);
    if (ch.profile) return { action: 'tunnel-first', profile: ch.profile };
    const p = activeWireGuard(state);
    const hasVpnAddr = !!(computer && computer.vpn && computer.vpn.length);
    if (mode === 'direct' || !p || running(tunnel) || !hasVpnAddr) return { action: 'as-is', profile: '' };
    return { action: mode === 'vpn' ? 'tunnel-first' : 'direct-then-tunnel', profile: p.id };
  }
  const PERMISSION_WORDS = "Android will ask once to allow this app's VPN. Choose OK; after that the VPN starts by itself.";
  // When Android's own VPN question is asked: right after a WireGuard profile is picked or created, and at the connect step if it is still missing.
  function permissionStep(event, granted, type) {
    const ask = !granted && type === 'wireguard' && (event === 'profile-picked' || event === 'connect');
    return { ask, words: ask ? PERMISSION_WORDS : '' };
  }
  // A session the app started by itself ends: stop the tunnel unless Always on computers or the manual switch still need it.
  function stopAfterSession({ auto, alwaysOn, manual }) {
    return auto && !alwaysOn && !manual ? 'stop' : 'keep';
  }
  // The small line of a computer: how it will connect.
  function connectWay({ mode, computer, state }) {
    const ch = computerChoice(computer, state);
    if (ch.profile) {
      const p = find(state, ch.profile);
      return (p ? p.name : 'VPN') + (ch.mode === 'always' ? ', always on' : '');
    }
    const p = activeWireGuard(state);
    if (!p || mode === 'direct') return 'Direct';
    return mode === 'vpn' ? p.name : 'Automatic';
  }
  function autoLine(state, mode) {
    if (!activeWireGuard(state)) return '';
    if (mode === 'direct') return 'The connect choice is only directly, so this VPN is not started for computers without their own VPN setting.';
    if (mode === 'vpn') return 'Every computer connects through this VPN (the connect choice is only through the VPN).';
    return 'Computers that are not reachable at home connect through this VPN automatically. Computers that answer at home never use it.';
  }
  const startingLine = (name) => 'Starting VPN ' + name + '... (waiting for the server to answer)';
  const timeoutLine = (name) => 'The VPN ' + name + ' did not answer in a minute. Check the profile and the server, then open the computer again.';

  // ---- Connect and find computers: look, through the tunnel, at the VPN addresses of the computers that are already saved. mDNS does not cross WireGuard and no
  // scan of the VPN subnet is made: only a computer paired before (or added by address) can be found, and only an answer with its saved fingerprint counts.
  function vpnFindStart(state) {
    const wgs = computerProfiles(state);
    if (!state.profiles.length || !wgs.length) return { ok: false, profile: '', words: state.profiles.length ? 'The phone\'s own VPN needs a WireGuard profile. Add one with the + (an OpenVPN profile runs in the OpenVPN app).' : 'There is no VPN profile yet. Add a WireGuard profile with the + , then tap this again.' };
    const p = activeWireGuard(state);
    if (!p) return { ok: false, profile: '', words: state.active ? 'The picked profile is an OpenVPN one, which runs in the OpenVPN app. Pick a WireGuard profile.' : 'Pick a profile in the list first, then tap this again.' };
    return { ok: true, profile: p.id, words: '' };
  }
  function vpnFindTargets(computers) {
    const out = { look: [], noVpnAddress: [], noFingerprint: [] };
    for (const c of computers) {
      const name = c.name || (c.direct && c.direct[0]) || (c.vpn && c.vpn[0]) || 'A computer';
      if (!c.vpn || !c.vpn.length) out.noVpnAddress.push(name);
      else if (!/^[0-9a-f]{64}$/i.test(c.pin || '')) out.noFingerprint.push(name);
      else out.look.push({ id: c.id, name, addrs: c.vpn.slice(0, 4), pin: c.pin.toLowerCase() });
    }
    return out;
  }
  // answers: computer id -> the fingerprints seen at its VPN addresses, in order ('' = nothing answered there)
  function vpnFindResult(computers, answers) {
    const t = vpnFindTargets(computers);
    const r = { reachable: [], notAnswering: [], otherCertificate: [], noVpnAddress: t.noVpnAddress, noFingerprint: t.noFingerprint };
    for (const x of t.look) {
      const seen = (answers && answers[x.id]) || [];
      const i = seen.findIndex((s) => String(s || '').toLowerCase() === x.pin);
      if (i >= 0) r.reachable.push({ id: x.id, name: x.name, addr: x.addrs[i] });
      else {
        r.notAnswering.push(x.name);
        if (seen.some((s) => /^[0-9a-f]{64}$/i.test(s || ''))) r.otherCertificate.push(x.name);
      }
    }
    return r;
  }
  function vpnFindWords(r) {
    const w = [];
    if (r.reachable.length) w.push('Reachable through this VPN: ' + r.reachable.map((x) => x.name).join(', '));
    if (r.notAnswering.length) w.push('Not answering: ' + r.notAnswering.join(', '));
    if (r.otherCertificate.length) w.push('Another certificate answered for ' + r.otherCertificate.join(', ') + ' and was not trusted.');
    if (r.noVpnAddress.length) w.push('No VPN address saved for ' + r.noVpnAddress.join(', ') + '.');
    if (r.noFingerprint.length) w.push('Not looked at (no saved fingerprint): ' + r.noFingerprint.join(', ') + '.');
    if (!r.reachable.length && !r.notAnswering.length && !r.noVpnAddress.length && !r.noFingerprint.length) w.push('No computer is saved yet. Use Add by VPN address, or pair one first.');
    else if (!r.reachable.length && !r.notAnswering.length) w.push('Use Add by VPN address for a computer that has a VPN address.');
    w.push('Only computers that were paired before or added by address can be found this way: the phone does not search the whole VPN.');
    return w;
  }

  const api = { vpnFindStart, vpnFindTargets, vpnFindResult, vpnFindWords, connectPlan, permissionStep, stopAfterSession, connectWay, autoLine, startingLine, timeoutLine, PERMISSION_WORDS, MAX_NAME, MAX_BYTES, TYPES, parseProfile, checkName, validateForm, emptyState, addProfile, renameProfile, replaceConfig, setActive, removeProfile, mirrorText, publicView, keyLine, save, load, rows, switchState, uploadProblem, guessType, computerProfiles, computerChoice, setComputerChoice, usedBy, fallBack, deleteNotice, tunnelConflict, find };
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
  else root.IyakkiVpnProfiles = api;
})(typeof window !== 'undefined' ? window : globalThis);
