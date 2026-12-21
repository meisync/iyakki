// The IYAKKI mobile client's page logic (EXPERIMENTAL). Plain JavaScript, no library, no network of its own.
// The rules (QR symbols, the pairing offer, the client link, the way to an instance, QR parts) are the Rust module core.wasm
// (crates/iyakki-mobile-wasm); this file is the screen, the camera loop and the calls to the shell.
// The shell (window.IyakkiShell, given by the Android app) holds what a page must not: the clipboard, the list of computers, looking at
// an address's certificate, and the second web view that shows a computer. Without a shell (the page opened in a browser for a test)
// the page falls back to the browser's own clipboard and storage and cannot look at certificates.
'use strict';

const $ = (id) => document.getElementById(id);
const shell = window.IyakkiShell || null;
if (window.IyakkiViewport) window.IyakkiViewport.start(window);
const VP = window.IyakkiVpnProfiles;
const CM = window.IyakkiComputerMenu;
const CL = window.IyakkiComputerList;
const enc = new TextEncoder();
const dec = new TextDecoder('utf-8', { fatal: false });

// ---------------------------------------------------------------------------------------------------------------- the Rust module
let wasm = null;

async function loadCore() {
  const bytes = await (await fetch('core.wasm')).arrayBuffer();
  const { instance } = await WebAssembly.instantiate(bytes, {});
  wasm = instance.exports;
}

// Call an im_* function that takes one block of bytes (after `before`, before `after`) and leaves an answer; gives the answer's bytes.
function call(name, data, before = [], after = []) {
  const len = data.length;
  const ptr = wasm.im_alloc(len);
  new Uint8Array(wasm.memory.buffer, ptr, len).set(data);
  let n;
  try {
    n = wasm[name](...before, ptr, len, ...after);
  } finally {
    wasm.im_free(ptr, len);
  }
  return new Uint8Array(wasm.memory.buffer, wasm.im_result(), n).slice();
}
const callText = (name, data, before, after) => dec.decode(call(name, data, before, after));

const core = {
  qrMake: (bytes) => call('im_qr_make', bytes),
  qrScan: (w, h, rgba) => call('im_qr_scan_rgba', rgba, [w, h]),
  qrDiag: () => { const n = wasm.im_qr_diag(); return dec.decode(new Uint8Array(wasm.memory.buffer, wasm.im_result(), n)); },
  offerCheck(scanned, knownHex) {
    const known = enc.encode(knownHex || '');
    const kp = wasm.im_alloc(known.length);
    new Uint8Array(wasm.memory.buffer, kp, known.length).set(known);
    try {
      return JSON.parse(callText('im_offer_check', scanned, [], [Date.now() / 1000, kp, known.length]));
    } finally {
      wasm.im_free(kp, known.length);
    }
  },
  linkCheck: (scanned) => JSON.parse(callText('im_link_check', scanned)),
  routeChoose: (request) => JSON.parse(callText('im_route_choose', enc.encode(request))),
  partsSplit(id, kind, bytes) {
    const packed = call('im_parts_split', bytes, [id, kind]);
    const parts = [];
    for (let at = 0; at + 2 <= packed.length; ) {
      const n = (packed[at] << 8) | packed[at + 1];
      parts.push(packed.slice(at + 2, at + 2 + n));
      at += 2 + n;
    }
    return parts;
  },
  partsPush: (scanned) => call('im_parts_push', scanned),
  partsReset: () => wasm.im_parts_reset(),
  manualCheck: (name, host, port, pin, code) => JSON.parse(callText('im_manual_check', enc.encode([name, host, port, pin, code].join('\n')))),
  pinShow: (hexText) => callText('im_pin_show', enc.encode(hexText)),
  vpnInspect: (bytes) => JSON.parse(callText('im_vpn_inspect', bytes)),
  vpnUse: (request) => JSON.parse(callText('im_vpn_use', enc.encode(request))),
  stationCheck: (name, url) => JSON.parse(callText('im_station_check', enc.encode(name + '\n' + url))),
};

// ---------------------------------------------------------------------------------------------------------------- the shell
const store = {
  get(key) {
    try {
      return (shell ? shell.storeGet(key) : localStorage.getItem(key)) || '';
    } catch (e) {
      return '';
    }
  },
  set(key, value) {
    try {
      if (shell) shell.storeSet(key, value);
      else localStorage.setItem(key, value);
    } catch (e) {
      notice('The phone could not save this.');
    }
  },
};

async function clipboardGet() {
  if (shell) return shell.clipboardGet() || '';
  try {
    return await navigator.clipboard.readText();
  } catch (e) {
    return '';
  }
}

async function clipboardSet(text) {
  if (shell) return shell.clipboardSet(text);
  try {
    await navigator.clipboard.writeText(text);
  } catch (e) {
    notice('The clipboard could not be written.');
  }
}

// Looking at addresses: the shell opens a TLS connection, sends nothing, and reports the SHA-256 of the certificate it was shown.
let probeSeq = 0;
const probeWaiters = new Map();
const lookWaiters = new Map();
window.IyakkiApp = {
  // called by the shell: fingerprint is 64 hex digits, or '' when nothing answered
  probed(id, fingerprint) {
    const done = probeWaiters.get(id);
    if (done) {
      probeWaiters.delete(id);
      done(fingerprint);
    }
  },
  // called by the shell when the second web view was closed or stopped: reason is '' (the person closed it) or a sentence
  // `detail` is one more line of what the phone saw (never a code or a key), shown under the reason
  closed(reason, detail) {
    releaseHeld();
    if (window.IyakkiViewport) window.IyakkiViewport.enforce(window);
    if (reason) notice(reason + (detail ? '\nDetails: ' + detail : ''));
    show('home');
  },
  // called by the shell when the radio changes: state is 'connecting', 'playing', 'stopped' or 'error'
  radio(state, name) {
    radioState(state, name);
  },
  // called by the shell for the phone's Back key while no computer is shown
  back() {
    releaseHeld();
    goBack();
  },
  // called by the shell after "Save as a file": ok is '1' or ''
  // called by the shell with the answer of one look of Find computers: the answer's JSON text, or '' when nothing (IYAKKI) answered
  discovered(id, text) {
    const done = lookWaiters.get(id);
    if (done) {
      lookWaiters.delete(id);
      done(text);
    }
  },
  // called by the shell after "Open the OpenVPN app": ok is '1' or a sentence
  handed(ok) {
    $('vpn-status').textContent = ok === '1' ? 'The OpenVPN app was opened at this profile. Add it there and connect; IYAKKI cannot start the tunnel for you. When you come back, this screen says whether a VPN is on.' : ok;
  },
  exported(ok) {
    $('vpn-status').textContent = ok ? 'Saved. Now import that file in your VPN app.' : 'The file was not saved.';
  },
  // called by the shell after Android's one-time VPN question was asked on its own (no start): ok is '1' (given) or ''
  vpnAllowed(ok) {
    if (permWaiter) { const w = permWaiter; permWaiter = null; w(!!ok); }
    if (!ok) $('vpn-status').textContent = 'Android\'s VPN question was not accepted. The VPN cannot start until it is: tap Connect and find computers and choose OK.';
    else if (!$('vpn').hidden && $('vpn-status').textContent === VP.PERMISSION_WORDS) $('vpn-status').textContent = 'Android allowed this app\'s VPN. It now starts by itself when a computer needs it.';
  },
  // called by the shell after the start of the app's own tunnel was asked: ok is '1' (Android's question was accepted or not needed) or '' (refused, or this phone cannot run it)
  vpnAsked(ok) {
    vpnAnswer = ok ? 'yes' : 'no';
    if (!ok) $('wg-state').textContent = shell && shell.vpnProblem && shell.vpnProblem() ? shell.vpnProblem() : 'Android\'s VPN question was not accepted, so the tunnel did not start. Press Start VPN and choose OK.';
  },
};

function probe(addr) {
  return new Promise((resolve) => {
    if (!shell) return resolve('');
    const id = String(++probeSeq);
    probeWaiters.set(id, resolve);
    shell.probe(id, addr);
    // the shell answers within its own time limit; this is the backstop so a lost answer cannot hang the screen
    setTimeout(() => window.IyakkiApp.probed(id, ''), 8000);
  });
}

// ---------------------------------------------------------------------------------------------------------------- the screen
const sections = ['phome', 'home', 'scan', 'found', 'make', 'add', 'vpn', 'vpnform', 'radio', 'qr', 'wallet', 'walletshow', 'clip', 'files', 'find', 'paths'];
let current = 'home';
// the global Connect choice as a radio list, like the VPN profile list (the stored value is still auto, vpn or direct)
const CONNECT_MODES = [['auto', 'Automatic', ''], ['vpn', 'VPN only', ''], ['direct', 'Direct only', '']];
function renderModes() {
  const ul = $('mode-list');
  ul.textContent = '';
  for (const [value, title, sub] of CONNECT_MODES) {
    const li = document.createElement('li');
    const picked = $('mode').value === value;
    if (picked) li.className = 'picked';
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'pick';
    b.setAttribute('role', 'radio');
    b.setAttribute('aria-checked', picked ? 'true' : 'false');
    const dot = document.createElement('span');
    dot.className = 'dot';
    const meta = document.createElement('span');
    meta.className = 'meta';
    const strong = document.createElement('strong');
    strong.textContent = title;
    meta.append(strong);
    if (sub) {
      const q = document.createElement('span');
      q.className = 'quiet';
      q.textContent = sub;
      meta.append(q);
    }
    b.append(dot, meta);
    b.addEventListener('click', () => { $('mode').value = value; store.set('mode', value); renderModes(); });
    li.append(b);
    ul.append(li);
  }
}

const tapGuard = window.IyakkiTapGuard.install(document, () => performance.now());
function show(name) {
  tapGuard.shown(current, name === 'home' && phome && !wantList ? 'phome' : name);
  // the first screen is the SDK-drawn Home when it could be loaded, else the list of buttons it replaced
  if (name === 'home' && phome && !wantList) name = 'phome';
  wantList = false;
  current = name;
  for (const s of sections) $(s).hidden = s !== name;
  // the SDK-drawn Home has the OS top bar of its own: the page's header and padding give way to it
  document.body.classList.toggle('sdk', name === 'phome');
  document.body.classList.toggle('radio', name === 'radio');
  $('bar-back').hidden = name === 'phome' || (name === 'home' && !phome);
  if (name === 'phome') phomeShown();
  if (name !== 'scan') stopCamera();
  if (name !== 'make') stopMake();
  if (name !== 'wallet' && name !== 'walletshow') walletAway();
  if (name === 'home') drawHome();
  if (name === 'vpn') { loadMode(); renderModes(); drawVpn(); }
  if (name === 'radio') drawRadio();
  if (name === 'paths') drawPaths();
  if (name === 'clip') drawClip();
  if (name === 'files') drawFilesComputers();
  if (name === 'find') drawFind();
  window.scrollTo(0, 0);
}

function notice(text) {
  $('notice').textContent = text || '';
  $('notice').hidden = !text;
}

function computers() {
  try {
    const raw = JSON.parse(store.get('computers') || '[]');
    if (!Array.isArray(raw)) return [];
    // one entry per computer: twins already saved (the same fingerprint at two addresses) merge here, the one with the link leads
    const list = CL.dedupe(raw);
    if (list.length !== raw.length) store.set('computers', JSON.stringify(list));
    return list;
  } catch (e) {
    return [];
  }
}

// Saves one computer; the same fingerprint at another address is merged into its entry, never a second tile. Gives the entry kept.
function saveComputer(c) {
  const list = CL.add(computers(), c);
  store.set('computers', JSON.stringify(list));
  return list.find((x) => x.id === c.id || CL.keyOf(x) === CL.keyOf(c)) || c;
}

function el(tag, text, cls) {
  const e = document.createElement(tag);
  if (text !== undefined) e.textContent = text;
  if (cls) e.className = cls;
  return e;
}

function drawHome() {
  const list = computers();
  const ul = $('computers');
  ul.replaceChildren();
  for (const c of list) {
    const li = el('li');
    // a compact face (D-MOB-MENU-1): the name, one small line of how it connects, Connect and the ⋮ menu that holds every other option
    li.append(el('strong', CM.nameOf(c)));
    li.append(el('span', ' ' + CM.face({ way: VP.connectWay({ mode: loadMode(), computer: c, state: vlist() }) }), 'quiet'));
    const row = el('div', undefined, 'buttons');
    const go = el('button', 'Connect', 'main');
    go.addEventListener('click', () => connect(c, ''));
    const more = el('button', '\u22EE', 'menu');
    more.type = 'button';
    more.setAttribute('aria-label', 'More about ' + CM.nameOf(c));
    more.setAttribute('aria-haspopup', 'dialog');
    more.addEventListener('click', () => computerSheet(c));
    row.append(go, more);
    li.append(row);
    holdToMenu(li, () => computerSheet(c));
    ul.append(li);
  }
  $('none').hidden = list.length > 0;
}

function loadMode() {
  $('mode').value = store.get('mode') || 'auto';
  return $('mode').value;
}

