// The IYAKKI mobile client's page logic (EXPERIMENTAL). Plain JavaScript, no library, no network of its own.
// The rules (QR symbols, the pairing offer, the client link, the way to an instance, QR parts) are the Rust module core.wasm
// (crates/iyakki-mobile-wasm); this file is the screen, the camera loop and the calls to the shell.
// The shell (window.IyakkiShell, given by the Android app) holds what a page must not: the clipboard, the list of computers, looking at
// an address's certificate, and the second web view that shows a computer. Without a shell (the page opened in a browser for a test)
// the page falls back to the browser's own clipboard and storage and cannot look at certificates.
'use strict';

const $ = (id) => document.getElementById(id);
const shell = window.IyakkiShell || null;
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
    if (reason) notice(reason + (detail ? '\nDetails: ' + detail : ''));
    show('home');
  },
  // called by the shell when the radio changes: state is 'connecting', 'playing', 'stopped' or 'error'
  radio(state, name) {
    radioState(state, name);
  },
  // called by the shell for the phone's Back key while no computer is shown
  back() {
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
const sections = ['phome', 'home', 'scan', 'found', 'make', 'add', 'vpn', 'radio', 'qr', 'clip', 'files', 'find', 'paths'];
let current = 'home';
function show(name) {
  // the first screen is the SDK-drawn Home when it could be loaded, else the list of buttons it replaced
  if (name === 'home' && phome && !wantList) name = 'phome';
  wantList = false;
  current = name;
  for (const s of sections) $(s).hidden = s !== name;
  // the SDK-drawn Home has the OS top bar of its own: the page's header and padding give way to it
  document.body.classList.toggle('sdk', name === 'phome');
  $('bar-back').hidden = name === 'phome' || (name === 'home' && !phome);
  if (name === 'phome') phomeShown();
  if (name !== 'scan') stopCamera();
  if (name !== 'make') stopMake();
  if (name === 'home') drawHome();
  if (name === 'vpn') drawVpn();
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
    const list = JSON.parse(store.get('computers') || '[]');
    return Array.isArray(list) ? list : [];
  } catch (e) {
    return [];
  }
}

function saveComputer(c) {
  const list = computers().filter((x) => x.id !== c.id);
  list.push(c);
  store.set('computers', JSON.stringify(list));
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
    li.append(el('strong', c.name || c.direct[0] || 'Computer'));
    const how = pathFacts().computer;
    if (how) li.append(el('span', 'Reached ' + how + '. ', 'quiet'));
    li.append(el('span', [...c.direct, ...c.vpn.map((a) => a + ' (through the VPN)')].join(', '), 'quiet'));
    // how this computer is opened (D-MOBILE-60): the Mobile view (apps drawn on the phone, calling the computer) or the Remote screen
    // (the computer's own screen and apps as pictures). Remembered per computer; the Mobile view is used when the computer offers it.
    const pick = el('label', 'Open as', 'row');
    const sel = el('select');
    for (const [v, t] of [['mobile', 'Mobile view (when the computer offers it)'], ['screen', 'Remote screen']]) {
      const o = el('option', t);
      o.value = v;
      sel.append(o);
    }
    sel.value = c.view === 'screen' ? 'screen' : 'mobile';
    sel.addEventListener('change', () => saveComputer({ ...c, view: sel.value }));
    pick.append(sel);
    li.append(pick);
    const row = el('div', undefined, 'buttons');
    const go = el('button', 'Connect', 'main');
    go.addEventListener('click', () => connect(c, ''));
    const forget = el('button', 'Forget');
    forget.addEventListener('click', () => forgetComputer(c));
    row.append(go, forget);
    li.append(row);
    holdToMenu(li, () => computerSheet(c));
    ul.append(li);
  }
  $('none').hidden = list.length > 0;
  $('mode').value = store.get('mode') || 'auto';
  const t = shell ? shell.tunnel() : 'none';
  $('tunnel').textContent = t === 'up' ? 'A VPN is on on this phone.' : 'No VPN is on on this phone.';
}

