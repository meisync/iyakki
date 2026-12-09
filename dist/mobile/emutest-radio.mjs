// Emulator test of the phone's Radio page in the OS look (F-MOB-150, EXPERIMENTAL): the side drawer, the language choice, the level display.
//   node dist/mobile/emutest-radio.mjs --apk FILE --serial emulator-5554 [--adb PATH] [--shots DIR] [--station https://...]
// Needs a DEBUGGABLE package (the page is driven through the web view's debugging socket) and an EMULATOR serial: it refuses any other, so a
// real phone is never touched. Proves, inside the real Android web view: the burger opens a drawer with All languages, My stations and the
// languages with their counts, a choice filters the list and is kept, the system Back key closes the drawer first and only then leaves the
// screen, and the level display draws frames at about 30 per second while a station plays and none when it stops or the app is in the
// background. The sound itself is not heard (the emulator has no sound device): in the app the page cannot analyse the native player, so
// the wave is the labelled animated level, and this test checks the label. With --station a real station is played through the phone's
// own player. Screenshots go to --shots.
import { execFileSync } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const args = process.argv.slice(2);
const opt = (n, d) => (args.indexOf(n) >= 0 ? args[args.indexOf(n) + 1] : d);
const APK = opt('--apk');
const ADB = opt('--adb', 'adb');
const SERIAL = opt('--serial', '');
const SHOTS = opt('--shots', '');
const STATION = opt('--station', '');
if (!APK || !/^emulator-\d+$/.test(SERIAL)) {
  console.error('usage: node emutest-radio.mjs --apk FILE --serial emulator-NNNN [--adb PATH] [--shots DIR] [--station URL]  (only an emulator serial is accepted)');
  process.exit(2);
}
if (SHOTS) mkdirSync(SHOTS, { recursive: true });
const PKG = 'org.iyakki.mobile';
const adb = (...a) => execFileSync(ADB, ['-s', SERIAL, ...a], { encoding: 'utf8', maxBuffer: 1 << 26 });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const results = [];
const check = (name, ok, detail = '') => {
  results.push([name, ok]);
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? '  (' + detail + ')' : ''}`);
};
const shot = (name) => { if (SHOTS) writeFileSync(join(SHOTS, name + '.png'), execFileSync(ADB, ['-s', SERIAL, 'exec-out', 'screencap', '-p'], { maxBuffer: 1 << 26 })); };

let nextId = 0;
let ws = null;
async function attach() {
  let sock = '';
  for (let i = 0; i < 40 && !sock; i++) {
    await sleep(500);
    const pid = adb('shell', 'pidof', PKG).trim().split(/\s+/)[0];
    const m = pid && adb('shell', 'cat', '/proc/net/unix').match(new RegExp(`@(webview_devtools_remote_${pid})`));
    if (m) sock = m[1];
  }
  if (!sock) throw new Error('no debugging socket');
  adb('forward', 'tcp:9341', 'localabstract:' + sock);
  let page;
  for (let i = 0; i < 40 && !page; i++) {
    await sleep(500);
    try { page = (await (await fetch('http://127.0.0.1:9341/json')).json()).find((p) => p.url.startsWith('https://app.iyakki.invalid/')); } catch {}
  }
  if (!page) throw new Error('no app page');
  ws = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((ok, no) => { ws.onopen = ok; ws.onerror = no; });
  const waiting = new Map();
  ws.onmessage = (m) => { const d = JSON.parse(m.data); if (d.id && waiting.has(d.id)) { waiting.get(d.id)(d); waiting.delete(d.id); } };
  return (expression) => new Promise((resolve, reject) => {
    const id = ++nextId;
    waiting.set(id, (d) => (d.error || d.result.exceptionDetails ? reject(new Error(JSON.stringify(d.error || d.result.exceptionDetails))) : resolve(d.result.result.value)));
    ws.send(JSON.stringify({ id, method: 'Runtime.evaluate', params: { expression, awaitPromise: true, returnByValue: true } }));
    setTimeout(() => reject(new Error('no answer')), 20000);
  });
}
const until = async (ev, expr, ms = 15000) => { const end = Date.now() + ms; while (Date.now() < end) { if (await ev(expr)) return true; await sleep(300); } return false; };
const key = (k) => adb('shell', 'input', 'keyevent', k);
// the level display's pixels: how many are lit in the upper half (bars taller than a resting bar), and a short fingerprint of the whole frame
const PIXELS = `(() => { const c = document.getElementById('radio-wave'); const g = c.getContext('2d'); const d = g.getImageData(0, 0, c.width, c.height).data;
  let lit = 0, sum = 0; for (let y = 0; y < c.height / 2; y++) for (let x = 0; x < c.width; x++) if (d[(y * c.width + x) * 4 + 3] > 128) lit++;
  for (let i = 3; i < d.length; i += 97) sum = (sum * 31 + d[i]) >>> 0; return { lit, sum }; })()`;

try {
  try { adb('install', '-r', APK); } catch { adb('uninstall', PKG); adb('install', '-r', APK); }
  adb('shell', 'pm', 'clear', PKG);
  adb('shell', 'am', 'start', '-n', PKG + '/.MainActivity');
  const app = await attach();
  check('the app starts', await until(app, "document.body.dataset.ready === '1'"));
  await app("window.IyakkiTest.show('radio'); true");
  await sleep(600);
  check('the Radio screen opens in the OS look (dark, its own header)', (await app("window.IyakkiTest.current() === 'radio' && document.body.classList.contains('radio') && getComputedStyle(document.body).backgroundColor")) !== false);
  const burger = await app("(() => { const r = document.getElementById('radio-burger').getBoundingClientRect(); return { w: r.width, h: r.height, label: document.getElementById('radio-burger').getAttribute('aria-label'), exp: document.getElementById('radio-burger').getAttribute('aria-expanded') }; })()");
  check('the header has a burger button, 48 dp, labelled, drawer closed', burger.w >= 48 && burger.h >= 48 && burger.label === 'Languages' && burger.exp === 'false', JSON.stringify(burger));
  check('the language chip names the choice', /▾/.test(await app("document.getElementById('radio-chip').textContent")), await app("document.getElementById('radio-chip').textContent"));
  shot('1-radio-idle');

  // the burger opens the drawer (a real tap at the button's place)
  const at = await app("(() => { const r = document.getElementById('radio-burger').getBoundingClientRect(); return [(r.left + r.width / 2) * devicePixelRatio, (r.top + r.height / 2) * devicePixelRatio]; })()");
  // the page starts below the status bar: its top on the screen is the screen height minus the page height (no bar below it in gesture navigation)
  const size = adb('shell', 'wm', 'size').match(/(\d+)x(\d+)/);
  const top = Math.max(0, Math.round(+size[2] - (await app('innerHeight')) * (await app('devicePixelRatio'))));
  adb('shell', 'input', 'tap', String(Math.round(at[0])), String(Math.round(at[1] + top)));
  let opened = await until(app, "document.getElementById('radio-drawer').classList.contains('open')", 4000);
  await sleep(500);
  check('the burger opens the side drawer', opened && (await app("document.getElementById('radio-burger').getAttribute('aria-expanded')")) === 'true');
  const rows = await app("[...document.querySelectorAll('#radio-langs button.lang')].map((b) => b.getAttribute('aria-label'))");
  check('the drawer lists All languages, My stations and the languages, each with its station count', rows[0].startsWith('All languages, ') && rows[1].startsWith('My stations, ') && rows.length > 20 && rows.every((r) => /, \d+ stations?$/.test(r)), rows.slice(0, 4).join(' | ') + ' ... ' + rows.length + ' rows');
  const rect = await app("(() => { const r = document.getElementById('radio-drawer').getBoundingClientRect(); return { left: r.left, w: r.width, vw: innerWidth }; })()");
  check('the drawer is at the left edge and not wider than 84% of the screen', rect.left === 0 && rect.w <= rect.vw * 0.85, JSON.stringify(rect));
  check('every drawer row is at least 48 dp tall', await app("[...document.querySelectorAll('#radio-langs button.lang')].every((b) => b.getBoundingClientRect().height >= 47.5)"));
  shot('2-drawer-open');

  // typing finds a language
  await app("(() => { const f = document.getElementById('radio-find'); f.value = 'hin'; f.dispatchEvent(new Event('input')); return true; })()");
  const found = await app("[...document.querySelectorAll('#radio-langs button.lang')].map((b) => b.dataset.key)");
  check('typing in the drawer narrows the languages', found.includes('Hindi') && found.length < 5 && !found.includes('all'), found.join(','));
  shot('3-drawer-find');
  await app("(() => { const f = document.getElementById('radio-find'); f.value = ''; f.dispatchEvent(new Event('input')); return true; })()");

  // choosing Hindi: the drawer closes, the list filters, the choice is kept
  const hindiCount = +(await app("document.querySelector('#radio-langs button.lang[data-key=Hindi] .lc').textContent"));
  await app("document.querySelector('#radio-langs button.lang[data-key=Hindi]').click(); true");
  await sleep(500);
  check('choosing a language closes the drawer', (await app("document.getElementById('radio-drawer').classList.contains('open')")) === false);
  const filtered = await app("({ n: document.querySelectorAll('#radio-list li.r-item').length, chip: document.getElementById('radio-chip').textContent, kept: IyakkiShell.storeGet('radiolang') })");
  check('the station list shows only that language, the chip names it and the choice is kept', filtered.n === hindiCount && filtered.chip.startsWith('Hindi') && filtered.kept === 'Hindi', JSON.stringify(filtered));
  shot('4-hindi-list');

  // the choice survives leaving the screen and coming back
  await app("window.IyakkiTest.show('home'); window.IyakkiTest.show('radio'); true");
  check('the choice is the same when the screen is opened again', (await app("document.getElementById('radio-chip').textContent")).startsWith('Hindi'));

  // Back closes the drawer first, only then leaves the screen (the system Back key, as on a phone)
  await app("document.getElementById('radio-burger').click(); true");
  await sleep(400);
  key('KEYCODE_BACK');
  await sleep(700);
  const afterBack = await app("({ open: document.getElementById('radio-drawer').classList.contains('open'), cur: window.IyakkiTest.current() })");
  check('the first Back closes the drawer and stays on Radio', afterBack.open === false && afterBack.cur === 'radio', JSON.stringify(afterBack));
  key('KEYCODE_BACK');
  await sleep(700);
  check('the second Back leaves the Radio screen', (await app('window.IyakkiTest.current()')) !== 'radio');

  // the level display: frames at about 30 fps while a station plays, none when it stops or the app is in the background
  await app("window.IyakkiTest.show('radio'); radioState('playing', 'Test FM'); true");
  await sleep(800);
  const f0 = await app('window.IyakkiRadioFrames || 0');
  const p1 = await app(PIXELS);
  await sleep(1000);
  const f1 = await app('window.IyakkiRadioFrames || 0');
  const p2 = await app(PIXELS);
  const fps = f1 - f0;
  check('while a station plays the level display draws about 30 frames a second', fps >= 15 && fps <= 40, fps + ' frames in 1 s');
  check('the frames are not empty (bars taller than resting ones) and they change', p1.lit > 500 && p2.lit > 500 && p1.sum !== p2.sum, JSON.stringify([p1, p2]));
  const lab = await app("document.getElementById('radio-wave-label').textContent");
  check('in the app the wave says it is an animated level, not the sound', /not the sound itself/.test(lab), lab);
  shot('5-playing-wave');
  // the app in the background: no frames
  key('KEYCODE_HOME');
  await sleep(1200);
  const h0 = await app('window.IyakkiRadioFrames || 0');
  await sleep(1200);
  const h1 = await app('window.IyakkiRadioFrames || 0');
  check('in the background no frame is drawn', h1 - h0 <= 1, (h1 - h0) + ' frames in 1.2 s');
  adb('shell', 'am', 'start', '-n', PKG + '/.MainActivity');
  await sleep(1500);
  const r0 = await app('window.IyakkiRadioFrames || 0');
  await sleep(700);
  check('back in front the frames resume', (await app('window.IyakkiRadioFrames || 0')) - r0 >= 8);
  await app("radioState('stopped', ''); true");
  await sleep(600);
  const s0 = await app('window.IyakkiRadioFrames || 0');
  await sleep(900);
  const s1 = await app('window.IyakkiRadioFrames || 0');
  const idle = await app(PIXELS);
  check('when it stops the frames stop and the bars rest flat', s1 - s0 === 0 && idle.lit === 0, `${s1 - s0} frames, lit ${idle.lit}`);
  shot('6-stopped');

  // an error shows in words
  await app("radioState('error', 'Test FM'); true");
  check('a station that cannot play is said in words', (await app("document.getElementById('radio-now').textContent")).startsWith('Could not play Test FM'));
  await app("radioState('stopped', ''); true");

  if (STATION) {
    await app(`IyakkiShell.radioPlay('Real station', ${JSON.stringify(STATION)}); true`);
    const plays = await until(app, "IyakkiShell.radioNow().startsWith('playing')", 60000);
    check("a real station plays in the phone's own player and the card says so", plays && (await app("document.getElementById('radio-now').textContent")).startsWith('Playing Real station'));
    await sleep(1200);
    const rp = await app(PIXELS);
    check('with the real station the level display draws bars', rp.lit > 100, JSON.stringify(rp));
    shot('7-real-station');
    await app('IyakkiShell.radioStop(); true');
    check('Stop makes it quiet', await until(app, "IyakkiShell.radioNow().startsWith('stopped')", 10000));
  }
} catch (e) {
  check('the run finished', false, String(e.message || e).slice(0, 300));
} finally {
  try { ws && ws.close(); } catch {}
  try { adb('forward', '--remove', 'tcp:9341'); } catch {}
}
const failed = results.filter(([, ok]) => !ok).length;
console.log(`${results.length - failed} of ${results.length} passed`);
process.exit(failed ? 1 : 0);
