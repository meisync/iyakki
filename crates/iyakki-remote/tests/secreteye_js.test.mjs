// Node tests of the eye on password boxes (F-SDK-7530, F-SDK-7531, F-SDK-7532, F-WEB-60, secreteye.js): hidden by default, the button's names, hide on blur, on the page being hidden,
// on hideAll and after 30 seconds. The clock is made by the test and moved by hand (no sleeps). A small pretend document stands in for the page.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { readFileSync } from 'node:fs';
const require = createRequire(import.meta.url);
const E = require('../src/secreteye.js');

// a pretend element: enough of the DOM for attach()
class El {
  constructor(tag) { this.tag = tag; this.children = []; this.attrs = {}; this.listeners = {}; this.parentNode = null; this.className = ''; this.type = ''; }
  setAttribute(k, v) { this.attrs[k] = String(v); if (k === 'type') this.type = String(v); }
  getAttribute(k) { return this.attrs[k]; }
  appendChild(c) { if (c.parentNode) c.parentNode.removeChild(c); c.parentNode = this; this.children.push(c); return c; }
  removeChild(c) { this.children = this.children.filter((x) => x !== c); c.parentNode = null; return c; }
  insertBefore(c, ref) { if (c.parentNode) c.parentNode.removeChild(c); c.parentNode = this; this.children.splice(this.children.indexOf(ref), 0, c); return c; }
  get firstChild() { return this.children[0] || null; }
  contains(o) { return o === this || this.children.some((c) => c.contains && c.contains(o)); }
  addEventListener(t, f) { (this.listeners[t] = this.listeners[t] || []).push(f); }
  fire(t, ev = {}) { const e = { type: t, defaultPrevented: false, preventDefault() { this.defaultPrevented = true; }, ...ev }; for (const f of this.listeners[t] || []) f(e); return e; }
}
function doc() {
  const d = { createElement: (t) => new El(t), createElementNS: (_n, t) => new El(t) };
  return d;
}
function clock() {
  let t = 1000, next = 1; const timers = new Map();
  const c = {
    now: () => t,
    after: (ms, fn) => { const id = next++; timers.set(id, { at: t + ms, fn }); return id; },
    cancel: (id) => timers.delete(id),
    advance(ms) { t += ms; for (const [id, x] of [...timers]) if (x.at <= t) { timers.delete(id); x.fn(); } },
    pending: () => timers.size,
  };
  return c;
}
function box(env) {
  const d = doc();
  const form = new El('form');
  const input = new El('input'); input.setAttribute('type', 'password'); input.setAttribute('id', 'pass'); input.setAttribute('autocomplete', 'current-password');
  form.appendChild(input);
  const h = E.attach(input, { document: d, clock: env.clock });
  return { form, input, h };
}

test('hidden by default; the eye sits in a wrapper at the right end of the same box; its attributes stay', () => {
  const c = clock();
  const { form, input, h } = box({ clock: c });
  assert.equal(input.type, 'password');
  assert.equal(input.getAttribute('autocomplete'), 'current-password');
  assert.equal(input.getAttribute('id'), 'pass');
  assert.equal(h.wrap.className, 'eye-wrap');
  assert.equal(form.children[0], h.wrap, 'the wrapper took the box\'s place');
  assert.deepEqual(h.wrap.children, [input, h.button], 'the button follows the box inside the wrapper');
  assert.equal(h.button.getAttribute('type'), 'button', 'a button that never submits the form');
  assert.equal(h.button.getAttribute('aria-label'), 'Show password');
  assert.equal(h.button.getAttribute('title'), 'Show password');
  assert.equal(h.button.getAttribute('aria-pressed'), 'false');
  assert.equal(h.button.firstChild.tag, 'svg', 'the picture is an inline svg');
  assert.equal(E.attach(input, { document: doc(), clock: c }), h, 'attached once');
});

test('a click shows the text (type text, "Hide password"), the next click hides it again', () => {
  const c = clock();
  const { input, h } = box({ clock: c });
  h.button.fire('click');
  assert.equal(input.type, 'text');
  assert.equal(h.button.getAttribute('aria-label'), 'Hide password');
  assert.equal(h.button.getAttribute('aria-pressed'), 'true');
  assert.equal(h.button.firstChild.children.length, 3, 'the slash is drawn while shown');
  h.button.fire('click');
  assert.equal(input.type, 'password');
  assert.equal(h.button.getAttribute('aria-label'), 'Show password');
  assert.equal(h.button.firstChild.children.length, 2);
});