// Forget a computer: it leaves the phone's list, and what its page kept on this phone (its device key, the stored relay port) goes too.
function forgetComputer(c) {
  store.set('computers', JSON.stringify(computers().filter((x) => x.id !== c.id)));
  // what the computer's page kept on this phone (its device key) goes too: forgotten means forgotten
  if (shell && shell.forget && c.direct[0]) shell.forget(c.direct[0], c.pin || '');
  notice('Forgotten on this phone, with the device key its page kept. To cut the phone off, also remove it on the computer: Settings, Remote access, Devices.');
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
  for (const n of ['pointerup', 'pointercancel', 'pointerleave']) node.addEventListener(n, stop);
  node.addEventListener('contextmenu', (ev) => { ev.preventDefault(); if (!held) open(); });
  // a click after the hold (the lift) is not a tap on anything under the sheet
  node.addEventListener('click', (ev) => { if (held) { held = false; ev.preventDefault(); ev.stopPropagation(); } }, true);
  node.addEventListener('keydown', (ev) => { if (ev.key === 'ContextMenu' || (ev.key === 'F10' && ev.shiftKey)) { ev.preventDefault(); open(); } });
}

// The sheet of a saved computer: its facts, how it opens, Forget (which asks first). The same words and steps as the SDK-drawn Home's sheet.
let sheetOpener = null;
function computerFacts(c) {
  const how = c.view === 'screen' ? 'Remote screen' : 'Mobile view';
  const direct = c.direct[0] || '';
  const via = c.direct.length ? 'directly' : 'via the VPN';
  return [['Opens as', how], ['Address', direct || c.vpn[0] || ''], ['Fingerprint', String(c.pin || '').slice(0, 10)], ['Reached', via]].filter((r) => r[1]);
}
function computerSheet(c) {
  const box = $('csheet-box');
  sheetOpener = document.activeElement;
  const close = () => {
    $('csheet').hidden = true;
    document.removeEventListener('keydown', onKey, true);
    if (sheetOpener && sheetOpener.focus) sheetOpener.focus();
  };
  const onKey = (ev) => { if (ev.key === 'Escape') { ev.preventDefault(); ev.stopPropagation(); close(); } };
  const name = c.name || c.direct[0] || 'Computer';
  const buttons = (items) => {
    $('csheet-buttons').replaceChildren(...items.map(([label, fn, cls]) => {
      const b = el('button', label, cls);
      b.type = 'button';
      b.addEventListener('click', () => fn());
      return b;
    }));
  };
  const root = () => {
    $('csheet-title').textContent = name;
    $('csheet-ask').hidden = true;
    $('csheet-facts').replaceChildren(...computerFacts(c).flatMap(([k, v]) => [el('dt', k), el('dd', v)]));
    buttons([
      ['Open as Mobile view', () => { saveComputer({ ...c, view: 'mobile' }); close(); drawHome(); }],
      ['Open as Remote screen', () => { saveComputer({ ...c, view: 'screen' }); close(); drawHome(); }],
      ['Forget this computer', ask, 'danger'],
      ['Cancel', close],
    ]);
    box.querySelector('button').focus();
  };
  const ask = () => {
    $('csheet-ask').textContent = `Forget ${name}? The phone stops trusting it and deletes what its page stored. To cut the phone off on the computer too: Settings, Remote access, Devices.`;
    $('csheet-ask').hidden = false;
    $('csheet-facts').replaceChildren();
    buttons([['Forget', () => { close(); forgetComputer(c); }, 'danger'], ['Cancel', close]]);
    box.querySelectorAll('button')[1].focus();
  };
  // the click the lift of the long press makes lands on the dim part that has just appeared under the finger: it is not a wish to close
  const openedAt = performance.now();
  $('csheet-back').onclick = () => { if (performance.now() - openedAt > 600) close(); };
  document.addEventListener('keydown', onKey, true);
  $('csheet').hidden = false;
  root();
}

