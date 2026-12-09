// One tap, one thing (EXPERIMENTAL, F-MOB-156, OWNER-BUGS #35, KI-6004): the SDK-drawn Home answers a tile on the lift of the finger and shows the
// tile's page at once; the click the browser makes after that lift then landed on the button under the finger on the new page (the QR tile opened
// Scan or the Wallet lock prompt as well). For a short time after the page was left from the SDK Home, a click from a finger is swallowed in the
// capture phase. Clicks the page makes itself (isTrusted false) and later taps are untouched. Rules in plain functions: dist/mobile/test/tapguard.test.mjs.
'use strict';
(function (root) {
  // the same quiet time as the sheet's dim part (app.js, 600 ms), a little less: a person cannot tap again that fast on purpose
  const QUIET_MS = 500;

  function install(doc, now) {
    let until = -1;
    doc.addEventListener('click', (ev) => {
      if (ev.isTrusted === false || now() > until) return;
      ev.stopPropagation();
      if (ev.stopImmediatePropagation) ev.stopImmediatePropagation();
      ev.preventDefault();
    }, true);
    return {
      // the page changes from `from` to `to`: only the way out of the SDK Home opens the quiet time
      shown(from, to) { if (from === 'phome' && to !== 'phome') until = now() + QUIET_MS; },
    };
  }

  const api = { QUIET_MS, install };
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
  else root.IyakkiTapGuard = api;
})(typeof window !== 'undefined' ? window : globalThis);
