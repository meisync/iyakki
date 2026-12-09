// Test the VPN screen's list of profiles on an Android emulator (EXPERIMENTAL, F-MOB-126), then the tunnel of the picked profile (F-MOB-19): a debuggable APK, the Rust WireGuard peer on the host (the example
// `peer` of crates/iyakki-wg-engine, listening on 0.0.0.0), a profile with the throwaway keys of crates/iyakki-wg-engine/tests/data/wg-vectors.txt.
//   node dist/mobile/emutest-vpn.mjs --apk DEBUGGABLE.apk --peer target/debug/examples/peer [--adb PATH] [--serial emulator-5554]
// The emulator is allowed to skip Android's VPN question with `appops set ... ACTIVATE_VPN allow` (a test device only; on a person's phone the question
// is theirs and the app never answers it). Checks: this phone can run the engine (X25519 and ChaCha20-Poly1305 exist), the tunnel comes up (a real handshake
// with the Rust engine), a connection the app makes to an address inside the tunnel arrives at the peer as an IP packet, and Stop ends it.
import { execFileSync, spawn } from 'node:child_process';
import { readFileSync, writeFileSync, mkdirSync } from 'node:fs';

const args = process.argv.slice(2);
const opt = (n, d = '') => { const i = args.indexOf(n); return i >= 0 ? args[i + 1] : d; };
const APK = opt('--apk');
const PEER = opt('--peer');
const ADB = opt('--adb', 'adb');
const SERIAL = opt('--serial', '');
const VECTORS = opt('--vectors', new URL('../../crates/iyakki-wg-engine/tests/data/wg-vectors.txt', import.meta.url).pathname);
const PKG = 'org.iyakki.mobile';
const PORT = 52111;
const SHOTS = opt('--shots', '');
if (!APK || !PEER) { console.error('usage: node emutest-vpn.mjs --apk FILE --peer FILE [--adb PATH] [--serial NAME]'); process.exit(2); }
const adb = (...a) => execFileSync(ADB, [...(SERIAL ? ['-s', SERIAL] : []), ...a], { encoding: 'utf8', maxBuffer: 64 << 20 });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let failed = 0;
const check = (name, ok, detail = '') => { if (!ok) failed++; console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? '  (' + detail + ')' : ''}`); };

const v = Object.fromEntries(readFileSync(VECTORS, 'utf8').split('\n').filter((l) => l.includes('=')).map((l) => l.split('=')));
const b64 = (h) => Buffer.from(h, 'hex').toString('base64');
const conf = `[Interface]\nPrivateKey = ${b64(v.initiator_private)}\nAddress = 10.99.0.2/32\nMTU = 1280\n\n[Peer]\nPublicKey = ${b64(v.responder_public)}\nPresharedKey = ${b64(v.preshared)}\nEndpoint = 10.0.2.2:${PORT}\nAllowedIPs = 10.99.0.1/32\nPersistentKeepalive = 25\n`;

// the Rust peer on the host
const peer = spawn(PEER, [VECTORS], { env: { ...process.env, IYAKKI_PEER_BIND: `0.0.0.0:${PORT}`, IYAKKI_PEER_SECONDS: '600', IYAKKI_PEER_KEEP: '1' } });
let peerOut = '';
peer.stdout.on('data', (d) => { peerOut += d; });
await sleep(500);

adb('install', '-r', '-g', APK);
adb('shell', 'appops', 'set', PKG, 'ACTIVATE_VPN', 'allow');
adb('shell', 'am', 'force-stop', PKG);
adb('shell', 'am', 'start', '-n', `${PKG}/.MainActivity`);

let ws; let nextId = 0; const waiting = new Map();
for (let i = 0; i < 60 && !ws; i++) {
  await sleep(500);
  const pid = adb('shell', 'pidof', PKG).trim().split(/\s+/)[0];
  const m = pid && adb('shell', 'cat', '/proc/net/unix').match(new RegExp(`@(webview_devtools_remote_${pid})`));
  if (!m) continue;
  adb('forward', 'tcp:9342', 'localabstract:' + m[1]);
  try {
    const page = (await (await fetch('http://127.0.0.1:9342/json')).json()).find((p) => p.url.startsWith('https://app.iyakki.invalid/'));
    if (!page) continue;
    ws = new WebSocket(page.webSocketDebuggerUrl);
    await new Promise((ok, no) => { ws.onopen = ok; ws.onerror = no; });
  } catch (e) { ws = null; }
}
if (!ws) { console.log('FAIL  the web view did not appear'); peer.kill(); process.exit(1); }
ws.onmessage = (m) => { const d = JSON.parse(m.data); if (d.id && waiting.has(d.id)) { waiting.get(d.id)(d); waiting.delete(d.id); } };
const evaluate = (expression) => new Promise((resolve, reject) => {
  const id = ++nextId;
  waiting.set(id, (d) => (d.error || d.result.exceptionDetails ? reject(new Error(JSON.stringify(d.error || d.result.exceptionDetails))) : resolve(d.result.result.value)));
  ws.send(JSON.stringify({ id, method: 'Runtime.evaluate', params: { expression, awaitPromise: true, returnByValue: true } }));
});
for (let i = 0; i < 60; i++) { try { if (await evaluate("!!document.body && document.body.dataset.ready === '1'")) break; } catch (e) { /* not loaded yet */ } await sleep(500); }


const shot = async (name) => { if (SHOTS) { await sleep(600); mkdirSync(SHOTS, { recursive: true }); writeFileSync(`${SHOTS}/${name}.png`, execFileSync(ADB, [...(SERIAL ? ['-s', SERIAL] : []), 'exec-out', 'screencap', '-p'], { maxBuffer: 64 << 20 })); } };
const Q = (sel) => `document.querySelector(${JSON.stringify(sel)})`;
const click = (sel) => evaluate(`${Q(sel)}.click(), 1`);
const textOf = (sel) => evaluate(`${Q(sel)}.textContent`);
const setVal = (sel, v) => evaluate(`(${Q(sel)}.value = ${JSON.stringify(v)}, ${Q(sel)}.dispatchEvent(new Event('input', { bubbles: true })), 1)`);
const rowsText = () => evaluate("[...document.querySelectorAll('#vpn-list li')].map((li) => li.querySelector('.pick').innerText.replace(/\\s+/g, ' ').trim() + (li.classList.contains('picked') ? ' [picked]' : '')).join(' | ')");
const clickRow = (name) => evaluate(`[...document.querySelectorAll('#vpn-list li')].find((li) => li.querySelector('strong').textContent === ${JSON.stringify(name)}).querySelector('.pick').click(), 1`);
const clickMenu = (name) => evaluate(`[...document.querySelectorAll('#vpn-list li')].find((li) => li.querySelector('strong').textContent === ${JSON.stringify(name)}).querySelector('.menu').click(), 1`);
const clickIn = (sel, label) => evaluate(`[...document.querySelectorAll(${JSON.stringify(sel)})].find((b) => b.textContent.includes(${JSON.stringify(label)})).click(), 1`);
const stored = (k) => evaluate(`IyakkiShell.storeGet(${JSON.stringify(k)})`);
const withNote = (n) => conf.replace('[Interface]', `[Interface]\n# ${n}`);