// Find the way to a computer and open it. `token` is the one-time token of a fresh pairing, or '' for a computer paired before.
async function connect(c, token, anyway, panel) {
  // a phone the computer does not know yet needs the one-time code once: say so here instead of opening a page that can only say "No link"
  if (!token && !c.linked && !anyway) {
    return found(
      'This phone needs the one-time code first',
      [['Computer', c.name || c.direct[0] || ''], ['Address', [...c.direct, ...c.vpn].join(', ')]],
      'A computer lets a phone in the first time only with a one-time code. On the computer open Settings, Remote access, Connect a client, and make a new one-time link. Then scan its code here, or paste the link on the first screen. If this phone was connected to this computer before, open it anyway.',
      'Scan the code',
      startCamera,
      undefined,
      'Open it anyway',
      () => connect(c, '', true),
    );
  }
  notice('Looking for ' + (c.name || 'the computer') + '...');
  const mode = $('mode').value;
  const tunnel = shell ? shell.tunnel() : 'none';
  let addr = '';
  if (!c.pin) {
    // a link without a fingerprint: there is nothing to compare, the phone's own certificate check is the only one
    addr = c.direct[0] || '';
  } else {
    let request = `mode ${mode}\ntunnel ${tunnel}\npin ${c.pin}\n`;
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
        [['Computer', c.name || ''], ['Address', i >= 0 ? looks[i][1] : ''], ['It was', core.pinShow(c.pin)], ['It is now', core.pinShow(now)]],
        'Nothing was sent. This happens when the computer was set up again, and also when another device answers at its address. Trust the new certificate only if the computer shows this same fingerprint (Settings, Remote access); you will need a new one-time code afterwards.',
        '',
        null,
        undefined,
        'It is the same on the computer: trust the new one',
        () => {
          if (!/^[0-9a-f]{64}$/.test(now)) return;
          const again = { ...c, pin: now, signer: '', linked: false };
          saveComputer(again);
          notice('The new certificate is trusted for ' + (c.name || 'this computer') + '. Connect again with a new one-time code.');
          show('home');
        },
      );
    }
    if (!r.ok) return notice(r.error);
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
  const query = [c.pin ? `pin=${c.pin}` : '', panelOf ? `panel=${panelOf}` : '', mobile ? 'view=mobile' : '', mobile && c.name ? `name=${encodeURIComponent(String(c.name).slice(0, 40))}` : ''].filter(Boolean).join('&');
  const url = `https://${addr}/connect` + (query ? `?${query}` : '') + (token ? `#${token}` : '');
  if (shell) shell.open(c.name || addr, addr, c.pin || '', url);
  else window.open(url, '_blank', 'noopener');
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
  for (const c of computers()) {
    // id, name, waiting, how it opens, address, the start of the fingerprint, how it is reached: what the sheet of a long press shows
    s += `computer ${clean(c.id)}\t${clean(c.name || c.direct[0] || 'Computer')}\t0\t${c.view === 'screen' ? 'screen' : 'mobile'}\t${clean(c.direct[0] || c.vpn[0])}\t${clean(String(c.pin || '').slice(0, 10))}\t${c.direct.length ? 'directly' : 'via the VPN'}\n`;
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
  else if (key === 'local:paste') {
    showList();
    $('home-paste').focus();
  } else if (key === 'local:qr') show('qr');
  else if (key === 'local:clipboard') show('clip');
  else if (key === 'local:files') show('files');
  else if (key === 'local:radio') show('radio');
  else if (key === 'bar:settings') showList();
  else if (key === 'bar:sound') {
    // the phone's own volume, shown by the phone
    if (shell && shell.volume) shell.volume();
    else show('radio');
  } else if (key === 'app:leave' && shell && shell.leave) shell.leave();
}

