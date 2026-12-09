// Node tests of the app page's own scale rule (F-MOB-154, OWNER-BUGS #19, KI-5954): after the Remote screen the page was drawn wider than the screen.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { readFileSync } from 'node:fs';
const require = createRequire(import.meta.url);
const V = require('../app/viewport.js');

test('a viewport meta pins the page only with device width, scale 1 and no zoom', () => {
  assert.equal(V.metaOk(V.CONTENT), true);
  assert.equal(V.metaOk('width=device-width, initial-scale=1, viewport-fit=cover'), false); // the old one: pinch zoom allowed
  assert.equal(V.metaOk('width=1600, initial-scale=1, maximum-scale=1, user-scalable=no'), false);
  assert.equal(V.metaOk(''), false);
  assert.equal(V.metaOk(null), false);
});

test('the owner screenshot (page 2x the screen, scaled down) needs a fix; the normal page does not', () => {
  assert.equal(V.needsFix({ innerWidth: 360, screenWidth: 360, scale: 1, scrollWidth: 360 }), false);
  assert.equal(V.needsFix({ innerWidth: 720, screenWidth: 360, scale: 0.5, scrollWidth: 720 }), true);
  assert.equal(V.needsFix({ innerWidth: 360, screenWidth: 360, scale: 1.4, scrollWidth: 360 }), true);
  assert.equal(V.needsFix({ innerWidth: 360, screenWidth: 360, scale: 1, scrollWidth: 540 }), true);
  assert.equal(V.needsFix({ innerWidth: 360, screenWidth: 360, scale: 1, scrollWidth: 361 }), false); // rounding
});

test('after a turn the screen width changes with the window and that is not a fault', () => {
  assert.equal(V.needsFix({ innerWidth: 780, screenWidth: 780, scale: 1, scrollWidth: 780 }), false);
});

test('enforce rewrites the meta, resets the scroll and says whether it fixed anything', () => {
  const attrs = { content: 'width=device-width, initial-scale=1' };
  const meta = { getAttribute: (k) => attrs[k], setAttribute: (k, v) => { attrs[k] = v; } };
  let scrolled = null;
  const win = {
    innerWidth: 720, screen: { width: 360 }, visualViewport: { scale: 0.5 }, scrollX: 40, scrollY: 3, scrollTo: (x, y) => { scrolled = [x, y]; },
    document: { querySelector: () => meta, documentElement: { scrollWidth: 720 } },
  };
  assert.equal(V.enforce(win), true);
  assert.equal(attrs.content, V.CONTENT);
  assert.deepEqual(scrolled, [0, 3]);
  win.innerWidth = 360; win.visualViewport.scale = 1; win.document.documentElement.scrollWidth = 360; win.scrollX = 0;
  assert.equal(V.enforce(win), false);
});

test('the app page itself carries the pinned meta, loads viewport.js, and never scrolls sideways', () => {
  const html = readFileSync(new URL('../app/index.html', import.meta.url), 'utf8');
  const m = html.match(/<meta name="viewport" content="([^"]*)"/);
  assert.ok(m && V.metaOk(m[1]), 'index.html viewport meta');
  assert.ok(html.indexOf('viewport.js') > 0 && html.indexOf('viewport.js') < html.indexOf('"app.js"'));
  const css = readFileSync(new URL('../app/app.css', import.meta.url), 'utf8');
  assert.match(css, /html\s*\{[^}]*overflow-x:\s*hidden/);
});

test('the shell switches the app view zoom off and resets it when the Remote screen closes', () => {
  const j = readFileSync(new URL('../android/src/org/iyakki/mobile/MainActivity.java', import.meta.url), 'utf8');
  assert.match(j, /setSupportZoom\(false\)/);
  assert.match(j, /resetAppScale\(\)/);
  assert.ok(/closeNow[\s\S]*resetAppScale/.test(j));
});