// Forget a computer: it leaves the phone's list, and what its page kept on this phone (its device key, the stored relay port) goes too.
function forgetComputer(c) {
  applyStep(ruleCall('forget ' + vpnId(c)));
  const plan = CL.forgetPlan(computers(), c);
  store.set('computers', JSON.stringify(plan.list));
  // what the computer's page kept on this phone (its device key) goes too, except what another entry still uses
  if (shell && shell.forget) for (const [a, pin] of plan.shell) shell.forget(a, pin);
  notice('Forgotten. To cut this phone off, also remove it on the computer (Remote access, Devices).');
  drawHome();
  if (phome) homeRefresh();
}

// A long press (F-MOB-90): about half a second down without moving opens a sheet; the tap that would follow the lift is not made. A short press, a drag
// of the list and a press on a button are left alone. The context-menu key does the same for the keyboard.
const HOLD_MS = 500;
const HOLD_SLOP = 10;
function tickPhone() {
  try { if (shell && shell.vibrate) shell.vibrate(15); else if (navigator.vibrate) navigator.vibrate(15); } catch (e) { /* no tick */ }
}
function holdToMenu(node, open) {
  let timer = 0;
  let at = null;
  let held = false;
  const stop = () => { clearTimeout(timer); timer = 0; };
  node.addEventListener('pointerdown', (ev) => {
    held = false;
    if (ev.target.closest && ev.target.closest('button, select, label')) return;
    at = [ev.clientX, ev.clientY];
    stop();
    timer = setTimeout(() => { timer = 0; held = true; tickPhone(); open(); }, HOLD_MS);
  });
  node.addEventListener('pointermove', (ev) => { if (timer && at && Math.hypot(ev.clientX - at[0], ev.clientY - at[1]) > HOLD_SLOP) stop(); });
  // a real phone's browser may decide the long press itself, before the page's timer, and take the pointer with it: that is the long press too,
  // at that moment (while the finger is still down), unless the finger had moved away. A context-menu event with no finger down (a mouse's right
  // button, the menu key) opens it as well.
  let pressed = false;
  let downAt = 0;
  const fire = () => { stop(); held = true; tickPhone(); open(); };
  node.addEventListener('pointerdown', () => { pressed = true; downAt = performance.now(); });
  node.addEventListener('pointerup', () => { pressed = false; stop(); });
  node.addEventListener('pointerleave', () => { pressed = false; stop(); });
  node.addEventListener('pointercancel', () => {
    const early = timer && performance.now() - downAt >= HOLD_MS * 0.6;
    pressed = false;
    if (early) fire();
    else stop();
  });
  node.addEventListener('contextmenu', (ev) => {
    ev.preventDefault();
    if (!held && (timer || !pressed)) fire();
  });
  // a click after the hold (the lift) is not a tap on anything under the sheet
  node.addEventListener('click', (ev) => { if (held) { held = false; ev.preventDefault(); ev.stopPropagation(); } }, true);
  node.addEventListener('keydown', (ev) => { if (ev.key === 'ContextMenu' || (ev.key === 'F10' && ev.shiftKey)) { ev.preventDefault(); open(); } });
}

// The sheet of a saved computer: its facts, how it opens, Forget (which asks first). The same words and steps as the SDK-drawn Home's sheet.
let sheetOpener = null;
function computerFacts(c) {
  const via = VP.connectWay({ mode: loadMode(), computer: c, state: vlist() });
  return [...CM.sections({ c, vpn: vlist(), watching: { available: false } }).find((s) => s.id === 'details').facts, ['Reached', via]].filter((r) => r[1]);
}
// a radio list like the VPN screen's: a dot and a title in each row (the same CSS), one tap picks
function rlist(label, choices, pick) {
  const ul = el('ul', undefined, 'rlist');
  ul.setAttribute('role', 'radiogroup');
  ul.setAttribute('aria-label', label);
  for (const ch of choices) {
    const li = el('li', undefined, ch.picked ? 'picked' : '');
    const b = el('button', undefined, 'pick');
    b.type = 'button';
    b.setAttribute('role', 'radio');
    b.setAttribute('aria-checked', ch.picked ? 'true' : 'false');
    const meta = el('span', undefined, 'meta');
    meta.append(el('strong', ch.label));
    b.append(el('span', undefined, 'dot'), meta);
    b.addEventListener('click', () => pick(ch));
    li.append(b);
    ul.append(li);
  }
  return ul;
}
function computerSheet(c) {
  sheetOpener = document.activeElement;
  // F-MOB-154: a sheet with a fixed header (the name and Close), a body that scrolls and a fixed footer (Save, Cancel). The options are a draft:
  // nothing is applied until Save, Cancel discards.
  const W = window.IyakkiWatchUi;
  const watching = () => (W && W.info ? { available: true, ...W.info(c) } : { available: false });
  let draft = CM.draftOf(c, watching());
  const mk = (label, fn, cls) => {
    const b = el('button', label, cls);
    b.type = 'button';
    b.addEventListener('click', () => fn());
    return b;
  };
  const close = () => {
    $('csheet').hidden = true;
    $('csheet-head-actions').replaceChildren();
    $('csheet-foot').replaceChildren();
    document.removeEventListener('keydown', onKey, true);
    if (sheetOpener && sheetOpener.focus) sheetOpener.focus();
  };
  const dirtyAsk = () => CM.leaveAsk(c, draft, vlist());
  // leaving (Close, Escape, a tap outside): short question only when something changed
  const leave = () => {
    if (!dirtyAsk()) { close(); return; }
    $('csheet-ask').textContent = dirtyAsk();
    $('csheet-ask').hidden = false;
    $('csheet-buttons').replaceChildren();
    $('csheet-foot').replaceChildren(mk('Discard', close, 'danger'), mk('Keep editing', root));
    $('csheet-foot').querySelectorAll('button')[1].focus();
  };
  const onKey = (ev) => { if (ev.key === 'Escape') { ev.preventDefault(); ev.stopPropagation(); leave(); } };
  const footer = () => $('csheet-foot').replaceChildren(mk('Save', save, 'main'), mk('Cancel', close));
  const body = () => $('csheet-body');
  const root = () => {
    const keep = body().scrollTop;
    $('csheet-title').textContent = CM.header({ ...c, custom: draft.c.custom });
    $('csheet-ask').hidden = true;
    $('csheet-facts').replaceChildren();
    $('csheet-head-actions').replaceChildren(mk('Close', leave));
    footer();
    const parts = [];
    for (const sec of CM.sections({ c: draft.c, vpn: vlist(), watching: watching().available ? { ...watching(), on: draft.watching } : { available: false } })) {
      if (sec.id === 'name') {
        const inp = el('input');
        inp.id = 'csheet-name';
        inp.type = 'text';
        inp.maxLength = sec.max;
        inp.value = draft.c.custom || '';
        inp.placeholder = sec.placeholder;
        inp.setAttribute('aria-label', sec.title);
        inp.autocomplete = 'off';
        inp.addEventListener('input', () => { draft = CM.edit(draft, { name: inp.value }); $('csheet-title').textContent = CM.header({ ...c, custom: draft.c.custom }); });
        parts.push(el('h3', sec.title), inp);
      } else if (sec.id === 'details') {
        const d = el('details');
        d.id = 'csheet-details';
        d.append(el('summary', sec.title));
        const dl = el('dl');
        dl.append(...computerFacts(c).flatMap(([k, v]) => [el('dt', k), el('dd', v)]));
        d.append(dl);
        parts.push(d);
      } else if (sec.id === 'openas') {
        parts.push(el('h3', sec.title), rlist(sec.title, sec.choices, (ch) => { draft = CM.edit(draft, { view: ch.value }); root(); }));
      } else if (sec.id === 'tiles') {
        parts.push(el('h3', sec.title), rlist(sec.title, sec.choices, (ch) => { draft = CM.edit(draft, { tiles: ch.value === 'on' }); root(); }));
      } else if (sec.id === 'connection') {
        parts.push(el('h3', sec.title), rlist(sec.title, sec.choices, (ch) => choose(ch.value, !ch.value ? 'off' : ch.picked ? VP.computerChoice(draft.c, vlist()).mode : 'when')));
        if (sec.use.length) parts.push(rlist('Use it', sec.use, (ch) => choose(VP.computerChoice(draft.c, vlist()).profile, ch.value)));
      } else if (sec.id === 'watching') {
        parts.push(el('h3', sec.title), ...(sec.on ? [el('p', sec.line, 'quiet')] : []), rlist(sec.title, sec.choices, (ch) => { draft = CM.edit(draft, { watching: ch.value === 'on' }); root(); }));
      } else if (sec.id === 'forget') {
        const wrap = el('div', undefined, 'buttons');
        wrap.append(mk('Forget this computer', ask, 'danger'));
        parts.push(wrap);
      }
    }
    $('csheet-buttons').replaceChildren(...parts);
    body().scrollTop = keep;
  };
  // a Connection pick: a profile gets a second small choice, When connecting / Always on (F-MOB-126); kept in the draft until Save
  const choose = (profile, mode) => {
    draft = CM.edit(draft, { connection: { profile, mode } });
    root();
  };
  const save = () => {
    const r = CM.save(c, draft, vlist());
    if (!r.changed) { close(); return; }
    const before = VP.computerChoice(c, vlist());
    const after = VP.computerChoice(r.computer, vlist());
    const connChanged = before.profile !== after.profile || before.mode !== after.mode;
    if (connChanged && after.profile) {
      const clash = VP.tunnelConflict(vlist(), after.profile, wgStatus());
      if (clash) { notice(clash); return; }
    }
    c = r.computer;
    saveComputer(c);
    if (connChanged) {
      if (after.profile && vlist().active !== after.profile && wgStatus().state === 'off') vkeep(VP.setActive(vlist(), after.profile));
      applyStep(ruleCall('set ' + vpnId(c) + ' ' + VP.computerChoice(c, vlist()).mode));
    }
    const shown = { ...c, name: CM.nameOf(c) };
    close();
    if (r.watching === 'off') W.off(shown);
    else if (r.watching === 'on') W.consent(shown, () => drawHome());
    drawHome();
    if (phome) homeRefresh();
  };
  const ask = () => {
    $('csheet-ask').textContent = `Forget ${CM.nameOf(c)}?`;
    $('csheet-ask').hidden = false;
    $('csheet-facts').replaceChildren();
    $('csheet-buttons').replaceChildren();
    $('csheet-foot').replaceChildren(mk('Forget', () => { close(); forgetComputer(c); }, 'danger'), mk('Cancel', root));
    $('csheet-foot').querySelectorAll('button')[1].focus();
  };
  // the click the lift of the long press makes lands on the dim part that has just appeared under the finger: it is not a wish to close
  const openedAt = performance.now();
  $('csheet-back').onclick = () => { if (performance.now() - openedAt > 600) leave(); };
  document.addEventListener('keydown', onKey, true);
  $('csheet').hidden = false;
  body().scrollTop = 0;
  root();
}

// Find the way to a computer and open it. `token` is the one-time token of a fresh pairing, or '' for a computer paired before.
async function connect(c, token, anyway, panel) {
  // the app's own VPN tunnel for this computer (F-MOB-19): started first when its setting asks for it, released when the connection closes
  // F-MOB-152: with no setting of its own the global choice decides: Automatic tries direct first and starts the picked profile only if nothing answers
  const plan = VP.connectPlan({ mode: $('mode').value, computer: c, state: vlist(), tunnel: wgStatus() });
  let auto = '';
  if (plan.action === 'tunnel-first' && !profileOf(c)) auto = plan.profile;
  else if (plan.action === 'direct-then-tunnel' && shell && shell.vpnStart && c.pin) {
    const seen = await Promise.all(c.direct.slice(0, 4).map((a) => probe(a)));
    if (!seen.some((s) => /^[0-9a-f]{64}$/.test(s))) auto = plan.profile;
  }
  const held = await holdTunnel(c, auto);
  if (held === false) return;
  const opened = await connectInner(c, token, anyway, panel);
  const id = auto ? AUTO_ID : vpnId(c);
  if (held && !opened) releaseTunnel(c, auto);
  else if (held) activeHold = id;
}

