// How small and how blurred may a QR code be in a camera frame before the phone app's reader loses it? (EXPERIMENTAL; KI-4953.)
//   node dist/mobile/scan-bench.mjs core.wasm
// It makes the code a computer shows (a one-time link of the usual length, and one with three other addresses), draws it into a
// 1920x1080 "camera frame" at several sizes with a small turn, a blur, uneven light and noise, and asks the app's own module to read it:
// once from the frame as it is, and once from the frame shrunk to 800 pixels wide (what the first two builds of the app did).
// No camera and no phone are involved: this is arithmetic on made-up pictures, good for finding a threshold, not for proving a phone.
import { readFileSync } from 'node:fs';

const w = new WebAssembly.Instance(new WebAssembly.Module(readFileSync(process.argv[2])), {}).exports;
const enc = new TextEncoder();
const dec = new TextDecoder();
function call(name, data, before = []) {
  const ptr = w.im_alloc(data.length);
  new Uint8Array(w.memory.buffer, ptr, data.length).set(data);
  const n = w[name](...before, ptr, data.length);
  w.im_free(ptr, data.length);
  return new Uint8Array(w.memory.buffer, w.im_result(), n).slice();
}
// a small repeatable random number maker (so every run draws the same frames)
let seed = 12345;
const rnd = () => ((seed = (seed * 1103515245 + 12345) >>> 0) / 4294967296);

/** A grey frame W x H with the symbol drawn `side` pixels wide in the middle, turned by `deg`, on a darker "screen" around it. */
function frame(symbol, W, H, side, deg, blur, noise) {
  const size = symbol[0], cells = size + 8, a = (deg * Math.PI) / 180, cos = Math.cos(a), sin = Math.sin(a);
  const g = new Float32Array(W * H);
  for (let y = 0; y < H; y++)
    for (let x = 0; x < W; x++) {
      // four samples a pixel, so edges are as soft as a lens makes them
      let v = 0;
      for (const [ox, oy] of [[0.25, 0.25], [0.75, 0.25], [0.25, 0.75], [0.75, 0.75]]) {
        const dx = x + ox - W / 2, dy = y + oy - H / 2;
        const u = (dx * cos + dy * sin) / side + 0.5, t = (-dx * sin + dy * cos) / side + 0.5;
        let c = 70; // the page around the code
        if (u >= 0 && u < 1 && t >= 0 && t < 1) {
          const mx = Math.floor(u * cells) - 4, my = Math.floor(t * cells) - 4;
          c = mx >= 0 && my >= 0 && mx < size && my < size && symbol[1 + my * size + mx] ? 25 : 225;
        }
        v += c;
      }
      g[y * W + x] = v / 4;
    }
  // a box blur, twice, of radius `blur`
  for (let pass = 0; pass < 2 && blur > 0; pass++) {
    const t = new Float32Array(W * H);
    for (let y = 0; y < H; y++) for (let x = 0; x < W; x++) { let s = 0, n = 0; for (let k = -blur; k <= blur; k++) { const xx = x + k; if (xx >= 0 && xx < W) { s += g[y * W + xx]; n++; } } t[y * W + x] = s / n; }
    for (let y = 0; y < H; y++) for (let x = 0; x < W; x++) { let s = 0, n = 0; for (let k = -blur; k <= blur; k++) { const yy = y + k; if (yy >= 0 && yy < H) { s += t[yy * W + x]; n++; } } g[y * W + x] = s / n; }
  }
  const out = new Uint8Array(W * H);
  for (let y = 0; y < H; y++) for (let x = 0; x < W; x++) out[y * W + x] = Math.max(0, Math.min(255, g[y * W + x] * (0.75 + 0.5 * (x / W)) + (rnd() - 0.5) * noise));
  return out;
}
function shrink(gray, W, H, W2) {
  const H2 = Math.round((H * W2) / W), out = new Uint8Array(W2 * H2), k = W / W2;
  for (let y = 0; y < H2; y++) for (let x = 0; x < W2; x++) {
    let s = 0, n = 0;
    for (let yy = Math.floor(y * k); yy < Math.min(H, Math.floor((y + 1) * k) + 1); yy++) for (let xx = Math.floor(x * k); xx < Math.min(W, Math.floor((x + 1) * k) + 1); xx++) { s += gray[yy * W + xx]; n++; }
    out[y * W2 + x] = s / n;
  }
  return [out, W2, H2];
}
function reads(gray, W, H, want) {
  const rgba = new Uint8Array(W * H * 4);
  for (let i = 0; i < W * H; i++) { rgba[i * 4] = rgba[i * 4 + 1] = rgba[i * 4 + 2] = gray[i]; rgba[i * 4 + 3] = 255; }
  return dec.decode(call('im_qr_scan_rgba', rgba, [W, H])) === want;
}
const token = '0123456789abcdef'.repeat(4), pin = 'ab'.repeat(32);
const links = {
  'link (174 bytes)': `https://iyakki-30ed15.local:8443/connect?pin=${pin}#${token}`,
  'link with 3 addresses (236 bytes)': `https://iyakki-30ed15.local:8443/connect?pin=${pin}&alt=192.168.168.105:8443,192.168.168.106:8443,10.100.100.100:8443#${token}`,
};
const W = 1920, H = 1080;
for (const [name, text] of Object.entries(links)) {
  const symbol = call('im_qr_make', enc.encode(text));
  console.log(`${name}: ${text.length} bytes, ${symbol[0]} modules a side (version ${(symbol[0] - 17) / 4})`);
  console.log('  code height in frame | px per module | whole frame (1920) | shrunk to 800 (old) | shrunk to 1280');
  for (const share of [0.9, 0.7, 0.5, 0.4, 0.3, 0.22, 0.16]) {
    const side = Math.round(H * share), cells = symbol[0] + 8;
    let full = 0, old = 0, mid = 0;
    const tries = 4;
    for (let t = 0; t < tries; t++) {
      const g = frame(symbol, W, H, side, [3, -8, 14, 27][t], 1, 14);
      if (reads(g, W, H, text)) full++;
      const [s, sw, sh] = shrink(g, W, H, 800);
      if (reads(s, sw, sh, text)) old++;
      const [m, mw, mh] = shrink(g, W, H, 1280);
      if (reads(m, mw, mh, text)) mid++;
    }
    console.log(`  ${String(Math.round(share * 100)).padStart(3)}%                 | ${(side / cells).toFixed(1).padStart(5)}         | ${full}/${tries}                | ${old}/${tries}                 | ${mid}/${tries}`);
  }
}
