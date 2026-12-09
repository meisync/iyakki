// Check the mobile client's core module (dist/mobile/build-core.sh): it has no imports, it exports what the app's page calls, and
// it works: a QR symbol made by the module is read back by the module, a pairing link is refused or read, a way is chosen.
//   node dist/mobile/check-core.mjs core.wasm
import { readFileSync } from 'node:fs';

const file = process.argv[2];
if (!file) {
  console.error('usage: node check-core.mjs core.wasm');
  process.exit(2);
}
const module = new WebAssembly.Module(readFileSync(file));
const imports = WebAssembly.Module.imports(module);
if (imports.length) {
  console.error('the module has imports (it must have none):', imports.map((i) => `${i.module}.${i.name}`).join(', '));
  process.exit(1);
}
const want = ['memory', 'im_alloc', 'im_free', 'im_result', 'im_result_len', 'im_qr_make', 'im_qr_scan_rgba', 'im_offer_check', 'im_link_check', 'im_route_choose', 'im_parts_split', 'im_parts_push', 'im_parts_reset', 'im_manual_check', 'im_pin_show', 'im_vpn_inspect', 'im_vpn_use', 'im_station_check', 'im_qr_diag', 'im_home_open', 'im_home_set', 'im_home_input', 'im_home_take', 'im_home_moving'];
const have = WebAssembly.Module.exports(module).map((e) => e.name);
const missing = want.filter((n) => !have.includes(n));
if (missing.length) {
  console.error('the module lacks exports:', missing.join(', '));
  process.exit(1);
}
const w = new WebAssembly.Instance(module, {}).exports;
const enc = new TextEncoder();
const dec = new TextDecoder();
function call(name, data, before = [], after = []) {
  const ptr = w.im_alloc(data.length);
  new Uint8Array(w.memory.buffer, ptr, data.length).set(data);
  const n = w[name](...before, ptr, data.length, ...after);
  w.im_free(ptr, data.length);
  return new Uint8Array(w.memory.buffer, w.im_result(), n).slice();
}
function fail(what) {
  console.error('FAIL:', what);
  process.exit(1);
}
// a symbol made here, drawn 4 pixels to a module with a quiet zone, read back here (this also proves the reader runs without a clock)
for (const text of ['hello phone', 'https://192.168.1.20:8443/connect?pin=' + 'ab'.repeat(32) + '#' + '0123456789abcdef'.repeat(4), 'x'.repeat(271)]) {
  const symbol = call('im_qr_make', enc.encode(text));
  const size = symbol[0];
  if (symbol.length !== 1 + size * size) fail('qr_make gave a wrong size');
  const scale = 4;
  const n = (size + 8) * scale;
  const px = new Uint8Array(n * n * 4).fill(255);
  for (let y = 0; y < size; y++)
    for (let x = 0; x < size; x++)
      if (symbol[1 + y * size + x])
        for (let dy = 0; dy < scale; dy++)
          for (let dx = 0; dx < scale; dx++) {
            const at = (((y + 4) * scale + dy) * n + (x + 4) * scale + dx) * 4;
            px[at] = px[at + 1] = px[at + 2] = 0;
          }
  const back = dec.decode(call('im_qr_scan_rgba', px, [n, n]));
  if (back !== text) fail(`a ${text.length}-byte symbol was not read back (got ${back.length} bytes)`);
}
// a code as a screen at a scale a little over one draws it: module origins 10.37 pixels apart, dark squares of 10, so light lines one
// pixel wide run between dark modules (KI-4956: the reader lost such a code on a real screen until it tried a smoothed picture too)
{
  const text = 'https://iyakki-test-box.local:8443/connect?pin=' + 'ab'.repeat(32) + '&alt=192.0.2.102:8443,198.51.100.1:8443#' + '0123456789abcdef'.repeat(4);
  const symbol = call('im_qr_make', enc.encode(text));
  const size = symbol[0], pitch = 10.37, n = Math.ceil((size + 8) * pitch) + 1;
  const px = new Uint8Array(n * n * 4).fill(238);
  for (let y = 0; y < size; y++)
    for (let x = 0; x < size; x++)
      if (symbol[1 + y * size + x]) {
        const x0 = Math.round((x + 4) * pitch), y0 = Math.round((y + 4) * pitch);
        for (let dy = 0; dy < 10; dy++) for (let dx = 0; dx < 10; dx++) { const at = ((y0 + dy) * n + x0 + dx) * 4; px[at] = px[at + 1] = px[at + 2] = 25; }
      }
  if (dec.decode(call('im_qr_scan_rgba', px, [n, n])) !== text) fail('a code drawn with one-pixel seams between its modules was not read');
}
const link = JSON.parse(dec.decode(call('im_link_check', enc.encode('https://192.168.1.20:8443/connect?pin=' + 'ab'.repeat(32) + '#' + '0123456789abcdef'.repeat(4)))));
if (!link.ok || link.addr !== '192.168.1.20:8443') fail('the client link was not read');
const notOffer = JSON.parse(dec.decode(call('im_offer_check', enc.encode('hello'), [], [Date.now() / 1000, 0, 0])));
if (notOffer.ok || notOffer.code !== 'not-an-offer') fail('a plain text was taken for an offer');
const pin = '11'.repeat(32);
const route = JSON.parse(dec.decode(call('im_route_choose', enc.encode(`mode auto\ntunnel none\npin ${pin}\ndirect 192.168.1.20:8443\nanswer direct 192.168.1.20:8443 ${pin}\n`))));
if (!route.ok || route.via !== 'direct') fail('the way was not chosen');
const parts = call('im_parts_split', enc.encode('y'.repeat(600)), [7, 1]);
if (parts.length !== 600 + 3 * (2 + 21)) fail('the parts have a wrong size');
// the phone's own Home (F-MOB-42): the SDK launcher runs inside the module (no clock, no imports) and gives display-list text; a key turns
// the page, an action opens a tile and its key is handed back
{
  const spec = enc.encode('clock 14:05\nvpn none\ncomputer a1\tStudy\t0');
  const ptr = w.im_alloc(spec.length);
  new Uint8Array(w.memory.buffer, ptr, spec.length).set(spec);
  const n = w.im_home_open(ptr, spec.length, 360, 740, 1);
  w.im_free(ptr, spec.length);
  const first = dec.decode(new Uint8Array(w.memory.buffer, w.im_result(), n));
  if (!first.startsWith('iyakki-display-list') || !first.includes('Study')) fail('Home did not give a display list with the saved computer');
  const next = dec.decode(call('im_home_input', enc.encode('tick 100\nkey right')));
  if (!next.startsWith('iyakki-display-list') || !next.includes('Scan')) fail('Home did not turn to the Connect page');
  if (w.im_home_moving() !== 1) fail('the page does not slide in');
  dec.decode(call('im_home_input', enc.encode('tick 900\naction 100')));
  const tookLen = w.im_home_take();
  const took = dec.decode(new Uint8Array(w.memory.buffer, w.im_result(), tookLen));
  if (took !== 'local:scan') fail('the tapped tile was not handed back as its key (got ' + took + ')');
  if (!dec.decode(call('im_home_input', enc.encode('nonsense'))).startsWith('error ')) fail('a bad batch was not refused in words');
}
console.log(`core module ok: ${readFileSync(file).length} bytes, no imports, ${want.length} exports, QR round trip in the module`);