async function connectInner(c, token, anyway, panel) {
  // a phone the computer does not know yet needs the one-time code once: say so here instead of opening a page that can only say "No link"
  if (!token && !c.linked && !anyway) {
    return found(
      'This phone needs the one-time code first',
      [['Computer', CM.nameOf(c)], ['Address', [...c.direct, ...c.vpn].join(', ')]],
      'A computer lets a phone in the first time only with a one-time code. On the computer open Settings, Remote access, Connect a client, and make a new one-time link. Then scan its code here, or paste the link on the scan screen (Paste a link). If this phone was connected to this computer before, open it anyway.',
      'Scan the code',
      startCamera,
      undefined,
      'Open it anyway',
      () => connect(c, '', true),
    );
  }
  notice('Looking for ' + CM.bannerName(c) + '...');
  const useMode = useModeOf(c);
  let mode = $('mode').value;
  // a computer set to use the VPN is not reached directly under a global "only directly" (the same rule as core.routeChoose's `use` line)
  if (useMode !== 'off' && mode === 'direct') mode = 'vpn';
  const tunnel = shell ? shell.tunnel() : 'none';
  let addr = '';
  if (!c.pin) {
    // a link without a fingerprint: there is nothing to compare, the phone's own certificate check is the only one
    addr = c.direct[0] || '';
  } else {
    let request = `mode ${mode}\nuse ${useMode}\ntunnel ${tunnel}\npin ${c.pin}\n`;
    for (const a of c.direct) request += `direct ${a}\n`;
    for (const a of c.vpn) request += `vpn ${a}\n`;
    // look only where the mode allows: VPN only never touches a direct address
    const looks = [];
    if (mode !== 'vpn') for (const a of c.direct.slice(0, 4)) looks.push(['direct', a]);
    if (mode !== 'direct' && tunnel === 'up') for (const a of c.vpn.slice(0, 4)) looks.push(['vpn', a]);
    const seen = await Promise.all(looks.map(([, a]) => probe(a)));
    looks.forEach(([via, a], i) => {
      if (/^[0-9a-f]{64}$/.test(seen[i])) request += `answer ${via} ${a} ${seen[i]}\n`;
    });
    const r = core.routeChoose(request);
    if (!r.ok && r.code === 'wrong-pin' && !token) {
      // (a fresh code whose fingerprint does not answer is simply not this computer: the sentence below)
      // something answers at the computer's address with another certificate: never used by itself; the person may trust it anew
      const i = looks.findIndex(([via, a]) => r.wrong.includes(via + ' ' + a));
      const now = i >= 0 ? seen[i] : '';
      notice('');
      return found(
        "The computer's certificate changed",
        [['Computer', CM.nameOf(c)], ['Address', i >= 0 ? looks[i][1] : ''], ['It was', core.pinShow(c.pin)], ['It is now', core.pinShow(now)]],
        'Nothing was sent. This happens when the computer was set up again, and also when another device answers at its address. Trust the new certificate only if the computer shows this same fingerprint (Settings, Remote access); you will need a new one-time code afterwards.',
        '',
        null,
        undefined,
        'It is the same on the computer: trust the new one',
        () => {
          if (!/^[0-9a-f]{64}$/.test(now)) return;
          const again = { ...c, pin: now, signer: '', linked: false };
          saveComputer(again);
          notice('The new certificate is trusted for ' + CM.bannerName(c) + '. Connect again with a new one-time code.');
          show('home');
        },
      );
    }
    if (!r.ok) return notice(CM.failureWords(r.error, { wifi: pathFacts().radiokind === 'wifi' }));
    addr = r.addr;
    if (r.wrong.length) notice('Not used (another certificate answered there): ' + r.wrong.join(', '));
    else notice('');
  }
  if (!addr) return notice('This computer has no address to connect to. Pair it again.');
  if (token && !c.linked) saveComputer({ ...c, linked: true });
  // `panel=clip` opens the computer's page at its clipboard list (the Clipboard tile), `panel=files` at its files (the Files tile).
  // `view=mobile` (D-MOBILE-60, F-MOB-49) asks the computer's page for the Mobile view: the apps run on the phone as the module the computer
  // serves and ask it through its session; `name` is what the phone calls the computer, for the bar. A computer that does not offer the
  // Mobile view shows its Remote screen and says so itself; a computer set to Remote screen, and a panel, are opened as before.
  const panelOf = panel === 'clip' || panel === 'files' ? panel : '';
  const mobile = c.view !== 'screen' && !panelOf;
  const query = [c.pin ? `pin=${c.pin}` : '', panelOf ? `panel=${panelOf}` : '', mobile ? 'view=mobile' : '', CM.tilesParam(c, mobile), mobile && (c.custom || c.name) ? `name=${encodeURIComponent(CM.barName(c))}` : ''].filter(Boolean).join('&');
  const url = `https://${addr}/connect` + (query ? `?${query}` : '') + (token ? `#${token}` : '');
  if (shell) shell.open(CM.nameOf(c) || addr, addr, c.pin || '', url);
  else window.open(url, '_blank', 'noopener');
  return true;
}


// ---------------------------------------------------------------------------------------------------------------- the SDK-drawn Home
// The phone's own Home (F-MOB-42): drawn by the SDK launcher inside core.wasm (the same app that draws a computer's Home), under the OS top
// bar, and put on the screen by the client engine's renderer (engine.wasm with engine.js and uidisplay.js, the files a computer serves to
// its client page; they are copied into the package when it is built). The page only hands over what it knows (the saved computers, the
// time, the VPN), the finger and the keys, and does what the tapped tile's key says. When any of it cannot be loaded the list of buttons
// (`home`) is the first screen, as before.
let phome = null;
let wantList = false;

function homeSpec() {
  const d = new Date();
  const two = (n) => String(n).padStart(2, '0');
  let s = `clock ${two(d.getHours())}:${two(d.getMinutes())}\nvpn ${shell && shell.tunnel() === 'up' ? 'up' : 'none'}\n`;
  const clean = (v) => String(v || '').replace(/[\t\n\r]/g, ' ');
  const WC = window.IyakkiWaitCount;
  const waits = WC && shell && shell.watchState ? WC.parse(shell.watchState()) : null;
  for (const c of computers()) {
    // id, name, waiting, how it opens, address, the start of the fingerprint, how it is reached: what the sheet of a long press shows
    s += `computer ${clean(c.id)}\t${clean(CM.nameOf(c))}\t${waits ? WC.waitingFor(waits, c) : 0}\t${c.view === 'screen' ? 'screen' : 'mobile'}\t${clean(c.direct[0] || c.vpn[0])}\t${clean(String(c.pin || '').slice(0, 10))}\t${clean(VP.connectWay({ mode: $('mode').value, computer: c, state: vlist() }))}\n`;
  }
  return s;
}

const homeSize = () => [Math.max(100, Math.floor(window.innerWidth)), Math.max(100, Math.floor(window.innerHeight))];

async function loadHome() {
  const t0 = performance.now();
  const [{ IyakkiEngine }, ui] = await Promise.all([import('./engine.js'), import('./uidisplay.js')]);
  const engine = await IyakkiEngine.load(await (await fetch('engine.wasm')).arrayBuffer());
  const [w, h] = homeSize();
  const first = callText('im_home_open', enc.encode(homeSpec()), [], [w, h, 1]);
  if (!first.startsWith('iyakki-display-list')) throw new Error('Home did not draw');
  const scale = Math.min(3, window.devicePixelRatio || 1);
  const io = {
    send(lines) {
      const out = callText('im_home_input', enc.encode(lines.join('\n')));
      if (out.startsWith('error ')) return Promise.reject(new Error(out.slice(6)));
      // what the person asked for is done after the frame is on the screen
      setTimeout(homeAsked, 0);
      setTimeout(homeFrames, 0);
      return Promise.resolve(out);
    },
  };
  const view = ui.mountDisplayList({ engine, canvas: $('phome-canvas'), ariaHost: $('phome-aria'), io, scale, onError: () => {}, settle: { clock: () => Math.round(performance.now()), count: 1, every: 16 } });
  view.show(first);
  phome = { view, size: [w, h], firstPaintMs: Math.round(performance.now() - t0) };
  document.addEventListener('keydown', (ev) => { if (current === 'phome') view.onKey(ev); });
  window.addEventListener('resize', phomeShown);
  // the clock on the bar, and a VPN that came up meanwhile
  setInterval(() => { if (current === 'phome' && !document.hidden) homeRefresh(); }, 20000);
}

// While the page slides in, a heartbeat for each picture; none otherwise.
let homeLoop = false;
function homeFrames() {
  if (homeLoop || !phome || !wasm.im_home_moving()) return;
  homeLoop = true;
  const step = () => {
    if (current !== 'phome' || !wasm.im_home_moving()) { homeLoop = false; return; }
    phome.view.show(callText('im_home_input', enc.encode('tick ' + Math.round(performance.now()))));
    requestAnimationFrame(step);
  };
  requestAnimationFrame(step);
}

function homeRefresh() {
  const frame = callText('im_home_set', enc.encode(homeSpec()));
  if (frame) phome.view.show(frame);
}

// Home came on the screen, or the phone was turned: what the page knows and the pane's size are told again.
function phomeShown() {
  if (!phome || current !== 'phome') return;
  const [w, h] = homeSize();
  homeRefresh();
  if (w !== phome.size[0] || h !== phome.size[1]) {
    phome.size = [w, h];
    phome.view.resize(w, h);
  }
}

function homeAsked() {
  const n = wasm.im_home_take();
  if (!n) return;
  const keys = dec.decode(new Uint8Array(wasm.memory.buffer, wasm.im_result(), n).slice()).split('\n');
  for (const key of keys) homeDo(key);
}

// The list of buttons, now the place for what Home has no tile for: the saved computers with Forget and how each is opened, the way to connect.
function showList() {
  wantList = true;
  show('home');
}

function homeDo(key) {
  if (key === 'haptic') tickPhone();
  else if (key.startsWith('forget:')) {
    // the sheet of the SDK-drawn Home asked first; this is the yes
    const c = computers().find((x) => String(x.id) === key.slice(7));
    if (c) forgetComputer(c);
  } else if (key.startsWith('view:')) {
    const [, id, view] = key.split(':');
    const c = computers().find((x) => String(x.id) === id);
    if (c && (view === 'mobile' || view === 'screen')) {
      saveComputer({ ...c, view });
      homeRefresh();
    }
  } else if (key.startsWith('computer:')) {
    const c = computers().find((x) => String(x.id) === key.slice(9));
    if (c) connect(c, '');
  } else if (key === 'local:scan') startCamera();
  else if (key === 'local:address') show('add');
  else if (key === 'local:find') show('find');
  else if (key === 'local:vpn') show('vpn');
  else if (key.startsWith('more:')) {
    const c = computers().find((x) => String(x.id) === key.slice(5));
    if (c) computerSheet(c);
  } else if (key === 'local:paste') {
    show('scan');
    $('scan-paste').focus();
  } else if (key === 'local:qr') show('qr');
  else if (key === 'local:clipboard') show('clip');
  else if (key === 'local:files') show('files');
  else if (key === 'local:radio') show('radio');
  else if (key === 'bar:sound') {
    // the phone's own volume, shown by the phone
    if (shell && shell.volume) shell.volume();
    else show('radio');
  } else if (key === 'app:leave' && shell && shell.leave) shell.leave();
}

// Back (the phone's Back key, or the page's Back in its bar): one screen up; from the first screen the app goes to the background.
function goBack() {
  // the Radio language drawer closes first
  if (current === 'radio' && window.IyakkiRadioUi && window.IyakkiRadioUi.back()) return;
  if (current === 'phome') {
    const out = callText('im_home_input', enc.encode('key esc'));
    if (!out.startsWith('error ')) phome.view.show(out);
    homeAsked();
  } else if (current === 'make') show('qr');
  else if (current === 'walletshow') show('wallet');
  else if (current === 'wallet') show(walletFrom);
  // Find computers stops its search when it is left: its own Back does that
  else if (current === 'find') $('find-back').click();
  else if (current === 'vpnform') show('vpn');
  else if (current === 'home' && !phome) shell && shell.leave && shell.leave();
  else show('home');
}

// ---------------------------------------------------------------------------------------------------------------- scanning
// The camera loop. What the first builds got wrong on a real phone (KI-4953): they asked the camera for a small picture and shrank every
// frame to 800 pixels wide before reading it, so a code that did not fill a good third of the picture had under three pixels to a module
// and was never read (dist/mobile/scan-bench.mjs measures it). Now the camera is asked for its full-HD picture and the frame is read at
// its own size (the reader takes up to 2.5 million pixels); a light-on-dark code is tried as well; and when nothing is read the screen
// says what to do and offers a photo and the pasted link instead.
let stream = null;
let scanTimer = 0;
let scanTurn = 0;
let scanSince = 0;
// frames straight from the camera (not from the preview, which may not be playing), where the phone's web view has that
let grabber = null;
let scanFrames = 0;
let scanLast = '';
const SCAN_MAX_PIXELS = 2400000;

function cameraProblem(e) {
  const name = (e && e.name) || '';
  if (name === 'NotAllowedError' || name === 'SecurityError') return 'The camera is not allowed for IYAKKI. Open the phone settings, Apps, IYAKKI, Permissions, allow the camera, then come back. Or use a photo or the pasted link below.';
  if (name === 'NotFoundError' || name === 'OverconstrainedError') return 'This phone gave the app no camera. Use a photo or the pasted link below.';
  if (name === 'NotReadableError' || name === 'AbortError') return 'The camera is in use by another app. Close that app, then try again. Or use a photo or the pasted link below.';
  return 'The camera could not be used' + (name ? ' (' + name + ')' : '') + '. Use a photo or the pasted link below.';
}