// Back (the phone's Back key, or the page's Back in its bar): one screen up; from the first screen the app goes to the background.
function goBack() {
  if (current === 'phome') {
    const out = callText('im_home_input', enc.encode('key esc'));
    if (!out.startsWith('error ')) phome.view.show(out);
    homeAsked();
  } else if (current === 'make') show('qr');
  // Find computers stops its search when it is left: its own Back does that
  else if (current === 'find') $('find-back').click();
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
      const c = { id: o.id, name: o.name, signer: o.signer, pin: o.pin, direct: o.direct, vpn: o.vpn };
      saveComputer(c);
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
      const c = { id: 'link:' + l.addr, name: l.addr, signer: '', pin: l.pin, direct: [l.addr, ...(l.alt || [])], vpn: [] };
      saveComputer(c);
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
  const canvas = $('make-canvas');
  const size = symbol[0];
  const px = 6;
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

function makeCode() {
  stopMake();
  const text = $('make-text').value;
  const bytes = enc.encode(text);
  if (!bytes.length) return void ($('make-status').textContent = 'There is nothing to show: type or paste a text first.');
  // one symbol when the computer's own reader can take it (271 bytes); else several, shown one after the other
  const isUrl = /^https?:\/\/\S+$/.test(text);
  let frames = [];
  if (bytes.length <= 271) frames = [bytes];
  else frames = core.partsSplit((Math.random() * 0xffffffff) >>> 0, isUrl ? 2 : 1, bytes);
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
}

// ---------------------------------------------------------------------------------------------------------------- add by address
// A computer typed in by hand. With a fingerprint it is saved as typed. Without one the shell looks at the certificate the address
// shows and the person compares its fingerprint with the one on the computer's screen; only their yes pins it.
async function addByAddress() {
  const m = core.manualCheck($('add-name').value, $('add-host').value, $('add-port').value, $('add-pin').value, $('add-code').value);
  if (!m.ok) return void ($('add-status').textContent = m.error);
  const save = (pin) => {
    const c = { id: 'addr:' + m.addr, name: m.name, signer: '', pin, direct: [m.addr], vpn: [] };
    saveComputer(c);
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
      const c = { id: 'addr:' + f.addr, name: f.name, signer: '', pin: f.fingerprint, direct: [f.addr], vpn: [] };
      saveComputer(c);
      connect(c, '');
    },
  );
}

// ---------------------------------------------------------------------------------------------------------------- VPN profile
// The profile is kept by the shell in the app's private storage and never shown again: the screen shows only what core.vpnInspect
// says about it, which holds nothing secret.
function drawVpn() {
  const kept = store.get('vpn');
  const facts = $('vpn-facts');
  facts.replaceChildren();
  $('vpn-have').hidden = !kept;
  $('vpn-none').hidden = !!kept;
  if (!kept) return;
  const v = core.vpnInspect(enc.encode(kept));
  for (const line of v.ok ? v.lines : [v.error]) facts.append(el('li', line));
  drawOpenvpn(v);
}

// The two OpenVPN apps the shell knows, as the person reads them.
const OPENVPN_NAMES = { 'net.openvpn.openvpn': 'OpenVPN Connect', 'de.blinkt.openvpn': 'OpenVPN for Android' };

// An OpenVPN profile can be handed to the OpenVPN app that is installed: it opens at its import screen with this file. The tunnel itself is
// the OpenVPN app's (it has no way for another app to start it), and the app already notices when a VPN is on.
function drawOpenvpn(v) {
  const box = $('vpn-openvpn');
  const help = $('vpn-openvpn-help');
  box.replaceChildren();
  box.hidden = true;
  help.hidden = true;
  if (!v || !v.ok || v.ending !== 'ovpn') return;
  const apps = shell && shell.openvpnApps ? shell.openvpnApps().split('\n').filter(Boolean) : [];
  help.hidden = false;
  if (!apps.length) {
    help.textContent = 'This is an OpenVPN profile. No OpenVPN app is installed on this phone: install OpenVPN Connect from your app store, then come back here, or save the file and import it by hand.';
    return;
  }
  box.hidden = false;
  help.textContent = 'This is an OpenVPN profile. The button above opens your OpenVPN app at its import screen with this file; add it there and connect. The profile is removed from the share folder when this app starts again.';
  for (const pkg of apps) {
    const b = el('button', apps.length > 1 || pkg !== 'net.openvpn.openvpn' ? 'Open ' + (OPENVPN_NAMES[pkg] || pkg) : 'Open the OpenVPN app', 'main');
    b.addEventListener('click', () => handToOpenvpn(pkg));
    box.append(b);
  }
}

function handToOpenvpn(pkg) {
  const kept = store.get('vpn');
  const v = kept ? core.vpnInspect(enc.encode(kept)) : { ok: false };
  if (!shell || !v.ok || v.ending !== 'ovpn') return void ($('vpn-status').textContent = 'There is no OpenVPN profile to hand over.');
  $('vpn-status').textContent = 'Opening ' + (OPENVPN_NAMES[pkg] || pkg) + '...';
  shell.handToOpenvpn(pkg, 'iyakki-home.ovpn', kept);
}

