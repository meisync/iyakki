// Check the Mobile view's apps module (dist/mobile/build-apps.sh): no imports at all (nothing can reach outside the sandbox), the exports
// the page calls, a size limit, and that it works: the view opens, draws a display list and asks the computer. With a second file, also
// compares the two modules' export lists (the committed one must match a fresh build).
//   node dist/mobile/check-apps.mjs apps.wasm [committed.wasm]
import { readFileSync } from 'node:fs';

const WANT = ['memory', 'ma_alloc', 'ma_free', 'ma_result', 'ma_result_len', 'ma_open', 'ma_input', 'ma_clock', 'ma_take_out', 'ma_put', 'ma_dropped', 'ma_take_said', 'ma_take_asked', 'ma_answered'];
// the budget of MOBILE-CLIENT-PLAN.md section 16.6: under 1.5 MB before compression
const LIMIT = 1536 * 1024;
const fail = (msg) => { console.error('mobile apps check failed: ' + msg); process.exit(1); };
const info = (f) => {
  const bytes = readFileSync(f);
  const m = new WebAssembly.Module(bytes);
  return { bytes, m, size: bytes.length, imports: WebAssembly.Module.imports(m).map((i) => i.module + '.' + i.name), exports: WebAssembly.Module.exports(m).map((e) => e.name).filter((n) => n === 'memory' || n.startsWith('ma_')).sort() };
};
const [a, b] = process.argv.slice(2);
if (!a) { console.error('usage: node check-apps.mjs apps.wasm [committed.wasm]'); process.exit(2); }
const x = info(a);
if (x.imports.length) fail('the module imports ' + x.imports.join(', '));
for (const w of WANT) if (!x.exports.includes(w)) fail('missing export ' + w);
if (x.size > LIMIT) fail('module is ' + x.size + ' bytes, limit ' + LIMIT);
// it works: open, a frame, the calls that wait
const w = new WebAssembly.Instance(x.m, {}).exports;
const enc = new TextEncoder(), dec = new TextDecoder();
const result = () => dec.decode(new Uint8Array(w.memory.buffer, w.ma_result(), w.ma_result_len()).slice());
const give = (text) => { const d = enc.encode(text); const p = w.ma_alloc(d.length); new Uint8Array(w.memory.buffer, p, d.length).set(d); return [p, d.length]; };
const [p, n] = give('Computer\nwork.read work.answer\n12:00');
w.ma_open(p, n, 360, 740, 1);
w.ma_free(p, n);
if (!result().startsWith('iyakki-display-list')) fail('the view did not draw a display list');
if (!w.ma_take_out()) fail('the view asked the computer nothing');
if (!result().split('\n').some((l) => /^call \d+ agents\.agents$/.test(l))) fail('the view did not ask for the runs: ' + result());
// the phone's tiles (F-MOB-181, F-MOB-188): a fourth line `tiles` opens on the menu, which asks the computer for no runs; a tap on a tile asks for its own call
{
  const [p2, n2] = give('Computer\nwork.read work.answer\n12:00\ntiles');
  w.ma_open(p2, n2, 360, 740, 1);
  w.ma_free(p2, n2);
  const frame = result();
  const said = decodeURIComponent(frame.split('\n').filter((l) => l.startsWith('text ')).map((l) => l.split(' ').pop()).join('\n'));
  for (const tile of ['AI IDE', 'Workspaces', 'Features']) if (!said.includes(tile)) fail('the tiles menu has no ' + tile + ': ' + said);
  const tapTile = (frame, name) => {
    const hit = frame.split('\n').find((l) => l.startsWith('hit ') && decodeURIComponent(l.split(' ').pop()).startsWith(name));
    if (!hit) fail('no control named ' + name);
    const [x, y, hw, hh] = hit.split(' ').slice(1, 5).map(Number);
    const send = (t) => { const [q, m] = give(t); w.ma_input(q, m); w.ma_free(q, m); return result(); };
    send(`ptr 0 down ${x + hw / 2} ${y + hh / 2} 10`);
    return send(`ptr 0 up ${x + hw / 2} ${y + hh / 2} 60`);
  };
  w.ma_take_out(); // the menu's own questions (the scopes) go first
  const out0 = result();
  if (/agents\.agents/.test(out0)) fail('the menu asked for the runs: ' + out0);
  tapTile(frame, 'Features');
  if (!w.ma_take_out() || !/^call \d+ features\.page\t\t\t\t0$/m.test(result())) fail('the Features tile did not ask for a page: ' + result());
  w.ma_open(...give('Computer\nwork.read work.answer\n12:00\ntiles'), 360, 740, 1);
  tapTile(result(), 'Workspaces');
  if (!w.ma_take_out() || !/agents\.workspaces/.test(result())) fail('the Workspaces tile did not ask for the workspaces: ' + result());
}
if (b) {
  const y = info(b);
  if (JSON.stringify(x.exports) !== JSON.stringify(y.exports)) fail("the committed module's exports differ from a fresh build; run dist/mobile/build-apps.sh");
}
const same = b && readFileSync(a).equals(readFileSync(b));
console.log('mobile apps ok: ' + x.size + ' bytes, no imports, ' + x.exports.length + ' exports' + (b ? (same ? ', committed module is byte for byte a fresh build' : ', committed module differs from this build in bytes only') : ''));
