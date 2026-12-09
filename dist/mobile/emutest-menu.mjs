// Test the computer's menu on an Android emulator (EXPERIMENTAL, F-MOB-154, D-MOB-MENU-1): no gear and no Settings page; a computer's compact face and its
// menu (Details, Open as, Connection, Watching, Forget); the first screen's tiles; the Connect choice on the VPN screen; the failure banner's next step.
//   node dist/mobile/emutest-menu.mjs --apk DEBUGGABLE.apk --serial emulator-5590 [--adb PATH] [--shots DIR]
// Emulator serials only: the script refuses a serial that is not `emulator-NNNN`.
import { execFileSync } from 'node:child_process';
import { writeFileSync, mkdirSync } from 'node:fs';

const args = process.argv.slice(2);
const opt = (n, d = '') => { const i = args.indexOf(n); return i >= 0 ? args[i + 1] : d; };
const APK = opt('--apk');
const ADB = opt('--adb', 'adb');
const SERIAL = opt('--serial', '');
const SHOTS = opt('--shots', '');
const PKG = 'org.iyakki.mobile';
if (!APK || !/^emulator-\d+$/.test(SERIAL)) { console.error('usage: node emutest-menu.mjs --apk FILE --serial emulator-NNNN [--adb PATH] [--shots DIR]'); process.exit(2); }
const adb = (...a) => execFileSync(ADB, ['-s', SERIAL, ...a], { encoding: 'utf8', maxBuffer: 64 << 20 });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let failed = 0;
let c1;
const check = (name, ok, detail = '') => { if (!ok) failed++; console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? '  (' + String(detail).slice(0, 220) + ')' : ''}`); };

adb('install', '-r', '-g', APK);
adb('shell', 'pm', 'clear', PKG);
adb('shell', 'am', 'start', '-n', `${PKG}/.MainActivity`);
let ws; let nextId = 0; const waiting = new Map();
for (let i = 0; i < 60 && !ws; i++) {
  await sleep(500);
  const pid = adb('shell', 'pidof', PKG).trim().split(/\s+/)[0];
  const m = pid && adb('shell', 'cat', '/proc/net/unix').match(new RegExp(`@(webview_devtools_remote_${pid})`));
  if (!m) continue;
  adb('forward', 'tcp:9347', 'localabstract:' + m[1]);
  try {
    const page = (await (await fetch('http://127.0.0.1:9347/json')).json()).find((p) => p.url.startsWith('https://app.iyakki.invalid/'));
    if (!page) continue;
    ws = new WebSocket(page.webSocketDebuggerUrl);
    await new Promise((ok, no) => { ws.onopen = ok; ws.onerror = no; });
  } catch (e) { ws = null; }
}
if (!ws) { console.log('FAIL  the web view did not appear'); process.exit(1); }
ws.onmessage = (m) => { const d = JSON.parse(m.data); if (d.id && waiting.has(d.id)) { waiting.get(d.id)(d); waiting.delete(d.id); } };
const evaluate = (expression) => new Promise((resolve, reject) => {
  const id = ++nextId;
  waiting.set(id, (d) => (d.error || d.result.exceptionDetails ? reject(new Error(JSON.stringify(d.error || d.result.exceptionDetails))) : resolve(d.result.result.value)));
  ws.send(JSON.stringify({ id, method: 'Runtime.evaluate', params: { expression, awaitPromise: true, returnByValue: true } }));
});
for (let i = 0; i < 60; i++) { try { if (await evaluate("!!document.body && document.body.dataset.ready === '1'")) break; } catch (e) { /* not loaded yet */ } await sleep(500); }
const shot = async (name) => { if (SHOTS) { await sleep(600); mkdirSync(SHOTS, { recursive: true }); writeFileSync(`${SHOTS}/${name}.png`, execFileSync(ADB, ['-s', SERIAL, 'exec-out', 'screencap', '-p'], { maxBuffer: 64 << 20 })); } };
const sheetText = () => evaluate("document.getElementById('csheet').hidden ? '' : document.getElementById('csheet-box').innerText.replace(/\\s+/g, ' ')");
const sheetOpen = () => evaluate("document.getElementById('csheet').hidden === false");
const pick = (label) => evaluate(`(() => { const b = [...document.querySelectorAll('#csheet-box button')].find((x) => x.innerText.replace(/\\s+/g, ' ').trim() === ${JSON.stringify(label)}); if (!b) return false; b.click(); return true; })()`);
const radios = (group) => evaluate(`[...document.querySelectorAll('#csheet-box [aria-label=${JSON.stringify(group)}] li')].map((li) => li.innerText.trim() + (li.classList.contains('picked') ? ' [picked]' : '')).join(' | ')`);
const computer = (id) => evaluate(`JSON.stringify(IyakkiTest.computers().find((c) => c.id === ${JSON.stringify(id)}) || null)`).then((t) => JSON.parse(t));
const menuOf = (name) => evaluate(`[...document.querySelectorAll('#computers li')].find((li) => li.innerText.startsWith(${JSON.stringify(name)})).querySelector('button.menu').click(), 1`);
const ariaNames = () => evaluate("[...document.querySelectorAll('#phome-aria [aria-label]')].map((e) => e.getAttribute('aria-label')).join('|')");

await evaluate("IyakkiShell.storeSet('computers', '[]'), IyakkiTest.show('home'), 1");
await sleep(800);
const first = await ariaNames();
check('with no computer every global control is a tile on the first screen, and there is no gear', ['Scan a code', 'By address', 'Find computers', 'VPN profile', 'Paste a link'].every((n) => first.includes(n)) && !/Settings/.test(first), first);
await shot('00-tiles');
const PROFILE = '[Interface]\nPrivateKey = ' + 'A'.repeat(43) + '=\nAddress = 10.99.0.2/32\n\n[Peer]\nPublicKey = ' + 'B'.repeat(43) + '=\nEndpoint = 10.0.2.2:51820\nAllowedIPs = 10.99.0.0/24\n';
await evaluate(`IyakkiShell.storeSet('vpnprofs', ''), IyakkiShell.storeSet('vpn', ${JSON.stringify(PROFILE)}), IyakkiShell.storeSet('computers', JSON.stringify([
  { id: 'c1', name: 'HP', direct: ['iyakki-7a40ba.local:8443', '192.168.1.20:8443', '10.0.0.5:8443', 'hp.lan:8443'], vpn: ['10.99.0.4:8443'], pin: '${'ab'.repeat(32)}' },
  { id: 'c2', name: 'Lab', linked: true, direct: ['10.255.255.1:8443'], vpn: [], pin: '${'cd'.repeat(32)}' }])), IyakkiTest.vpnProfiles.reset(), IyakkiTest.show('home'), 1`);
await sleep(800);

// 1. no gear on the first screen; the clock, speaker and home stay
const names = await ariaNames();
check('the top bar has no gear (Settings); Sound and Home stay', !/Settings/.test(names) && /Sound/.test(names) && /Home/.test(names), names);
await shot('01-home-no-gear');

// 2. the list's compact face
await evaluate('IyakkiTest.list(), 1');
const face = await evaluate("document.querySelector('#computers li').innerText.replace(/\\s+/g, ' ')");
check('the face: name, "Connects: Direct", Connect and the menu button, nothing else', /^HP Connects: (Direct|Automatic)/.test(face) && /Connect/.test(face) && /⋮/.test(face), face);
check('no address list, no Open as, no Watching on the face', !/iyakki-7a40ba|192\.168|Open as|Watching|Forget|Reached/.test(face), face);
check('the words are not run together (a separator before Reached)', !/Direct[A-Za-z]/.test(face), face);
await shot('02-list-face');

// 3. the menu
await menuOf('HP');
check('the menu button opens the computer\'s sheet', await sheetOpen());
const t0 = await sheetText();
check('the menu has Details, Open as, Connection and Forget', ['Details', 'Open as', 'Connection', 'Forget this computer'].every((w) => t0.includes(w)), t0);
check('Watching is there where the app has it', t0.includes('Watching') && t0.includes('Tell me when an agent needs me'), t0);
await shot('03-menu');
// Details holds the addresses
await evaluate("document.getElementById('csheet-details').open = true, 1");
const det = await sheetText();
check('Details lists every address, the VPN one marked, and the fingerprint', ['iyakki-7a40ba.local:8443', '192.168.1.20:8443', 'hp.lan:8443', '10.99.0.4:8443 (through the VPN)', 'abababab'].every((w) => det.includes(w)), det);
await shot('04-menu-details');
// F-MOB-154 sheet: fixed header with the name, fixed footer Save / Cancel, options edited as a draft
const rect = (sel) => evaluate(`(() => { const r = document.querySelector(${JSON.stringify(sel)}).getBoundingClientRect(); return JSON.stringify({ top: r.top, bottom: r.bottom, h: r.height }); })()`).then((t) => JSON.parse(t));
const head = () => evaluate("document.getElementById('csheet-title').textContent");
check('the header shows the host name when there is no custom name', (await head()) === 'HP', await head());
check('the footer has Save and Cancel', await evaluate("[...document.querySelectorAll('#csheet-foot button')].map((b) => b.innerText).join('|')") === 'Save|Cancel');
// header and footer stay while the body scrolls
await evaluate("document.getElementById('csheet-details').open = true, document.getElementById('csheet-body').style.maxHeight = '180px', 1");
const h0 = await rect('#csheet-head'); const f0 = await rect('#csheet-foot');
await evaluate("document.getElementById('csheet-body').scrollTop = 9999, 1");
const h1 = await rect('#csheet-head'); const f1 = await rect('#csheet-foot');
const sc = await evaluate("document.getElementById('csheet-body').scrollTop");
check('the body scrolls while the header and the footer stay where they are', sc > 0 && h0.top === h1.top && f0.top === f1.top && h1.h > 0 && f1.h > 0, JSON.stringify({ sc, h0, h1, f0, f1 }));
await shot('04b-header-footer-fixed');
await evaluate("document.getElementById('csheet-body').style.maxHeight = '', document.getElementById('csheet-body').scrollTop = 0, 1");
// Open as: a draft until Save
check('Open as: Mobile view is picked', (await radios('Open as')) === 'Mobile view [picked] | Remote screen', await radios('Open as'));
await pick('Remote screen');
check('Open as Remote screen is a draft: not kept before Save', (await computer('c1')).view !== 'screen' && (await radios('Open as')) === 'Mobile view | Remote screen [picked]', await radios('Open as'));
// Cancel discards
await pick('Cancel');
check('Cancel discards and closes', !(await sheetOpen()) && (await computer('c1')).view !== 'screen');
await menuOf('HP');
check('opened again, the draft is gone: Mobile view picked', (await radios('Open as')) === 'Mobile view [picked] | Remote screen');
// Close with a change asks, only then
await pick('Close');
check('Close with nothing changed closes at once', !(await sheetOpen()));
await menuOf('HP');
await pick('Remote screen');
await pick('Close');
check('Close with a change asks "Discard changes?"', (await sheetOpen()) && (await sheetText()).includes('Discard changes?'), await sheetText());
await pick('Keep editing');
check('Keep editing returns to the menu with the draft', (await radios('Open as')) === 'Mobile view | Remote screen [picked]');
// Name field
await evaluate("(() => { const i = document.getElementById('csheet-name'); i.value = '  Kitchen PC  '; i.dispatchEvent(new Event('input')); })(), 1");
check('the header follows the custom name while typing', (await head()) === 'Kitchen PC', await head());
const max = await evaluate("document.getElementById('csheet-name').maxLength");
check('the name field is limited to 40 characters', max === 40, max);
await pick('Save');
check('Save closes the sheet', !(await sheetOpen()));
c1 = await computer('c1');
check('Save applied all at once: view, trimmed custom name; the host name is untouched', c1.view === 'screen' && c1.custom === 'Kitchen PC' && c1.name === 'HP', JSON.stringify(c1));
const tile = await evaluate("document.querySelector('#computers li strong').innerText");
check('the custom name shows on the list', tile === 'Kitchen PC' || (await evaluate("document.getElementById('computers').innerText")).includes('Kitchen PC'), tile);
await shot('04c-renamed');
// restart: the name survives
adb('shell', 'am', 'force-stop', PKG);
adb('shell', 'am', 'start', '-n', `${PKG}/.MainActivity`);
for (let i = 0; i < 60; i++) { await sleep(500); try { ws.close(); } catch (e) { /* closed */ } break; }
let ws2 = null;
for (let i = 0; i < 60 && !ws2; i++) {
  await sleep(500);
  try {
    const pid = adb('shell', 'pidof', PKG).trim().split(/\s+/)[0];
    const m = pid && adb('shell', 'cat', '/proc/net/unix').match(new RegExp(`@(webview_devtools_remote_${pid})`));
    if (!m) continue;
    adb('forward', 'tcp:9347', 'localabstract:' + m[1]);
    const page = (await (await fetch('http://127.0.0.1:9347/json')).json()).find((p) => p.url.startsWith('https://app.iyakki.invalid/'));
    if (!page) continue;
    ws2 = new WebSocket(page.webSocketDebuggerUrl);
    await new Promise((ok, no) => { ws2.onopen = ok; ws2.onerror = no; });
  } catch (e) { ws2 = null; }
}
ws = ws2;
ws.onmessage = (m) => { const d = JSON.parse(m.data); if (d.id && waiting.has(d.id)) { waiting.get(d.id)(d); waiting.delete(d.id); } };
for (let i = 0; i < 60; i++) { try { if (await evaluate("!!document.body && document.body.dataset.ready === '1'")) break; } catch (e) { /* not loaded yet */ } await sleep(500); }
check('the custom name survives a restart', (await computer('c1')).custom === 'Kitchen PC');
await evaluate('IyakkiTest.list(), 1');
const reshown = await evaluate("document.getElementById('computers').innerText.replace(/\\s+/g, ' ')");
check('and shows on the list after the restart', reshown.includes('Kitchen PC'), reshown);
await menuOf('Kitchen PC');
check('the header shows the custom name; Details keeps the host name', (await head()) === 'Kitchen PC' && (await evaluate("document.getElementById('csheet-details').open = true, document.getElementById('csheet-box').innerText")).includes('Host name'));
// an empty name goes back to the host name
await evaluate("(() => { const i = document.getElementById('csheet-name'); i.value = '   '; i.dispatchEvent(new Event('input')); })(), 1");
await pick('Save');
c1 = await computer('c1');
check('an empty name goes back to the host name', !c1.custom && (await evaluate("document.getElementById('computers').innerText")).includes('HP'), JSON.stringify(c1));
await menuOf('HP');
await evaluate("document.getElementById('csheet-details').open = true, 1");
// Connection
const conn0 = await radios('Connection');
check('Connection: Direct (no VPN) and the profile, Direct picked', /^Direct \(no VPN\) \[picked\] \| WireGuard/.test(conn0), conn0);
await pick('WireGuard');
check('picking the profile is a draft until Save, with "When connecting" picked and the Use it list', !(await computer('c1')).vpnprofile && (await radios('Use it')) === 'When connecting [picked] | Always on', await radios('Use it'));
await pick('Always on');
check('Always on is picked in the draft', (await radios('Use it')) === 'When connecting | Always on [picked]');
await shot('05-menu-always-on');
await pick('Save');
c1 = await computer('c1');
check('Save keeps the profile and Always on', c1.vpnprofile && c1.vpnuse === 'always', JSON.stringify(c1));
await menuOf('HP');
await pick('Direct (no VPN)');
await pick('Save');
check('Direct clears it', (await computer('c1')).vpnuse === 'off' && !(await computer('c1')).vpnprofile);
// Watching: on Save, the on choice asks first
await menuOf('HP');
await pick('Tell me when an agent needs me');
await pick('Save');
const consent = await sheetText();
check('Watching on asks first after Save, with its own words', /Watch HP\?/.test(consent) && /Switch watching on/.test(consent) && /Cancel/.test(consent), consent);
await pick('Cancel');
check('Cancel leaves the sheet closed', !(await sheetOpen()));
// Forget asks
await menuOf('HP');
await pick('Forget this computer');
const ask = await sheetText();
check('Forget asks first, naming the computer', /Forget HP\?/.test(ask) && /Forget/.test(ask), ask);
await pick('Cancel');
check('Cancel goes back to the menu and the computer is still saved', (await sheetOpen()) && !!(await computer('c1')));
await pick('Close');
check('Close closes the sheet', !(await sheetOpen()));
// the long press route of the SDK Home hands over to the same menu
await evaluate("IyakkiTest.homeDo('more:c1'), 1");
check('"More options" of the SDK Home opens the same menu', (await sheetOpen()) && (await sheetText()).includes('Connection'));
await pick('Close');

// 4. the Connect choice is on the VPN screen
await evaluate("IyakkiTest.show('vpn'), 1");
const modes = await evaluate("[...document.querySelectorAll('#mode-list li')].map((li) => li.innerText.replace(/\\s+/g, ' ').trim() + (li.classList.contains('picked') ? ' [picked]' : '')).join(' | ')");
check('the VPN screen holds the Connect choice, Automatic picked', /^Automatic \[picked\] \| VPN only \| Direct only$/.test(modes), modes);
await evaluate("[...document.querySelectorAll('#mode-list .pick')].find((b) => b.innerText.includes('Direct only')).click(), 1");
check('Direct only is kept', (await evaluate("IyakkiShell.storeGet('mode')")) === 'direct');
await shot('06-vpn-connect-choice');
await evaluate("[...document.querySelectorAll('#mode-list .pick')].find((b) => b.innerText.includes('Automatic')).click(), 1");

// 5. the failure banner names the next step on Wi-Fi
const kind = (await evaluate('IyakkiShell.paths()')).split('\n').find((l) => l.startsWith('radiokind=')) || '';
await evaluate("IyakkiTest.show('home'), IyakkiTest.list(), 1");
await evaluate("[...document.querySelectorAll('#computers li')].find((li) => li.innerText.startsWith('Lab')).querySelector('button.main').click(), 1");
let banner = '';
for (let i = 0; i < 120 && !/did not answer/.test(banner); i++) { await sleep(500); banner = await evaluate("document.getElementById('notice').hidden ? '' : document.getElementById('notice').textContent"); }
check('a computer that does not answer: the banner keeps its words', /The computer did not answer \(\d address(es)? tried\)\. Is it on, and on this network\?/.test(banner), banner);
check('and says Try Find computers exactly when the phone is on Wi-Fi', /Try Find computers\.$/.test(banner) === (kind === 'radiokind=wifi'), kind + ' | ' + banner);
await shot('07-banner');

// 6. Forget removes the computer
await menuOf('HP');
await pick('Forget this computer');
await pick('Forget');
await sleep(500);
check('Forget (after the question) removes the computer and its menu is closed', !(await sheetOpen()) && !(await computer('c1')));

adb('shell', 'am', 'force-stop', PKG);
console.log(failed ? `${failed} FAILED` : 'ALL PASSED');
process.exit(failed ? 1 : 0);
