// Node tests of the one-tap rule (F-MOB-156, OWNER-BUGS #35, KI-6004): a tap on a Home tile opens its page and the click that the lift makes
// afterwards must not press the button that lies under the finger on the new page. No emulator, no page: a small pretend document.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { readFileSync } from 'node:fs';
const require = createRequire(import.meta.url);
const G = require('../app/tapguard.js');

// a pretend document with capture listeners and the page's buttons; `tap` is the sequence the phone makes: the tile answers on the lift
// (pointerup, which shows the next page), then the click arrives at the button under the finger
function page() {
  let t = 0;
  const pressed = [];
  const listeners = [];
  const doc = { addEventListener: (type, fn, capture) => listeners.push({ type, fn, capture }) };
  const guard = G.install(doc, () => t);
  let current = 'phome';
  const show = (name) => { guard.shown(current, name); current = name; };
  const click = (button, trusted = true) => {
    const ev = { type: 'click', isTrusted: trusted, stopped: false, prevented: false, stopPropagation() { this.stopped = true; }, stopImmediatePropagation() { this.stopped = true; }, preventDefault() { this.prevented = true; } };
    for (const l of listeners) if (l.type === 'click' && l.capture) l.fn(ev);
    if (!ev.stopped) pressed.push(button);
    return ev;
  };
  return { at: (ms) => { t = ms; }, show, click, pressed, listeners };
}

test('the owner steps: tap the QR tile icon, one tap opens only the QR page (the Scan button under the finger is not pressed)', () => {
  const p = page();
  p.at(1000);
  p.show('qr'); // the tile answered on the lift
  p.at(1030);
  p.click('qr-scan'); // the click the lift makes, 30 ms later
  assert.deepEqual(p.pressed, []);
});

test('the same for the tile label (the Wallet button lay under it): nothing is pressed and no lock prompt', () => {
  const p = page();
  p.at(5000);
  p.show('qr');
  p.at(5200);
  p.click('qr-wallet');
  assert.deepEqual(p.pressed, []);
});

test('a later tap on a button of the new page works, and so does the next one', () => {
  const p = page();
  p.at(1000);
  p.show('qr');
  p.at(1000 + G.QUIET_MS + 1);
  p.click('qr-scan');
  p.click('qr-make');
  assert.deepEqual(p.pressed, ['qr-scan', 'qr-make']);
});

test('only the way out of the SDK Home is guarded: Back from the Make page and other screen changes keep their clicks', () => {
  const p = page();
  p.at(1000);
  p.show('qr');
  p.at(1000 + G.QUIET_MS + 1);
  p.show('make');
  p.at(1000 + G.QUIET_MS + 5);
  p.click('make-show');
  assert.deepEqual(p.pressed, ['make-show']);
});

test('a click the page itself makes (not a finger) is never swallowed', () => {
  const p = page();
  p.at(1000);
  p.show('find');
  p.at(1010);
  p.click('find-back', false);
  assert.deepEqual(p.pressed, ['find-back']);
});

test('the guard answers in the capture phase and the app wires it', () => {
  const p = page();
  assert.ok(p.listeners.some((l) => l.type === 'click' && l.capture === true));
  const html = readFileSync(new URL('../app/index.html', import.meta.url), 'utf8');
  const js = readFileSync(new URL('../app/app.js', import.meta.url), 'utf8');
  const apk = readFileSync(new URL('../build-apk.sh', import.meta.url), 'utf8');
  assert.ok(html.indexOf('tapguard.js') > 0 && html.indexOf('tapguard.js') < html.indexOf('"app.js"'));
  assert.match(js, /IyakkiTapGuard/);
  assert.match(js, /tapGuard\.shown\(/);
  assert.match(apk, /app\/tapguard\.js/);
});
