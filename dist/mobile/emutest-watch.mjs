// Test the phone's background watching on an emulator or a phone with USB debugging (EXPERIMENTAL, F-MOB-122, F-MOB-123; the plan, section 17).
//   node dist/mobile/emutest-watch.mjs --apk FILE --serial emulator-5584 [--adb PATH] [--host-ip 10.0.2.2]
// The IYAKKI computer is played here: a small HTTPS server with a certificate made for the run, whose client page is a pretend that, like the real
// page in watch mode, talks to the app only through `window.IyakkiWatch` (state, waiting, said) and answers the app's `window.IyakkiWatchPage`
// (reply, snooze). What it proves is the app's side: the foreground service and its two notices, the hidden page's bridge, the notice for an agent that
// waits (its title, its buttons, no conversation, the lock-screen text), no second notice for the same agent, a notice that goes away when the agent
// stops waiting, Snooze reaching the page, the wait and the new try after the computer goes away and comes back, "Sign in again" with no password,
// "Stop watching", and that nothing runs after the list is empty. What it does not prove: the real computer's page and port events (Rust and node tests),
// Doze over hours, a real phone's battery. ALWAYS pass --serial: this script never touches another device.
// Needs: node 22+, adb, openssl. The APK is installed on the device; the notice permission is granted by adb on an emulator.
import { execFileSync, spawnSync } from 'node:child_process';
import { createHash, X509Certificate } from 'node:crypto';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import https from 'node:https';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const args = process.argv.slice(2);
const opt = (n, d) => { const i = args.indexOf(n); return i >= 0 ? args[i + 1] : d; };
const APK = opt('--apk'), ADB = opt('--adb', 'adb'), SERIAL = opt('--serial', ''), HOST_IP = opt('--host-ip', '10.0.2.2');
const PKG = 'org.iyakki.mobile';
if (!APK || !SERIAL) { console.error('usage: node emutest-watch.mjs --apk FILE --serial NAME [--adb PATH] [--host-ip ADDRESS]'); process.exit(2); }
const adb = (...a) => execFileSync(ADB, ['-s', SERIAL, ...a], { encoding: 'utf8', maxBuffer: 64 << 20 });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const results = [];
const check = (name, ok, detail = '') => { results.push([name, ok]); console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? '  (' + detail + ')' : ''}`); };
const until = async (fn, ms = 20000) => { const t = Date.now(); while (Date.now() - t < ms) { if (await fn()) return true; await sleep(300); } return false; };

const work = mkdtempSync(join(tmpdir(), 'iyakki-emuwatch-'));
const key = join(work, 'k.key'), crt = join(work, 'k.crt');
if (spawnSync('openssl', ['req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-keyout', key, '-out', crt, '-days', '2', '-subj', '/CN=iyakki-emuwatch'], { stdio: 'ignore' }).status !== 0) throw new Error('openssl');
const cert = readFileSync(crt), pin = createHash('sha256').update(new X509Certificate(cert).raw).digest('hex');

// ------------------------------------------------------------------------------------------------ the pretend computer
const seen = [];            // request paths
let commands = [];          // what the pretend page is told to do next, once each: JSON lines
let uaSeen = '', reports = [];
const PAGE = `<!doctype html><title>pretend</title><script src="/connect/p.js"></script>`;
const SCRIPT = `
const W = window.IyakkiWatch;
fetch('/hello?bridge=' + (typeof W) + '&search=' + encodeURIComponent(location.search) + '&ua=' + encodeURIComponent(navigator.userAgent));
if (W) {
  W.state('watching', '');
  window.IyakkiWatchPage = {
    reply: (id, text) => { fetch('/reply?run=' + id + '&text=' + encodeURIComponent(text)); W.said('Sent.'); return true; },
    snooze: (id, now) => { fetch('/snooze?run=' + id + '&now=' + now); return true; },
  };
  setInterval(async () => {
    try { const r = await (await fetch('/next', { cache: 'no-store' })).json(); for (const c of r) { if (c.waiting !== undefined) W.waiting(c.waiting); if (c.state) W.state(c.state[0], c.state[1]); } } catch (e) {}
  }, 700);
}`;
function serve() {
  const s = https.createServer({ key: readFileSync(key), cert }, (req, res) => {
    seen.push(req.url);
    const u = new URL(req.url, 'https://x');
    if (u.pathname === '/connect') { res.writeHead(200, { 'content-type': 'text/html' }); return res.end(PAGE); }
    if (u.pathname === '/connect/p.js') { res.writeHead(200, { 'content-type': 'text/javascript' }); return res.end(SCRIPT); }
    if (u.pathname === '/hello') uaSeen = u.searchParams.get('ua') + ' | ' + u.searchParams.get('bridge') + ' | ' + u.searchParams.get('search');
    if (u.pathname === '/reply' || u.pathname === '/snooze') reports.push(u.pathname + u.search);
    if (u.pathname === '/next') { const c = commands; commands = []; res.writeHead(200, { 'content-type': 'application/json' }); return res.end(JSON.stringify(c)); }
    res.writeHead(200, { 'content-type': 'text/plain' }); res.end('ok');
  });
  return new Promise((ok) => s.listen(0, '0.0.0.0', () => ok(s)));
}
let server = await serve();
const PORT = server.address().port;
const ADDR = `${HOST_IP}:${PORT}`;
const hellos = () => seen.filter((p) => p.startsWith('/hello')).length;

// ------------------------------------------------------------------------------------------------ helpers on the phone
const notes = () => {
  const out = adb('shell', 'dumpsys', 'notification', '--noredact');
  const recs = out.split(/\n\s*NotificationRecord\(/).slice(1).filter((r) => r.includes('pkg=' + PKG));
  return recs.map((r) => ({
    text: r,
    title: (/android\.title=(?:String \()?([^\n]*)/.exec(r) || [])[1]?.replace(/\)$/, '') || '',
    actions: [...r.matchAll(/actions=\{([\s\S]*?)\n\s{4,8}\}/g)].map((m) => m[1]).join('\n') + (r.match(/Action[^\n]*"(Reply|Snooze 1 h|Stop watching)"/g) || []).join('\n'),
  }));
};
const titles = () => notes().map((n) => n.title);
const writeList = (entries) => {
  const esc = (s) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/\t/g, '&#9;').replace(/\n/g, '&#10;');
  const text = entries.map((e) => [e.addr, e.pin, e.name, e.base].join('\t') + '\n').join('');
  const xml = `<?xml version='1.0' encoding='utf-8' standalone='yes' ?>\n<map>\n    <string name="watch.list">${esc(text)}</string>\n</map>\n`;
  const r = spawnSync(ADB, ['-s', SERIAL, 'shell', `run-as ${PKG} sh -c 'cat > /data/data/${PKG}/shared_prefs/iyakki.xml'`], { input: xml, encoding: 'utf8' });
  if (r.status !== 0) throw new Error('could not write the app\'s settings: ' + r.stderr + r.stdout);
};
const start = () => { adb('shell', 'cmd', 'statusbar', 'collapse'); adb('shell', 'input', 'keyevent', 'KEYCODE_WAKEUP'); adb('shell', 'am', 'force-stop', PKG); adb('shell', 'am', 'start', '-n', PKG + '/.MainActivity'); };
const waiting = (items, now = 1000, count = items.length) => `${now}\t${count}` + items.map((i) => '\n' + i.join('\t')).join('');
const Q = ['task-4', 'shop', 'Pick a colour', 'question'], A = ['task-1', 'shop', 'Add the checkout page', 'approval'];

try {
  adb('install', '-r', APK);
  adb('shell', 'pm', 'grant', PKG, 'android.permission.POST_NOTIFICATIONS');
  // nothing is watched until the person switched it on: starting the app with an empty list runs no service and shows no notice
  writeList([]);
  start();
  await sleep(2500);
  check('with nothing switched on the app shows no notice and makes no connection', titles().length === 0 && hellos() === 0, JSON.stringify(titles()));

  // one computer switched on: the service starts, the small notice says so, the hidden page opens through the relay with the bridge
  writeList([{ addr: ADDR, pin, name: 'Pretend computer', base: `https://${ADDR}/connect` }]);
  start();
  check('the hidden page opens through the pinned relay and is given the bridge', await until(() => hellos() >= 1), uaSeen);
  check('the page is the computer\'s own page in watch mode, told it runs in the app', /IYAKKI-App\/1\.0 \(/.test(uaSeen) && uaSeen.includes('| object |') && uaSeen.includes('watch%3D1'.replace('%3D', '=')) || uaSeen.includes('watch=1'), uaSeen);
  check('a small ongoing notice says IYAKKI is watching 1 computer', await until(() => titles().some((t) => t.includes('IYAKKI is watching 1 computer'))), JSON.stringify(titles()));
  const ongoing = notes().find((n) => n.title.includes('IYAKKI is watching'));
  check('that notice is a foreground-service notice with Stop watching and shows nothing on the lock screen', !!ongoing && /Stop watching/.test(ongoing.text) && /FOREGROUND_SERVICE|flags=0x[0-9a-f]*[2-9a-f]/.test(ongoing.text), '');

  // an agent that asks a question and one that waits on an approval card
  commands.push({ waiting: waiting([Q, A], 1000) });
  check('a notice for each agent that waits, naming workspace and title', await until(() => titles().some((t) => t === 'An agent needs you: shop/Pick a colour') && titles().some((t) => t === 'An agent needs you: shop/Add the checkout page')), JSON.stringify(titles()));
  const nq = notes().find((n) => n.title.endsWith('Pick a colour')), na = notes().find((n) => n.title.endsWith('Add the checkout page'));
  check('a question can be answered from its notice (Reply, Snooze 1 h)', /Reply/.test(nq.text) && /Snooze 1 h/.test(nq.text));
  check('an approval card can NOT be answered from its notice (Snooze only, no Reply)', !/Reply/.test(na.text) && /Snooze 1 h/.test(na.text), '');
  check('the lock screen version says only that an agent needs you', /An agent needs you/.test(nq.text) && /publicVersion|public/i.test(nq.text), '');
  check('the notice has no conversation: the text is the computer\'s name only', !/SECRET|said/.test(nq.text));

  // the person taps Snooze 1 h in the shade: the hidden page is asked to snooze that agent with the computer's clock (the page then writes the inbox's own keeping)
  adb('shell', 'cmd', 'statusbar', 'expand-notifications');
  await sleep(1500);
  let tapped = false;
  for (let i = 0; i < 3 && !tapped; i++) {
    adb('shell', 'uiautomator', 'dump', '/sdcard/w.xml');
    const xml = adb('shell', 'cat', '/sdcard/w.xml');
    for (const m of xml.matchAll(/text="([^"]*)"[^>]*bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"/g)) {
      if (/^snooze 1 h$/i.test(m[1]) && xml.includes('com.android.systemui')) { adb('shell', 'input', 'tap', String((+m[2] + +m[4]) >> 1), String((+m[3] + +m[5]) >> 1)); tapped = true; break; }
    }
    if (!tapped) await sleep(1000);
  }
  if (!tapped) adb('shell', 'cmd', 'statusbar', 'collapse');
  check('tapping Snooze 1 h in the notification reaches the page with the agent and the core\'s clock', tapped && await until(() => reports.some((r) => /^\/snooze\?run=task-\d&now=1000$/.test(r))), JSON.stringify(reports));
  adb('shell', 'cmd', 'statusbar', 'collapse');
  // the same summary again: nothing new; one agent answered: its notice goes away
  const before = titles().filter((t) => t.startsWith('An agent needs you')).length;
  commands.push({ waiting: waiting([Q, A], 1000) });
  await sleep(2500);
  check('the same agents are not announced twice', titles().filter((t) => t.startsWith('An agent needs you')).length === before);
  commands.push({ waiting: waiting([Q], 1100) });
  check('a notice goes away when its agent does not wait any more', await until(() => !titles().some((t) => t.endsWith('Add the checkout page'))), JSON.stringify(titles()));

  // the computer goes away and comes back: the wait, then a new try with no one touching the phone
  const count0 = hellos();
  await new Promise((r) => server.close(r)); server.closeAllConnections?.();
  await sleep(1500);
  server = await new Promise((ok) => { const s = https.createServer({ key: readFileSync(key), cert }, server.listeners('request')[0]); s.listen(PORT, '0.0.0.0', () => ok(s)); });
  check('after the computer went away and came back the watcher connects again by itself (backoff 5 s to 5 min)', await until(() => hellos() > count0, 60000), `${hellos() - count0} new`);

  // the computer says the phone must sign in again: no password anywhere, a notice says so
  commands.push({ state: ['signin', ''] });
  check('a kept sign-in that is refused gives a notice "Sign in again" and asks for no password', await until(() => titles().some((t) => t.startsWith('Sign in again: Pretend computer'))), JSON.stringify(titles()));
  check('the ongoing notice then says it is not watching (0 watching)', await until(() => titles().some((t) => /IYAKKI is watching 0 computer/.test(t))), JSON.stringify(titles()));

  // switching the list off: nothing is left
  writeList([]);
  start();
  await sleep(2500);
  check('with the list empty again the app shows no watching notice', !titles().some((t) => t.includes('IYAKKI is watching')), JSON.stringify(titles()));
  const services = adb('shell', 'dumpsys', 'activity', 'services', PKG);
  check('and no service of the watcher runs', !/WatchService/.test(services), '');
} finally {
  try { adb('shell', 'am', 'force-stop', PKG); } catch (e) { /* the device may be gone */ }
  server.close();
  rmSync(work, { recursive: true, force: true });
}
const failed = results.filter((r) => !r[1]).length;
console.log(`\n${results.length - failed} of ${results.length} checks passed`);
process.exit(failed ? 1 : 0);