async function startCamera() {
  show('scan');
  core.partsReset();
  $('scan-hint').hidden = true;
  $('scan-status').textContent = "Point the camera at the code on the computer's screen. Hold the phone so the code fills most of the picture.";
  if (!navigator.mediaDevices || !navigator.mediaDevices.getUserMedia) {
    $('scan-status').textContent = cameraProblem(null);
    return;
  }
  try {
    stream = await navigator.mediaDevices.getUserMedia({ video: { facingMode: { ideal: 'environment' }, width: { ideal: 1920 }, height: { ideal: 1080 } }, audio: false });
  } catch (e) {
    $('scan-status').textContent = cameraProblem(e);
    return;
  }
  // a camera that can keep focusing by itself is asked to (a screen at arm's length is close for a phone camera); others ignore this
  try {
    const track = stream.getVideoTracks()[0];
    const caps = track.getCapabilities ? track.getCapabilities() : {};
    if (caps.focusMode && caps.focusMode.includes('continuous')) await track.applyConstraints({ advanced: [{ focusMode: 'continuous' }] });
  } catch (e) {
    // not every camera takes it
  }
  const v = $('video');
  v.muted = true;
  v.srcObject = stream;
  // The preview must start by itself. On a real phone it stayed a grey box with a play mark until it was tapped (KI-4958): so it is
  // started here, again when the picture's size is known and when it can play, and once more a moment later; if it still stands,
  // a button starts it with the person's own tap. The frames for reading do not wait for the preview (grabber below).
  const start = () => v.play().catch(() => {});
  v.onloadedmetadata = start;
  v.oncanplay = start;
  await start();
  setTimeout(() => { if (stream && v.paused) start(); }, 400);
  setTimeout(() => { if (stream) $('scan-start').hidden = !v.paused; }, 1500);
  v.onplaying = () => { $('scan-start').hidden = true; };
  try {
    grabber = typeof ImageCapture === 'function' ? new ImageCapture(stream.getVideoTracks()[0]) : null;
  } catch (e) {
    grabber = null;
  }
  scanSince = Date.now();
  scanTurn = 0;
  scanFrames = 0;
  scanLast = '';
  scanTimer = setTimeout(scanLoop, 200);
}

function stopCamera() {
  clearTimeout(scanTimer);
  scanTimer = 0;
  if (stream) for (const t of stream.getTracks()) t.stop();
  stream = null;
  grabber = null;
  $('video').srcObject = null;
  $('scan-start').hidden = true;
}

// One frame, then the next a moment after this one is done (a slow phone is never asked for a frame while it still reads the last).
async function scanLoop() {
  if (!stream) return;
  let found = false;
  try {
    found = await scanFrame();
  } catch (e) {
    scanLast = 'the reader stopped: ' + String((e && e.message) || e).slice(0, 60);
  }
  if (!stream) return;
  // one small grey line for the next diagnosis: how many frames were read, what the reader saw in the last one (numbers only)
  $('scan-diag').textContent = `frames ${scanFrames} · ${scanLast}`;
  if (!found) {
    const waited = Date.now() - scanSince;
    if (waited > 6000) {
      $('scan-hint').hidden = false;
      $('scan-hint').textContent = !scanFrames
        ? 'The camera gives no picture yet. If the box stays grey, tap "Tap to start the camera"; if it stays black, allow the camera for IYAKKI in the phone settings. Or use a photo or the pasted link below.'
        : 'Nothing read yet. Move closer until the code fills most of the picture, keep the phone still, and tilt it a little if the screen reflects a lamp. Make the code bigger on the computer if you can. Or use a photo or the pasted link below.';
    }
    scanTimer = setTimeout(scanLoop, 80);
  }
}

/** The pixels of a picture source drawn at `scale`, as the reader wants them; `invert` turns a light-on-dark code around. */
function pixelsOf(source, sw, sh, scale, invert) {
  const w = Math.max(21, Math.round(sw * scale));
  const h = Math.max(21, Math.round(sh * scale));
  const canvas = $('frame');
  canvas.width = w;
  canvas.height = h;
  const g = canvas.getContext('2d', { willReadFrequently: true });
  g.drawImage(source, 0, 0, w, h);
  const data = new Uint8Array(g.getImageData(0, 0, w, h).data.buffer);
  if (invert) for (let i = 0; i < data.length; i += 4) { data[i] = 255 - data[i]; data[i + 1] = 255 - data[i + 1]; data[i + 2] = 255 - data[i + 2]; }
  return [w, h, data];
}

/** Read a code from a picture source at its own size (shrunk only when it is over the reader's limit). */
function readCode(source, sw, sh, invert, shrink = 1) {
  const fit = Math.min(1, Math.sqrt(SCAN_MAX_PIXELS / (sw * sh))) * shrink;
  const [w, h, data] = pixelsOf(source, sw, sh, fit, invert);
  return core.qrScan(w, h, data);
}

async function scanFrame() {
  const v = $('video');
  let source = null, sw = 0, sh = 0;
  if (grabber) {
    try {
      source = await grabber.grabFrame();
      sw = source.width;
      sh = source.height;
    } catch (e) {
      source = null; // the camera was not ready for this one, or this phone does not hand out frames this way: the preview is used
    }
  }
  if (!source && v.videoWidth && !v.paused) {
    source = v;
    sw = v.videoWidth;
    sh = v.videoHeight;
  }
  if (!source) {
    scanLast = v.paused ? 'the preview is not playing' : 'no frame yet';
    return false;
  }
  scanFrames++;
  // most frames are read at about a million pixels (quick, and enough for a code that fills a good part of the picture); every third
  // at the camera's own size (a small code far away); every fourth as a light-on-dark code
  const turn = scanTurn++;
  const small = Math.min(1, Math.sqrt(1000000 / (sw * sh)));
  const t0 = performance.now();
  const scanned = readCode(source, sw, sh, turn % 4 === 3, turn % 3 === 2 ? 1 : small);
  scanLast = `${sw}x${sh}${turn % 3 === 2 ? '' : ' at ' + Math.round(small * 100) + '%'} · ${core.qrDiag()} · ${Math.round(performance.now() - t0)} ms`;
  if (source !== v && source.close) source.close();
  if (!scanned.length) return false;
  scannedCode(scanned);
  // a part of several codes keeps the camera going; anything else left this screen
  return $('scan').hidden;
}

/** A photo of the code (the phone's own camera app takes sharper pictures than a live frame): read at several sizes, dark-on-light and light-on-dark. */
async function scanPhoto(file) {
  $('scan-hint').hidden = false;
  if (!file) return;
  $('scan-hint').textContent = 'Reading the photo...';
  let bitmap;
  try {
    bitmap = await createImageBitmap(file);
  } catch (e) {
    $('scan-hint').textContent = 'This file is not a picture the phone can open.';
    return;
  }
  await new Promise((r) => setTimeout(r, 30));
  for (const shrink of [1, 0.6, 0.35]) {
    for (const invert of [false, true]) {
      const scanned = readCode(bitmap, bitmap.width, bitmap.height, invert, shrink);
      if (scanned.length) {
        $('scan-hint').hidden = true;
        return scannedCode(scanned);
      }
    }
  }
  $('scan-hint').textContent = 'No code was found in the photo. Take it straight on, with the whole code and a little of the white around it in the picture, without a lamp reflected in it. Or paste the link below.';
}

/** The link typed or pasted instead of a scan: the same path a scanned code takes, with a plain answer when it is not one. */
function useLink(text, statusId) {
  const t = (text || '').trim();
  if (!t) return void ($(statusId).textContent = 'Paste the link first: it is the line under the code on the computer, starting with https://');
  const link = core.linkCheck(enc.encode(t));
  const offer = link.ok ? null : core.offerCheck(enc.encode(t), '');
  if (!link.ok && !(offer && (offer.ok || offer.code !== 'not-an-offer'))) {
    $(statusId).hidden = false;
    $(statusId).textContent = link.code === 'not-a-link' ? 'This is not an IYAKKI link. It starts with https://, has /connect in it and ends with a long row of letters and digits after #. Copy the whole line.' : link.error;
    return;
  }
  scannedCode(enc.encode(t));
}

function scannedCode(scanned) {
  // 1. a part of a text that comes as several codes
  const p = core.partsPush(scanned);
  if (p[0] === 1) return void ($('scan-status').textContent = `Part ${p[1]} of ${p[2]} read. Keep the camera on the codes.`);
  if (p[0] === 2) return foundText(dec.decode(p.slice(2)));
  if (p[0] === 3) return void ($('scan-status').textContent = 'This code belongs to another transfer. Go back and start again to read it.');
  if (p[0] === 4) {
    core.partsReset();
    return void ($('scan-status').textContent = 'The parts did not fit together. Reading starts again.');
  }
  // 2. a signed pairing offer
  const probeOffer = core.offerCheck(scanned, '');
  if (probeOffer.ok || probeOffer.code !== 'not-an-offer') {
    // check again with the key this phone remembers for that computer, if it has one
    let offer = probeOffer;
    if (probeOffer.ok) {
      const before = computers().find((c) => c.id === probeOffer.id);
      if (before && before.signer) offer = core.offerCheck(scanned, before.signer);
    }
    return offer.ok ? foundOffer(offer) : foundProblem(offer.error);
  }
  // 3. the client link a computer shows today
  const link = core.linkCheck(scanned);
  if (link.ok) return foundLink(link);
  if (link.code !== 'not-a-link') return foundProblem(link.error);
  // 4. anything else is shown as text and never opened
  foundText(dec.decode(scanned));
}

function facts(pairs) {
  const dl = $('found-facts');
  dl.replaceChildren();
  for (const [k, v] of pairs) dl.append(el('dt', k), el('dd', v));
}

function found(title, pairs, note, okLabel, onOk, text, altLabel, onAlt) {
  show('found');
  $('found-title').textContent = title;
  facts(pairs);
  $('found-note').textContent = note || '';
  $('found-text').hidden = text === undefined;
  $('found-text').textContent = text || '';
  $('found-copy').hidden = text === undefined;
  $('found-copy').onclick = async () => {
    await clipboardSet(text);
    notice("Copied to the phone's clipboard.");
  };
  $('found-ok').hidden = !onOk;
  $('found-ok').textContent = okLabel || '';
  $('found-ok').onclick = onOk || null;
  $('found-alt').hidden = !onAlt;
  $('found-alt').textContent = altLabel || '';
  $('found-alt').onclick = onAlt || null;
}

const short = (hexText) => (hexText.match(/.{1,4}/g) || []).slice(0, 4).join(' ');

function foundOffer(o) {
  found(
    'Pair with this computer?',
    [['Name', o.name], ['Key', short(o.signer)], ['Certificate', short(o.pin)], ['At home', o.direct.join(', ') || 'none'], ['Through the VPN', o.vpn.join(', ') || 'none'], ['Runs out in', o.left + ' s']],
    'Pair only with a code you scanned from the screen of your own computer. The two short numbers are also shown there.',
    'Pair and connect',
    () => {
      const c = saveComputer({ id: o.id, name: o.name, signer: o.signer, pin: o.pin, direct: o.direct, vpn: o.vpn });
      connect(c, o.token);
    },
  );
}

function foundLink(l) {
  found(
    'Connect to this computer?',
    [['Address', [l.addr, ...(l.alt || [])].join(', ')], ['Certificate', l.pin ? short(l.pin) : 'not in the code']],
    l.pin
      ? 'This code is not signed. Connect only if you scanned it from the screen of your own computer.'
      : "This code is not signed and names no certificate: the phone's own certificate check is the only one. Connect only if you scanned it from the screen of your own computer.",
    'Connect',
    () => {
      const c = saveComputer({ id: 'link:' + l.addr, name: l.addr, signer: '', pin: l.pin, direct: [l.addr, ...(l.alt || [])], vpn: [] });
      const token = l.url.split('#')[1] || '';
      connect(c, token);
    },
  );
}

function foundProblem(sentence) {
  found('This code cannot be used', [], sentence, '', null);
}

function foundText(text) {
  found('Text from the code', [], 'This is shown only. Nothing was opened.', '', null, text);
}

// ---------------------------------------------------------------------------------------------------------------- making codes
let makeTimer = 0;

function stopMake() {
  clearInterval(makeTimer);
  makeTimer = 0;
}

function drawSymbol(symbol) {
  drawSymbolOn($('make-canvas'), symbol, 6);
}

function drawSymbolOn(canvas, symbol, px) {
  const size = symbol[0];
  const n = (size + 8) * px;
  canvas.width = n;
  canvas.height = n;
  const g = canvas.getContext('2d');
  g.fillStyle = '#ffffff';
  g.fillRect(0, 0, n, n);
  g.fillStyle = '#000000';
  for (let y = 0; y < size; y++) for (let x = 0; x < size; x++) if (symbol[1 + y * size + x]) g.fillRect((x + 4) * px, (y + 4) * px, px, px);
  canvas.hidden = false;
}

// one symbol when the computer's own reader can take it (271 bytes); else several, shown one after the other
function framesFor(text) {
  const bytes = enc.encode(text);
  const isUrl = /^https?:\/\/\S+$/.test(text);
  return bytes.length <= 271 ? [bytes] : core.partsSplit((Math.random() * 0xffffffff) >>> 0, isUrl ? 2 : 1, bytes);
}

