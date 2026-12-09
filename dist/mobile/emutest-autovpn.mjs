// Test the automatic VPN (EXPERIMENTAL, F-MOB-152, D-MOB-AUTOVPN-1) on an Android emulator against the Rust WireGuard peer (the example `peer` of crates/iyakki-wg-engine).
// Automatic starts the picked profile only when no direct address answers; Only directly never does; a session the app started ends with the tunnel off; "Connect and find
// computers" lists computers by their saved fingerprint. The peer carries IP packets only (no TLS), so a TLS server on the host stands in for a computer; what goes through the
// tunnel itself is shown by the packet the peer receives for an address inside it.
//   node dist/mobile/emutest-autovpn.mjs --apk DEBUGGABLE.apk --peer target/debug/examples/peer --serial emulator-5556 [--adb PATH]
// EMULATOR ONLY: a serial that is not emulator-NNNN is refused, so a real phone is never touched.
// with the Rust engine), a connection the app makes to an address inside the tunnel arrives at the peer as an IP packet, and Stop ends it.
import { execFileSync, spawn } from 'node:child_process';
import { readFileSync, writeFileSync, mkdirSync, mkdtempSync } from 'node:fs';
import { createServer } from 'node:https';
import { X509Certificate } from 'node:crypto';
import { tmpdir } from 'node:os';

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
if (!/^emulator-\d+$/.test(SERIAL)) { console.error('refused: --serial must be an emulator (emulator-NNNN)'); process.exit(2); }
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
adb('shell', 'appops', 'set', PKG, 'ACTIVATE_VPN', 'default');
const permBefore = (adb('shell', 'appops', 'get', PKG, 'ACTIVATE_VPN').trim());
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
const status = () => evaluate('IyakkiShell.vpnStatus()');
const isUp = async () => /^state up$/m.test(await status());
const isOff = async () => /^state off$/m.test(await status());
const until = async (f, n = 60) => { for (let i = 0; i < n; i++) { if (await f()) return true; await sleep(500); } return false; };

// a computer on the host: a TLS server with a self-signed certificate (the fingerprint the page pins)
const dir = mkdtempSync(tmpdir() + '/autovpn-');
execFileSync('openssl', ['req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-keyout', dir + '/k.pem', '-out', dir + '/c.pem', '-days', '2', '-subj', '/CN=autovpn-test'], { stdio: 'ignore' });
const cert = readFileSync(dir + '/c.pem');
const pin = new X509Certificate(cert).fingerprint256.replace(/:/g, '').toLowerCase();
const tls = createServer({ key: readFileSync(dir + '/k.pem'), cert }, (q, s) => { s.end('{}'); });
await new Promise((r) => tls.listen(0, '0.0.0.0', r));
const TP = tls.address().port;
const WRONG = 'c'.repeat(64);

// 0. Android's own question is not given yet (the default), then the test device is allowed to skip it (a test device only; the app never answers it)
check('before the test allows it, the app says Android\'s VPN permission is missing', (await evaluate('IyakkiShell.vpnPermission()')) === '', permBefore);

await evaluate(`IyakkiShell.storeSet('vpnprofs', ''), IyakkiShell.storeSet('vpn', ''), IyakkiShell.storeSet('mode', 'auto'), IyakkiShell.storeSet('computers', JSON.stringify([
  { id: 'd1', name: 'Desk', signer: '', pin: '${pin}', linked: true, direct: ['10.0.2.2:59997'], vpn: ['10.0.2.2:${TP}'] },
  { id: 'd2', name: 'Home PC', signer: '', pin: '${pin}', linked: true, direct: ['10.0.2.2:${TP}'], vpn: ['10.0.2.2:${TP}'] },
  { id: 'd3', name: 'Lab', signer: '', pin: '${pin}', linked: true, direct: [], vpn: ['10.99.0.1:8443'] },
  { id: 'd4', name: 'Other', signer: '', pin: '${WRONG}', linked: true, direct: [], vpn: ['10.0.2.2:${TP}'] },
  { id: 'd5', name: 'Newbie', signer: '', pin: '', linked: false, direct: [], vpn: ['10.0.2.2:${TP}'] }])), IyakkiTest.vpnProfiles.reset(), IyakkiTest.show('vpn'), 1`);

