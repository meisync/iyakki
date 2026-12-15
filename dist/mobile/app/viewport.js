// The app's own page keeps its own scale (EXPERIMENTAL, F-MOB-154, OWNER-BUGS #19, KI-5954): never user-zoomable, never wider than the screen. Plain
// functions with no page for the rules (dist/mobile/test/viewport.test.mjs); `enforce` applies them to the page and is called when the page starts, when
// the Remote screen closes, when the window is resized or turned, and when the app comes back to the front.
'use strict';
(function (root) {
  const CONTENT = 'width=device-width, initial-scale=1, minimum-scale=1, maximum-scale=1, user-scalable=no, viewport-fit=cover';

  /** True when a viewport meta content already pins the page: device width, scale 1, no zoom. */
  function metaOk(content) {
    const m = {};
    for (const part of String(content == null ? '' : content).split(/[,;]/)) {
      const [k, v] = part.split('=').map((s) => s.trim().toLowerCase());
      if (k) m[k] = v;
    }
    return m.width === 'device-width' && m['initial-scale'] === '1' && m['maximum-scale'] === '1' && (m['user-scalable'] === 'no' || m['user-scalable'] === '0');
  }

  /**
   * Whether the page's scale or width is wrong now. `innerWidth` and `screenWidth` are in CSS pixels, `scale` is the visual viewport's scale,
   * `scrollWidth` is the document's width.
   */
  function needsFix({ innerWidth, screenWidth, scale, scrollWidth }) {
    const eps = 1.5;
    if (Math.abs((scale == null ? 1 : scale) - 1) > 0.001) return true;
    if (screenWidth > 0 && Math.abs(innerWidth - screenWidth) > eps) return true;
    if (scrollWidth != null && scrollWidth > innerWidth + eps) return true;
    return false;
  }

  /** Put the page back: pin the viewport meta (written again, so the web view reads it anew), go to the left edge. Returns whether it had to fix anything. */
  function enforce(win) {
    const doc = win.document;
    let meta = doc.querySelector('meta[name=viewport]');
    if (!meta) {
      meta = doc.createElement('meta');
      meta.name = 'viewport';
      doc.head.appendChild(meta);
    }
    const vv = win.visualViewport;
    const bad = needsFix({ innerWidth: win.innerWidth, screenWidth: win.screen && win.screen.width, scale: vv ? vv.scale : 1, scrollWidth: doc.documentElement.scrollWidth });
    if (bad || !metaOk(meta.getAttribute('content'))) {
      meta.setAttribute('content', 'width=device-width, initial-scale=1');
      meta.setAttribute('content', CONTENT);
    }
    if (win.scrollX) win.scrollTo(0, win.scrollY);
    return bad;
  }

  function start(win) {
    const again = () => enforce(win);
    win.addEventListener('resize', again);
    win.addEventListener('orientationchange', again);
    win.addEventListener('pageshow', again);
    win.document.addEventListener('visibilitychange', again);
    if (win.visualViewport) win.visualViewport.addEventListener('resize', again);
    // a pinch on the page is never a zoom (a second finger's gesture is cancelled; the web view's own zoom is switched off by the shell as well)
    win.document.addEventListener('gesturestart', (e) => e.preventDefault());
    again();
  }

  const api = { CONTENT, metaOk, needsFix, enforce, start };
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
  else root.IyakkiViewport = api;
})(typeof window !== 'undefined' ? window : globalThis);
