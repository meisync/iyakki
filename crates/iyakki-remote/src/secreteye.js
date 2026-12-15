// The eye on a secret text box: ONE behaviour for every password box of the IYAKKI web pages (the sign-in page, the client page's sign-in and
// vault prompt, the phone app). Plain JS, no library, no inline style (the page's content security policy has none).
//   - hidden by default; a tap or click (Enter or Space on the focused button) shows the text, the next one hides it
//   - it hides again when the box loses the focus, when the page is hidden or closed, on `hideAll()` (a lock, a sign-out) and after 30 seconds
//   - the button is named "Show password" or "Hide password" and is 44 px wide at least (secreteye.css)
// The time comes from an injected clock (`now`, `after`, `cancel`), so a test moves it by hand. `autocomplete` and every other attribute of the
// box stay as the page wrote them; only `type` goes between password and text.
(function (root, make) {
  const api = make();
  if (typeof module === "object" && module.exports) module.exports = api;
  if (root) {
    root.IyakkiSecretEye = api;
    if (root.document) api.install(root.document, root);
  }
})(typeof window !== "undefined" ? window : null, function () {
  "use strict";
  const HIDE_AFTER_MS = 30000;
  const SHOW = "Show password";
  const HIDE = "Hide password";
  const SVG = "http://www.w3.org/2000/svg";
  const realClock = {
    now: () => Date.now(),
    after: (ms, fn) => setTimeout(fn, ms),
    cancel: (h) => clearTimeout(h),
  };
  const all = new Set();

  // the state of one eye: pure, on a clock
  function createEye(clock) {
    clock = clock || realClock;
    let at = null, timer = null;
    const eye = {
      onchange: null,
      shown() {
        if (at !== null && clock.now() - at >= HIDE_AFTER_MS) eye.hide();
        return at !== null;
      },
      name() { return eye.shown() ? HIDE : SHOW; },
      show() {
        if (at !== null) return;
        at = clock.now();
        timer = clock.after(HIDE_AFTER_MS, () => { timer = null; eye.hide(); });
        if (eye.onchange) eye.onchange(true);
      },
      hide() {
        if (timer !== null) { clock.cancel(timer); timer = null; }
        if (at === null) return;
        at = null;
        if (eye.onchange) eye.onchange(false);
      },
      toggle() { if (eye.shown()) eye.hide(); else eye.show(); return at !== null; },
    };
    return eye;
  }

  // the picture: an eye, with a slash while the text is shown
  function icon(doc, open) {
    const s = doc.createElementNS(SVG, "svg");
    s.setAttribute("viewBox", "0 0 24 24");
    s.setAttribute("width", "22");
    s.setAttribute("height", "22");
    s.setAttribute("aria-hidden", "true");
    s.setAttribute("focusable", "false");
    const add = (tag, attrs) => { const e = doc.createElementNS(SVG, tag); for (const k in attrs) e.setAttribute(k, attrs[k]); s.appendChild(e); };
    add("path", { d: "M1.5 12C4 7 8 5 12 5s8 2 10.5 7C20 17 16 19 12 19S4 17 1.5 12z", fill: "none", stroke: "currentColor", "stroke-width": "1.8", "stroke-linejoin": "round" });
    add("circle", { cx: "12", cy: "12", r: "3.2", fill: "currentColor" });
    if (open) add("path", { d: "M4 20L20 4", fill: "none", stroke: "currentColor", "stroke-width": "2", "stroke-linecap": "round" });
    return s;
  }

  // put an eye at the right end inside a password box (the box stays the same element, keeps its id and attributes)
  function attach(input, env) {
    if (!input || input.__secretEye) return input && input.__secretEye;
    env = env || {};
    const doc = env.document || input.ownerDocument;
    const eye = createEye(env.clock);
    input.className = (String(input.className || "") + " eye-input").trim();
    const wrap = doc.createElement("span");
    wrap.className = "eye-wrap";
    input.parentNode.insertBefore(wrap, input);
    wrap.appendChild(input);
    const btn = doc.createElement("button");
    btn.setAttribute("type", "button");
    btn.className = "eye-btn";
    wrap.appendChild(btn);
    const paint = () => {
      const on = eye.shown();
      input.type = on ? "text" : "password";
      btn.setAttribute("aria-label", on ? HIDE : SHOW);
      btn.setAttribute("title", on ? HIDE : SHOW);
      btn.setAttribute("aria-pressed", on ? "true" : "false");
      while (btn.firstChild) btn.removeChild(btn.firstChild);
      btn.appendChild(icon(doc, on));
    };
    eye.onchange = paint;
    // a press on the button must not take the focus from the box (the box would lose it, and so hide the text before the click)
    btn.addEventListener("pointerdown", (e) => e.preventDefault());
    btn.addEventListener("mousedown", (e) => e.preventDefault());
    btn.addEventListener("click", () => { eye.toggle(); paint(); });
    // the focus leaves the box and its button: hide again
    wrap.addEventListener("focusout", (e) => { if (!e.relatedTarget || !wrap.contains(e.relatedTarget)) eye.hide(); });
    paint();
    const handle = { eye, input, button: btn, wrap, hide: () => eye.hide() };
    input.__secretEye = handle;
    all.add(handle);
    return handle;
  }

  // every password box (or box marked `data-secret`) under `root`
  function attachAll(rootEl, env) {
    const found = rootEl.querySelectorAll('input[type="password"], input[data-secret]');
    const out = [];
    for (const i of found) out.push(attach(i, env));
    return out;
  }

  // a lock, a sign-out, the page going away: every eye closes
  function hideAll() { for (const h of all) h.hide(); }

  function install(doc, win) {
    attachAll(doc);
    doc.addEventListener("visibilitychange", () => { if (doc.visibilityState === "hidden") hideAll(); });
    if (win && win.addEventListener) win.addEventListener("pagehide", hideAll);
    if (typeof MutationObserver === "function" && doc.documentElement) {
      new MutationObserver(() => attachAll(doc)).observe(doc.documentElement, { childList: true, subtree: true });
    }
  }

  return { HIDE_AFTER_MS, SHOW, HIDE, createEye, attach, attachAll, hideAll, install };
});