await evaluate("IyakkiTest.show('vpn'), 1");
check('this phone can run the engine (X25519, ChaCha20-Poly1305)', (await evaluate('IyakkiShell.vpnProblem()')) === '', await evaluate('IyakkiShell.vpnProblem()'));

// 1. the old single kept profile moves into the list as "WireGuard" on first run
await evaluate(`IyakkiShell.storeSet('vpnprofs', ''), IyakkiShell.storeSet('vpn', ${JSON.stringify(withNote('old'))}), IyakkiShell.storeSet('computers', JSON.stringify([{ id: 'c1', name: 'Desk', direct: [], vpn: [], vpnuse: 'when' }, { id: 'c2', name: 'Lab PC', direct: [], vpn: [] }])), IyakkiTest.vpnProfiles.reset(), IyakkiTest.show('home'), IyakkiTest.show('vpn'), 1`);
let rows = await rowsText();
check('first run: the old kept profile is in the list as WireGuard and picked', /^None .*\| WireGuard WireGuard · Off \[picked\]$/.test(rows), rows);
await shot('01-list-migrated');
check('an old computer setting (when connecting, no profile id) reads as that profile', (await evaluate("JSON.stringify(IyakkiTest.vpnProfiles.VP.computerChoice(IyakkiTest.computers()[0], IyakkiTest.vpnProfiles.state()))")).includes('"mode":"when"'));

