// Test the app's OWN VPN tunnel on an Android emulator (EXPERIMENTAL, F-MOB-19): a debuggable APK, the Rust WireGuard peer on the host (the example
// `peer` of crates/iyakki-wg-engine, listening on 0.0.0.0), a profile with the throwaway keys of crates/iyakki-wg-engine/tests/data/wg-vectors.txt.
//   node dist/mobile/emutest-vpn.mjs --apk DEBUGGABLE.apk --peer target/debug/examples/peer [--adb PATH] [--serial emulator-5554]
// The emulator is allowed to skip Android's VPN question with `appops set ... ACTIVATE_VPN allow` (a test device only; on a person's phone the question
// is theirs and the app never answers it). Checks: this phone can run the engine (X25519 and ChaCha20-Poly1305 exist), the tunnel comes up (a real handshake
// with the Rust engine), a connection the app makes to an address inside the tunnel arrives at the peer as an IP packet, and Stop ends it.
import { execFileSync, spawn } from 'node:child_process';
import { readFileSync } from 'node:fs';

const args = process.argv.slice(2);
const opt = (n, d = '') => { const i = args.indexOf(n); return i >= 0 ? args[i + 1] : d; };
const APK = opt('--apk');
const PEER = opt('--peer');
const ADB = opt('--adb', 'adb');
const SERIAL = opt('--serial', '');
const VECTORS = opt('--vectors', new URL('../../crates/iyakki-wg-engine/tests/data/wg-vectors.txt', import.meta.url).pathname);
const PKG = 'org.iyakki.mobile';
const PORT = 51999;
if (!APK || !PEER) { console.error('usage: node emutest-vpn.mjs --apk FILE --peer FILE [--adb PATH] [--serial NAME]'); process.exit(2); }
const adb = (...a) => execFileSync(ADB, [...(SERIAL ? ['-s', SERIAL] : []), ...a], { encoding: 'utf8', maxBuffer: 64 << 20 });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let failed = 0;
const check = (name, ok, detail = '') => { if (!ok) failed++; console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? '  (' + detail + ')' : ''}`); };

const v = Object.fromEntries(readFileSync(VECTORS, 'utf8').split('\n').filter((l) => l.includes('=')).map((l) => l.split('=')));
const b64 = (h) => Buffer.from(h, 'hex').toString('base64');
const conf = `[Interface]\nPrivateKey = ${b64(v.initiator_private)}\nAddress = 10.99.0.2/32\nMTU = 1280\n\n[Peer]\nPublicKey = ${b64(v.responder_public)}\nPresharedKey = ${b64(v.preshared)}\nEndpoint = 10.0.2.2:${PORT}\nAllowedIPs = 10.99.0.1/32\nPersistentKeepalive = 25\n`;

// the Rust peer on the host
const peer = spawn(PEER, [VECTORS], { env: { ...process.env, IYAKKI_PEER_BIND: `0.0.0.0:${PORT}`, IYAKKI_PEER_SECONDS: '150', IYAKKI_PEER_KEEP: '1' } });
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
  adb('forward', 'tcp:9340', 'localabstract:' + m[1]);
  try {
    const page = (await (await fetch('http://127.0.0.1:9340/json')).json()).find((p) => p.url.startsWith('https://app.iyakki.invalid/'));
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

check('this phone can run the engine (X25519, ChaCha20-Poly1305)', (await evaluate('IyakkiShell.vpnProblem()')) === '', await evaluate('IyakkiShell.vpnProblem()'));
await evaluate(`IyakkiTest.keepVpn(${JSON.stringify(conf)})`);
check('the WireGuard profile is kept', (await evaluate("IyakkiShell.storeGet('vpn')")).includes('[Interface]'));
await evaluate('IyakkiShell.vpnStart()');
let status = '';
for (let i = 0; i < 40; i++) { await sleep(500); status = await evaluate('IyakkiShell.vpnStatus()'); if (/^state up$/m.test(status) || /^state error$/m.test(status)) break; }
check('the tunnel comes up (a real handshake with the Rust engine)', /^state up$/m.test(status), status.replace(/\n/g, ' | '));
check('the page reports a VPN is on', (await evaluate('IyakkiShell.tunnel()')) === 'up');
// the app makes a connection to an address inside the tunnel: its first packet must reach the peer through the tunnel
evaluate("IyakkiShell.probe('t1', '10.99.0.1:8443')").catch(() => {}); // the app's own connection (a TCP connect from the app's process)
for (let i = 0; i < 20 && !/PACKET 4/.test(peerOut); i++) await sleep(500);

const pk = [...peerOut.matchAll(/PACKET (4[0-9a-f]+)/g)].map((m) => m[1])[0] || '';
check('a connection of the app arrives at the Rust peer as an IP packet (IPv4 TCP to 10.99.0.1)', /^45/.test(pk) && pk.slice(18, 20) === '06' && pk.slice(32, 40) === '0a630001', pk.slice(0, 48) + ' | peer packets: ' + (peerOut.match(/PACKET [0-9a-f]{12}/g) || []).join(' / '));
status = await evaluate('IyakkiShell.vpnStatus()');
check('bytes were counted both ways', Number((status.match(/^tx (\d+)/m) || [])[1]) > 0 && Number((status.match(/^rx (\d+)/m) || [])[1]) > 0, status.replace(/\n/g, ' | '));
await evaluate('IyakkiShell.vpnStop()');
await sleep(1500);
console.log(adb('shell', 'dumpsys', 'activity', 'services', PKG).split('\n').filter((l) => /WgVpn/.test(l)).join('\n') || '(service not listed)');
for (let i = 0; i < 20; i++) { await sleep(500); status = await evaluate('IyakkiShell.vpnStatus()'); if (/^state off$/m.test(status)) break; }
check('Stop ends the tunnel', /^state off$/m.test(status), status.replace(/\n/g, ' | '));
// the per-computer setting: two computers that use the tunnel when connecting share one tunnel; it stops after the last (the page's rule is core.vpnUse)
await evaluate("IyakkiTest.vpn.saveComputer({ id: 'c1', name: 'one', direct: [], vpn: [], vpnuse: 'when' }), IyakkiTest.vpn.saveComputer({ id: 'c2', name: 'two', direct: [], vpn: [], vpnuse: 'when' }), 1");
const upNow = async () => /^state up$/m.test(await evaluate('IyakkiShell.vpnStatus()'));
check('before a connection the tunnel is off', !(await upNow()));
const h1 = await evaluate("IyakkiTest.vpn.holdTunnel({ id: 'c1', name: 'one', vpnuse: 'when' })");
check('a connection to computer one starts the tunnel', h1 === true && (await upNow()), `returned ${h1}; rule ${await evaluate('JSON.stringify(IyakkiTest.vpn.vpnState())')}; notice: ${await evaluate("document.getElementById('notice').textContent")}`);
check('computer two shares it (no second start)', (await evaluate("IyakkiTest.vpn.holdTunnel({ id: 'c2', name: 'two', vpnuse: 'when' })")) === true && (await upNow()));
await evaluate("IyakkiTest.vpn.releaseTunnel({ id: 'c1' })");
await sleep(3000);
check('closing computer one keeps it (two still needs it)', await upNow());
await evaluate("IyakkiTest.vpn.releaseTunnel({ id: 'c2' })");
let gone = false;
for (let i = 0; i < 20 && !gone; i++) { await sleep(500); gone = /^state off$/m.test(await evaluate('IyakkiShell.vpnStatus()')); }
check('closing the last one stops it', gone);
check('a computer set to Off never starts it', (await evaluate("IyakkiTest.vpn.holdTunnel({ id: 'c3', name: 'three' })")) === null && !(await upNow()));
check('no key or profile text in the log of the app', !/PrivateKey|PresharedKey/.test(adb('logcat', '-d', '--pid', adb('shell', 'pidof', PKG).trim().split(/\s+/)[0] || '0')) );
peer.kill();
console.log(failed ? `${failed} FAILED` : 'ALL PASSED');
process.exit(failed ? 1 : 0);
