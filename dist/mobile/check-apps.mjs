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
if (b) {
  const y = info(b);
  if (JSON.stringify(x.exports) !== JSON.stringify(y.exports)) fail("the committed module's exports differ from a fresh build; run dist/mobile/build-apps.sh");
}
const same = b && readFileSync(a).equals(readFileSync(b));
console.log('mobile apps ok: ' + x.size + ' bytes, no imports, ' + x.exports.length + ' exports' + (b ? (same ? ', committed module is byte for byte a fresh build' : ', committed module differs from this build in bytes only') : ''));
