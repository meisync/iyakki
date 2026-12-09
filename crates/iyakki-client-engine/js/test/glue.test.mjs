// Tests of the glue and the real WebAssembly module in node (run: node --test crates/iyakki-client-engine/js/test/glue.test.mjs).
// Needs the committed module (dist/client-engine/build.sh). Shares golden vectors with the Rust tests: signatures (tests/golden/sig.json) and a
// frame from the instance's encoder (tests/golden/frame.bin).
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createHash, webcrypto } from "node:crypto";
import { IyakkiEngine, hex, unhex, fitSize, defaultFitMode, pictureLayout, pictureToScreen, barRows, iconBarSize, iconBarNeed } from "../engine.js";

const dir = new URL("../../", import.meta.url);
const read = (p) => readFileSync(new URL(p, dir));
const wasm = read("assets/iyakki-client-engine.wasm");
const sig = JSON.parse(read("tests/golden/sig.json")).vectors;
const frameMeta = JSON.parse(read("tests/golden/frame.json"));
const frame = new Uint8Array(read("tests/golden/frame.bin"));

const HELLO_OK = (challenge) => JSON.stringify({ t: "hello_ok", v: 1, caps: ["picture", "input", "events", "calls"], challenge, tile: 64, max_message: 65536 });
const sends = (recs) => recs.filter((r) => r.k === "send").map((r) => JSON.parse(r.text));

async function engineFor(v, extra = {}) {
  const e = await IyakkiEngine.load(wasm);
  assert.ok(e.init({ token: null, public: v.public, name: "n", device: v.device, client: "test", ...extra }));
  return e;
}

test("the module has no imports and starts", async () => {
  assert.deepEqual(WebAssembly.Module.imports(new WebAssembly.Module(wasm)), []);
  const e = await IyakkiEngine.load(wasm);
  assert.equal(e.cmd({ c: "version" }).engine, "iyakki-client-engine");
  assert.equal(e.cmd({ c: "connected" }), false, "nothing before init");
});

test("the wasm module signs exactly the golden vectors (seed path)", async () => {
  for (const v of sig) {
    const e = await engineFor(v);
    assert.equal(e.publicFromSeed(v.seed), v.public);
    e.cmd({ c: "connected" });
    e.drain();
    e.onText(HELLO_OK(v.challenge));
    const recs = e.drain();
    assert.ok(recs.some((r) => r.k === "sign" && r.device === v.device && r.challenge === v.challenge));
    assert.equal(e.cmd({ c: "sign_seed", seed: v.seed, ts: v.ts, nonce: v.nonce }), true);
    const auth = sends(e.drain()).find((m) => m.t === "auth");
    assert.equal(auth.authorization, v.authorization);
  }
});

test("the WebCrypto path: the engine's text, signed by the browser's Ed25519, gives the golden header", async () => {
  const subtle = webcrypto.subtle;
  for (const v of sig) {
    const e = await engineFor(v);
    e.cmd({ c: "connected" });
    e.drain();
    e.onText(HELLO_OK(v.challenge));
    e.drain();
    const t = e.cmd({ c: "begin_sign", ts: v.ts, nonce: v.nonce });
    assert.equal(t.text, v.text);
    // a PKCS#8 wrapper around the seed, as WebCrypto imports it
    const pkcs8 = Uint8Array.from([0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04, 0x20, ...unhex(v.seed)]);
    const key = await subtle.importKey("pkcs8", pkcs8, { name: "Ed25519" }, false, ["sign"]);
    const s = hex(new Uint8Array(await subtle.sign({ name: "Ed25519" }, key, new TextEncoder().encode(t.text))));
    assert.equal(e.cmd({ c: "finish_sign", sig: s }), true);
    assert.equal(sends(e.drain()).find((m) => m.t === "auth").authorization, v.authorization);
  }
});

