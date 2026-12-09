// The phone Radio page's pure rules (EXPERIMENTAL, F-MOB-150): the language list with counts, the filter, the remembered choice, the side drawer's
// state machine (Back closes it first), the waveform's bars and smoothing, and the decision between the real analyser and the labelled
// animated level. No page, no audio here: node tests drive it (dist/mobile/test/radio.test.mjs); radio.js draws it.
'use strict';
(function (root) {
  const BANDS = 28; // the same number of bars as the OS Radio's level display (iyakki-agent radio BANDS)
  const DECAY = 0.035; // the OS display's fall per tick; here per 1/60 s so the speed does not depend on the frame rate
  const SILENT_FRAMES = 90; // 3 s at 30 fps of an analyser that reads zero while the station plays: it cannot hear this stream
  const SWIPE_CLOSE = 60, EDGE_X = 24, EDGE_OPEN = 60;

  const listOf = (v) => (Array.isArray(v) ? v : []);

  // [{key, label, count}]: All languages, My stations, then the languages with the most stations first (then by name)
  function languageList(data, mine) {
    const langs = [];
    for (const l of listOf(data)) {
      if (l && typeof l.lang === 'string' && l.lang && Array.isArray(l.stations)) langs.push({ key: l.lang, label: l.lang, count: l.stations.length });
    }
    langs.sort((a, b) => b.count - a.count || a.label.localeCompare(b.label));
    const total = langs.reduce((n, l) => n + l.count, 0);
    return [{ key: 'all', label: 'All languages', count: total }, { key: 'mine', label: 'My stations', count: listOf(mine).length }, ...langs];
  }

  // typing a word shows only the languages that contain it (the two fixed rows go while a word is typed)
  function filterLanguages(list, query) {
    const q = String(query || '').trim().toLowerCase();
    if (!q) return list.slice();
    return list.filter((x) => x.key !== 'all' && x.key !== 'mine' && x.label.toLowerCase().includes(q));
  }

  function stationsFor(key, data, mine) {
    if (key === 'mine') return listOf(mine).map(([name, url]) => ({ name, url, lang: '' }));
    const out = [];
    for (const l of listOf(data)) {
      if (!l || !Array.isArray(l.stations)) continue;
      if (key === 'all' || l.lang === key) for (const [name, url] of l.stations) out.push({ name, url, lang: l.lang });
    }
    return out;
  }

  // the remembered key if it is still in the list, else the first language of the data (as before this page), else My stations
  function resolveChoice(stored, list, data) {
    if (stored && list.some((x) => x.key === stored)) return stored;
    const first = listOf(data).find((l) => l && l.lang && Array.isArray(l.stations));
    return first ? first.lang : 'mine';
  }

  // ---- the drawer: { open, chosen }, never changed in place
  const drawerStart = () => ({ open: false, chosen: null });
  function drawerStep(s, ev) {
    switch (ev.type) {
      case 'open': return { ...s, open: true };
      case 'close': case 'scrim': case 'escape': return { ...s, open: false };
      case 'choose': return { open: false, chosen: ev.key };
      case 'swipe': return s.open && ev.dx <= -SWIPE_CLOSE ? { ...s, open: false } : s;
      case 'edge': return !s.open && ev.x <= EDGE_X && ev.dx >= EDGE_OPEN ? { ...s, open: true } : s;
      default: return s;
    }
  }
  // the phone's Back: closes the drawer when it is open (handled), else is not handled and the page goes up
  function drawerBack(s) {
    return s.open ? { state: { ...s, open: false }, handled: true } : { state: s, handled: false };
  }

  // ---- the waveform
  // Bytes of an AnalyserNode (getByteFrequencyData) to `count` bars, 0 to 1, low pitch first, on a log scale; bin 0 (no pitch) is left out.
  function barsFromBytes(bytes, count) {
    if (!(count > 0)) return [];
    const out = new Array(count).fill(0);
    const n = bytes ? bytes.length : 0;
    if (n < 2) return out;
    for (let i = 0; i < count; i++) {
      const lo = Math.max(1, Math.floor(Math.pow(n - 1, i / count)));
      const hi = Math.min(n, Math.max(lo + 1, Math.floor(Math.pow(n - 1, (i + 1) / count)) + (i === count - 1 ? 1 : 0)));
      let m = 0;
      for (let b = lo; b < hi; b++) if (bytes[b] > m) m = bytes[b];
      out[i] = Math.pow(m / 255, 1.2);
    }
    return out;
  }
  // up at once, down slowly by the time passed
  function smooth(prev, next, dtMs) {
    const fall = (DECAY * Math.max(0, dtMs)) / (1000 / 60);
    return next.map((v, i) => {
      const p = prev && prev[i] !== undefined ? prev[i] : 0;
      return v >= p ? v : Math.max(v, p - fall);
    });
  }
  const isSilent = (levels) => !levels.some((v) => v > 0.02);

  // 'real' (the analyser hears the stream), 'level' (animated, said to be so) or 'idle' (nothing plays, a flat wave)
  function waveSource(f) {
    if (f.state !== 'playing') return 'idle';
    if (f.shell || !f.audioContext) return 'level'; // the phone's own player is native: the page cannot hear it
    if (f.silentFrames >= SILENT_FRAMES) return 'level'; // a stream from another site without permission reads as silence
    return 'real';
  }
  function waveLabel(src) {
    if (src === 'real') return 'Live wave of the sound';
    if (src === 'level') return 'Animated level: it shows that the station plays, not the sound itself';
    return '';
  }
  // the animated level: a moving shape, bass bars taller; `still` (reduced motion) freezes it
  function levelWave(tMs, count, still) {
    const t = still ? 0 : tMs;
    const out = [];
    for (let i = 0; i < count; i++) {
      const slope = 1 - (i / count) * 0.55;
      const v = (0.42 + 0.26 * Math.sin(t / 230 + i * 0.83) + 0.14 * Math.sin(t / 97 + i * 1.7)) * slope;
      out.push(Math.min(1, Math.max(0, v)));
    }
    return out;
  }
  // ms between frames; 0 = draw nothing (hidden page, or nothing plays)
  function frameInterval(f) {
    if (f.hidden || !f.playing) return 0;
    return f.reduced ? 500 : 33;
  }

  // Previous and Next on the shown list, wrapping; an unknown name goes to the first
  function neighbour(list, name, step) {
    if (!list.length) return null;
    const i = list.findIndex((s) => s.name === name);
    if (i < 0) return list[0];
    return list[(i + step + list.length) % list.length];
  }

  const api = { BANDS, SILENT_FRAMES, languageList, filterLanguages, stationsFor, resolveChoice, drawerStart, drawerStep, drawerBack, barsFromBytes, smooth, isSilent, waveSource, waveLabel, levelWave, frameInterval, neighbour };
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
  else root.IyakkiRadioLogic = api;
})(typeof window !== 'undefined' ? window : globalThis);