// Coming back from the other app: say whether a VPN is on now (any VPN; the phone does not say whose).
document.addEventListener('visibilitychange', () => {
  if (document.visibilityState !== 'visible' || !shell) return;
  const up = shell.tunnel() === 'up';
  $('tunnel').textContent = up ? 'A VPN is on on this phone.' : 'No VPN is on on this phone.';
  if (!$('vpn').hidden && $('vpn-status').textContent.startsWith('The OpenVPN app was opened')) {
    $('vpn-status').textContent = up ? 'A VPN is on on this phone now. Your computers at home can be reached through it.' : 'No VPN is on yet. In the OpenVPN app, add the profile and connect.';
  }
});

function keepVpn(text) {
  const v = core.vpnInspect(enc.encode(text));
  if (!v.ok) return void ($('vpn-status').textContent = v.error);
  store.set('vpn', text);
  $('vpn-text').value = '';
  $('vpn-file').value = '';
  $('vpn-status').textContent = 'Kept on this phone only.';
  drawVpn();
}

function exportVpn() {
  const kept = store.get('vpn');
  const v = kept ? core.vpnInspect(enc.encode(kept)) : { ok: false };
  if (!v.ok) return;
  const name = 'iyakki-home.' + v.ending;
  if (shell) return shell.exportFile(name, kept);
  // in a plain browser: an ordinary download
  const a = el('a');
  a.href = URL.createObjectURL(new Blob([kept], { type: 'text/plain' }));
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
    li.append(el('strong', c.name || c.direct[0] || 'Computer'));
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
    li.append(el('strong', c.name || c.direct[0] || 'Computer'));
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

// ---------------------------------------------------------------------------------------------------------------- radio
// The phone plays a station itself: the shell's player (or, in a plain browser, an audio element) fetches the stream from the station.
// The list is the IYAKKI computer's own list of stations to start from (stations.json, made from it when the app is built).
let stations = [];
let playing = { state: 'stopped', name: '' };

async function loadStations() {
  try {
    stations = await (await fetch('stations.json')).json();
  } catch (e) {
    stations = [];
  }
}

function myStations() {
  try {
    const l = JSON.parse(store.get('stations') || '[]');
    return Array.isArray(l) ? l.filter((x) => Array.isArray(x) && x.length === 2) : [];
  } catch (e) {
    return [];
  }
}

function drawRadio() {
  const sel = $('radio-lang');
  if (!sel.options.length) {
    sel.append(new Option('My stations', 'mine'));
    for (const l of stations) sel.append(new Option(l.lang, l.lang));
    sel.value = store.get('radiolang') || (stations[0] ? stations[0].lang : 'mine');
    if (!sel.value) sel.value = 'mine';
  }
  $('radio-path').value = store.get('radiopath') === 'vpn' ? 'vpn' : 'direct';
  { const f = pathFacts(); $('radio-path-now').textContent = (f.radio || '') + (f.bypass === 'refused' ? ' ' + NO_BYPASS : ''); }
  const mine = sel.value === 'mine';
  const list = mine ? myStations() : (stations.find((l) => l.lang === sel.value) || { stations: [] }).stations;
  const ul = $('radio-list');
  ul.replaceChildren();
  if (!list.length) ul.append(el('li', mine ? 'You have added no station yet.' : 'No station in this language.', 'quiet'));
  list.forEach(([name, url], i) => {
    const li = el('li');
    if (playing.state !== 'stopped' && playing.name === name) li.className = 'playing';
    const b = el('button', name, 'station');
    b.addEventListener('click', () => radioPlay(name, url));
    li.append(b);
    if (mine) {
      const rm = el('button', 'Remove');
      rm.addEventListener('click', () => {
        const l = myStations();
        l.splice(i, 1);
        store.set('stations', JSON.stringify(l));
        drawRadio();
      });
      li.append(rm);
    }
    ul.append(li);
  });
  const words = { connecting: 'Connecting to ', playing: 'Playing ', error: 'Could not play ' };
  $('radio-now').hidden = playing.state === 'stopped';
  $('radio-now').textContent = (words[playing.state] || '') + playing.name + (playing.state === 'error' ? '. The station did not answer or sends something this phone cannot play.' : '');
  $('radio-stop').hidden = playing.state === 'stopped' || playing.state === 'error';
}

function radioState(state, name) {
  playing = { state, name: name || playing.name };
  if (!$('radio').hidden) drawRadio();
}

function radioPlay(name, url) {
  const c = core.stationCheck(name, url);
  if (!c.ok) return void ($('radio-status').textContent = c.error);
  $('radio-status').textContent = '';
  if (shell) return shell.radioPlay(c.name, c.url);
  const a = $('radio-audio');
  a.src = c.url;
  radioState('connecting', c.name);
  a.play().then(() => radioState('playing', c.name), () => radioState('error', c.name));
}

function radioStop() {
  if (shell) return shell.radioStop();
  $('radio-audio').pause();
  $('radio-audio').removeAttribute('src');
  radioState('stopped', '');
}

function radioAdd() {
  const c = core.stationCheck($('radio-name').value, $('radio-url').value);
  if (!c.ok) return void ($('radio-status').textContent = c.error);
  const l = myStations().filter(([, u]) => u !== c.url).slice(0, 49);
  l.push([c.name, c.url]);
  store.set('stations', JSON.stringify(l));
  $('radio-name').value = '';
  $('radio-url').value = '';
  $('radio-status').textContent = 'Added to My stations.';
  $('radio-lang').value = 'mine';
  drawRadio();
}

// ---------------------------------------------------------------------------------------------------------------- start
function wire() {
  $('go-scan').addEventListener('click', startCamera);
  $('go-qr').addEventListener('click', () => show('qr'));
  $('qr-scan').addEventListener('click', startCamera);
  $('qr-make').addEventListener('click', () => show('make'));
  $('qr-back').addEventListener('click', () => show('home'));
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
  $('make-back').addEventListener('click', () => show('qr'));
  $('make-go').addEventListener('click', makeCode);
  $('make-paste').addEventListener('click', async () => {
    const t = await clipboardGet();
    if (t) $('make-text').value = t;
    else $('make-status').textContent = "The phone's clipboard is empty or holds no text.";
  });
  $('mode').addEventListener('change', () => store.set('mode', $('mode').value));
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
  $('vpn-keep').addEventListener('click', () => keepVpn($('vpn-text').value));
  $('vpn-file').addEventListener('change', async () => {
    const f = $('vpn-file').files[0];
    if (!f) return;
    if (f.size > 65536) return void ($('vpn-status').textContent = 'This file is too big to be a VPN profile.');
    keepVpn(await f.text());
  });
  $('vpn-export').addEventListener('click', exportVpn);
  $('vpn-remove').addEventListener('click', () => {
    store.set('vpn', '');
    if (shell && shell.clearHandoff) shell.clearHandoff();
    $('vpn-status').textContent = 'Removed from this phone. A copy you imported in your VPN app stays there.';
    drawVpn();
  });
  $('go-radio').addEventListener('click', () => show('radio'));
  $('radio-back').addEventListener('click', () => show('home'));
  $('radio-path').addEventListener('change', () => {
    store.set('radiopath', $('radio-path').value);
    $('radio-path-now').textContent = (pathFacts().radio || '') + (playing.state === 'playing' ? ' It counts from the next station you start.' : '');
  });
  $('vpn-paths').addEventListener('click', () => show('paths'));
  $('paths-back').addEventListener('click', () => show('vpn'));
  $('paths-again').addEventListener('click', drawPaths);
  $('radio-stop').addEventListener('click', radioStop);
  $('radio-add').addEventListener('click', radioAdd);
  $('radio-lang').addEventListener('change', () => {
    store.set('radiolang', $('radio-lang').value);
    drawRadio();
  });
  if (shell && shell.radioNow) {
    const now = shell.radioNow();
    const cut = now.indexOf('\n');
    if (cut > 0) playing = { state: now.slice(0, cut), name: now.slice(cut + 1) };
  }
}

// For tests in a browser without a camera (dist/mobile/emutest.mjs): the same path a scanned frame takes.
window.IyakkiTest = { computerSheet, forgetComputer, computers, core, scannedCode, makeCode, show, list: showList, keepVpn, readCode, scanPhoto, home: () => phome, homeDo, goBack, current: () => current };

Promise.all([loadCore(), loadStations()]).then(
  async () => {
    wire();
    $('bar-back').addEventListener('click', goBack);
  $('notice').addEventListener('click', () => notice(''));
    // the SDK-drawn Home; when it cannot be loaded the list of buttons is the first screen
    await loadHome().catch(() => { phome = null; });
    show('home');
    document.body.dataset.ready = '1';
  },
  () => notice('The app could not start (its core did not load). Install it again.'),
);