test("the wasm module decodes the golden frame to the same pixels as the instance's decoder", async () => {
  const v = sig[0];
  const e = await engineFor(v);
  e.cmd({ c: "connected" }); e.drain();
  e.onText(HELLO_OK("c")); e.drain();
  e.cmd({ c: "sign_seed", seed: v.seed, ts: v.ts, nonce: v.nonce }); e.drain();
  e.onText(JSON.stringify({ t: "authed", device: v.device, name: "n" })); e.drain();
  assert.equal(e.cmd({ c: "sign_in", user: "ann", password: "right" }), true);
  const m = sends(e.drain()).find((x) => x.t === "sign_in");
  assert.equal(m.user, "ann");
  e.onText(JSON.stringify({ t: "signed_in", person: "ann" }));
  const opened = sends(e.drain());
  assert.ok(opened.some((x) => x.t === "picture_open" && x.deflate === true));
  e.onText(JSON.stringify({ t: "picture_ok" })); e.drain();
  const bin = new Uint8Array(frame.length + 1);
  bin[0] = 1; bin.set(frame, 1);
  e.onBinary(bin);
  const recs = e.drain();
  assert.ok(sends(recs).some((x) => x.t === "ack"), "acknowledged");
  // KI-5480: the frame record names the rectangle it changed (the first picture is all new), so the page copies only that
  const fr = recs.find((r) => r.k === "frame");
  assert.deepEqual([fr.dx, fr.dy, fr.dw, fr.dh], [0, 0, frameMeta.w, frameMeta.h]);
  const f = e.framebuffer();
  assert.equal(f.w, frameMeta.w); assert.equal(f.h, frameMeta.h);
  assert.equal(createHash("sha256").update(f.data).digest("hex"), frameMeta.rgba_sha256);
  // input maps onto the machine's screen and arrives as the page's JSON
  const p = e.cmd({ c: "map", x: f.w / 2, y: f.h / 2, w: f.w, h: f.h });
  assert.deepEqual(p, { x: Math.round(f.w / 2), y: Math.round(f.h / 2) });
  e.cmd({ c: "pointer", kind: "down", x: p.x, y: p.y });
  e.cmd({ c: "key", key: "a", code: "KeyA", ctrl: false, alt: false, shift: false });
  const inputs = sends(e.drain()).filter((x) => x.t === "input").map((x) => JSON.parse(x.msg));
  assert.deepEqual(inputs.map((i) => i.t), ["down", "key"]);
  // the password never comes back out
  assert.ok(!JSON.stringify(recs).includes("right"));
});

