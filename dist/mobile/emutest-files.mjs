// Emulator test of the phone's Files (F-MOB-70, D-MOBILE-50 and 52): the Android part only (EXPERIMENTAL).
//   node dist/mobile/emutest-files.mjs --apk FILE --serial emulator-5584 [--adb PATH]
// It plays the IYAKKI computer (a small HTTPS server with a certificate made for the run) and a pretend client page that holds a file field and
// the page's own save function (taken from crates/iyakki-remote/src/clientpage/page.js, so the real code is what runs). What it proves inside a
// real Android web view: the Files tile opens the computer's page at the files panel, the computer's page gets exactly the four functions of
// `IyakkiSave` and none of the shell's, a file field opens the system picker, and a download is written where the person chose in the system
// "save as" screen, byte for byte. What it does not prove: a real IYAKKI client page, the computer's cards, a real phone's picker.
import { execFileSync, spawnSync } from 'node:child_process';
import { createHash, X509Certificate } from 'node:crypto';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import https from 'node:https';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const args = process.argv.slice(2);
const opt = (n, d) => (args.indexOf(n) >= 0 ? args[args.indexOf(n) + 1] : d);
const APK = opt('--apk');
const ADB = opt('--adb', 'adb');
const SERIAL = opt('--serial', '');
if (!APK || !SERIAL) {
  console.error('usage: node emutest-files.mjs --apk FILE --serial emulator-5584 [--adb PATH]');
  process.exit(2);
}
const PKG = 'org.iyakki.mobile';
const adb = (...a) => execFileSync(ADB, ['-s', SERIAL, ...a], { encoding: 'utf8', maxBuffer: 1 << 26 });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const results = [];
const check = (name, ok, detail = '') => {
  results.push([name, ok]);
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? '  (' + detail + ')' : ''}`);
};

// the page's own save function, as shipped
const pageJs = readFileSync(new URL('../../crates/iyakki-remote/src/clientpage/page.js', import.meta.url), 'utf8');
const saveSrc = pageJs.slice(pageJs.indexOf('function saveFile('), pageJs.indexOf('// the display-list module'));
if (!saveSrc.includes('IyakkiSave')) throw new Error('page.js has no saveFile');

const work = mkdtempSync(join(tmpdir(), 'iyakki-emutest-files-'));
const key = join(work, 'a.key'), crt = join(work, 'a.crt');
if (spawnSync('openssl', ['req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-keyout', key, '-out', crt, '-days', '2', '-subj', '/CN=iyakki-emutest-files'], { stdio: 'ignore' }).status !== 0) throw new Error('openssl');
const pem = readFileSync(crt);
const PIN = createHash('sha256').update(new X509Certificate(pem).raw).digest('hex');
const seen = [];
const server = https.createServer({ key: readFileSync(key), cert: pem }, (req, res) => {
  seen.push(req.url);
  res.writeHead(200, { 'content-type': req.url.startsWith('/connect') ? 'text/html' : 'text/plain' });
  if (!req.url.startsWith('/connect')) return res.end('ok');
  res.end(`<!doctype html><title>pretend computer</title><input id=pick type=file multiple><script>
