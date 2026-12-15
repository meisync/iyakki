// Zoom test (OWNER-BUGS #19, KI-5954): open a remote-like page, scale it, turn the phone, close it, and the app's own page is still at the screen's width and scale 1.
// Built from emutest.mjs (emulator serials only). Test the Android app on an emulator (EXPERIMENTAL; docs/development/MOBILE-CLIENT-PLAN.md section 9).
//   node dist/mobile/emutest.mjs --apk FILE [--adb PATH] [--serial NAME] [--host-ip 10.0.2.2]
// The computer view reaches the pretend computer through the app's own relay (PinnedRelay), as it reaches a real one.
// It installs the package, starts it, drives the app's page through the web view's debugging socket (open on an emulator image and
// on a debuggable build only), and plays the IYAKKI computer itself: a small HTTPS server here with a certificate made for the run.
// What it proves is what happens inside a real Android web view: the page and the Rust module start from the package, a QR code
// drawn there reads back, a scanned client link opens the computer only at the pinned certificate, a wrong or changed certificate
// opens nothing, the computer's page gets none of the shell's functions, and the app's own page cannot reach the network.
// What it does not prove: a real camera reading a real screen, a real IYAKKI computer's client page, sound, a VPN. Those need a phone.
// Needs: node 22+, adb, openssl. Nothing is installed by this script except the APK on the device.
import { execFileSync, spawn, spawnSync } from 'node:child_process';
import { createHash, X509Certificate } from 'node:crypto';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import https from 'node:https';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const args = process.argv.slice(2);
const opt = (name, fallback) => {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : fallback;
};
const APK = opt('--apk');
const ADB = opt('--adb', 'adb');
const SERIAL = opt('--serial', '');
const HOST_IP = opt('--host-ip', '10.0.2.2'); // how the device reaches this computer (10.0.2.2 on the emulator)
const STATION = opt('--station', ''); // optional: a real https stream address; only then is an outside station contacted
const PKG = 'org.iyakki.mobile';
if (!APK || !/^emulator-\d+$/.test(SERIAL)) {
  console.error('usage: node emutest-zoom.mjs --apk FILE --serial emulator-NNNN [--adb PATH] [--host-ip ADDRESS]');
  process.exit(2);
}
const adb = (...a) => execFileSync(ADB, [...(SERIAL ? ['-s', SERIAL] : []), ...a], { encoding: 'utf8', maxBuffer: 64 << 20 });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const results = [];
const check = (name, ok, detail = '') => {
  results.push([name, ok]);
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? '  (' + detail + ')' : ''}`);
};

// ------------------------------------------------------------------------------------------------ the pretend computer
const work = mkdtempSync(join(tmpdir(), 'iyakki-emutest-'));
function makeCert(name) {
  const key = join(work, name + '.key');
  const crt = join(work, name + '.crt');
  const r = spawnSync('openssl', ['req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-keyout', key, '-out', crt, '-days', '2', '-subj', '/CN=iyakki-emutest-' + name], { stdio: 'ignore' });
  if (r.status !== 0) throw new Error('openssl could not make a certificate');
  const pem = readFileSync(crt);
  return { key: readFileSync(key), cert: pem, pin: createHash('sha256').update(new X509Certificate(pem).raw).digest('hex') };
}
const certA = makeCert('a');
const certB = makeCert('b');
const seen = []; // request paths, in order
let switchAfterFirstHandshake = false;
let handshakes = 0;
const server = https.createServer({ key: certA.key, cert: certA.cert }, (req, res) => {
  seen.push(req.url);
  if (req.url === '/connect/page.css') {
    res.writeHead(200, { 'content-type': 'text/css; charset=utf-8', 'x-content-type-options': 'nosniff', 'cache-control': 'no-store' });
    res.end('body { background: rgb(1, 2, 3); color: white; }');
  } else if (req.url.startsWith('/connect')) {
    res.writeHead(200, { 'content-type': 'text/html' });
    // the pretend client page reports back what it can see: whether it was handed the shell, and the start of the token it was given
    // and it opens a WebSocket to the computer, as the real client page does for its session: over the same pinned connection or not at all
    // with a stylesheet of its own, as the real page has: a page that comes up unstyled lost a file on the way (KI-4959)
    res.end("<!doctype html><meta name=viewport content='width=1600, initial-scale=0.25, minimum-scale=0.1, maximum-scale=10, user-scalable=yes'><title>pretend computer</title><div style='width:1600px;height:3000px;background:#246'>wide remote</div><link rel=stylesheet href=/connect/page.css><p id=p>pretend computer</p><script>window.addEventListener('load', function () { fetch('/styled?ok=' + (getComputedStyle(document.body).backgroundColor === 'rgb(1, 2, 3)')); });var known = localStorage.getItem('device') || 'new';localStorage.setItem('device', 'kept');fetch('/ran?shell=' + (typeof window.IyakkiShell) + '&known=' + known + '&port=' + location.port + '&token=' + location.hash.slice(1, 9) + '&app=' + /IYAKKI-App\\/[0-9.]+ \\([^)]+\\)/.test(navigator.userAgent));var w = new WebSocket((location.protocol === 'https:' ? 'wss://' : 'ws://') + location.host + '/ws');w.onopen = function () { w.send('hello'); };w.onmessage = function (m) { fetch('/ws-ok?echo=' + m.data); };w.onerror = function () { fetch('/ws-failed'); };</script>");
  } else {
    res.writeHead(200, { 'content-type': 'text/plain' });
    res.end('ok');
  }
});
// a WebSocket that answers one short text message with the same text (RFC 6455, just enough for the check)
server.on('upgrade', (req, socket) => {
  seen.push('/ws-upgrade');
  const accept = createHash('sha1').update(req.headers['sec-websocket-key'] + '258EAFA5-E914-47DA-95CA-C5AB0DC85B11').digest('base64');
  socket.write('HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: ' + accept + '\r\n\r\n');
  socket.on('data', (d) => {
    if ((d[0] & 0x0f) !== 1 || d.length < 6) return;
    const n = d[1] & 0x7f, mask = d.subarray(2, 6), text = Buffer.from(d.subarray(6, 6 + n).map((b, i) => b ^ mask[i % 4]));
    socket.write(Buffer.concat([Buffer.from([0x81, text.length]), text]));
  });
  socket.on('error', () => {});
});
server.on('secureConnection', () => {
  handshakes++;
  if (switchAfterFirstHandshake && handshakes === 1) server.setSecureContext({ key: certB.key, cert: certB.cert });
});
await new Promise((r) => server.listen(0, '0.0.0.0', r));
const PORT = server.address().port;
const ADDR = `${HOST_IP}:${PORT}`;
const TOKEN = '0123456789abcdef'.repeat(4);

// ------------------------------------------------------------------------------------------------ the app and its debugging socket
let ws;
let nextId = 0;
const waiting = new Map();
async function attach() {
  let sock = '';
  for (let i = 0; i < 40 && !sock; i++) {
    await sleep(500);
    const pid = adb('shell', 'pidof', PKG).trim().split(/\s+/)[0];
    if (!pid) continue;
    const m = adb('shell', 'cat', '/proc/net/unix').match(new RegExp(`@(webview_devtools_remote_${pid})`));
    if (m) sock = m[1];
  }
  if (!sock) throw new Error("the web view's debugging socket did not appear (not an emulator image and not a debuggable build?)");
  adb('forward', 'tcp:9339', 'localabstract:' + sock);
  let page;
  for (let i = 0; i < 40 && !page; i++) {
    await sleep(500);
    try {
      const list = await (await fetch('http://127.0.0.1:9339/json')).json();
      page = list.find((p) => p.url.startsWith('https://app.iyakki.invalid/'));
    } catch (e) {}
  }
  if (!page) throw new Error("the app's page was not found on the debugging socket");
  ws = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((ok, no) => {
    ws.onopen = ok;
    ws.onerror = no;
  });
  ws.onmessage = (m) => {
    const d = JSON.parse(m.data);
    if (d.id && waiting.has(d.id)) {
      waiting.get(d.id)(d);
      waiting.delete(d.id);
    }
  };
}
function evaluate(expression) {
  return new Promise((resolve, reject) => {
    const id = ++nextId;
    waiting.set(id, (d) => {
      if (d.error || d.result.exceptionDetails) reject(new Error(JSON.stringify(d.error || d.result.exceptionDetails.exception || d.result.exceptionDetails)));
      else resolve(d.result.result.value);
    });
    ws.send(JSON.stringify({ id, method: 'Runtime.evaluate', params: { expression, awaitPromise: true, returnByValue: true } }));
    setTimeout(() => reject(new Error('no answer to: ' + expression.slice(0, 80))), 20000);
  });
}
// A real finger through the web view's input path: down, held, up (the page sees the pointer events a phone's touch makes).
function cdp(method, params) {
  return new Promise((resolve, reject) => {
    const id = ++nextId;
    waiting.set(id, (d) => (d.error ? reject(new Error(JSON.stringify(d.error))) : resolve(d.result)));
    ws.send(JSON.stringify({ id, method, params }));
    setTimeout(() => reject(new Error('no answer to ' + method)), 20000);
  });
}
async function finger(x, y, ms, whileDown) {
  await cdp('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [{ x, y, id: 1 }] });
  await sleep(ms);
  // what is on the screen while the finger is still down (F-MOB-90: the sheet opens at the hold, not at the lift)
  const during = whileDown ? await whileDown() : undefined;
  await cdp('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
  return during;
}
// A finger through ANDROID's own input path (adb shell input): the browser's gesture detector sees it, as it sees a real thumb (its own long-press
// event and pointer handling), which the web view's debugging touch above does not go through. Page coordinates are mapped to screen pixels once,
// by one tap at a known place (swallowed before it reaches the page).
let screenMap = null;
async function calibrate() {
  await evaluate("window.__cal = null; window.__swallow = (e) => { e.stopImmediatePropagation(); if (e.type === 'pointerdown') window.__cal = [e.clientX, e.clientY]; }; for (const t of ['pointerdown', 'pointerup', 'click', 'touchstart', 'touchend']) window.addEventListener(t, window.__swallow, true); true");
  adb('shell', 'input', 'tap', '300', '700');
  await sleep(400);
  const got = await evaluate("window.__cal");
  await evaluate("for (const t of ['pointerdown', 'pointerup', 'click', 'touchstart', 'touchend']) window.removeEventListener(t, window.__swallow, true); true");
  const dpr = await evaluate('window.devicePixelRatio');
  if (!got) throw new Error('the calibration tap did not reach the page');
  screenMap = { dpr, dx: 300 / dpr - got[0], dy: 700 / dpr - got[1] };
}
async function realFinger(x, y, ms, whileDown) {
  if (!screenMap) await calibrate();
  const px = Math.round((x + screenMap.dx) * screenMap.dpr), py = Math.round((y + screenMap.dy) * screenMap.dpr);
  const child = spawn(ADB, [...(SERIAL ? ['-s', SERIAL] : []), 'shell', 'input', 'swipe', String(px), String(py), String(px), String(py), String(ms)], { stdio: 'ignore' });
  const done = new Promise((r) => child.on('exit', r));
  await sleep(Math.max(300, ms - 250)); // about when the finger has been down long enough, still down
  const during = whileDown ? await whileDown() : undefined;
  await done;
  return during;
}
const centreOf = (js) => evaluate(`(() => { const e = ${js}; if (!e) return null; const r = e.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; })()`);
const ariaOf = (name) => `[...document.querySelectorAll('#phome-aria [aria-label]')].find((e) => e.getAttribute('aria-label') === ${JSON.stringify(name)})`;
async function until(expression, ms = 12000) {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    if (await evaluate(expression)) return true;
    await sleep(300);
  }
  return false;
}
const text = (id) => evaluate(`document.getElementById(${JSON.stringify(id)}).textContent`);
const scan = (s) => evaluate(`window.IyakkiTest.scannedCode(new TextEncoder().encode(${JSON.stringify(s)}))`);
// the first screen: Home drawn by the SDK (F-MOB-42), or the list of buttons where Home could not be loaded
const HOME_ON = "document.getElementById('phome').hidden === false || document.getElementById('home').hidden === false";
const closeComputer = () => adb('shell', 'input', 'keyevent', 'KEYCODE_BACK');


const STATE = "(() => { const v = window.visualViewport; return { w: window.innerWidth, sw: window.screen.width, scale: v ? v.scale : 1, sc: document.documentElement.scrollWidth, meta: document.querySelector('meta[name=viewport]').content, tz: getComputedStyle(document.body).fontSize }; })()";
const sane = (s) => Math.abs(s.w - s.sw) <= 1.5 && Math.abs(s.scale - 1) < 0.001 && s.sc <= s.w + 1.5 && /user-scalable=no/.test(s.meta) && /maximum-scale=1/.test(s.meta);
async function remoteTarget() {
  for (let i = 0; i < 30; i++) {
    const list = await (await fetch('http://127.0.0.1:9339/json')).json();
    const t = list.find((p) => /^http:\/\/127\.0\.0\.1:\d+\//.test(p.url) && p.type === 'page');
    if (t) return t;
    await sleep(500);
  }
  return null;
}
async function onTarget(t, fn) {
  const sock = new WebSocket(t.webSocketDebuggerUrl);
  await new Promise((ok, no) => { sock.onopen = ok; sock.onerror = no; });
  let n = 0; const wait = new Map();
  sock.onmessage = (m) => { const d = JSON.parse(m.data); if (d.id && wait.has(d.id)) { wait.get(d.id)(d); wait.delete(d.id); } };
  const call = (method, params = {}) => new Promise((res) => { const id = ++n; wait.set(id, res); sock.send(JSON.stringify({ id, method, params })); setTimeout(() => res({ error: 'timeout' }), 15000); });
  try { return await fn(call); } finally { sock.close(); }
}
try {
  try { adb('install', '-r', APK); } catch (e) { adb('uninstall', PKG); adb('install', '-r', APK); }
  adb('shell', 'pm', 'clear', PKG);
  adb('shell', 'settings', 'put', 'system', 'accelerometer_rotation', '0');
  adb('shell', 'settings', 'put', 'system', 'user_rotation', '0');
  adb('shell', 'am', 'start', '-n', PKG + '/.MainActivity');
  await attach();
  check('the app page starts', await until("document.body.dataset.ready === '1'"));
  const before = await evaluate(STATE);
  check('before the Remote screen the page is at the screen width, scale 1, pinned meta', sane(before), JSON.stringify(before));

  // open the remote-like page (a wide layout that asks for zoom) through the app, as a scanned client link does
  await evaluate(`window.IyakkiTest.scannedCode(new TextEncoder().encode(${JSON.stringify(`https://${ADDR}/connect?pin=${certA.pin}#${TOKEN}`)}))`);
  await evaluate("document.getElementById('found-ok').click(); true");
  const end = Date.now() + 15000;
  while (Date.now() < end && !seen.some((u) => u.startsWith('/ran'))) await sleep(300);
  check('the remote-like page opened', seen.some((u) => u.startsWith('/ran')));
  const rt = await remoteTarget();
  check('the remote page is a second web view on the debugging socket', !!rt);
  if (rt) {
    // pinch it (the browser's own pinch), then the page's own zoom, then rotate the phone and back
    const r1 = await onTarget(rt, async (call) => {
      const a = await call('Input.synthesizePinchGesture', { x: 300, y: 500, scaleFactor: 3, relativeSpeed: 400, gestureSourceType: 'touch' });
      const b = await call('Runtime.evaluate', { expression: 'window.visualViewport.scale', returnByValue: true });
      return { pinch: a.error ? JSON.stringify(a.error) : 'ok', scale: b.result && b.result.result && b.result.result.value };
    });
    // info only: this web view may not apply a synthetic pinch; the bug itself did not reproduce on the emulator (the screen-size effect needs the phone)
    console.log('INFO  the remote page scale after the pinch: ' + JSON.stringify(r1));
    await onTarget(rt, async (call) => call('Emulation.setPageScaleFactor', { pageScaleFactor: 4 }));
  }
  adb('shell', 'settings', 'put', 'system', 'user_rotation', '1');
  await sleep(1500);
  adb('shell', 'settings', 'put', 'system', 'user_rotation', '0');
  await sleep(1500);
  adb('shell', 'input', 'keyevent', 'KEYCODE_BACK'); // closes the computer view
  check('closing the Remote screen returns to the app page', await until("document.getElementById('phome').hidden === false || document.getElementById('home').hidden === false"));
  await sleep(1200);
  const after = await evaluate(STATE);
  check('after closing: width = screen width, scale 1, no sideways overflow, pinned meta', sane(after), JSON.stringify(after));
  check('the width is what it was before', Math.abs(after.w - before.w) <= 1.5, `${before.w} -> ${after.w}`);

  // the page pins itself again if its viewport is bent from outside (the owner's picture: twice the screen, scaled down)
  await evaluate("document.querySelector('meta[name=viewport]').content = 'width=1000, initial-scale=0.4'; window.dispatchEvent(new Event('resize')); true");
  await sleep(1500);
  const healed = await evaluate(STATE);
  check('a bent viewport is pinned again by the page itself', sane(healed), JSON.stringify(healed));
  // two fingers on the app page do not zoom it (pinch through the browser's input path)
  const p = await cdp('Input.synthesizePinchGesture', { x: 200, y: 500, scaleFactor: 2.5, relativeSpeed: 400, gestureSourceType: 'touch' }).catch((e) => ({ err: String(e) }));
  await sleep(800);
  const pinched = await evaluate(STATE);
  check('a pinch on the app page does not zoom it', sane(pinched), JSON.stringify(pinched));
} catch (e) {
  check('the zoom test ran to the end', false, String(e && e.message));
} finally {
  try { adb('shell', 'settings', 'put', 'system', 'user_rotation', '0'); } catch (e) {}
  server.close();
  server.closeAllConnections && server.closeAllConnections();
  rmSync(work, { recursive: true, force: true });
  ws && ws.close();
  const failed = results.filter(([, ok]) => !ok).length;
  console.log(failed ? `${failed} FAILED` : `all ${results.length} passed`);
  process.exit(failed ? 1 : 0);
}