function makeCode() {
  stopMake();
  const text = $('make-text').value;
  const bytes = enc.encode(text);
  if (!bytes.length) return void ($('make-status').textContent = 'There is nothing to show: type or paste a text first.');
  const frames = framesFor(text);
  if (!frames.length) return void ($('make-status').textContent = 'This is too long to show as QR codes (the most is 32000 bytes).');
  const symbols = frames.map((f) => core.qrMake(f));
  let i = 0;
  const step = () => {
    drawSymbol(symbols[i]);
    $('make-status').textContent = symbols.length > 1 ? `Code ${i + 1} of ${symbols.length}. Hold the phone still in front of the camera until the computer has them all.` : 'Show this code to the camera.';
    i = (i + 1) % symbols.length;
  };
  step();
  if (symbols.length > 1) makeTimer = setInterval(step, 900);
  madeText = text;
  $('make-name').value = '';
  $('make-name').placeholder = QW.suggestName(text);
  $('make-save').hidden = false;
}

// ---------------------------------------------------------------------------------------------------------------- QR wallet (F-MOB-156)
// Saved codes live encrypted on the phone (QrWallet.java: Keystore key that needs the phone's own unlock, 30 s). The list is in this page's
// memory only between the unlock and the lock (60 s without a touch, or when the app leaves the front). Rules: qrwallet.js.
const QW = window.IyakkiQrWallet;
const wal = window.IyakkiWallet || null;
let madeText = '';
let walItems = null; // null = locked
let walUnlockedAt = null;
let walActive = 0;
let walTimer = 0;
let walShown = null; // the item on the big view
let walShowTimer = 0;
let walPending = null;

let walSeq = 0;
window.IyakkiWalletDone = (code, seq) => { if (seq !== walSeq) return; const p = walPending; walPending = null; if (p) p(code); };
const walAsk = () => new Promise((resolve) => { walPending = resolve; walSeq = wal.unlock(); });
const walTouch = () => { walActive = Date.now(); };

function walletLock() {
  walItems = null;
  walUnlockedAt = null;
  walShown = null;
  clearInterval(walTimer); walTimer = 0;
  clearInterval(walShowTimer); walShowTimer = 0;
  $('wallet-list').textContent = '';
  const c = $('ws-canvas'); c.width = 10; c.height = 10;
  if (wal) { wal.secure(false); wal.bright(false); }
  if (current === 'wallet' || current === 'walletshow') show(walletFrom);
}
window.IyakkiWalletLock = walletLock;
// leaving the wallet screens by any way locks it
function walletAway() { if (walItems !== null) walletLock(); }

function walTick() {
  if (QW.shouldLock({ unlockedAt: walUnlockedAt, now: Date.now(), hidden: document.hidden, lastActive: walActive })) walletLock();
}

// The phone's unlock, then the list. Returns the status word: ok, nolock, cancelled, error.
async function walletOpenData() {
  if (!wal) return 'error';
  if (!QW.saveGate(wal.hasLock()).ok) return 'nolock';
  const code = await walAsk();
  if (code !== 'ok') return code;
  const raw = wal.load();
  if (raw === 'nolock' || raw === 'auth' || raw === 'error') return raw === 'auth' ? 'cancelled' : raw;
  walItems = raw ? QW.parse(raw) : [];
  walUnlockedAt = Date.now();
  walTouch();
  clearInterval(walTimer);
  walTimer = setInterval(walTick, 1000);
  return 'ok';
}

const WAL_WORDS = { nolock: 'Set a screen lock on this phone first.', cancelled: 'Not opened.', error: 'The wallet could not be read.' };

async function saveToWallet() {
  const g = QW.saveGate(!!wal && wal.hasLock());
  if (!g.ok) return void ($('make-status').textContent = g.message);
  if (walItems === null) {
    const r = await walletOpenData();
    if (r !== 'ok') return void ($('make-status').textContent = WAL_WORDS[r] || '');
  }
  const can = QW.canAdd(walItems, madeText);
  if (!can.ok) return void ($('make-status').textContent = can.error);
  const now = Date.now();
  let expires;
  if ($('make-exp-n').value.trim() !== '') {
    const ex = QW.expiryFrom(now, $('make-exp-n').value, $('make-exp-unit').value);
    if (!ex.ok) return void ($('make-status').textContent = ex.error);
    expires = ex.at;
  }
  const next = QW.add(walItems, $('make-name').value, madeText, now, expires);
  let res = wal.save(QW.serialize(next));
  if (res === 'auth') {
    if ((await walAsk()) !== 'ok') return void ($('make-status').textContent = WAL_WORDS.cancelled);
    res = wal.save(QW.serialize(next));
  }
  if (res !== 'ok') return void ($('make-status').textContent = res === 'nolock' ? WAL_WORDS.nolock : 'Not saved.');
  walItems = next;
  walTouch();
  $('make-status').textContent = 'Saved as ' + next[0].name + '.';
  $('make-save').hidden = true;
  $('make-exp-n').value = '';
}

// Expired cards go when the wallet is opened and at each draw; only expired ones, committed at once. False when the commit failed (the list stays as it was).
async function walletPurge() {
  const r = QW.purgeExpired(walItems, Date.now());
  if (!r.removed) return 0;
  return (await walletCommit(r.items)) ? r.removed : 0;
}

let walletFrom = 'qr';
async function openWallet() {
  walletLock();
  const r = await walletOpenData();
  if (r !== 'ok') return void ($('qr-status').textContent = WAL_WORDS[r] || '');
  $('qr-status').textContent = '';
  await walletPurge();
  show('wallet');
  walletDraw();
  wal.secure(true);
}

function walletDraw() {
  // a card that ran out while the wallet was open goes at this draw (written in the background; the list shown is already without it)
  const gone = QW.purgeExpired(walItems, Date.now());
  if (gone.removed) { walItems = gone.items; walletCommit(gone.items); }
  const ul = $('wallet-list');
  ul.textContent = '';
  $('wallet-status').textContent = walItems.length ? '' : 'No saved codes.';
  for (const it of walItems) {
    const li = document.createElement('li');
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'pick';
    if (QW.showThumb(walItems !== null)) {
      const t = document.createElement('canvas');
      t.className = 'wthumb';
      try { drawSymbolOn(t, core.qrMake(framesFor(it.text)[0]), 2); } catch (e) { /* too long for one thumbnail */ }
      b.append(t);
    }
    b.append(document.createTextNode(' ' + it.name));
    const lab = QW.expiryLabel(it, Date.now());
    if (lab) { const q = document.createElement('span'); q.className = 'quiet'; q.textContent = lab; b.append(document.createElement('br'), q); }
    b.addEventListener('click', () => { walTouch(); walletShowItem(it); });
    const rm = document.createElement('button');
    rm.type = 'button';
    rm.className = 'wremove';
    rm.textContent = 'Remove';
    rm.addEventListener('click', async () => {
      walTouch();
      if (rm.textContent === 'Remove') { rm.textContent = 'Remove this code?'; return; }
      if (await walletCommit(QW.remove(walItems, it.id))) walletDraw(); else $('wallet-status').textContent = 'Not removed.';
    });
    li.append(b, rm);
    ul.append(li);
  }
}

function walletShowItem(it) {
  walShown = it;
  show('walletshow');
  wal.secure(true);
  wal.bright(true);
  $('ws-title').textContent = it.name;
  $('ws-name').hidden = true;
  $('ws-exp-row').hidden = true;
  $('ws-expiry').textContent = 'Expiry';
  $('ws-delete').textContent = 'Delete';
  $('ws-status').textContent = QW.expiryLabel(it, Date.now());
  const symbols = framesFor(it.text).map((f) => core.qrMake(f));
  let i = 0;
  const step = () => { drawSymbolOn($('ws-canvas'), symbols[i], 6); i = (i + 1) % symbols.length; };
  step();
  clearInterval(walShowTimer);
  walShowTimer = symbols.length > 1 ? setInterval(step, 900) : 0;
}

async function walletCommit(next) {
  let res = wal.save(QW.serialize(next));
  if (res === 'auth') {
    if ((await walAsk()) !== 'ok') return false;
    res = wal.save(QW.serialize(next));
  }
  if (res !== 'ok') return false;
  walItems = next;
  return true;
}

function walletButtons() {
  $('make-save-go').addEventListener('click', saveToWallet);
  $('ws-copy').addEventListener('click', async () => { walTouch(); if (walShown) { await clipboardSet(walShown.text); $('ws-status').textContent = 'Copied.'; } });
  $('ws-rename').addEventListener('click', async () => {
    walTouch();
    const box = $('ws-name');
    if (box.hidden) { box.hidden = false; box.value = walShown.name; box.focus(); $('ws-rename').textContent = 'Save name'; return; }
    if (await walletCommit(QW.rename(walItems, walShown.id, box.value))) {
      walShown = walItems.find((x) => x.id === walShown.id);
      $('ws-title').textContent = walShown.name;
    } else $('ws-status').textContent = 'Not saved.';
    box.hidden = true;
    $('ws-rename').textContent = 'Rename';
  });
  $('ws-expiry').addEventListener('click', async () => {
    walTouch();
    const row = $('ws-exp-row'), btn = $('ws-expiry');
    if (row.hidden) { row.hidden = false; $('ws-exp-n').value = ''; btn.textContent = 'Save expiry'; return; }
    let at = null;
    if ($('ws-exp-n').value.trim() !== '') {
      const ex = QW.expiryFrom(Date.now(), $('ws-exp-n').value, $('ws-exp-unit').value);
      if (!ex.ok) return void ($('ws-status').textContent = ex.error);
      at = ex.at;
    }
    if (await walletCommit(QW.setExpiry(walItems, walShown.id, at))) {
      walShown = walItems.find((x) => x.id === walShown.id);
      $('ws-status').textContent = QW.expiryLabel(walShown, Date.now()) || 'Never expires.';
    } else $('ws-status').textContent = 'Not saved.';
    row.hidden = true;
    btn.textContent = 'Expiry';
  });
  $('ws-delete').addEventListener('click', async () => {
    walTouch();
    const b = $('ws-delete');
    if (b.textContent === 'Delete') { b.textContent = 'Delete this code?'; return; }
    if (await walletCommit(QW.remove(walItems, walShown.id))) { walShown = null; show('wallet'); walletDraw(); wal.secure(true); } else { b.textContent = 'Delete'; $('ws-status').textContent = 'Not deleted.'; }
  });
  document.addEventListener('touchstart', walTouch, { passive: true });
  document.addEventListener('visibilitychange', () => { if (document.hidden && walItems !== null) walletLock(); });
}

// ---------------------------------------------------------------------------------------------------------------- add by address
// A computer typed in by hand. With a fingerprint it is saved as typed. Without one the shell looks at the certificate the address
// shows and the person compares its fingerprint with the one on the computer's screen; only their yes pins it.
async function addByAddress() {
  const m = core.manualCheck($('add-name').value, $('add-host').value, $('add-port').value, $('add-pin').value, $('add-code').value);
  if (!m.ok) return void ($('add-status').textContent = m.error);
  const save = (pin) => {
    const c = saveComputer({ id: 'addr:' + m.addr, name: m.name, signer: '', pin, direct: [m.addr], vpn: [] });
    for (const id of ['add-name', 'add-host', 'add-port', 'add-pin', 'add-code']) $(id).value = '';
    $('add-status').textContent = '';
    connect(c, m.token);
  };
  if (m.pin) return save(m.pin);
  $('add-status').textContent = 'Looking at ' + m.addr + '...';
  const seen = await probe(m.addr);
  if (!/^[0-9a-f]{64}$/.test(seen)) {
    $('add-status').textContent = shell
      ? 'Nothing answered at ' + m.addr + '. Is the computer on, on this network, and is the port right? Without an answer there is no certificate to compare, so it is not added.'
      : 'This page cannot look at certificates without the app, so type the fingerprint.';
    return;
  }
  $('add-status').textContent = '';
  found(
    'Is this your computer?',
    [['Address', m.addr], ['Fingerprint', core.pinShow(seen)]],
    'Compare this fingerprint with the one the computer shows (Settings, Remote access). If every character is the same, it is your computer. If not, somebody else answered: go back.',
    'It is the same: add it',
    () => save(seen),
  );
}

// ---------------------------------------------------------------------------------------------------------------- find computers
// Looks for IYAKKI computers on a private network, only on the person's tap (rules and bounds: finder.js, the same as crates/iyakki-mobile-proto
// discover.rs). The shell makes each look (one plain request, no credential, the address checked again there); a found computer goes through the same
// check as an address typed by hand: the person compares the fingerprint, and a computer not paired yet still asks for its one-time code.
const finder = window.IyakkiFinder;
let findCancel = null;

// What the phone knows about its networks, from the shell: "tunnel A", "wifi A" and "route N/P" lines, plus the addresses of the saved computers.
function findSources() {
  const lines = shell && shell.networks ? shell.networks().split('\n').filter(Boolean).map((l) => l.split(' ')) : [];
  const saved = [];
  for (const c of computers()) for (const a of [...(c.direct || []), ...(c.vpn || [])]) {
    const h = String(a).split(':')[0];
    if (/^\d{1,3}(\.\d{1,3}){3}$/.test(h) && !saved.includes(h)) saved.push(h);
  }
  return { saved, routes: lines.filter((l) => l[0] === 'route').map((l) => l[1]), wifi: lines.filter((l) => l[0] === 'wifi').map((l) => l[1]), tunnel: lines.filter((l) => l[0] === 'tunnel').map((l) => l[1]) };
}

let findCands = [];
let findOwn = '';