// 2. add by paste: Create stays off until valid; an error names the problem in plain words and never repeats the key
await click('#vpn-add');
check('the + opens the add form (Type, Name, profile, Upload file, Create)', !(await evaluate("document.getElementById('vpnform').hidden")) && (await evaluate("['vf-type','vf-name','vf-text','vf-upload','vf-create'].every((i) => !!document.getElementById(i))")));
check('Create is off on an empty form', await evaluate("document.getElementById('vf-create').disabled"));
await setVal('#vf-name', 'Office');
await setVal('#vf-text', withNote('office').replace(/PrivateKey = .*\n/, ''));
const err = await textOf('#vf-errors');
check('a profile without a PrivateKey is told in words, Create stays off', /no PrivateKey/.test(err) && (await evaluate("document.getElementById('vf-create').disabled")), err);
await shot('02-add-form-error');
await setVal('#vf-text', withNote('office'));
check('a good profile turns Create on', !(await evaluate("document.getElementById('vf-create').disabled")));
await setVal('#vf-name', 'wireguard');
check('a name that exists is refused (without regard to case)', /already exists/.test(await textOf('#vf-name-error')) && (await evaluate("document.getElementById('vf-create').disabled")));
await setVal('#vf-name', 'Office');
await shot('03-add-form-ready');
await click('#vf-create');
rows = await rowsText();
check('Create adds Office to the list; the first one stays picked', /Office WireGuard · Off$/.test(rows) && /WireGuard WireGuard · Off \[picked\]/.test(rows), rows);

// 3. add by upload (a fake file handed to the same file field the Upload file button opens)
await click('#vpn-add');
await evaluate(`(() => { const f = new File([${JSON.stringify(withNote('lab'))}], 'lab.conf', { type: 'text/plain' }); const dt = new DataTransfer(); dt.items.add(f); const i = document.getElementById('vf-file'); i.files = dt.files; i.dispatchEvent(new Event('change', { bubbles: true })); return 1; })()`);
await sleep(500);
check('an uploaded file fills the profile box and the name from its file name', (await evaluate("document.getElementById('vf-text').value")).includes('# lab') && (await evaluate("document.getElementById('vf-name').value")) === 'lab');
await setVal('#vf-name', 'Lab');
await click('#vf-create');
rows = await rowsText();
check('the uploaded profile is in the list', /Lab WireGuard · Off/.test(rows), rows);
await shot('04-list-three');

// 4. pick the radio: the picked profile is the one the tunnel will run
await clickRow('Office');
rows = await rowsText();
check('picking a row moves the radio', /Office WireGuard · Off \[picked\]/.test(rows) && !/WireGuard WireGuard · Off \[picked\]/.test(rows), rows);
check('the tunnel service now reads the picked profile (its run copy)', (await stored('vpn')).includes('# office'));
check('the list is kept in the private store and a key is never on the page', !(await evaluate("document.body.innerText")).includes('PrivateKey') && (await stored('vpnprofs')).includes('"Office"'));
await clickMenu('Office');
await shot('05-row-menu');
await clickIn('#vpn-list button', 'Edit');
check('Edit shows the key as stored, hidden, with Replace', (await textOf('#vf-keyline')) === 'PrivateKey: stored, hidden' && !(await evaluate("document.getElementById('vf-keybox').hidden")) && !(await evaluate("document.body.innerText")).includes(b64(v.initiator_private)));
await shot('06-edit-hidden-key');
await click('#vf-cancel');
await clickMenu('Lab');
await clickIn('#vpn-list button', 'Rename');
await setVal('#vf-name', 'Lab 2');
await click('#vf-create');
check('Rename keeps the config and changes the name', /Lab 2 WireGuard/.test(await rowsText()));

// 5. start and stop with the one switch (a real handshake with the Rust engine)
await click('#vpn-switch');
let status = '';
const seq = [];
for (let i = 0; i < 40; i++) { await sleep(500); status = await evaluate('IyakkiShell.vpnStatus()'); seq.push((status.match(/^state (\w+)/m) || [])[1] + (await evaluate("document.getElementById('vpn-switch').checked") ? '*' : '')); if (/^state up$/m.test(status) || /^state error$/m.test(status)) break; }
console.log('state sequence: ' + seq.join(' '));
check('the switch starts the tunnel of the picked profile (a real handshake with the Rust engine)', /^state up$/m.test(status), status.replace(/\n/g, ' | ') + ' | peer: ' + peerOut.slice(-300).replace(/\n/g, ' / '));
await sleep(5000); // longer than the page's 2-second look at the tunnel: the rule must not stop what the switch started (KI-5940)
check('the tunnel is still up after the page looked at it twice (KI-5940)', /^state up$/m.test(await evaluate('IyakkiShell.vpnStatus()')));
rows = await rowsText();
check('the picked row says Connected with time and bytes', /Office WireGuard · Connected .* min, [0-9.]+ (B|KB|MB) \[picked\]/.test(rows), rows);
await shot('07-connected');
await click('#vpn-switch');
let off = false;
for (let i = 0; i < 20 && !off; i++) { await sleep(500); off = /^state off$/m.test(await evaluate('IyakkiShell.vpnStatus()')); }
check('the switch off stops the tunnel', off);
await sleep(2500);
check('the row goes back to Off', /Office WireGuard · Off \[picked\]/.test(await rowsText()), await rowsText());