test("the wasm module speaks the display-list mode: offered in hello, asked for only when agreed and signed in, and the machine's list messages come out as app records", async () => {
  const v = sig[0];
  const e = await engineFor(v);
  e.cmd({ c: "connected" });
  const hello = sends(e.drain()).find((m) => m.t === "hello");
  assert.ok(hello.offered.includes("display.list") && !hello.needed.includes("display.list"), "offered, never needed");
  assert.ok(hello.offered.includes("picture.copy") && !hello.needed.includes("picture.copy"), "scrolled pictures as copies: offered, never needed (KI-5480)");
  e.onText(JSON.stringify({ t: "hello_ok", v: 1, caps: ["picture", "input", "events", "calls", "display.list"], challenge: v.challenge, tile: 64, max_message: 65536 }));
  e.drain();
  assert.equal(e.cmd({ c: "app_open", app: "sample", w: 800, h: 600 }), false, "not signed in yet");
  assert.equal(e.cmd({ c: "sign_seed", seed: v.seed, ts: v.ts, nonce: v.nonce }), true);
  e.drain();
  e.onText(JSON.stringify({ t: "authed", device: v.device, name: "n" }));
  assert.equal(e.cmd({ c: "sign_in", user: "ann", password: "pw" }), true);
  e.drain();
  e.onText(JSON.stringify({ t: "signed_in", person: "ann" }));
  e.drain();
  assert.equal(e.cmd({ c: "app_open", app: "sample", w: 800, h: 600 }), true);
  assert.equal(e.cmd({ c: "app_input", lines: "key enter" }), true);
  assert.equal(e.cmd({ c: "app_close" }), true);
  assert.deepEqual(sends(e.drain()).filter((m) => m.t.startsWith("app_")), [{ t: "app_open", app: "sample", w: 800, h: 600 }, { t: "app_input", lines: "key enter" }, { t: "app_close" }]);
  const list = "iyakki-display-list 1 800 600\nrect 0 0 10 10 ff0000ff\n";
  e.onText(JSON.stringify({ t: "app_list", app: "sample", text: list }));
  e.onText(JSON.stringify({ t: "app_err", code: "denied", message: "no" }));
  e.onText(JSON.stringify({ t: "app_closed", app: "sample", reason: "left" }));
  e.onText('{"t":"app_list","app":"sample"}'); // a broken one is a notice, not a crash
  e.onText(JSON.stringify({ t: "file_list", dir: "", entries: [{ name: "a.txt", is_dir: false, size: 3 }], truncated: false })); // file transfer's texts pass through to the page
  const recs = e.drain();
  assert.deepEqual(recs.filter((r) => r.k === "app").map((r) => r.ev), ["app_list", "app_err", "app_closed", "file_list"]);
  assert.ok(hello.offered.includes("files.transfer") && !hello.needed.includes("files.transfer"));
  assert.equal(recs.find((r) => r.k === "app").body.text, list);
  assert.ok(recs.some((r) => r.k === "notice"));
});

test("garbage in is refused, not fatal", async () => {
  const e = await engineFor(sig[0]);
  for (const bad of [{ c: "nope" }, { c: "pointer" }, { c: "sign_seed", seed: "00", ts: 1, nonce: "x" }, { c: "finish_sign", sig: "00" }]) assert.equal(e.cmd(bad), false);
  e.onText("not json"); e.onBinary(new Uint8Array([1, 2, 3])); e.onBinary(new Uint8Array([]));
  assert.ok(e.drain().every((r) => r.k === "notice"));
});

test("the wasm module draws a display list (F-SDK-22): picture, accessibility tree, hit, input lines and refusals", async () => {
  const e = await IyakkiEngine.load(wasm);
  const list = "iyakki-display-list 1 40 20\nrect 0 0 40 20 102030ff\nrect 4 4 10 10 ff0000ff\ntext 2 2 10 ffffffff bold hi%20there\nhit 4 4 10 10 7 button Go\n";
  const r = e.uiLoad(list, 2);
  assert.equal(r.w, 80);
  assert.equal(r.h, 40);
  assert.deepEqual(r.a11y, [{ name: "Go", role: "button", action: 7, x: 8, y: 8, w: 20, h: 20 }]);
  assert.equal(r.texts[0].text, "hi there");
  assert.equal(r.texts[0].size, 20);
  const fb = e.uiFramebuffer();
  const at = (x, y) => Array.from(fb.data.subarray((y * fb.w + x) * 4, (y * fb.w + x) * 4 + 4));
  assert.deepEqual(at(1, 1), [16, 32, 48, 255]);
  assert.deepEqual(at(10, 10), [255, 0, 0, 255]);
  assert.deepEqual(e.uiHit(12, 12), { action: 7, line: "action 7" });
  assert.deepEqual(e.uiHit(60, 30), { action: null });
  assert.equal(e.uiLine({ kind: "pointer", phase: "down", x: 12, y: 12, t: 3 }), "ptr 0 down 6 6 3");
  assert.equal(e.uiLine({ kind: "key", name: "enter" }), "key enter");
  assert.equal(e.uiLine({ kind: "key", name: "f13" }), null);
  const bad = e.uiLoad("iyakki-display-list 4 1 1\n", 1);
  assert.match(bad.error, /newer/);
  assert.equal(e.uiFramebuffer().version, fb.version, "a refused list keeps the picture");
  assert.match(e.uiLoad("iyakki-display-list 1 10 10\nsparkle 1\n", 1).error, /line 2.*sparkle/);
});