// The last range used on a network is remembered under that network's own /24 (the Wi-Fi's, or else the tunnel's).
function findKey(src) {
  const a = (src.wifi[0] || src.tunnel[0] || '');
  const s = finder.defaultSpan(a);
  return s ? 'findrange.' + finder.spanText(s) : '';
}

function showSpan(from, to, keepFields) {
  if (!keepFields) {
    $('find-from').value = from;
    $('find-to').value = to;
  }
  const p = finder.parseSpan(from, to);
  $('find-range-words').textContent = p.span ? 'Looking at ' + finder.spanText(p.span) : p.error;
}

function drawFind() {
  const src = findSources();
  const vpn = shell && shell.tunnel() === 'up';
  findOwn = src.wifi[0] || src.tunnel[0] || '';
  findCands = finder.candidates(src);
  $('find-where').textContent = !shell
    ? 'Without the app this page cannot look at a network: use the app.'
    : !findCands.length
      ? 'No network was found. Type From and To of your home network, for example 192.168.1.2 to 192.168.1.254.'
      : vpn
        ? 'A VPN is on on this phone. The range below is chosen from ' + findCands[0].words + '.'
        : 'No VPN is on. The range below is chosen from ' + findCands[0].words + '. To find a computer at home from outside, turn on the VPN to home first.';
  const pick = $('find-pick');
  pick.replaceChildren();
  findCands.forEach((c, i) => {
    const o = el('option', finder.spanText(c.span) + ' (' + c.words + ')');
    o.value = String(i);
    pick.append(o);
  });
  $('find-pick-row').hidden = findCands.length < 2;
  const key = findKey(src);
  const mem = key ? (store.get(key) || '').split('|') : [];
  if (mem.length === 2 && finder.parseSpan(mem[0], mem[1]).span) showSpan(mem[0], mem[1]);
  else if (findCands.length) showSpan(ipOut(findCands[0].span.from), ipOut(findCands[0].span.to));
  else showSpan('', '');
  $('find-wide-row').hidden = true;
  $('find-ranges').value = '';
  if (!findCancel) $('find-status').textContent = '';
}

const ipOut = (n) => [n >>> 24, (n >>> 16) & 255, (n >>> 8) & 255, n & 255].join('.');

function lookAt(host, port) {
  return new Promise((resolve) => {
    if (!shell || !shell.discover) return resolve('');
    const id = 'd' + ++probeSeq;
    lookWaiters.set(id, resolve);
    setTimeout(() => { if (lookWaiters.delete(id)) resolve(''); }, 3000);
    shell.discover(id, host, port);
  });
}

async function findGo() {
  if (findCancel) return;
  // the wider field wins only when it is open and filled; else the From and To
  let scanArgs;
  if (!$('find-wide-row').hidden && $('find-ranges').value.trim()) {
    const r = finder.parseRanges($('find-ranges').value);
    if (r.error) return void ($('find-status').textContent = r.error);
    scanArgs = { ranges: r.ranges };
  } else {
    const p = finder.parseSpan($('find-from').value.trim(), $('find-to').value.trim());
    if (p.error) return void ($('find-status').textContent = p.error);
    const h = finder.spanHosts(p.span, findOwn);
    if (h.error) return void ($('find-status').textContent = h.error);
    scanArgs = { hosts: h.hosts };
    $('find-range-words').textContent = 'Looking at ' + finder.spanText(p.span);
    const key = findKey(findSources());
    if (key) store.set(key, $('find-from').value.trim() + '|' + $('find-to').value.trim());
  }
  const extra = $('find-port').value.trim();
  const ports = [finder.DEFAULT_PORT];
  if (extra) {
    const p = Number(extra);
    if (!/^\d{1,5}$/.test(extra) || p < 1 || p > 65535) return void ($('find-status').textContent = 'That is not a port number.');
    if (p !== finder.DEFAULT_PORT) ports.push(p);
  }
  if (!shell) return void ($('find-status').textContent = 'Only the app can look at a network.');
  findCancel = { cancelled: false };
  $('find-go').disabled = true;
  $('find-cancel').hidden = false;
  $('find-list').replaceChildren();
  $('find-status').textContent = 'Looking...';
  const result = await finder.scan({
    probe: lookAt,
    ...scanArgs,
    ports,
    cancel: findCancel,
    onProgress: (p) => { $('find-status').textContent = `Looking... ${p.done} of ${p.total}`; },
  });
  findCancel = null;
  $('find-go').disabled = false;
  $('find-cancel').hidden = true;
  if (result.error) return void ($('find-status').textContent = result.error);
  $('find-status').textContent = finder.resultSentence(result);
  const ul = $('find-list');
  for (const f of result.found) {
    const li = el('li');
    li.append(el('strong', f.name));
    li.append(el('span', ` ${f.addr}  fingerprint ${finder.shortFingerprint(f.fingerprint)}  ${f.clients ? '' : '(client connections are off there)'}`, 'quiet'));
    const row = el('div', undefined, 'buttons');
    const b = el('button', 'Add this computer', 'main');
    b.addEventListener('click', () => foundComputer(f));
    row.append(b);
    li.append(row);
    ul.append(li);
  }
}

function foundComputer(f) {
  found(
    'Is this your computer?',
    [['Name', f.name], ['Address', f.addr], ['Fingerprint', core.pinShow(f.fingerprint)]],
    'Compare this fingerprint with the one the computer shows (Settings, Remote access). If every character is the same, it is your computer. If not, somebody else answered: go back. ' +
      (f.clients ? '' : 'Client connections are off on that computer: switch Connect a client on there first. ') +
      'A computer this phone has not been paired with asks for a one-time code next.',
    'It is the same: add it',
    () => {
      const c = saveComputer({ id: 'addr:' + f.addr, name: f.name, signer: '', pin: f.fingerprint, direct: [f.addr], vpn: [] });
      connect(c, '');
    },
  );
}

// ---------------------------------------------------------------------------------------------------------------- the app's own VPN tunnel
// F-MOB-19 (EXPERIMENTAL): a WireGuard tunnel run by the app itself (Android's VpnService), for THIS app's traffic only, from the profile kept above. The rule for
// when it runs (start for the first computer that needs it, stop after the last, "always on", a start that failed is not retried in a loop) is core.vpnUse (Rust,
// tested); this page keeps its state between calls and does what it says. Android asks the person its own question the first time: that tap is theirs.
let vpnRule = { state: 'off', open: [] };
let vpnAnswer = '';
let activeHold = '';
const AUTO_ID = '__auto'; // the need of a tunnel the app started by itself (Automatic): counted like a computer set to When connecting
let autoNeed = false;
let permWaiter = null;
let tunnelSince = 0;
const UseLabel = { off: 'Off', when: 'When connecting', always: 'Always on' };
const UseHelp = {
  off: 'Off: this computer does not use the app\'s VPN tunnel. It is reached the way the route setting says.',
  when: 'When connecting: the tunnel starts when you open this computer and stops after, unless another computer still needs it.',
  always: 'Always on: the tunnel starts when the app starts and stays on until you stop it or switch this off.',
};
// The list of VPN profiles (vpnprofiles.js), read once and kept here; every change is saved at once (the list and the run copy the tunnel service reads).
let vpState = null;
function vlist() {
  if (!vpState) vpState = VP.load(store);
  return vpState;
}
function vkeep(next) {
  vpState = next;
  VP.save(store, next);
}
// a computer's way: Direct (Off) or a profile with When connecting / Always on. Old settings (no profile id) read as the migrated profile.
function useModeOf(c) {
  return VP.computerChoice(c, vlist()).mode;
}
function profileOf(c) {
  return VP.computerChoice(c, vlist()).profile;
}
function vpnId(c) {
  return String((c && c.id) || '').replace(/[^A-Za-z0-9._:-]/g, '_').slice(0, 80) || 'x';
}
function wgKept() {
  return !!VP.mirrorText(vlist());
}
// The switch on the VPN screen is a need of its own, counted like an Always on computer ('__manual'): without it the rule, told that the tunnel is up
// while no computer uses it, would stop what the person started by hand.
let manualOn = false;
let manualSeenUp = false; // it was up once: only then does a tunnel that is off again mean the person's switch is over (Android's question may take a while)
function stopTunnelNow() {
  manualOn = false;
  manualSeenUp = false;
  if (shell && shell.vpnStop) shell.vpnStop();
  vpnRule = { state: 'off', open: [] };
}
function ruleCall(event) {
  const modes = (manualOn ? 'mode __manual always\n' : '') + (autoNeed ? `mode ${AUTO_ID} when\n` : '') + computers().filter((c) => useModeOf(c) !== 'off').map((c) => `mode ${vpnId(c)} ${useModeOf(c)}\n`).join('');
  const open = vpnRule.open.map(([id, n]) => `open ${id} ${n}\n`).join('');
  const r = core.vpnUse(`state ${vpnRule.state}\n${modes}${open}event ${event}\n`);
  if (!r.ok) return 'keep';
  vpnRule = { state: r.state, open: r.open };
  return r.step;
}
// a computer set to Always on names its own profile: that one is the one the tunnel runs when the app starts
function prepareAlways() {
  const c = computers().find((x) => VP.computerChoice(x, vlist()).mode === 'always');
  if (!c) return;
  const want = profileOf(c);
  if (want && vlist().active !== want && wgStatus().state === 'off') vkeep(VP.setActive(vlist(), want));
}
function applyStep(step) {
  if (!shell || !shell.vpnStart) return;
  if (step === 'start') {
    vpnAnswer = '';
    shell.vpnStart();
  } else if (step === 'stop') {
    shell.vpnStop();
  }
}
function wgStatus() {
  const o = { state: 'off', message: '', server: '', handshake: 0, tx: 0, rx: 0 };
  if (!shell || !shell.vpnStatus) return o;
  for (const line of shell.vpnStatus().split('\n')) {
    const i = line.indexOf(' ');
    if (i > 0) o[line.slice(0, i)] = ['handshake', 'tx', 'rx'].includes(line.slice(0, i)) ? Number(line.slice(i + 1)) || 0 : line.slice(i + 1);
  }
  return o;
}
// Called before a connection to a computer: true when the tunnel was started (and is up) for it, false when it was needed and could not be, null when this
// computer does not use it.
async function holdTunnel(c, autoProfile) {
  const auto = !!autoProfile;
  if (!auto && useModeOf(c) === 'off') return null;
  if (!shell || !shell.vpnStart) { notice('The VPN for this computer needs the phone app.'); return false; }
  const want = auto ? autoProfile : profileOf(c);
  if (!want) { notice('The VPN profile of this computer is gone. Choose its connection again (press and hold the computer).'); return false; }
  const problem = shell.vpnProblem();
  if (problem) { notice(problem); return false; }
  syncTunnel(); // what the tunnel really is (the person may have stopped it from the notice) before the rule is asked
  const clash = VP.tunnelConflict(vlist(), want, wgStatus());
  if (clash) { notice(clash); return false; }
  if (vlist().active !== want) vkeep(VP.setActive(vlist(), want)); // the tunnel runs the active profile: this computer's
  const pname = (VP.find(vlist(), want) || {}).name || 'VPN';
  // Android's one-time question comes at the connect step if it was not answered earlier, so the start itself needs no box
  if (!vpnGranted()) {
    notice(VP.PERMISSION_WORDS);
    if (!(await askPermission())) { notice('The VPN did not start: Android\'s question was not accepted. Open this computer again and choose OK.'); return false; }
  }
  autoNeed = auto;
  applyStep(ruleCall('acquire ' + (auto ? AUTO_ID : vpnId(c))));
  notice(auto ? VP.startingLine(pname) : 'Starting the VPN for ' + CM.bannerName(c) + '...');
  for (let waited = 0; waited < 60000; waited += 500) {
    const st = wgStatus();
    if (st.state === 'up') { syncTunnel(); notice(''); return true; }
    if (st.state === 'error') { notice('The VPN did not start: ' + st.message); releaseTunnel(c, auto); return false; }
    if (vpnAnswer === 'no') { notice('The VPN did not start: Android\'s question was not accepted. Open this computer again and choose OK.'); releaseTunnel(c, auto); return false; }
    await new Promise((r) => setTimeout(r, 500));
  }
  notice(auto ? VP.timeoutLine(pname) : 'The VPN did not come up in a minute (the server did not answer). Check the profile and the server.');
  releaseTunnel(c, auto);
  return false;
}
function releaseTunnel(c, auto) {
  releaseId(auto ? AUTO_ID : vpnId(c));
}
// a session ended: the rule stops the tunnel when nothing else needs it (an Always on computer, the manual switch)
function releaseId(id) {
  applyStep(ruleCall('release ' + id));
  if (id === AUTO_ID) autoNeed = false;
}
function vpnGranted() {
  return !shell || !shell.vpnPermission || shell.vpnPermission() === '1';
}
function askPermission() {
  return new Promise((resolve) => {
    if (!shell || !shell.vpnAllow) return resolve(true);
    permWaiter = resolve;
    shell.vpnAllow();
  });
}
// right after a WireGuard profile is picked or created: ask Android's one-time question now, so the later connect needs no box
function offerPermission() {
  const p = VP.find(vlist(), vlist().active);
  const s = VP.permissionStep('profile-picked', vpnGranted(), p ? p.type : '');
  if (!s.ask || !shell || !shell.vpnAllow) return;
  $('vpn-status').textContent = s.words;
  setTimeout(() => askPermission(), 50);
}
function releaseHeld() {
  if (!activeHold) return;
  const id = activeHold;
  activeHold = '';
  releaseId(id);
}
// What the tunnel really is, told to the rule (a tunnel the person stopped, one that failed, one that came up), and shown on the VPN screen.
function syncTunnel() {
  if (!shell || !shell.vpnStatus) return;
  const st = wgStatus();
  const up = st.state === 'up';
  if (up && !tunnelSince) tunnelSince = Date.now();
  if (!up) tunnelSince = 0;
  if (up && manualOn) manualSeenUp = true;
  if (!up && manualOn && (st.state === 'error' || (st.state === 'off' && (manualSeenUp || vpnAnswer === 'no')))) { manualOn = false; manualSeenUp = false; }
  if (up && vpnRule.state !== 'up') applyStep(ruleCall('up'));
  else if (!up && (st.state === 'off' || st.state === 'error') && (vpnRule.state === 'up' || vpnRule.state === 'starting' || vpnRule.state === 'stopping')) applyStep(ruleCall('down'));
  if (!$('vpn').hidden) drawVpn(st);
}
function ago(ms) {
  if (!ms) return 'no handshake yet';
  const s = Math.max(0, Math.round((Date.now() - ms) / 1000));
  return s < 90 ? s + ' s ago' : Math.round(s / 60) + ' min ago';
}
function bytesText(n) {
  return n < 1024 ? n + ' B' : n < 1048576 ? (n / 1024).toFixed(1) + ' KB' : (n / 1048576).toFixed(1) + ' MB';
}
const WG_STATE = {
  off: 'The tunnel is off.',
  connecting: 'Connecting: waiting for the server to answer.',
  up: 'The tunnel is on. Only this app\'s traffic goes through it.',
  waiting: 'The server has not answered. This app\'s traffic is held back until it does (the kill switch).',
  error: 'The tunnel is off because of a problem.',
};
function wgWire() {
  $('vpn-switch').addEventListener('change', () => ($('vpn-switch').checked ? vpnTurnOn() : vpnTurnOff()));
  setInterval(syncTunnel, 2000);
}

