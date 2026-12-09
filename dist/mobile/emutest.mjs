// Test the Android app on an emulator or a phone with USB debugging (EXPERIMENTAL; docs/development/MOBILE-CLIENT-PLAN.md section 9).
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
if (!APK) {
  console.error('usage: node emutest.mjs --apk FILE [--adb PATH] [--serial NAME] [--host-ip ADDRESS]');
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
    res.end("<!doctype html><title>pretend computer</title><link rel=stylesheet href=/connect/page.css><p id=p>pretend computer</p><script>window.addEventListener('load', function () { fetch('/styled?ok=' + (getComputedStyle(document.body).backgroundColor === 'rgb(1, 2, 3)')); });var known = localStorage.getItem('device') || 'new';localStorage.setItem('device', 'kept');fetch('/ran?shell=' + (typeof window.IyakkiShell) + '&known=' + known + '&port=' + location.port + '&token=' + location.hash.slice(1, 9) + '&app=' + /IYAKKI-App\\/[0-9.]+ \\([^)]+\\)/.test(navigator.userAgent));var w = new WebSocket((location.protocol === 'https:' ? 'wss://' : 'ws://') + location.host + '/ws');w.onopen = function () { w.send('hello'); };w.onmessage = function (m) { fetch('/ws-ok?echo=' + m.data); };w.onerror = function () { fetch('/ws-failed'); };</script>");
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

try {
  try {
    adb('install', '-r', APK);
  } catch (e) {
    // a package signed with another debug key is installed (an earlier test build): remove it, then install
    adb('uninstall', PKG);
    adb('install', '-r', APK);
  }
  adb('shell', 'pm', 'clear', PKG);
  adb('shell', 'pm', 'grant', PKG, 'android.permission.CAMERA');
  adb('shell', 'pm', 'grant', PKG, 'android.permission.POST_NOTIFICATIONS');
  adb('shell', 'am', 'start', '-n', PKG + '/.MainActivity');
  await attach();

  // 1. the page and the Rust module start from the package
  check('the page and its Rust module start inside the package', await until("document.body.dataset.ready === '1'"));
  // owner 2026-12-08: while the page loads only the logo shows (no half-drawn My computers page), and the logo is gone once the app is ready
  check('while loading only the logo shows, then it goes', (await evaluate("(async () => { const css = await (await fetch('app.css')).text(); return css.includes('body:not([data-ready]) > :not(#splash)') && getComputedStyle(document.getElementById('splash')).display === 'none'; })()")) === true);
  check('with no computer the home screen leads with Connect to a computer', (await evaluate("document.getElementById('none').hidden")) === false && (await text('none')).includes('Connect to a computer') && (await text('go-scan')).includes('Scan'));
  // 1b. the first screen is Home drawn by the SDK launcher in the phone's module (F-MOB-42); the list of buttons stays one step away
  const sdkHome = await evaluate("(() => { const h = window.IyakkiTest.home(); return h ? window.IyakkiTest.current() + ' ' + h.size.join('x') + ' ' + h.firstPaintMs + ' ms' : 'not loaded'; })()");
  check('the first screen is Home drawn by the SDK, with the page header given way to its top bar', sdkHome.startsWith('phome ') && (await evaluate("document.body.classList.contains('sdk') && document.getElementById('phome-canvas').width > 0")), sdkHome);
  await evaluate("window.IyakkiTest.homeDo('local:qr'); true");
  check('a tile of Home opens its screen, and Back returns to Home', (await evaluate("window.IyakkiTest.current()")) === 'qr' && (await evaluate("window.IyakkiTest.goBack(); window.IyakkiTest.current()")) === 'phome');
  check('the top bar has no gear (D-MOB-MENU-1: Settings is gone, its controls are tiles and the computer\'s menu)', !(await evaluate("[...document.querySelectorAll('#phome-aria [aria-label]')].some((e) => e.getAttribute('aria-label') === 'Settings')")));
  await evaluate("window.IyakkiTest.list(); true");
  check('the page is a secure context (the camera needs one)', await evaluate('window.isSecureContext'));

  // 2. a QR code made on the phone reads back, from the pixels the web view drew
  await evaluate("window.IyakkiTest.show('make'); document.getElementById('make-text').value = 'https://iyakki.test/from-the-phone'; window.IyakkiTest.makeCode(); true");
  const back = await evaluate(`(() => { const c = document.getElementById('make-canvas'); const d = c.getContext('2d').getImageData(0, 0, c.width, c.height); return new TextDecoder().decode(window.IyakkiTest.core.qrScan(c.width, c.height, new Uint8Array(d.data.buffer))); })()`);
  check('a QR code drawn on the phone reads back from its pixels', back === 'https://iyakki.test/from-the-phone', back.slice(0, 40));
  await evaluate(`document.getElementById('make-text').value = 'long text '.repeat(70); window.IyakkiTest.makeCode(); true`);
  check('a long text is shown as several codes', (await text('make-status')).startsWith('Code 1 of 3'), await text('make-status'));

  // 2b. the QR screen leads to both actions, and the Clipboard screen lists what was read and hands an item to Make
  await evaluate("window.IyakkiTest.show('qr'); true");
  check('the QR screen offers Scan, Make and Wallet', (await text('qr-scan')) === 'Scan a code' && (await text('qr-make')) === 'Make a QR code' && (await text('qr-wallet')) === 'Wallet');
  await evaluate("IyakkiShell.clipboardSet('clip item one'); window.IyakkiTest.show('clip'); document.getElementById('clip-read').click(); true");
  check("the Clipboard screen lists the phone's item", await until("document.getElementById('clip-list').textContent.includes('clip item one')"));
  await evaluate("document.querySelector('#clip-list button.main').click(); true");
  check('an item goes to Make as a QR code', (await evaluate("document.getElementById('make').hidden === false && document.getElementById('make-text').value")) === 'clip item one');

  // 3. the phone's clipboard, through the shell
  check("the phone's clipboard round trips through the shell", await evaluate("IyakkiShell.clipboardSet('from the test'); IyakkiShell.clipboardGet() === 'from the test'"));
  check('the list of computers is kept by the shell', await evaluate("IyakkiShell.storeSet('mode', 'direct'); IyakkiShell.storeGet('mode') === 'direct' && (IyakkiShell.storeSet('mode', 'auto'), true)"));

  // 4. the app's own page has no network
  const leak = await evaluate(`fetch('https://${ADDR}/leak').then((r) => 'status ' + r.status, (e) => 'failed')`);
  await sleep(500);
  check("the app's own page cannot reach the network", !seen.includes('/leak'), leak);

  // 5. the camera opens for the app's page (the emulator's pretend camera: no code in view, the loop must simply run)
  await evaluate("document.getElementById('go-scan').click(); true");
  const cam = await until("document.getElementById('video').videoWidth > 0", 15000);
  check('the camera opens for the scanner', cam, await text('scan-status'));
  await sleep(1500);
  check('the scan loop runs on live frames without stopping', (await evaluate("document.getElementById('scan').hidden")) === false);
  // the preview started by itself (this open was made by the test, with no tap), and frames are being read: the grey line says how many
  check('the camera preview plays by itself, without a tap', (await evaluate("document.getElementById('video').paused")) === false && (await evaluate("document.getElementById('scan-start').hidden")) === true);
  const diag = await text('scan-diag');
  check('the diagnosis line counts the frames read and what the reader saw', /^frames [1-9]\d* · \d+x\d+.* finders \d+, groups \d+, formats \d+, uncorrectable \d+ · \d+ ms$/.test(diag), diag);
  await evaluate("window.IyakkiTest.list(); true");

  // 5b. a small code in a big picture is read at the picture's own size (the first builds shrank it away, KI-4953), also light on dark
  const small = await evaluate(`(() => {
    const text = 'https://iyakki-30ed15.local:8443/connect?pin=${'ab'.repeat(32)}&alt=192.168.168.105:8443,192.168.168.106:8443#${TOKEN}';
    const sym = window.IyakkiTest.core.qrMake(new TextEncoder().encode(text));
    const size = sym[0], px = 4, side = (size + 8) * px;
    const out = [];
    for (const invert of [false, true]) {
      const c = document.createElement('canvas'); c.width = 1920; c.height = 1080;
      const g = c.getContext('2d');
      g.fillStyle = '#555555'; g.fillRect(0, 0, 1920, 1080);
      g.fillStyle = invert ? '#101010' : '#f0f0f0'; g.fillRect(800, 400, side, side);
      g.fillStyle = invert ? '#f0f0f0' : '#101010';
      for (let y = 0; y < size; y++) for (let x = 0; x < size; x++) if (sym[1 + y * size + x]) g.fillRect(800 + (x + 4) * px, 400 + (y + 4) * px, px, px);
      out.push(new TextDecoder().decode(window.IyakkiTest.readCode(c, 1920, 1080, invert)) === text);
      out.push(new TextDecoder().decode(window.IyakkiTest.readCode(c, 1920, 1080, invert, 800 / 1920)) === text);
    }
    return out.join(',') + ' modules ' + size;
  })()`);
  // (a clean drawn picture survives the old shrink too; that a blurred, noisy one does not is what scan-bench.mjs measures)
  check('a code a quarter of the picture high is read at the picture\'s own size, dark on light and light on dark', /^true,(true|false),true,/.test(small), small);
  // 5c. the pasted link is a way in without the camera, and what is not a link is said plainly
  await evaluate("window.IyakkiTest.list(); document.getElementById('home-paste').value = 'hello there'; document.getElementById('home-use').click(); true");
  check('a pasted text that is not a link is refused in words', (await text('notice')).startsWith('This is not an IYAKKI link'), (await text('notice')).slice(0, 40));
  await evaluate(`document.getElementById('home-paste').value = ' https://${ADDR}/connect?pin=${certA.pin}#${TOKEN} '; document.getElementById('home-use').click(); true`);
  check('a pasted link asks before connecting, like a scanned one', (await text('found-title')) === 'Connect to this computer?', await text('found-title'));
  await evaluate("window.IyakkiTest.list(); document.getElementById('notice').textContent = ''; true");

  // 6. a scanned client link with the right certificate opens the computer, and the computer's page gets no shell
  await scan(`https://${ADDR}/connect?pin=${certA.pin}#${TOKEN}`);
  check('a scanned client link asks before connecting', (await text('found-title')) === 'Connect to this computer?', await text('found-title'));
  await evaluate("document.getElementById('found-ok').click(); true");
  const end = Date.now() + 15000;
  while (Date.now() < end && !seen.some((u) => u.startsWith('/ran'))) await sleep(300);
  const ran = seen.find((u) => u.startsWith('/ran')) || '';
  check('the computer opens at the pinned certificate', seen.some((u) => u.startsWith('/connect?pin=' + certA.pin)), seen.join(' '));
  check("the computer's page ran and was given the one-time token", ran.includes('token=' + TOKEN.slice(0, 8)), ran);
  check("the computer's page gets none of the shell's functions", ran.includes('shell=undefined'), ran);
  check('the computer is told it is the IYAKKI app and the phone model (the device is named after it, not after a browser)', ran.includes('app=true'), ran);
  const endWs = Date.now() + 8000;
  while (Date.now() < endWs && !seen.some((u) => u.startsWith('/ws-ok') || u.startsWith('/ws-failed'))) await sleep(300);
  check("the computer's page opens its WebSocket over the pinned connection (the session's channel)", seen.includes('/ws-ok?echo=hello'), seen.filter((u) => u.startsWith('/ws')).join(' ') || 'no WebSocket request');
  const endCss = Date.now() + 8000;
  while (Date.now() < endCss && !seen.some((u) => u.startsWith('/styled'))) await sleep(300);
  check("the computer's page comes up with its stylesheet on the very first connect", seen.includes('/styled?ok=true'), seen.filter((u) => u.startsWith('/styled') || u.includes('page.css')).join(' ') || 'the stylesheet was never asked for');
  // a computer is opened as the Mobile view unless the person chose the Remote screen for it (F-MOB-49): the computer's page is asked for it
  check('the computer is asked for the Mobile view, with the name the phone calls it', seen.some((u) => u.startsWith('/connect?pin=' + certA.pin + '&view=mobile')), seen.filter((u) => u.startsWith('/connect?')).join(' '));
  check('the computer is remembered on the phone', (await evaluate("IyakkiShell.storeGet('computers')")).includes(ADDR));
  closeComputer();
  check('Back closes the computer and returns to the list', (await until(HOME_ON)) && (await evaluate("window.IyakkiTest.list(); document.getElementById('computers').children.length === 1")));

  // 6b. what the computer's page kept (its device key) is still there after the app was killed and started again: the same port, so
  // the same storage; a page that came up as new would make the computer ask for a one-time code again ("No link", KI-4959)
  const firstPort = (ran.match(/port=(\d+)/) || [])[1];
  check("the computer's page was new to this phone the first time", ran.includes('known=new') && !!firstPort, ran);
  for (const round of ['after closing the view', 'after the app was killed and started again', 'after a second kill']) {
    if (round !== 'after closing the view') {
      ws.close();
      adb('forward', '--remove', 'tcp:9339');
      adb('shell', 'am', 'force-stop', PKG);
      adb('shell', 'am', 'start', '-n', PKG + '/.MainActivity');
      await attach();
      await until("document.body.dataset.ready === '1'");
    }
    seen.length = 0;
    server.closeAllConnections();
    await evaluate("window.IyakkiTest.list(); true");
    await evaluate("document.querySelector('#computers button.main').click(); true");
    const endK = Date.now() + 15000;
    while (Date.now() < endK && !seen.some((u) => u.startsWith('/ran'))) await sleep(300);
    const again = seen.find((u) => u.startsWith('/ran')) || '';
    check(`${round} the page still has what it kept, on the same port`, again.includes('known=kept') && again.includes('port=' + firstPort), again || 'the page did not open');
    closeComputer();
    await until(HOME_ON);
  await evaluate("window.IyakkiTest.list(); true");
  }
  // Forget takes the page's storage with it: the same computer added again is new to its page
  await evaluate("document.querySelector('#computers li button.menu').click(); true");
  await evaluate("[...document.querySelectorAll('#csheet-buttons button')].find((b) => b.textContent === 'Forget this computer').click(); true");
  await evaluate("[...document.querySelectorAll('#csheet-buttons button')].find((b) => b.textContent === 'Forget').click(); true");
  await sleep(800);
  seen.length = 0;
  server.closeAllConnections();
  await scan(`https://${ADDR}/connect?pin=${certA.pin}#${TOKEN}`);
  await evaluate("document.getElementById('found-ok').click(); true");
  const endF = Date.now() + 15000;
  while (Date.now() < endF && !seen.some((u) => u.startsWith('/ran'))) await sleep(300);
  check('after Forget the page starts as new (its kept device key is gone)', (seen.find((u) => u.startsWith('/ran')) || '').includes('known=new'), seen.find((u) => u.startsWith('/ran')) || 'the page did not open');
  closeComputer();
  await until(HOME_ON);
  await evaluate("window.IyakkiTest.list(); true");

  // 6c. a LONG PRESS on a saved computer (F-MOB-90), with a real finger: a sheet with Forget, which asks first; a tap is not made by the lift
  seen.length = 0;
  await evaluate("window.IyakkiTest.list(); true");
  const heldAt = await centreOf("document.querySelector('#computers li strong')");
  const listOpenDuring = await finger(heldAt[0], heldAt[1], 800, () => evaluate("document.getElementById('csheet').hidden === false"));
  check('a long press on a saved computer in the list opens its sheet while the finger is still down', listOpenDuring === true, await text('csheet-title'));
  check('the sheet offers Forget (red), how it opens and the details', await evaluate("[...document.querySelectorAll('#csheet-buttons .buttons button')].map((b) => b.textContent).join('|')") === 'Forget this computer|Close' && (await text('csheet-buttons')).includes('Open as') && (await text('csheet-buttons')).includes('Fingerprint'));
  await sleep(1200);
  check('lifting the finger after the hold opens nothing', !seen.some((u) => u.startsWith('/connect')), seen.join(' '));
  await evaluate("[...document.querySelectorAll('#csheet-buttons button')].find((b) => b.textContent === 'Forget this computer').click(); true");
  check('Forget asks first, in words', (await text('csheet-ask')).startsWith('Forget '));
  await evaluate("[...document.querySelectorAll('#csheet-buttons button')].find((b) => b.textContent === 'Cancel').click(); [...document.querySelectorAll('#csheet-buttons button')].find((b) => b.textContent === 'Close').click(); true");
  check('Cancel goes back to the menu, Close closes the sheet and the computer is still saved', (await evaluate("document.getElementById('csheet').hidden")) === true && (await evaluate("window.IyakkiTest.computers().length")) === 1);
  // the same on the SDK-drawn Home: the launcher draws the sheet in the module; Forget asks, the yes forgets and the page's storage goes with it
  await evaluate("window.IyakkiTest.show('home'); true");
  const nameOnHome = await evaluate("window.IyakkiTest.computers()[0].name || window.IyakkiTest.computers()[0].direct[0]");
  check('the saved computer is a tile of My computers on the SDK Home', await until(`!!(${ariaOf(nameOnHome)})`));
  const tile = await centreOf(ariaOf(nameOnHome));
  const sdkOpenDuring = await finger(tile[0], tile[1], 800, () => evaluate(`!!(${ariaOf('Forget this computer')})`));
  check('a long press on its tile opens the sheet drawn by the SDK while the finger is still down', sdkOpenDuring === true);
  check('and the sheet is still there after the lift, with Forget', await until(`!!(${ariaOf('Forget this computer')})`) && !!(await evaluate(ariaOf('Open as Remote screen') + ' ? true : false')));
  seen.length = 0;
  await sleep(1000);
  check('and nothing is opened by the lift', !seen.some((u) => u.startsWith('/connect')));
  // the same with a finger that goes through Android's own input path (the browser's own long-press handling is in play)
  const closeSheet = async () => { const c = await centreOf(ariaOf('Cancel')); await finger(c[0], c[1], 60); await until(`!(${ariaOf('Forget this computer')})`); };
  await closeSheet();
  const tile2 = await centreOf(ariaOf(nameOnHome));
  const realDuring = await realFinger(tile2[0], tile2[1], 1100, () => evaluate(`!!(${ariaOf('Forget this computer')})`));
  check("with Android's own touch, a long press on its tile opens the sheet while the finger is still down", realDuring === true);
  await sleep(500);
  check('and the lift after it makes no tap and no second sheet', await evaluate(`!!(${ariaOf('Forget this computer')})`) && !seen.some((u) => u.startsWith('/connect')));
  const ask = await centreOf(ariaOf('Forget this computer'));
  await finger(ask[0], ask[1], 60);
  check('Forget on the SDK sheet asks first (the computer is still saved)', (await until(`!!(${ariaOf('Forget')})`)) && (await evaluate("window.IyakkiTest.computers().length")) === 1);
  const yes = await centreOf(ariaOf('Forget'));
  await finger(yes[0], yes[1], 60);
  check('the yes forgets it: the list and the stored relay port are cleared', await until("window.IyakkiTest.computers().length === 0") && !(await evaluate("IyakkiShell.storeGet('computers')")).includes(ADDR));

  // 7. the same link with another fingerprint: nothing is opened, and it is said why
  seen.length = 0;
  await scan(`https://${ADDR}/connect?pin=${certB.pin}#${TOKEN}`);
  await evaluate("document.getElementById('found-ok').click(); true");
  const said = await until("document.getElementById('notice').textContent.includes('not this computer')");
  check('a wrong fingerprint opens nothing and says so', said && !seen.some((u) => u.startsWith('/connect')), (await text('notice')).slice(0, 60));

  // 8. the shell itself refuses a wrong certificate even when the page asks it directly
  seen.length = 0;
  await evaluate("document.getElementById('notice').textContent = ''; true");
  await evaluate(`IyakkiShell.open('x', '${ADDR}', '${certB.pin}', 'https://${ADDR}/connect#${TOKEN}'); true`);
  const stopped = await until("document.getElementById('notice').textContent.startsWith('Stopped: this is not the computer')");
  check('the shell refuses a wrong certificate when asked directly', stopped && !seen.some((u) => u.startsWith('/connect')), (await text('notice')).slice(0, 50));
  await evaluate(`IyakkiShell.open('x', '${ADDR}', '${certA.pin}', 'https://elsewhere.example.test/connect#${TOKEN}'); true`);
  check('the shell refuses an address that is not the computer', await until("document.getElementById('notice').textContent.startsWith('Stopped: the page tried to leave')"));

  // 9. the certificate changes between the look and the connection: the web view's own check stops it
  // connections the web view still holds from step 6 were made to the right certificate: close them, so it must connect anew
  server.closeAllConnections();
  await sleep(500);
  seen.length = 0;
  handshakes = 0;
  switchAfterFirstHandshake = true;
  await evaluate("document.getElementById('notice').textContent = ''; true");
  await evaluate(`IyakkiShell.open('x', '${ADDR}', '${certA.pin}', 'https://${ADDR}/connect#${TOKEN}'); true`);
  const caught = await until("document.getElementById('notice').textContent.startsWith('Stopped: this is not the computer')", 15000);
  check('a certificate that changes after the look is refused for the page itself (the relay accepts only the trusted one)', caught && !seen.some((u) => u.startsWith('/connect')), `handshakes ${handshakes}, requests ${seen.join(' ') || 'none'}`);

  // 10. a computer that does not answer: said plainly, nothing opened
  await evaluate("document.getElementById('notice').textContent = ''; true");
  await evaluate(`IyakkiShell.open('x', '${HOST_IP}:9', '', 'https://${HOST_IP}:9/connect'); true`);
  check('a computer that cannot be reached is said plainly, with a line of details', await until("/^The computer (did not answer|is there but refused)/.test(document.getElementById('notice').textContent) && document.getElementById('notice').textContent.includes('Details: ')", 20000), (await text('notice')).replace(/\n/g, ' | ').slice(0, 160));

  // 11. add a computer by address: without a fingerprint the person is shown the one that answered, and only their yes pins it
  seen.length = 0;
  server.closeAllConnections();
  switchAfterFirstHandshake = false;
  server.setSecureContext({ key: certA.key, cert: certA.cert });
  await evaluate(`IyakkiShell.storeSet('computers', '[]'); window.IyakkiTest.show('add'); document.getElementById('add-host').value = '${HOST_IP}'; document.getElementById('add-port').value = '${PORT}'; document.getElementById('add-name').value = 'Typed'; document.getElementById('add-save').click(); true`);
  const asked = await until("document.getElementById('found-title').textContent === 'Is this your computer?'", 15000);
  const shownPin = (await text('found-facts')).replace(/[^0-9A-F]/g, '').toLowerCase();
  check('add by address shows the fingerprint that answered and asks', asked && shownPin.endsWith(certA.pin), (await text('add-status')).slice(0, 60));
  check('nothing is saved before the person says yes', (await evaluate("IyakkiShell.storeGet('computers')")) === '[]');
  await evaluate("document.getElementById('found-ok').click(); true");
  // no one-time code was typed: the app says the phone needs one before it opens a page that could only say "No link"
  check('a computer added without a code says the phone needs the one-time code first', await until("document.getElementById('found-title').textContent === 'This phone needs the one-time code first'") && (await text('found-ok')) === 'Scan the code');
  await evaluate("document.getElementById('found-alt').click(); true");
  const end2 = Date.now() + 15000;
  while (Date.now() < end2 && !seen.some((u) => u.startsWith('/ran'))) await sleep(300);
  check('after the yes the computer is saved with that fingerprint and opens', (await evaluate("IyakkiShell.storeGet('computers')")).includes(certA.pin) && seen.some((u) => u.startsWith('/connect?pin=' + certA.pin)), seen.join(' '));
  closeComputer();
  await until(HOME_ON);
  await evaluate("window.IyakkiTest.list(); true");
  await evaluate("window.IyakkiTest.show('add'); document.getElementById('add-host').value = 'not an address'; document.getElementById('add-save').click(); true");
  check('a wrong address is refused with a sentence', (await text('add-status')).startsWith('This is not an address'), await text('add-status'));

  // 11b. a link with the computer's other addresses: the name cannot be looked up, the second address shows the pinned certificate and is used
  seen.length = 0;
  server.closeAllConnections();
  await evaluate("IyakkiShell.storeSet('computers', '[]'); window.IyakkiTest.list(); true");
  await scan(`https://iyakki-nowhere.invalid:${PORT}/connect?pin=${certA.pin}&alt=${ADDR}#${TOKEN}`);
  check('a link with other addresses lists them all', (await text('found-facts')).includes('iyakki-nowhere.invalid') && (await text('found-facts')).includes(ADDR));
  await evaluate("document.getElementById('found-ok').click(); true");
  const end3 = Date.now() + 20000;
  while (Date.now() < end3 && !seen.some((u) => u.startsWith('/ran'))) await sleep(300);
  check('the address that shows the pinned certificate is used when the name is not found', seen.some((u) => u.startsWith('/connect?pin=' + certA.pin)) && seen.some((u) => u.includes('token=' + TOKEN.slice(0, 8))), seen.join(' ') || 'no request');
  closeComputer();
  await until(HOME_ON);
  await evaluate("window.IyakkiTest.list(); true");

  // 11c. the computer's certificate changes later: connecting again opens nothing, shows both fingerprints, and only an explicit yes trusts the new one
  seen.length = 0;
  server.closeAllConnections();
  await evaluate(`IyakkiShell.storeSet('computers', JSON.stringify([{ id: 'addr:${ADDR}', name: 'Changed', signer: '', pin: '${certA.pin}', direct: ['${ADDR}'], vpn: [], linked: true }])); window.IyakkiTest.list(); true`);
  server.setSecureContext({ key: certB.key, cert: certB.cert });
  await sleep(300);
  await evaluate("document.querySelector('#computers button.main').click(); true");
  const changed = await until("document.getElementById('found-title').textContent === \"The computer's certificate changed\"", 15000);
  const both = (await text('found-facts')).replace(/[^0-9A-F]/g, '').toLowerCase();
  check('a changed certificate opens nothing and shows the old and the new fingerprint', changed && both.includes(certA.pin) && both.includes(certB.pin) && !seen.some((u) => u.startsWith('/connect')), (await text('found-title')));
  check('nothing is trusted before the yes', (await evaluate("IyakkiShell.storeGet('computers')")).includes(certA.pin));
  await evaluate("document.getElementById('found-alt').click(); true");
  const kept = await evaluate("IyakkiShell.storeGet('computers')");
  check('the explicit yes trusts the new certificate and asks for a new one-time code', kept.includes(certB.pin) && !kept.includes(certA.pin) && kept.includes('"linked":false') && (await text('notice')).includes('new one-time code'), (await text('notice')).slice(0, 60));
  server.setSecureContext({ key: certA.key, cert: certA.cert });
  server.closeAllConnections();
  await evaluate("IyakkiShell.storeSet('computers', '[]'); document.getElementById('notice').textContent = ''; window.IyakkiTest.list(); true");

  // 12. a VPN profile is kept on the phone and only its summary is shown
  const key = 'yAnz5TF+lXXJte14tji3zlMNq+hd2rYUIgJBgB3fBmk=';
  await evaluate(`window.IyakkiTest.show('vpn'); window.IyakkiTest.keepVpn(${JSON.stringify(`[Interface]\nPrivateKey = ${key}\nAddress = 10.77.0.9/32\n[Peer]\nPublicKey = xTIBA5rboUvnH4htodjb6e697QjLERt1NAB4mZqp8Dg=\nAllowedIPs = 10.77.0.0/24\nEndpoint = home.example.test:51820\n`)}); true`);
  const vpnShown = await evaluate("document.getElementById('vpn').textContent");
  check('a VPN profile is kept and summed up without its key', vpnShown.includes('Connects to: home.example.test:51820') && !vpnShown.includes('yAnz5') && (await evaluate("IyakkiShell.storeGet('vpn')")).includes(key));
  await evaluate("window.IyakkiTest.keepVpn('a shopping list'); true");
  check('what is not a profile is refused', (await text('vpn-status')).startsWith('This is neither'));
  await evaluate("document.getElementById('vpn-remove').click(); true");
  check('the profile can be removed', (await evaluate("IyakkiShell.storeGet('vpn')")) === '');

  // 13. the phone's own radio: the list comes with the app, a plain-http station is refused, the player service starts and stops
  await evaluate("window.IyakkiTest.show('radio'); true");
  const nStations = await evaluate("document.querySelectorAll('#radio-drawer button.lang').length");
  check("the instance's station list is in the app", nStations > 20, nStations + ' languages');
  await evaluate("document.getElementById('radio-name').value = 'Plain'; document.getElementById('radio-url').value = 'http://plain.example.test/live.mp3'; document.getElementById('radio-add').click(); true");
  check('a station without a secure address is refused', (await text('radio-status')).includes('secure address'));
  // a station nobody serves: the player must say it could not play, not hang (no outside station is contacted by this test)
  await evaluate(`IyakkiShell.radioPlay('Nowhere FM', 'https://${HOST_IP}:9/live.mp3'); true`);
  const started = await until("document.getElementById('radio-now').textContent.includes('Nowhere FM')", 10000);
  const ended = await until("document.getElementById('radio-now').textContent.startsWith('Could not play Nowhere FM')", 40000);
  check('the radio service starts and reports a station that cannot be played', started && ended, (await text('radio-now')).slice(0, 50));
  await evaluate("IyakkiShell.radioStop(); true");
  check('the radio is quiet afterwards', await until("IyakkiShell.radioNow().startsWith('stopped') || IyakkiShell.radioNow().startsWith('error')", 10000));

  // 13b. the paths the app reports, and the radio's way out as a setting that is kept
  const paths = await evaluate("IyakkiShell.paths()");
  check('the app reports the VPN, its own path, the computer\'s path and the radio\'s network (kinds only)', /^vpn=(on|off)\napp=(vpn|direct)\ncomputer=[a-z ,()]+\nradio=The radio [^\n]+\nradiokind=(wifi|cellular|other|vpn|default)\nradioused=/.test(paths) && !/\d+\.\d+\.\d+/.test(paths), paths.replace(/\n/g, ' | '));
  await evaluate("window.IyakkiTest.show('paths'); true");
  check('the paths screen says where each thing goes', (await text('paths-facts')).includes('The radio') && (await text('paths')).includes('Per-app VPN, Allowed apps or Split tunnel'));
  await evaluate("window.IyakkiTest.show('radio'); { const p = document.getElementById('radio-path'); p.value = 'vpn'; p.dispatchEvent(new Event('change')); } true");
  check('the radio can be told to follow the VPN, and the choice is kept', (await evaluate("IyakkiShell.storeGet('radiopath')")) === 'vpn' && (await evaluate("IyakkiShell.paths()")).includes('radiokind=default'));
  await evaluate("{ const p = document.getElementById('radio-path'); p.value = 'direct'; p.dispatchEvent(new Event('change')); } true");
  check('direct is the default again', (await evaluate("IyakkiShell.storeGet('radiopath')")) === 'direct' && /radiokind=(wifi|cellular|other)/.test(await evaluate("IyakkiShell.paths()")), (await evaluate("IyakkiShell.paths()")).split('\n')[3]);

  // 14. only when asked for: a real station, so the whole player path is run (the device needs the internet; nothing is heard on an emulator without sound)
  if (STATION) {
    await evaluate(`IyakkiShell.radioPlay('Real station', ${JSON.stringify(STATION)}); true`);
    const plays = await until("IyakkiShell.radioNow().startsWith('playing')", 60000);
    check('a real station plays in the phone\'s own player', plays, await evaluate("IyakkiShell.radioNow().split('\\n')[0]"));
    const svc = adb('shell', 'dumpsys', 'activity', 'services', PKG);
    check('it plays as a foreground service (it goes on with the screen off)', /isForeground=true/.test(svc));
    const used = adb('logcat', '-d', '-s', 'IyakkiShell:I').split('\n').filter((l) => l.includes('radio relay: upstream on')).pop() || '';
    check('the station was fetched by the app\'s relay over a network that is not a VPN', /upstream on (wifi|cellular|other) \(direct asked\)/.test(used) && (await evaluate("IyakkiShell.paths()")).match(/radioused=(wifi|cellular|other)/) !== null, used.replace(/^.*radio relay: /, ''));
    await evaluate("IyakkiShell.radioStop(); true");
    check('Stop makes it quiet', await until("IyakkiShell.radioNow().startsWith('stopped')", 10000));
  }
} catch (e) {
  check('the run finished', false, String(e.message || e).slice(0, 300));
} finally {
  try {
    ws && ws.close();
    adb('forward', '--remove', 'tcp:9339');
  } catch (e) {}
  server.close();
  server.closeAllConnections && server.closeAllConnections();
  rmSync(work, { recursive: true, force: true });
}
const failed = results.filter(([, ok]) => !ok).length;
console.log(`${results.length - failed} of ${results.length} passed`);
process.exit(failed ? 1 : 0);
