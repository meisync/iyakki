// Test the QR wallet on an Android emulator (EXPERIMENTAL, F-MOB-156, D-MOB-QRWALLET-1): the QR page has two buttons and no text; Save is refused with
// no screen lock; two codes are saved after the PIN; the wallet is locked after a restart; a wrong PIN is refused; the right PIN lists them; delete works.
//   node dist/mobile/emutest-qrwallet.mjs --apk DEBUGGABLE.apk --serial emulator-5598 [--adb PATH] [--shots DIR]
// Emulator serials only: the script refuses a serial that is not `emulator-NNNN`. The PIN is a throw-away of the emulator's own.
import { execFileSync } from 'node:child_process';
import { writeFileSync, mkdirSync } from 'node:fs';

const args = process.argv.slice(2);
const opt = (n, d = '') => { const i = args.indexOf(n); return i >= 0 ? args[i + 1] : d; };
const APK = opt('--apk');
const ADB = opt('--adb', 'adb');
const SERIAL = opt('--serial', '');
const SHOTS = opt('--shots', '');
const PKG = 'org.iyakki.mobile';
if (!APK || !/^emulator-\d+$/.test(SERIAL)) { console.error('usage: node emutest-qrwallet.mjs --apk FILE --serial emulator-NNNN [--adb PATH] [--shots DIR]'); process.exit(2); }
const adb = (...a) => execFileSync(ADB, ['-s', SERIAL, ...a], { encoding: 'utf8', maxBuffer: 64 << 20 });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let failed = 0;
const check = (name, ok, detail = '') => { if (!ok) failed++; console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? '  (' + String(detail).slice(0, 220) + ')' : ''}`); };
const PIN = '1234', WRONG = '9999';

let ws; let nextId = 0; const waiting = new Map();
async function attach() {
  ws = null;
  for (let i = 0; i < 60 && !ws; i++) {
    await sleep(500);
    const pid = adb('shell', 'pidof', PKG).trim().split(/\s+/)[0];
    const m = pid && adb('shell', 'cat', '/proc/net/unix').match(new RegExp(`@(webview_devtools_remote_${pid})`));
    if (!m) continue;
    adb('forward', 'tcp:9348', 'localabstract:' + m[1]);
    try {
      const page = (await (await fetch('http://127.0.0.1:9348/json')).json()).find((p) => p.url.startsWith('https://app.iyakki.invalid/'));
      if (!page) continue;
      ws = new WebSocket(page.webSocketDebuggerUrl);
      await new Promise((ok, no) => { ws.onopen = ok; ws.onerror = no; });
    } catch (e) { ws = null; }
  }
  if (!ws) { console.log('FAIL  the web view did not appear'); process.exit(1); }
  ws.onmessage = (m) => { const d = JSON.parse(m.data); if (d.id && waiting.has(d.id)) { waiting.get(d.id)(d); waiting.delete(d.id); } };
  for (let i = 0; i < 60; i++) { try { if (await evaluate("!!document.body && document.body.dataset.ready === '1'")) break; } catch (e) { /* not loaded yet */ } await sleep(500); }
}
const evaluate = (expression) => new Promise((resolve, reject) => {
  const id = ++nextId;
  waiting.set(id, (d) => (d.error || d.result.exceptionDetails ? reject(new Error(JSON.stringify(d.error || d.result.exceptionDetails))) : resolve(d.result.result.value)));
  ws.send(JSON.stringify({ id, method: 'Runtime.evaluate', params: { expression, awaitPromise: true, returnByValue: true } }));
});
const shot = async (name) => { if (SHOTS) { await sleep(600); mkdirSync(SHOTS, { recursive: true }); writeFileSync(`${SHOTS}/${name}.png`, execFileSync(ADB, ['-s', SERIAL, 'exec-out', 'screencap', '-p'], { maxBuffer: 64 << 20 })); } };
const waitFor = async (js, ms = 10000) => { for (let t = 0; t < ms; t += 400) { try { if (await evaluate(js)) return true; } catch (e) { /* reloading */ } await sleep(400); } return false; };
const answer = async (pin) => { await sleep(2500);
  if (process.env.QRDEBUG) { try { adb('shell', 'uiautomator', 'dump', '/sdcard/u.xml'); console.log('UI', adb('shell', 'cat', '/sdcard/u.xml').match(/(text|content-desc|resource-id)="[^"]+"/g).join(' ').slice(0, 600)); } catch (e) { console.log('dump failed'); } } adb('shell', 'input', 'text', pin); await sleep(300); adb('shell', 'input', 'keyevent', '66'); await sleep(1500); };
const makeSave = (body, name) => evaluate(`IyakkiTest.show('make'), (document.getElementById('make-text').value = ${JSON.stringify(body)}), IyakkiTest.makeCode(), (document.getElementById('make-name').value = ${JSON.stringify(name)}), document.getElementById('make-save-go').click(), 1`);
const status = () => evaluate("document.getElementById('make-status').innerText");
const walletNames = () => evaluate("[...document.querySelectorAll('#wallet-list button')].map((b) => b.innerText.trim()).join('|')");

adb('install', '-r', '-g', APK);
adb('shell', 'locksettings', 'clear', '--old', PIN);
adb('shell', 'pm', 'clear', PKG);
adb('shell', 'am', 'start', '-n', `${PKG}/.MainActivity`);
await attach();

// 1. the QR page
await evaluate("IyakkiTest.show('qr'), 1");
const qr = await evaluate("[...document.querySelectorAll('#qr button')].map((b) => b.innerText).join('|') + '#' + document.querySelectorAll('#qr p').length");
check('the QR page has only Scan a code and Make a QR code, no Back and no paragraph', qr === 'Scan a code|Make a QR code#0', qr);
await shot('01-qr-page');

// 2. no screen lock: refused, nothing stored
await makeSave('Wi-Fi password test', 'Wi-Fi home');
await sleep(800);
check('with no screen lock Save is refused in one short line', /screen lock/i.test(await status()), await status());
check('with no screen lock no wallet file exists', !/qrwallet/.test(adb('shell', 'run-as', PKG, 'ls', 'files')));
await evaluate("document.getElementById('qr-wallet').click(), 1");
await sleep(800);
const qrSay = await evaluate("document.getElementById('qr-status').textContent");
check('with no screen lock the wallet does not open and says why', /screen lock/i.test(qrSay) && (await evaluate('IyakkiTest.current()')) === 'qr', qrSay);
await shot('02-no-lock');

// 3. a PIN is set; two codes saved, each after the phone's own unlock
adb('shell', 'locksettings', 'set-pin', PIN);
await makeSave('Wi-Fi: network Home password secret-one', 'Wi-Fi home');
await shot('03-prompt');
await answer(PIN);
check('the first code is saved after the PIN', await waitFor("/Saved as Wi-Fi home/.test(document.getElementById('make-status').innerText)"), await status());
await makeSave('Ticket 4711 row 5 seat 12', '');
await sleep(1500);
if (!/Saved as Ticket/.test(await status())) await answer(PIN);
check('the second code is saved, named from its first words', await waitFor("/Saved as Ticket 4711 row 5/.test(document.getElementById('make-status').innerText)"), await status());
check('the wallet file exists', /qrwallet\.bin/.test(adb('shell', 'run-as', PKG, 'ls', 'files')));
let raw = '';
try { raw = adb('shell', 'run-as', PKG, 'cat', 'files/qrwallet.bin'); } catch (e) { raw = 'MISSING'; }
check('the file holds no readable text of the codes', raw !== 'MISSING' && !/Ticket|secret-one|Wi-Fi/.test(raw));

// 4. restart: locked; a wrong PIN is refused; the right PIN lists them
adb('shell', 'am', 'force-stop', PKG);
adb('shell', 'am', 'start', '-n', `${PKG}/.MainActivity`);
await attach();
check('after a restart the wallet is locked (no list in memory)', (await evaluate('IyakkiTest.wallet.items()')) === null);
await evaluate("IyakkiTest.show('qr'), document.getElementById('qr-wallet').click(), 1");
await answer(WRONG);
await sleep(1500);
if (process.env.QRDEBUG) console.log('FOCUS after wrong', adb('shell', 'dumpsys', 'window', 'windows').split('\n').filter((l) => /mCurrentFocus/.test(l)).join(' '));
check('a wrong PIN does not open the wallet', (await evaluate('IyakkiTest.wallet.items()')) === null && (await evaluate('IyakkiTest.current()')) !== 'wallet');
await shot('04-wrong-pin');
// the prompt may still be up after a wrong PIN: cancel it with Back, then ask again
adb('shell', 'input', 'keyevent', '4');
await sleep(1500);
await evaluate("IyakkiTest.show('qr'), document.getElementById('qr-wallet').click(), 1");
await answer(PIN);
if (process.env.QRDEBUG) console.log('AFTER', await evaluate('IyakkiTest.current()'), await status(), await evaluate('JSON.stringify(IyakkiTest.wallet.items())'));
check('the right PIN opens the wallet and lists both codes, newest first', await waitFor("document.getElementById('wallet-list').children.length === 2") && /^Ticket 4711 row 5.*\|.*Wi-Fi home$/.test(await walletNames()), await walletNames());
check('each saved code has a thumbnail only after the unlock', (await evaluate("document.querySelectorAll('#wallet-list canvas.wthumb').length")) === 2);
await shot('05-wallet-list');

// 5. show, copy, rename, delete
await evaluate("document.querySelector('#wallet-list button').click(), 1");
check('a tap shows the code big', (await evaluate('IyakkiTest.current()')) === 'walletshow' && (await evaluate("document.getElementById('ws-canvas').width")) > 100);
await shot('06-code-big');
await evaluate("document.getElementById('ws-rename').click(), (document.getElementById('ws-name').value = 'Show ticket'), document.getElementById('ws-rename').click(), 1");
check('rename works', await waitFor("document.getElementById('ws-title').innerText === 'Show ticket'"), await evaluate("document.getElementById('ws-title').innerText"));
// expiry: set 3 days from the card view, the label shows, clear it again (not run yet: needs the emulator)
await evaluate("document.getElementById('ws-expiry').click(), (document.getElementById('ws-exp-n').value = '3'), (document.getElementById('ws-exp-unit').value = 'days'), document.getElementById('ws-expiry').click(), 1");
check('expiry set shows Expires in 3 days', await waitFor("document.getElementById('ws-status').innerText === 'Expires in 3 days'"), await evaluate("document.getElementById('ws-status').innerText"));
await evaluate("document.getElementById('ws-expiry').click(), (document.getElementById('ws-exp-n').value = ''), document.getElementById('ws-expiry').click(), 1");
check('expiry cleared', await waitFor("document.getElementById('ws-status').innerText === 'Never expires.'"), await evaluate("document.getElementById('ws-status').innerText"));
await evaluate("document.getElementById('ws-delete').click(), 1");
check('delete asks first', (await evaluate("document.getElementById('ws-delete').innerText")) === 'Delete this code?' && (await evaluate('IyakkiTest.wallet.items().length')) === 2);
await evaluate("document.getElementById('ws-delete').click(), 1");
await sleep(800);
if ((await evaluate('IyakkiTest.wallet.items().length')) === 2) { await answer(PIN); }
check('delete removes it', await waitFor('IyakkiTest.wallet.items().length === 1') && /Wi-Fi home/.test(await walletNames()), await walletNames());

// 6. the app going to the background locks the wallet
adb('shell', 'input', 'keyevent', '3');
await sleep(1500);
adb('shell', 'am', 'start', '-n', `${PKG}/.MainActivity`);
await sleep(2000);
check('the wallet is locked after the app went to the background', (await evaluate('IyakkiTest.wallet.items()')) === null);

adb('shell', 'locksettings', 'clear', '--old', PIN);
console.log(failed ? `FAILED: ${failed}` : 'ALL PASS');
process.exit(failed ? 1 : 0);