// the VPN switch and the Connect / Disconnect entry of a profile's menu do the same thing
function vpnTurnOn() {
  if (!shell || !shell.vpnStart) return;
  vpnAnswer = '';
  $('wg-state').textContent = 'Starting... Android may ask you once to allow the VPN: choose OK.';
  manualOn = true;
  manualSeenUp = false;
  applyStep(ruleCall('set __manual always'));
  setTimeout(syncTunnel, 300);
}
function vpnTurnOff() {
  if (!shell || !shell.vpnStart) return;
  stopTunnelNow();
  setTimeout(syncTunnel, 300);
}

// ---------------------------------------------------------------------------------------------------------------- VPN screen (F-MOB-126)
// A list like Radio's: None, then one row per profile with a radio dot (the ACTIVE one), its name, its type and one line of state; a + in the title bar adds
// one (the form below); the menu of a row has Rename, Edit, Save as a file, Delete. One switch starts and stops the tunnel of the active profile. The profiles are kept
// by vpnprofiles.js in the app's private storage and never shown again: this screen draws names, types and states, never a key.
let vpnMenu = ''; // the row whose menu is open
let vpnConfirm = ''; // the row asked "Delete?"
const OPENVPN_NAMES = { 'net.openvpn.openvpn': 'OpenVPN Connect', 'de.blinkt.openvpn': 'OpenVPN for Android' };

function drawVpn(st) {
  const state = vlist();
  st = st || wgStatus();
  const ul = $('vpn-list');
  ul.replaceChildren();
  const rows = VP.rows(state, st, tunnelSince, Date.now());
  $('vpn-empty').hidden = state.profiles.length > 0;
  for (const r of rows) {
    if (!r.id && !state.profiles.length) continue;
    const li = el('li', undefined, r.selected ? 'picked' : '');
    const pick = el('button', undefined, 'pick');
    pick.type = 'button';
    pick.setAttribute('role', 'radio');
    pick.setAttribute('aria-checked', r.selected ? 'true' : 'false');
    pick.dataset.profile = r.id;
    const meta = el('span', undefined, 'meta');
    meta.append(el('strong', r.name));
    const sub = [r.typeLabel, r.line].filter(Boolean).join(' · ');
    if (sub) meta.append(el('span', sub, 'quiet'));
    pick.append(el('span', undefined, 'dot'), meta);
    pick.addEventListener('click', () => vpnPick(r.id));
    li.append(pick);
    if (r.id) {
      const menu = el('button', '⋮', 'menu');
      menu.type = 'button';
      menu.setAttribute('aria-label', 'Menu of ' + r.name);
      menu.dataset.menu = r.id;
      menu.addEventListener('click', () => { vpnMenu = vpnMenu === r.id ? '' : r.id; vpnConfirm = ''; drawVpn(); });
      li.append(menu);
      if (vpnMenu === r.id) li.append(vpnMenuBox(r));
    }
    ul.append(li);
  }
  const autoWords = VP.autoLine(state, $('mode').value);
  $('vpn-auto').hidden = !autoWords;
  $('vpn-auto').textContent = autoWords;
  const sw = VP.switchState(state, st);
  const problem = shell && shell.vpnProblem ? shell.vpnProblem() : '';
  $('vpn-switch-row').hidden = !state.profiles.length;
  $('vpn-switch').checked = sw.on;
  $('vpn-switch').disabled = !sw.enabled || !!problem || !(shell && shell.vpnStart);
  $('vpn-switch-state').textContent = !state.active ? 'Pick a profile first' : !sw.enabled ? 'This profile runs in the OpenVPN app' : sw.label;
  $('wg-problem').hidden = !problem;
  $('wg-problem').textContent = problem;
  $('wg-state').textContent = sw.enabled ? (WG_STATE[st.state] || WG_STATE.off) + (st.message ? ' ' + st.message : '') : '';
  const facts = $('wg-facts');
  facts.replaceChildren();
  if (sw.on) facts.append(el('li', 'Server: ' + (st.server || '')), el('li', 'Last handshake: ' + ago(st.handshake)), el('li', 'Sent ' + bytesText(st.tx) + ', received ' + bytesText(st.rx)));
}

function vpnMenuBox(r) {
  const box = el('div', undefined, 'sub');
  const btn = (label, fn, cls) => { const b = el('button', label, cls); b.type = 'button'; b.addEventListener('click', fn); return b; };
  if (vpnConfirm === r.id) {
    const n = VP.usedBy(computers(), r.id).length;
    box.append(el('p', 'Delete ' + r.name + '?' + (n ? ' ' + n + (n === 1 ? ' computer uses' : ' computers use') + ' it and will connect directly.' : '') + ' The profile is removed from this phone.'));
    box.append(btn('Delete', () => vpnDelete(r.id), 'danger'), btn('Cancel', () => { vpnConfirm = ''; drawVpn(); }));
    return box;
  }
  if (r.type !== 'openvpn' && shell && shell.vpnStart) {
    const on = vlist().active === r.id && wgStatus().state !== 'off' && wgStatus().state !== 'error';
    box.append(on ? btn('Disconnect', () => { vpnMenu = ''; vpnTurnOff(); drawVpn(); }, 'main') : btn('Connect', () => { vpnPick(r.id); vpnMenu = ''; vpnTurnOn(); drawVpn(); }, 'main'));
  }
  box.append(btn('Rename', () => openVpnForm('rename', r.id)), btn('Edit', () => openVpnForm('edit', r.id)), btn('Save as a file', () => exportVpn(r.id)));
  if (r.type === 'openvpn') {
    const apps = shell && shell.openvpnApps ? shell.openvpnApps().split('\n').filter(Boolean) : [];
    if (!apps.length) box.append(el('p', 'No OpenVPN app is installed on this phone: install OpenVPN Connect from your app store, or save the file and import it by hand.', 'quiet'));
    for (const pkg of apps) box.append(btn('Open ' + (OPENVPN_NAMES[pkg] || pkg), () => handToOpenvpn(r.id, pkg), 'main'));
  }
  box.append(btn('Delete', () => { vpnConfirm = r.id; drawVpn(); }, 'danger'));
  return box;
}

function vpnPick(id) {
  const state = vlist();
  if (state.active === id) return;
  const was = wgStatus().state;
  vkeep(VP.setActive(state, id));
  if (was !== 'off' && was !== 'error' && shell && shell.vpnStop) {
    stopTunnelNow();
    $('vpn-status').textContent = 'The VPN was stopped because you picked another profile. Turn it on to connect.';
  } else $('vpn-status').textContent = '';
  vpnMenu = '';
  drawVpn();
  if (id) offerPermission();
}

function vpnDelete(id) {
  const state = vlist();
  const p = VP.find(state, id);
  if (!p) return;
  if (state.active === id && shell && shell.vpnStop && wgStatus().state !== 'off') stopTunnelNow();
  const fb = VP.fallBack(computers(), id);
  store.set('computers', JSON.stringify(fb.computers));
  for (const c of fb.computers) applyStep(ruleCall('set ' + vpnId(c) + ' ' + useModeOf(c)));
  if (p.type === 'openvpn' && shell && shell.clearHandoff) shell.clearHandoff();
  vkeep(VP.removeProfile(state, id));
  vpnMenu = vpnConfirm = '';
  const words = VP.deleteNotice(p.name, fb.names);
  $('vpn-status').textContent = words;
  if (fb.names.length) notice(words);
  drawVpn();
}

// ---- the add / edit / rename form: Type, Name, the profile (paste or Upload file), Create
let vform = { kind: 'add', id: '', replacing: true };
function openVpnForm(kind, id) {
  const p = id ? VP.find(vlist(), id) : null;
  vform = { kind, id: id || '', replacing: kind === 'add' };
  $('vf-title').textContent = kind === 'add' ? 'Add a VPN profile' : kind === 'rename' ? 'Rename ' + p.name : 'Edit ' + p.name;
  $('vf-type').value = p ? p.type : 'wireguard';
  $('vf-type').disabled = kind !== 'add';
  $('vf-name').value = p ? p.name : '';
  $('vf-text').value = '';
  $('vf-file').value = '';
  $('vf-keybox').hidden = kind !== 'edit';
  $('vf-keyline').textContent = p ? VP.keyLine(vlist(), id) || (p.type === 'openvpn' ? 'The profile is stored, hidden.' : 'The profile is stored, hidden.') : '';
  $('vf-config').hidden = kind === 'rename' || kind === 'edit';
  $('vf-create').textContent = kind === 'add' ? 'Create' : 'Save';
  vpnMenu = vpnConfirm = '';
  show('vpnform');
  checkVpnForm();
  $('vf-name').focus();
}
function vpnFormResult() {
  const state = vlist();
  const type = $('vf-type').value, name = $('vf-name').value, text = $('vf-text').value;
  if (vform.kind === 'add') return VP.validateForm({ type, name, text }, state);
  const nameError = VP.checkName(name, state.profiles, vform.id);
  if (vform.kind === 'rename' || !vform.replacing) return { ok: !nameError, nameError, errors: [], notes: [] };
  const cfg = VP.parseProfile(type, text);
  return { ok: !nameError && cfg.ok, nameError, errors: cfg.errors, notes: cfg.notes };
}
function checkVpnForm() {
  const r = vpnFormResult();
  const showName = $('vf-name').value.trim().length > 0 || vform.kind !== 'add';
  $('vf-name-error').hidden = !(showName && r.nameError);
  $('vf-name-error').textContent = r.nameError || '';
  const typed = $('vf-text').value.trim().length > 0;
  const errs = $('vf-errors'), notes = $('vf-notes');
  errs.replaceChildren(...(typed ? r.errors : []).map((e) => el('li', e)));
  errs.hidden = !errs.children.length;
  notes.replaceChildren(...(typed ? r.notes : []).map((e) => el('li', e)));
  notes.hidden = !notes.children.length;
  $('vf-create').disabled = !r.ok;
}
function createVpnForm() {
  const r = vpnFormResult();
  if (!r.ok) return;
  const state = vlist();
  const name = $('vf-name').value.trim();
  if (vform.kind === 'add') {
    vkeep(VP.addProfile(state, { type: $('vf-type').value, name, text: $('vf-text').value.replace(/^﻿/, '') }).state);
    $('vpn-status').textContent = 'Created ' + name + '.';
    offerPermission();
  } else {
    let next = VP.renameProfile(state, vform.id, name);
    if (vform.kind === 'edit' && vform.replacing) next = VP.replaceConfig(next, vform.id, $('vf-text').value.replace(/^﻿/, ''));
    const active = next.active === vform.id;
    vkeep(next);
    if (active && vform.replacing && wgStatus().state !== 'off' && shell && shell.vpnStop) stopTunnelNow();
    $('vpn-status').textContent = 'Saved ' + name + '.';
  }
  $('vf-text').value = '';
  show('vpn');
}
async function uploadVpnFile() {
  const f = $('vf-file').files[0];
  if (!f) return;
  const big = VP.uploadProblem(f);
  if (big) { $('vf-errors').replaceChildren(el('li', big)); $('vf-errors').hidden = false; return; }
  const text = await f.text();
  $('vf-text').value = text;
  if (vform.kind === 'add') $('vf-type').value = VP.guessType(f.name, text);
  if (!$('vf-name').value.trim() && f.name) {
    const base = f.name.replace(/\.[^.]*$/, '').slice(0, VP.MAX_NAME);
    if (!VP.checkName(base, vlist().profiles)) $('vf-name').value = base;
  }
  checkVpnForm();
}
function wireVpnForm() {
  $('vpn-add').addEventListener('click', () => openVpnForm('add'));
  for (const id of ['vf-type', 'vf-name', 'vf-text']) $(id).addEventListener('input', checkVpnForm);
  $('vf-upload').addEventListener('click', () => $('vf-file').click());
  $('vf-file').addEventListener('change', uploadVpnFile);
  $('vf-replace').addEventListener('click', () => { vform.replacing = true; $('vf-config').hidden = false; $('vf-keybox').hidden = true; checkVpnForm(); $('vf-text').focus(); });
  $('vf-create').addEventListener('click', createVpnForm);
  $('vf-cancel').addEventListener('click', () => show('vpn'));
}

