// What waits on each saved computer (F-MOB-28): the phone's list shows a count per computer without opening it. The count is the one the
// background watcher (F-MOB-122) last heard from that computer's own `mobile.waiting` summary; nothing is asked of the computer for this and
// nothing new is stored. Plain functions with no page, tested by test/waitcount.test.mjs.
'use strict';
(function (root) {
  const MAX = 999;
  /** The shell's `watchState()` text: a first line (the notice permission), then `address TAB fingerprint TAB state [TAB count]` lines. */
  function parse(text) {
    const lines = String(text || '').split('\n').filter(Boolean);
    const perm = lines.shift() || 'na';
    const by = new Map();
    for (const l of lines) {
      const [addr, pin, state, count] = l.split('\t');
      by.set((addr || '') + '|' + (pin || ''), { state: state || '', count });
    }
    return { perm, by };
  }
  /** The count for a computer: only a watcher that is live (watching, or paused because the phone has the computer open) has one to show. */
  function waitingFor(st, c) {
    const e = st && st.by.get((c.direct && c.direct[0] ? c.direct[0] : '') + '|' + (c.pin || ''));
    if (!e || (e.state !== 'watching' && e.state !== 'paused') || !/^-?\d+$/.test(String(e.count))) return 0;
    return Math.min(MAX, Math.max(0, parseInt(e.count, 10)));
  }
  const api = { parse, waitingFor };
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
  else root.IyakkiWaitCount = api;
})(typeof window !== 'undefined' ? window : globalThis);