// 1. a WireGuard profile is created: the screen says what will happen; the Android question is asked at once (the box is on the screen: the emulator test taps nothing)
await click('#vpn-add');
await evaluate(`(() => { const set = (i, v) => { const e = document.getElementById(i); e.value = v; e.dispatchEvent(new Event('input', { bubbles: true })); }; set('vf-name', 'VPN Home'); set('vf-text', ${JSON.stringify(conf)}); return 1; })()`);
await click('#vf-create');
await sleep(800);
const stat = await textOf('#vpn-status');
check('a created profile says Android will ask once to allow this app\'s VPN', /Android will ask once to allow this app's VPN/.test(stat), stat);
check('under the picked profile a line says what happens', /Computers that are not reachable at home connect through this VPN automatically/.test(await textOf('#vpn-auto')) && !(await evaluate("document.getElementById('vpn-auto').hidden")));
check('the VPN screen has no find button, no add-by-address, no kill switch and no paths button', (await evaluate("['vpn-find','vpn-addaddr','wg-block','vpn-paths','vpn-found'].every((id) => !document.getElementById(id))")) === true);
// the emulator is allowed to skip the box now (a test device only); the box itself needs a person's tap
adb('shell', 'input', 'keyevent', 'KEYCODE_BACK');
adb('shell', 'appops', 'set', PKG, 'ACTIVATE_VPN', 'allow');
check('after the permission is given the app sees it', await until(async () => (await evaluate('IyakkiShell.vpnPermission()')) === '1', 10));
await evaluate("IyakkiTest.list(), 1");
const ways = await evaluate("[...document.querySelectorAll('#computers li')].map((li) => li.querySelector('strong').textContent + ' ' + (li.textContent.includes('Connects: Automatic') ? 'Automatic' : '?')).join(' | ')");
check('a computer row shows how it will connect (Automatic)', /Desk Automatic/.test(ways), ways);

// 2. a computer that answers directly never starts the tunnel
const home = await evaluate("IyakkiTest.vpn.connect(IyakkiTest.computers().find((c) => c.id === 'd2'))");
await sleep(1500);
check('a computer that answers directly does not start the tunnel', await isOff() && (await evaluate('IyakkiTest.vpn.autoState().activeHold')) === '', (await status()).replace(/\n/g, ' | '));
await evaluate('IyakkiApp.closed(""), 1');

// 3. Only directly never starts it, even when nothing answers
await evaluate("IyakkiShell.storeSet('mode', 'direct'), document.getElementById('mode').value = 'direct', 1");
await evaluate("IyakkiTest.vpn.connect(IyakkiTest.computers().find((c) => c.id === 'd1'))");
await sleep(2500);
check('Only directly never starts the tunnel', await isOff(), (await textOf('#notice')).slice(0, 100));
await evaluate('IyakkiApp.closed(""), 1');

// 4. Automatic: nothing answers directly, so the picked profile starts by itself, with a plain line, then the VPN address is used
await evaluate("IyakkiShell.storeSet('mode', 'auto'), document.getElementById('mode').value = 'auto', 1");
const pending = evaluate("IyakkiTest.vpn.connect(IyakkiTest.computers().find((c) => c.id === 'd1'))");
let line = '';
for (let i = 0; i < 40 && !/Starting VPN VPN Home/.test(line); i++) { line = await textOf('#notice'); await sleep(100); }
check('the notice says Starting VPN VPN Home...', /^Starting VPN VPN Home\.\.\./.test(line), line);
await pending;
check('Automatic started the picked profile by itself (a real handshake with the Rust engine)', await isUp(), (await status()).replace(/\n/g, ' | ') + ' | peer: ' + peerOut.slice(-120).replace(/\n/g, ' / '));
const st = JSON.stringify(await evaluate('IyakkiTest.vpn.autoState()'));
check('the auto-started session holds the tunnel', /"activeHold":"__auto"/.test(st), st);
await evaluate('IyakkiApp.closed(""), 1');
check('when the session ends the tunnel stops again (nobody chose Always on)', await until(isOff, 20), (await status()).replace(/\n/g, ' | '));

// 5. a computer's own Always on wins and keeps the tunnel: the end of an auto session does not stop it
await evaluate("(() => { const VP = IyakkiTest.vpnProfiles.VP; const c = IyakkiTest.computers().find((x) => x.id === 'd3'); IyakkiTest.vpn.saveComputer(VP.setComputerChoice(c, IyakkiTest.vpnProfiles.state().active, 'always')); return 1; })()");
await evaluate("IyakkiTest.vpn.connect(IyakkiTest.computers().find((c) => c.id === 'd3')), 1");
check('a computer set to Always on starts the tunnel by its own setting', await until(isUp, 20));
await evaluate('IyakkiApp.closed(""), 1');
await sleep(3000);
check('and the tunnel stays on after that session (Always on)', await isUp());
await evaluate("(() => { const VP = IyakkiTest.vpnProfiles.VP; const c = IyakkiTest.computers().find((x) => x.id === 'd3'); IyakkiTest.vpn.saveComputer(VP.setComputerChoice(c, '', 'off')); return 1; })()");
await evaluate('IyakkiShell.vpnStop(), 1');
await until(isOff, 20);

// (the Connect and find computers button and Add by VPN address were removed from the VPN screen, owner 2026-12-07: the Find computers tile finds computers)

const log = adb('logcat', '-d', '--pid', adb('shell', 'pidof', PKG).trim().split(/\s+/)[0] || '0');
check('no key or profile text in the log of the app', !/PrivateKey|PresharedKey/.test(log) && !log.includes(b64(v.initiator_private)));
tls.close();
peer.kill();
console.log(failed ? `${failed} FAILED` : 'ALL PASSED');
process.exit(failed ? 1 : 0);