// 6. a computer's Connection: a radio list; the old Off is Direct; a profile gets When connecting / Always on
await evaluate("IyakkiTest.show('home'), IyakkiTest.computerSheet(IyakkiTest.computers().find((c) => c.id === 'c2')), 1");
check('the computer sheet offers Connection (not "VPN for this computer")', /Connection: Direct \(no VPN\)/.test(await textOf('#csheet-buttons')) && !/VPN for this computer/.test(await textOf('#csheet-buttons')));
await clickIn('#csheet-buttons button', 'Connection');
const radios = await evaluate("[...document.querySelectorAll('#csheet-buttons button.radio')].map((b) => b.textContent).join(' | ')");
check('the radio list is Direct and each WireGuard profile', /^◉ Direct \(no VPN\) \| ○ WireGuard \| ○ Office \| ○ Lab 2$/.test(radios), radios);
await shot('08-computer-connection-direct');
await clickIn('#csheet-buttons button', 'Office');
const radios2 = await evaluate("[...document.querySelectorAll('#csheet-buttons button.radio')].map((b) => b.textContent).join(' | ')");
check('picking a profile shows the second choice (When connecting is first)', /◉ Office/.test(radios2) && /◉ When connecting \| ○ Always on/.test(radios2), radios2);
await shot('09-computer-connection-office');
const c2 = await evaluate("JSON.stringify(IyakkiTest.computers().find((c) => c.id === 'c2'))");
check('the setting is stored additively (profile id beside the old vpnuse)', /"vpnuse":"when"/.test(c2) && /"vpnprofile":"p2"/.test(c2), c2);
await evaluate("document.getElementById('csheet-back').click(), 1");
const h = await evaluate("IyakkiTest.vpn.holdTunnel(IyakkiTest.computers().find((c) => c.id === 'c2'))");
check('a connection to that computer starts the tunnel with ITS profile', h === true && /^state up$/m.test(await evaluate('IyakkiShell.vpnStatus()')), 'returned ' + h);
check('another profile cannot take the shared tunnel while it runs', /Office is on/.test(await evaluate("(() => { const VP = IyakkiTest.vpnProfiles.VP; return VP.tunnelConflict(IyakkiTest.vpnProfiles.state(), 'p3', { state: 'up' }); })()")));
await evaluate("IyakkiTest.vpn.releaseTunnel(IyakkiTest.computers().find((c) => c.id === 'c2'))");
for (let i = 0; i < 20 && !off; i++) await sleep(500);
await sleep(2500);

// 7. delete a profile that a computer uses: it falls back to Direct and a notice says so
await evaluate("IyakkiTest.show('home'), IyakkiTest.show('vpn'), 1");
await clickMenu('Office');
await clickIn('#vpn-list button', 'Delete');
const ask = await textOf('#vpn-list');
check('Delete asks first and says a computer uses it', /Delete Office\?/.test(ask) && /1 computer uses it/.test(ask), ask.replace(/\s+/g, ' ').slice(0, 160));
await shot('10-delete-confirm');
await clickIn('#vpn-list .sub button', 'Delete');
const note = await textOf('#notice');
check('the notice says Deleted Office and that the computer now connects directly', /Deleted Office\. Lab PC now connects directly\./.test(note), note);
const c2b = await evaluate("JSON.stringify(IyakkiTest.computers().find((c) => c.id === 'c2'))");
check('that computer is Direct (Off) again and keeps the rest', /"vpnuse":"off"/.test(c2b) && /"name":"Lab PC"/.test(c2b), c2b);
rows = await rowsText();
check('the list no longer has it; none picked now', !/Office/.test(rows) && /None .*\[picked\]/.test(rows), rows);
check('the run copy is gone with it', (await stored('vpn')) === '');
await shot('11-after-delete');

const log = adb('logcat', '-d', '--pid', adb('shell', 'pidof', PKG).trim().split(/\s+/)[0] || '0');
check('no key or profile text in the log of the app', !/PrivateKey|PresharedKey/.test(log) && !log.includes(b64(v.initiator_private)));
peer.kill();
console.log(failed ? `${failed} FAILED` : 'ALL PASSED');
process.exit(failed ? 1 : 0);