${saveSrc}
fetch('/report?save=' + typeof window.IyakkiSave + '&keys=' + (window.IyakkiSave ? ['begin','part','finish','cancel'].filter((k) => typeof window.IyakkiSave[k] === 'function').join('+') : '') + '&shell=' + typeof window.IyakkiShell);
window.runSave = function () { window.__result = 'running'; saveFile('files-test.bin', [new Uint8Array([104, 101, 108, 108, 111, 0, 255]), new Uint8Array([33, 33])]).then(function (r) { window.__result = String(r); }); return 'started'; };
</script>`);
});
await new Promise((r) => server.listen(0, '0.0.0.0', r));
const ADDR = `10.0.2.2:${server.address().port}`;
const TOKEN = '0123456789abcdef'.repeat(4);

// ---- the web view's debugging socket: the app's page and the computer's page are two targets of one socket
let nextId = 0;
const sockets = new Map();
async function attach(prefix) {
  let sock = '';
  for (let i = 0; i < 40 && !sock; i++) {
    await sleep(500);
    const pid = adb('shell', 'pidof', PKG).trim().split(/\s+/)[0];
    const m = pid && adb('shell', 'cat', '/proc/net/unix').match(new RegExp(`@(webview_devtools_remote_${pid})`));
    if (m) sock = m[1];
  }
  if (!sock) throw new Error('no debugging socket');
  adb('forward', 'tcp:9339', 'localabstract:' + sock);
  let page;
  for (let i = 0; i < 40 && !page; i++) {
    await sleep(500);
    try { page = (await (await fetch('http://127.0.0.1:9339/json')).json()).find((p) => p.url.startsWith(prefix)); } catch {}
  }
  if (!page) throw new Error('no page ' + prefix);
  const ws = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((ok, no) => { ws.onopen = ok; ws.onerror = no; });
  const waiting = new Map();
  ws.onmessage = (m) => { const d = JSON.parse(m.data); if (d.id && waiting.has(d.id)) { waiting.get(d.id)(d); waiting.delete(d.id); } };
  const evaluate = (expression, userGesture = false) => new Promise((resolve, reject) => {
    const id = ++nextId;
    waiting.set(id, (d) => (d.error || d.result.exceptionDetails ? reject(new Error(JSON.stringify(d.error || d.result.exceptionDetails))) : resolve(d.result.result.value)));
    ws.send(JSON.stringify({ id, method: 'Runtime.evaluate', params: { expression, awaitPromise: true, returnByValue: true, userGesture } }));
    setTimeout(() => reject(new Error('no answer')), 20000);
  });
  sockets.set(prefix, ws);
  return evaluate;
}
const until = async (ev, expr, ms = 15000) => { const end = Date.now() + ms; while (Date.now() < end) { if (await ev(expr)) return true; await sleep(300); } return false; };
const resumed = () => (adb('shell', 'dumpsys', 'activity', 'activities').match(/mResumedActivity.*|ResumedActivity.*/) || [''])[0];
const ui = () => { adb('shell', 'uiautomator', 'dump', '/sdcard/ui.xml'); return adb('shell', 'cat', '/sdcard/ui.xml'); };
function tapText(re) {
  const xml = ui();
  for (const m of xml.matchAll(/<node[^>]*?text="([^"]*)"[^>]*?bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"/g)) {
    if (re.test(m[1])) { adb('shell', 'input', 'tap', String((+m[2] + +m[4]) / 2 | 0), String((+m[3] + +m[5]) / 2 | 0)); return m[1]; }
  }
  return '';
}

try {
  try { adb('install', '-r', APK); } catch { adb('uninstall', PKG); adb('install', '-r', APK); }
  adb('shell', 'pm', 'clear', PKG);
  adb('shell', 'rm', '-f', '/sdcard/Download/files-test.bin');
  adb('shell', 'am', 'start', '-n', PKG + '/.MainActivity');
  const app = await attach('https://app.iyakki.invalid/');
  check('the app starts', await until(app, "document.body.dataset.ready === '1'"));
  check('the home screen has a Files button beside Clipboard', (await app("document.getElementById('go-files') && document.getElementById('go-files').textContent")) === 'Files');
  // the SDK-drawn Home has a Files tile on its page of the phone's own tiles; its key opens the same screen
  await app("window.IyakkiTest.homeDo('local:files'); true");
  check('the Files tile of Home opens the Files screen', (await app("window.IyakkiTest.current()")) === 'files');
  check('with no computer saved the Files screen says to add one', (await app("document.getElementById('files-computers').textContent")).includes('No computer is saved yet'));
  const text = await app("document.getElementById('files').textContent");
  check('the Files screen says it is off until the computer allows it and needs the file server', /file server is on/.test(text) && /off until then/.test(text) && /8 MB/.test(text));

  // connect once by a client link, then close
  await app(`window.IyakkiTest.scannedCode(new TextEncoder().encode('https://${ADDR}/connect?pin=${PIN}#${TOKEN}'))`);
  await app("document.getElementById('found-ok').click(); true");
  for (let i = 0; i < 50 && !seen.some((u) => u.startsWith('/report')); i++) await sleep(300);
  adb('shell', 'input', 'keyevent', 'KEYCODE_BACK');
  // back on the first screen: Home drawn by the SDK (F-MOB-42), or the list of buttons where Home could not be loaded
  await until(app, "document.getElementById('phome').hidden === false || document.getElementById('home').hidden === false");

  // the Files tile opens the computer's page at the files panel
  seen.length = 0;
  await app("window.IyakkiTest.show('files'); true");
  check('the Files screen lists the saved computer with an Open button', await until(app, "document.querySelector('#files-computers button.main') !== null"));
  await app("document.querySelector('#files-computers button.main').click(); true");
  for (let i = 0; i < 50 && !seen.some((u) => u.startsWith('/report')); i++) await sleep(300);
  check("the computer opens at the files panel (?panel=files) at the pinned certificate", seen.some((u) => u.startsWith(`/connect?pin=${PIN}&panel=files`)), seen.join(' '));
  const rep = seen.find((u) => u.startsWith('/report')) || '';
  check("the computer's page gets IyakkiSave with begin, part, finish and cancel and none of the shell", rep.includes('save=object') && rep.includes('keys=begin+part+finish+cancel') && rep.includes('shell=undefined'), rep);

  const page = await attach('http://127.0.0.1:');
  // a file field opens the phone's own picker
  await page("document.getElementById('pick').click(); true", true);
  await sleep(2500);
  const r1 = resumed();
  check("a file field in the computer's page opens the system file picker", /documentsui|DocumentsUI|FilesActivity|PickActivity|GrantPermissions|chooser/i.test(r1) && !/MainActivity/.test(r1), r1.slice(-90));
  adb('shell', 'input', 'keyevent', 'KEYCODE_BACK');
  await sleep(1200);
  check('leaving the picker returns to the computer view', /MainActivity/.test(resumed()));

  // a download is saved where the person chooses, byte for byte
  await page('window.runSave()', true);
  await sleep(3000);
  const r2 = resumed();
  check('begin shows the system save-as screen', !/MainActivity/.test(r2), r2.slice(-90));
  const hit = tapText(/^save$/i);
  check('the person taps Save', hit !== '', hit || ui().slice(0, 300));
  const ok = await until(page, "window.__result === 'true' || window.__result === 'false'", 20000);
  check("the page's save promise says yes", ok && (await page('window.__result')) === 'true', await page('window.__result'));
  const got = adb('shell', 'od', '-An', '-tu1', '/sdcard/Download/files-test.bin').trim().replace(/\s+/g, ' ');
  check('the file on the phone has the exact bytes (one with a zero byte and one over 127)', got === '104 101 108 108 111 0 255 33 33', got);
} catch (e) {
  check('the run finished', false, String(e.message || e).slice(0, 300));
} finally {
  for (const ws of sockets.values()) try { ws.close(); } catch {}
  try { adb('forward', '--remove', 'tcp:9339'); } catch {}
  server.close(); server.closeAllConnections && server.closeAllConnections();
  rmSync(work, { recursive: true, force: true });
}
const failed = results.filter(([, ok]) => !ok).length;
console.log(`${results.length - failed} of ${results.length} passed`);
process.exit(failed ? 1 : 0);
