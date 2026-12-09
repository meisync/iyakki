// Test on an Android emulator that one machine reached by two addresses is one computer (OWNER-BUGS #16, KI-5947, F-MOB-154): Find twice, twins on the phone, Forget.
//   node dist/mobile/emutest-dup.mjs --apk DEBUGGABLE.apk --serial emulator-5590 [--adb PATH] [--shots DIR]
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
if (!APK || !/^emulator-\d+$/.test(SERIAL)) { console.error('usage: node emutest-dup.mjs --apk FILE --serial emulator-NNNN [--adb PATH] [--shots DIR]'); process.exit(2); }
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
const computer = (id) => evaluate(`JSON.stringify(IyakkiTest.computers().find((c) => c.id === ${JSON.stringify(id)}) || null)`).then((t) => JSON.parse(t));
const FP = 'ab'.repeat(32);
const ev = (js) => evaluate(`JSON.stringify((${js})())`).then((t) => JSON.parse(t));
const mk = (addr, extra = '') => `{ id: 'addr:${addr}', name: 'iyakki', signer: '', pin: '${FP}', direct: ['${addr}'], vpn: [] ${extra} }`;

await evaluate("IyakkiShell.storeSet('computers', '[]'), 1");
let list = await ev(`() => { const s = IyakkiTest.vpn.saveComputer; s(${mk('iyakki:8443')}); s(${mk('iyakki-7a40ba.local:8443')}); return IyakkiTest.computers(); }`);
check('the same fingerprint at two addresses is one computer with both addresses', list.length === 1 && list[0].direct.length === 2, JSON.stringify(list.map((c) => c.direct)));

await evaluate(`IyakkiShell.storeSet('computers', JSON.stringify([${mk('a:8443')}, ${mk('b.local:8443', ", linked: true")}])), 1`);
list = await ev('() => IyakkiTest.computers()');
check('twins already on the phone merge on load and keep the link', list.length === 1 && list[0].linked === true && list[0].direct.length === 2, JSON.stringify(list));

await evaluate(`IyakkiShell.storeSet('computers', JSON.stringify([${mk('a:8443')}, { id: 'z', name: 'z', pin: '${'cd'.repeat(32)}', direct: ['z:8443'], vpn: [], linked: true }])), 1`);
list = await ev('() => { IyakkiTest.forgetComputer(IyakkiTest.computers()[0]); return IyakkiTest.computers(); }');
check('Forget removes only that computer; the other keeps its link', list.length === 1 && list[0].id === 'z' && list[0].linked === true, JSON.stringify(list));

console.log(failed ? `${failed} FAILED` : 'ALL PASSED');
process.exit(failed ? 1 : 0);