test("a phone held upright can fill the window's height and pan sideways; a landscape window shows the whole picture", () => {
  assert.deepEqual(fitSize(390, 844, 1280, 800, "whole"), [390, 243]);
  assert.deepEqual(fitSize(390, 844, 1280, 800, "fill"), [1350, 844]);
  assert.deepEqual(fitSize(1000, 500, 1280, 800, "fill"), fitSize(1000, 500, 1280, 800, "whole"), "never smaller than the whole picture");
  assert.deepEqual(fitSize(0, 10, 10, 10, "whole"), [0, 0]);
  // the picture starts fitted to the width on an upright phone and to the height in landscape (the "Fill height" button is the toggle)
  assert.equal(defaultFitMode(390, 844, 1280, 800), "whole");
  assert.equal(defaultFitMode(844, 390, 1280, 800), "whole");
});

test("the picture sits under the menu bar, never over it, anchored at the top on a narrow page, and a tap lands where the finger is", () => {
  const sw = 1280, sh = 800;
  for (const [vw, vh, bar] of [[360, 740, 96], [740, 360, 48], [1280, 720, 48], [240, 493, 96], [360, 740, 300]]) {
    const l = pictureLayout({ vw, vh, barH: bar, sw, sh, mode: "whole" });
    assert.ok(l.rect.top >= bar, `${vw}x${vh}: picture top ${l.rect.top} is under the bar (${bar})`);
    assert.ok(l.rect.top + l.rect.height <= vh + 0.5 && l.rect.left >= 0 && l.rect.left + l.rect.width <= vw + 0.5, `${vw}x${vh}: inside the page`);
    if (vw <= 820) assert.equal(l.rect.top, bar, `${vw}x${vh}: anchored right under the bar, not pushed down`);
    // the middle of the picture is the middle of the machine's screen, and its corners are the corners
    const mid = pictureToScreen(l, l.rect.left + l.rect.width / 2, l.rect.top + l.rect.height / 2, sw, sh);
    assert.ok(Math.abs(mid[0] - sw / 2) <= 1 && Math.abs(mid[1] - sh / 2) <= 1, `${vw}x${vh}: centre ${mid}`);
    assert.deepEqual(pictureToScreen(l, l.rect.left, l.rect.top, sw, sh), [0, 0]);
    // a touch on the bar is not on the picture
    assert.equal(pictureToScreen(l, vw / 2, bar - 1, sw, sh, true), null);
  }
  // portrait fits the width, landscape the height
  assert.equal(pictureLayout({ vw: 360, vh: 740, barH: 96, sw, sh, mode: "whole" }).w, 360);
  assert.equal(pictureLayout({ vw: 740, vh: 360, barH: 48, sw, sh, mode: "whole" }).h, 312);
  // browser zoom 150 percent: the page is 240 wide in CSS pixels, a tap at the same fraction maps to the same screen point
  const z = pictureLayout({ vw: 240, vh: 493, barH: 64, sw, sh, mode: "whole" });
  const q = pictureToScreen(z, z.rect.left + z.rect.width * 0.25, z.rect.top + z.rect.height * 0.75, sw, sh);
  assert.ok(Math.abs(q[0] - 320) <= 1 && Math.abs(q[1] - 600) <= 1, "browser zoom: " + q);
  // fill height with a pan: a tap still maps by the shown rectangle, and the pan cannot leave the picture or go under the bar
  const f = pictureLayout({ vw: 360, vh: 740, barH: 96, sw, sh, mode: "fill", tx: 500, ty: -999 });
  assert.equal(f.h, 644); assert.equal(f.rect.left, 0); assert.ok(f.rect.top >= 96);
  const f2 = pictureLayout({ vw: 360, vh: 740, barH: 96, sw, sh, mode: "fill", tx: -99999 });
  assert.equal(f2.rect.left + f2.rect.width, 360);
  const pinched = pictureLayout({ vw: 360, vh: 740, barH: 96, sw, sh, mode: "whole", zoom: 3, tx: -50, ty: -40 });
  assert.ok(pinched.rect.top <= 96 && pinched.rect.top + pinched.rect.height >= 740, "zoomed picture covers the area");
  assert.equal(pictureLayout({ vw: 360, vh: 740, barH: 0, sw, sh, mode: "whole", zoom: 0.2 }).rect.width, 360, "zoom never below 1");
  // a wide desktop window keeps the picture centred
  const d = pictureLayout({ vw: 1920, vh: 1080, barH: 48, sw: 1280, sh: 800, mode: "whole" });
  assert.equal(d.rect.left, (1920 - d.rect.width) / 2); assert.ok(d.rect.top >= 48);
  assert.deepEqual(pictureLayout({ vw: 0, vh: 0, barH: 0, sw, sh, mode: "whole" }).rect, { left: 0, top: 0, width: 0, height: 0 });
});