// Hand an OpenVPN profile to the OpenVPN app that is installed: it opens at its import screen with this file. The tunnel itself is the OpenVPN app's
// (another app cannot start it), and this app notices when a VPN is on.
function handToOpenvpn(id, pkg) {
  const p = VP.find(vlist(), id);
  if (!shell || !p || p.type !== 'openvpn') return void ($('vpn-status').textContent = 'There is no OpenVPN profile to hand over.');
  $('vpn-status').textContent = 'Opening ' + (OPENVPN_NAMES[pkg] || pkg) + '...';
  shell.handToOpenvpn(pkg, 'iyakki-home.ovpn', p.text);
}

// Coming back from the other app: say whether a VPN is on now (any VPN; the phone does not say whose).
document.addEventListener('visibilitychange', () => {
  if (document.visibilityState !== 'visible' || !shell) return;
  const up = shell.tunnel() === 'up';
  if (!$('vpn').hidden && $('vpn-status').textContent.startsWith('The OpenVPN app was opened')) {
    $('vpn-status').textContent = up ? 'A VPN is on on this phone now. Your computers at home can be reached through it.' : 'No VPN is on yet. In the OpenVPN app, add the profile and connect.';
  }
});

// A profile as text, with no form (a test, or the old call): it gets the name of its type.
function keepVpn(text) {
  const type = VP.guessType('', text);
  const r = VP.parseProfile(type, text);
  if (!r.ok) return void ($('vpn-status').textContent = r.errors[0]);
  let name = VP.TYPES[type], n = 2;
  while (VP.checkName(name, vlist().profiles)) name = VP.TYPES[type] + ' ' + n++;
  vkeep(VP.addProfile(vlist(), { type, name, text }).state);
  $('vpn-status').textContent = 'Created ' + name + '.';
  drawVpn();
  offerPermission();
}

function exportVpn(id) {
  const p = VP.find(vlist(), id);
  if (!p) return;
  const name = 'iyakki-' + (p.name.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '') || 'vpn') + (p.type === 'openvpn' ? '.ovpn' : '.conf');
  if (shell) return shell.exportFile(name, p.text);
  // in a plain browser: an ordinary download
  const a = el('a');
  a.href = URL.createObjectURL(new Blob([p.text], { type: 'text/plain' }));
  a.download = name;
  a.click();
}

// ---------------------------------------------------------------------------------------------------------------- clipboard (the phone's side)
// What this app has read from the phone's clipboard since it was opened: held in memory only, never stored, never sent by itself.
const CLIP_MAX = 5;
let clipSeen = [];

function drawClip() {
  drawClipComputers();
  const ul = $('clip-list');
  ul.replaceChildren();
  if (!clipSeen.length) ul.append(el('li', 'Nothing read yet.', 'quiet'));
  for (const text of clipSeen) {
    const li = el('li');
    li.append(el('span', text.length > 200 ? text.slice(0, 200) + '...' : text));
    const row = el('div', undefined, 'buttons');
    const qr = el('button', 'Show as a QR code', 'main');
    qr.addEventListener('click', () => {
      show('make');
      $('make-text').value = text;
      makeCode();
    });
    const copy = el('button', 'Put back on the phone');
    copy.addEventListener('click', async () => {
      await clipboardSet(text);
      $('clip-status').textContent = "It is on the phone's clipboard.";
    });
    row.append(qr, copy);
    li.append(row);
    ul.append(li);
  }
}

// The computer's side: the list of a computer's recent copies and the sync switch live on the computer's own page, which holds the session (the app's
// page has none, and the computer's page is given no function of the phone's shell). One tap here opens that page at the list.
function drawClipComputers() {
  const ul = $('clip-computers');
  ul.replaceChildren();
  const list = computers();
  if (!list.length) ul.append(el('li', 'No computer is saved yet. Add one from the first screen, then its clipboard list opens from here.', 'quiet'));
  for (const c of list) {
    const li = el('li');
    li.append(el('strong', CM.nameOf(c)));
    const row = el('div', undefined, 'buttons');
    const open = el('button', "Open this computer's clipboard list", 'main');
    open.addEventListener('click', () => {
      $('clip-status').textContent = c.linked ? '' : 'This phone has not been paired with this computer yet: the first screen asks for the one-time code.';
      connect(c, '', false, 'clip');
    });
    row.append(open);
    li.append(row);
    ul.append(li);
  }
}

async function readClip() {
  const text = await clipboardGet();
  if (!text) return void ($('clip-status').textContent = "The phone's clipboard is empty or holds no text.");
  clipSeen = [text, ...clipSeen.filter((t) => t !== text)].slice(0, CLIP_MAX);
  $('clip-status').textContent = '';
  drawClip();
}

// ---------------------------------------------------------------------------------------------------------------- paths
// What the shell says about the networks, as key=value lines (kinds of network only, never an address).
function pathFacts() {
  const out = {};
  if (!shell || !shell.paths) return out;
  for (const line of String(shell.paths()).split('\n')) {
    const cut = line.indexOf('=');
    if (cut > 0) out[line.slice(0, cut)] = line.slice(cut + 1);
  }
  return out;
}

// What a real phone answered (KI-4971): the VPN app decides, and most do not let an app go around them.
const NO_BYPASS =
  'This VPN does not let an app go around it: while it covers IYAKKI, the radio cannot go out directly and follows the VPN. If stations do not play then, the VPN carries only your home network: in the VPN profile route only the home network through the VPN (no redirect of all traffic), or listen with the VPN off.';

function drawPaths() {
  const f = pathFacts();
  const dl = $('paths-facts');
  dl.replaceChildren();
  const rows = !shell
    ? [['Here', "This page runs outside the app, so it cannot see the phone's networks."]]
    : [
        ['VPN on this phone', f.vpn === 'on' ? 'on' : 'off'],
        ['This app', f.app === 'vpn' ? 'goes through the VPN' : f.vpn === 'on' ? 'does not go through the VPN (the VPN is on for other apps)' : 'goes out directly (no VPN)'],
        ['A computer is reached', f.computer || ''],
        ['The radio', f.radio || ''],
        ...(f.bypass === 'refused' ? [['Found on this phone', NO_BYPASS]] : []),
      ];
  for (const [k, v] of rows) dl.append(el('dt', k), el('dd', v));
}

// ---------------------------------------------------------------------------------------------------------------- files (F-MOB-70)
// The computer's files are listed, downloaded and uploaded on the computer's own page (it holds the session); the phone's side is the system file
// picker for what to send and for where a download is saved, both handled by the app around that page. One tap here opens the page at the files.
function drawFilesComputers() {
  const ul = $('files-computers');
  ul.replaceChildren();
  const list = computers();
  if (!list.length) ul.append(el('li', 'No computer is saved yet. Add one from the first screen, then its files open from here.', 'quiet'));
  for (const c of list) {
    const li = el('li');
    li.append(el('strong', CM.nameOf(c)));
    const row = el('div', undefined, 'buttons');
    const open = el('button', "Open this computer's files", 'main');
    open.addEventListener('click', () => {
      $('files-status').textContent = c.linked ? '' : 'This phone has not been paired with this computer yet: the first screen asks for the one-time code.';
      connect(c, '', false, 'files');
    });
    row.append(open);
    li.append(row);
    ul.append(li);
  }
}

// The radio screen (stations, drawer, level display, playing) is radio.js; its rules are radio-logic.js.

// ---------------------------------------------------------------------------------------------------------------- start
function wire() {
  $('go-scan').addEventListener('click', startCamera);
  $('go-qr').addEventListener('click', () => show('qr'));
  $('qr-scan').addEventListener('click', startCamera);
  $('qr-make').addEventListener('click', () => show('make'));
  $('qr-wallet').addEventListener('click', () => { walletFrom = 'qr'; openWallet(); });
  $('go-clip').addEventListener('click', () => show('clip'));
  $('go-files').addEventListener('click', () => show('files'));
  $('files-back').addEventListener('click', () => show('home'));
  $('clip-read').addEventListener('click', readClip);
  $('clip-back').addEventListener('click', () => show('home'));
  $('scan-back').addEventListener('click', () => show('home'));
  $('scan-start').addEventListener('click', () => { $('video').play().catch(() => {}); });
  $('scan-photo').addEventListener('change', () => { const f = $('scan-photo').files[0]; $('scan-photo').value = ''; scanPhoto(f); });
  $('scan-use').addEventListener('click', () => useLink($('scan-paste').value, 'scan-hint'));
  $('home-use').addEventListener('click', () => useLink($('home-paste').value, 'notice'));
  $('found-back').addEventListener('click', () => show('home'));
  walletButtons();
  $('make-go').addEventListener('click', makeCode);
  $('make-paste').addEventListener('click', async () => {
    const t = await clipboardGet();
    if (t) $('make-text').value = t;
    else $('make-status').textContent = "The phone's clipboard is empty or holds no text.";
  });
  $('go-add').addEventListener('click', () => show('add'));
  $('add-back').addEventListener('click', () => show('home'));
  $('add-save').addEventListener('click', addByAddress);
  $('go-find').addEventListener('click', () => show('find'));
  $('find-back').addEventListener('click', () => {
    if (findCancel) findCancel.cancelled = true;
    show('home');
  });
  $('find-go').addEventListener('click', findGo);
  $('find-pick').addEventListener('change', () => {
    const c = findCands[Number($('find-pick').value)];
    if (c) showSpan(ipOut(c.span.from), ipOut(c.span.to));
  });
  for (const id of ['find-from', 'find-to']) $(id).addEventListener('input', () => showSpan($('find-from').value.trim(), $('find-to').value.trim(), true));
  $('find-wider').addEventListener('click', () => {
    const row = $('find-wide-row');
    row.hidden = !row.hidden;
    // the wider field starts with the /24s of every range offered
    if (!row.hidden && !$('find-ranges').value) $('find-ranges').value = findCands.map((c) => ipOut(c.span.from - 2) + '/24').join(', ');
  });
  $('find-cancel').addEventListener('click', () => {
    if (findCancel) findCancel.cancelled = true;
    $('find-status').textContent = 'Stopping...';
  });
  $('go-vpn').addEventListener('click', () => show('vpn'));
  $('vpn-back').addEventListener('click', () => show('home'));
  wireVpnForm();
  $('go-radio').addEventListener('click', () => show('radio'));
  radioWire();
  wgWire();
  $('paths-back').addEventListener('click', () => show('vpn'));
  $('paths-again').addEventListener('click', drawPaths);
}

// For tests in a browser without a camera (dist/mobile/emutest.mjs): the same path a scanned frame takes.
window.IyakkiTest = { wallet: { items: () => walItems, lock: walletLock }, vpn: { connect, vpnGranted, autoState: () => ({ autoNeed, activeHold }), holdTunnel, releaseTunnel, saveComputer, wgStatus, useModeOf, vpnState: () => vpnRule }, computerSheet, forgetComputer, computers, core, scannedCode, makeCode, show, list: showList, keepVpn, vpnProfiles: { state: () => vlist(), VP, reset: () => { vpState = null; } }, readCode, scanPhoto, home: () => phome, homeDo, goBack, current: () => current };

Promise.all([loadCore(), loadStations()]).then(
  async () => {
    wire();
    $('bar-back').addEventListener('click', goBack);
  $('notice').addEventListener('click', () => notice(''));
    // the SDK-drawn Home; when it cannot be loaded the list of buttons is the first screen
    await loadHome().catch(() => { phome = null; });
    show('home');
    document.body.dataset.ready = '1';
    // a computer set to "Always on" starts the app's own tunnel with the app
    if (shell && shell.vpnStart) prepareAlways();
    if (shell && shell.vpnStart && wgKept() && !shell.vpnProblem()) applyStep(ruleCall('started'));
  },
  () => { document.body.dataset.ready = 'failed'; notice('The app could not start (its core did not load). Install it again.'); },
);
