// KI-5480: the page's drawing arithmetic: which rectangle to copy to the canvas, and the zoom a phone uses to read a 16:9 screen.
// Run: node --test crates/iyakki-client-engine/js/test/render.test.mjs
import test from "node:test";
import assert from "node:assert/strict";
import { unionRect, clipRect, zoomAt, pictureLayout, pictureToScreen } from "../engine.js";

test("the rectangles of several messages between two frames join into one", () => {
  let d = null;
  d = unionRect(d, { x: 128, y: 64, w: 64, h: 64 }, 1920, 1080);
  assert.deepEqual(d, { x: 128, y: 64, w: 64, h: 64 });
  d = unionRect(d, { x: 0, y: 200, w: 64, h: 10 }, 1920, 1080);
  assert.deepEqual(d, { x: 0, y: 64, w: 192, h: 146 });
});

test("a message that names no rectangle makes the next draw the whole picture", () => {
  assert.deepEqual(unionRect(null, null, 100, 50), { x: 0, y: 0, w: 100, h: 50 });
  assert.deepEqual(unionRect({ x: 1, y: 1, w: 2, h: 2 }, null, 100, 50), { x: 0, y: 0, w: 100, h: 50 });
});

test("a rectangle is cut to the picture; nothing left means draw nothing is never returned as a bad rectangle", () => {
  assert.deepEqual(clipRect({ x: -5, y: 10, w: 20, h: 500 }, 100, 50), { x: 0, y: 10, w: 15, h: 40 });
  assert.equal(clipRect(null, 100, 50), null, "null means all");
  assert.equal(clipRect({ x: 200, y: 0, w: 10, h: 10 }, 100, 50), null, "outside: the safe answer is the whole picture");
});

test("zooming at a point keeps the point under the finger (where the picture is big enough to cover the area)", () => {
  // a portrait screen on a portrait phone: the picture is taller than wide, so both axes can follow the finger
  const base = { vw: 360, vh: 740, barH: 96, sw: 1080, sh: 1920, mode: "whole" };
  const l1 = pictureLayout({ ...base, zoom: 1 });
  const p = { x: 200, y: 300 };
  const before = pictureToScreen(l1, p.x, p.y, 1080, 1920);
  const z = zoomAt(l1, p.x, p.y, 3, base.barH);
  const l2 = pictureLayout({ ...base, ...z });
  const after = pictureToScreen(l2, p.x, p.y, 1080, 1920);
  assert.ok(Math.abs(before[0] - after[0]) <= 8 && Math.abs(before[1] - after[1]) <= 8, `${before} -> ${after}`);
  assert.equal(z.zoom, 3);
  // a wide screen: the picture is a strip, the sideways position follows the finger and the picture still covers the area
  const wide = { vw: 360, vh: 740, barH: 96, sw: 1920, sh: 1080, mode: "whole" };
  const w1 = pictureLayout({ ...wide, zoom: 1 }), zw = zoomAt(w1, 300, 200, 4, 96), w2 = pictureLayout({ ...wide, ...zw });
  const bx = pictureToScreen(w1, 300, 200, 1920, 1080)[0], ax = pictureToScreen(w2, 300, 200, 1920, 1080)[0];
  assert.ok(Math.abs(bx - ax) <= 8, `${bx} -> ${ax}`);
  assert.ok(w2.rect.top <= 96 && w2.rect.top + w2.rect.height >= 740, "covers the area");
});

test("a zoom is never below 1 or above 8, and a tall phone page can read a 1920 screen at 100 percent", () => {
  const base = { vw: 360, vh: 740, barH: 96, sw: 1920, sh: 1080, mode: "whole" };
  assert.equal(pictureLayout({ ...base, zoom: 20 }).zoom, 8);
  // fit width is 360/1920 = 0.1875 of the screen; 5.33 times that is the machine's own pixels
  const l = pictureLayout({ ...base, zoom: 1920 / 360 });
  assert.ok(Math.abs(l.rect.width - 1920) < 2);
});