test("the bar's rows: the buttons wrap into as many rows as the text size needs, and the bar never takes more than 45 percent of the page", () => {
  assert.equal(barRows({ vw: 360, vh: 740, need: 640, gap: 4, rowH: 44 }).rows, 2);
  assert.equal(barRows({ vw: 1280, vh: 720, need: 640, gap: 4, rowH: 44 }).rows, 1);
  const big = barRows({ vw: 360, vh: 740, need: 1900, gap: 4, rowH: 132 });
  assert.ok(big.height <= 740 * 0.45 && big.scrolls, "three-times text: capped, and the bar scrolls inside itself");
  assert.equal(barRows({ vw: 360, vh: 740, need: 640, gap: 4, rowH: 44 }).height, 92);
});

test("the icon bar: eight icon buttons and the badge dot are one row at 360 px, the picture sits right under the compact bar, three-times text wraps to at most two rows", () => {
  const sw = 1280, sh = 800;
  assert.equal(iconBarSize(1), 44);
  assert.equal(iconBarSize(3), 55, "the buttons grow with the text but are capped");
  assert.equal(iconBarSize(0.5), 44, "never smaller than a finger");
  const need = iconBarNeed({ buttons: 7, size: 44 });
  assert.ok(need <= 360, `7 buttons and the dot want ${need} px`);
  const one = barRows({ vw: 360, vh: 740, need, gap: 2, rowH: 52 });
  assert.equal(one.rows, 1); assert.equal(one.height, 52);
  assert.equal(barRows({ vw: 1280, vh: 720, need: iconBarNeed({ buttons: 7, size: 44, labels: true }), gap: 2, rowH: 52 }).rows, 1, "icon plus text on a wide window");
  const big = barRows({ vw: 360, vh: 740, need: iconBarNeed({ buttons: 7, size: iconBarSize(3) }), gap: 2, rowH: iconBarSize(3) + 8 });
  assert.ok(big.rows >= 1 && big.rows <= 2, `three-times text: ${big.rows} rows`);
  for (const [vw, vh] of [[360, 740], [740, 360], [1280, 720]]) {
    const l = pictureLayout({ vw, vh, barH: 52, sw, sh, mode: "whole" });
    assert.ok(l.rect.top >= 52, `${vw}x${vh}: under the compact bar`);
    if (vw <= 820) assert.equal(l.rect.top, 52);
    assert.equal(pictureToScreen(l, vw / 2, 51, sw, sh, true), null);
  }
  assert.equal(pictureLayout({ vw: 360, vh: 740, barH: 52, sw, sh, mode: "whole" }).h, 225, "a 16:10 picture on 360 px: 225 high");
});