test('a press on the button does not take the focus from the box (pointerdown and mousedown are cancelled)', () => {
  const { h } = box({ clock: clock() });
  assert.equal(h.button.fire('pointerdown').defaultPrevented, true);
  assert.equal(h.button.fire('mousedown').defaultPrevented, true);
});

test('it hides when the focus leaves the box and its button, but not when it moves between the two', () => {
  const { input, h } = box({ clock: clock() });
  h.button.fire('click');
  h.wrap.fire('focusout', { relatedTarget: h.button });
  assert.equal(input.type, 'text', 'the focus went to the eye: still shown');
  h.wrap.fire('focusout', { relatedTarget: input });
  assert.equal(input.type, 'text', 'and back to the box');
  h.wrap.fire('focusout', { relatedTarget: new El('a') });
  assert.equal(input.type, 'password', 'to something else: hidden');
  h.button.fire('click');
  h.wrap.fire('focusout', { relatedTarget: null });
  assert.equal(input.type, 'password', 'the window lost the focus: hidden');
});

test('it hides after 30 seconds on the clock the test moves, and the timer is cancelled when it is hidden sooner', () => {
  const c = clock();
  const { input, h } = box({ clock: c });
  h.button.fire('click');
  assert.equal(c.pending(), 1);
  c.advance(E.HIDE_AFTER_MS - 1);
  assert.equal(input.type, 'text', 'one millisecond short');
  c.advance(1);
  assert.equal(input.type, 'password', 'time is up');
  assert.equal(h.button.getAttribute('aria-label'), 'Show password');
  h.button.fire('click');
  h.button.fire('click');
  assert.equal(c.pending(), 0, 'hidden by hand: no timer left');
  assert.equal(E.HIDE_AFTER_MS, 30000);
});

test('hideAll (a lock, a sign-out, the page going away) closes every eye', () => {
  const c = clock();
  const a = box({ clock: c }), b = box({ clock: c });
  a.h.button.fire('click'); b.h.button.fire('click');
  E.hideAll();
  assert.equal(a.input.type, 'password');
  assert.equal(b.input.type, 'password');
});

test('install hides every eye when the page is hidden or closed', () => {
  const d = doc(); const root = new El('html'); d.documentElement = root; d.visibilityState = 'visible';
  d.querySelectorAll = () => []; d.listeners = {}; d.addEventListener = (t, f) => { (d.listeners[t] = d.listeners[t] || []).push(f); };
  const w = { listeners: {}, addEventListener(t, f) { (this.listeners[t] = this.listeners[t] || []).push(f); } };
  E.install(d, w);
  const c = clock();
  const { input, h } = box({ clock: c });
  h.button.fire('click');
  d.visibilityState = 'hidden';
  for (const f of d.listeners.visibilitychange) f();
  assert.equal(input.type, 'password', 'the tab was hidden');
  h.button.fire('click');
  for (const f of w.listeners.pagehide) f();
  assert.equal(input.type, 'password', 'the page was closed');
});

test('the style sheet gives the button 44 px at least and no inline style is used by the script', () => {
  const css = readFileSync(new URL('../src/secreteye.css', import.meta.url), 'utf8');
  assert.match(css, /\.eye-btn \{[^}]*width: 44px[^}]*min-height: 44px/);
  const js = readFileSync(new URL('../src/secreteye.js', import.meta.url), 'utf8');
  assert.ok(!/setAttribute\(\s*["']style["']/.test(js) && !/\.style\./.test(js) && !/innerHTML/.test(js), 'the page has no inline style (CSP) and the script builds nodes, never markup');
});

test('the three web pages carry the one script: the sign-in page, the client page, the phone app', () => {
  const rs = readFileSync(new URL('../src/page.rs', import.meta.url), 'utf8');
  assert.ok(rs.includes('<script src="/secreteye.js"></script>') && rs.includes('include_str!("secreteye.css")'), 'sign-in page');
  const cp = readFileSync(new URL('../src/clientpage.rs', import.meta.url), 'utf8');
  assert.ok(cp.includes('include_str!("secreteye.js")') && cp.includes('include_str!("secreteye.css")'), 'client page');
  const app = readFileSync(new URL('../../../dist/mobile/app/index.html', import.meta.url), 'utf8');
  assert.ok(app.includes('<script src="secreteye.js"></script>') && app.includes('href="secreteye.css"') && app.includes('id="add-code" type="text" data-secret'), 'phone app');
  const apk = readFileSync(new URL('../../../dist/mobile/build-apk.sh', import.meta.url), 'utf8');
  assert.ok(apk.includes('crates/iyakki-remote/src/secreteye.js') && apk.includes('secreteye.css'), 'the APK build copies the one source');
});
