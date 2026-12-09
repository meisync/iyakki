// The phone's Radio page (EXPERIMENTAL, F-MOB-27, F-MOB-150): the look of the OS Radio (dark card, now playing, transport, a level display of
// 28 bars in the cyan-to-magenta pair), a side drawer opened by the burger button that picks a language, and the station list.
// The rules are in radio-logic.js (node tests). This file is the screen. The playing itself is unchanged: in the Android app the phone's own
// player (RadioService) plays, so the page cannot hear it and the wave is the LABELLED animated level; in a plain browser an audio element plays
// and a Web Audio analyser draws the real sound when the stream allows it (CORS), else the same labelled level.
// It uses the page's own helpers ($, el, store, shell, core, pathFacts, show) at call time, so app.js is loaded after it.
'use strict';
let stations = [];
let playing = { state: 'stopped', name: '' };

async function loadStations() {
  try {
    stations = await (await fetch('stations.json')).json();
  } catch (e) {
    stations = [];
  }
}

function myStations() {
  try {
    const l = JSON.parse(store.get('stations') || '[]');
    return Array.isArray(l) ? l.filter((x) => Array.isArray(x) && x.length === 2) : [];
  } catch (e) {
    return [];
  }
}

window.IyakkiRadioUi = (function () {
  const L = window.IyakkiRadioLogic;
  const BARS = L.BANDS;
  let drawer = L.drawerStart();
  let choice = '';
  let shown = [];
  // the browser's own player (no shell): one audio element per attempt, so a stream that does not allow analysis can be tried again plainly
  let audio = null, ctx = null, analyser = null, bytes = null, analysed = false, silentFrames = 0;
  let raf = 0, last = 0, levels = new Array(BARS).fill(0), peaks = new Array(BARS).fill(0), lastTs = 0, source = 'idle';
  let colours = null;
  const reduced = () => !!(window.matchMedia && window.matchMedia('(prefers-reduced-motion: reduce)').matches);

  // ------------------------------------------------------------------------------------------------ the list and the card
  function langOf(name) {
    for (const l of stations) if (l.stations.some(([n]) => n === name)) return l.lang;
    return '';
  }
  function chosenLabel() {
    const e = L.languageList(stations, myStations()).find((x) => x.key === choice);
    return e ? e.label : '';
  }

  function drawList() {
    const mine = choice === 'mine';
    shown = L.stationsFor(choice, stations, myStations());
    const ul = $('radio-list');
    ul.replaceChildren();
    if (!shown.length) ul.append(el('li', mine ? 'You have added no station yet.' : 'No station in this language.', 'quiet'));
    shown.forEach((s, i) => {
      const li = el('li', undefined, 'r-item');
      const on = playing.state !== 'stopped' && playing.name === s.name;
      if (on) li.className += ' playing';
      const b = el('button', undefined, 'station');
      b.type = 'button';
      b.append(el('span', s.name, 'sn'));
      if (s.lang && choice === 'all') b.append(el('span', s.lang, 'sl'));
      if (on) {
        const eq = el('span', undefined, 'eq');
        eq.setAttribute('aria-hidden', 'true');
        eq.innerHTML = '<i></i><i></i><i></i>';
        b.append(eq);
      }
      b.setAttribute('aria-label', (on ? 'Playing: ' : 'Play ') + s.name + (s.lang && choice === 'all' ? ', ' + s.lang : ''));
      b.addEventListener('click', () => radioPlay(s.name, s.url));
      li.append(b);
      if (mine) {
        const rm = el('button', 'Remove', 'rm');
        rm.type = 'button';
        rm.setAttribute('aria-label', 'Remove ' + s.name);
        rm.addEventListener('click', () => {
          const l = myStations();
          l.splice(i, 1);
          store.set('stations', JSON.stringify(l));
          drawRadio();
        });
        li.append(rm);
      }
      ul.append(li);
    });
  }

  function drawCard() {
    const active = playing.state === 'connecting' || playing.state === 'playing';
    const name = playing.name || '';
    $('radio-station').textContent = name || 'Choose a station';
    const lang = name ? langOf(name) : '';
    $('radio-sub').textContent = name ? [lang, shown.length ? 'station ' + Math.max(1, shown.findIndex((s) => s.name === name) + 1) + ' of ' + shown.length : ''].filter(Boolean).join(' · ') : chosenLabel() + (shown.length ? ' · ' + shown.length + ' stations' : '');
    const words = { connecting: 'Connecting to ', playing: 'Playing ', error: 'Could not play ' };
    $('radio-now').hidden = playing.state === 'stopped';
    $('radio-now').className = 'r-status' + (playing.state === 'error' ? ' err' : '');
    $('radio-now').textContent = (words[playing.state] || '') + playing.name + (playing.state === 'error' ? '. The station did not answer or sends something this phone cannot play.' : '');
    const pb = $('radio-play');
    pb.setAttribute('aria-label', active ? 'Stop' : 'Play');
    pb.classList.toggle('on', active);
    $('radio-play-ico').innerHTML = active ? '<rect x="7" y="7" width="10" height="10" rx="1.5" fill="currentColor"/>' : '<path d="M8 5v14l11-7z" fill="currentColor"/>';
    $('radio-card').classList.toggle('live', playing.state === 'playing');
  }

  function drawChip() {
    const label = chosenLabel();
    $('radio-chip').textContent = label + ' ▾';
    $('radio-chip').setAttribute('aria-label', 'Language: ' + label + '. Change');
  }

  // ------------------------------------------------------------------------------------------------ the drawer
  function drawLangs() {
    const all = L.languageList(stations, myStations());
    const list = L.filterLanguages(all, $('radio-find').value);
    const ul = $('radio-langs');
    ul.replaceChildren();
    if (!list.length) ul.append(el('li', 'No language matches.', 'quiet'));
    for (const x of list) {
      const li = el('li');
      const b = el('button', undefined, 'lang');
      b.type = 'button';
      b.setAttribute('role', 'radio');
      b.setAttribute('aria-checked', x.key === choice ? 'true' : 'false');
      b.dataset.key = x.key;
      b.append(el('span', x.label, 'ln'), el('span', String(x.count), 'lc'));
      b.setAttribute('aria-label', x.label + ', ' + x.count + (x.count === 1 ? ' station' : ' stations'));
      b.addEventListener('click', () => step({ type: 'choose', key: x.key }));
      li.append(b);
      ul.append(li);
    }
  }

  function step(ev) {
    const was = drawer.open;
    drawer = L.drawerStep(drawer, ev);
    if (ev.type === 'choose' && drawer.chosen) {
      choice = drawer.chosen;
      store.set('radiolang', choice);
      drawChoice();
    }
    if (was !== drawer.open) applyDrawer();
  }
  function applyDrawer() {
    const d = $('radio-drawer');
    d.classList.toggle('open', drawer.open);
    $('radio-scrim').classList.toggle('open', drawer.open);
    d.setAttribute('aria-hidden', drawer.open ? 'false' : 'true');
    $('radio-burger').setAttribute('aria-expanded', drawer.open ? 'true' : 'false');
    if (drawer.open) {
      $('radio-find').value = '';
      drawLangs();
      const cur = d.querySelector('button[aria-checked=true]') || d.querySelector('button.lang');
      setTimeout(() => (cur || d).focus(), 30);
    } else {
      $('radio-burger').focus();
    }
  }
  function back() {
    const r = L.drawerBack(drawer);
    if (!r.handled) return false;
    drawer = r.state;
    applyDrawer();
    return true;
  }
  function drawChoice() {
    drawChip();
    drawList();
    drawCard();
  }

  // ------------------------------------------------------------------------------------------------ the level display
  function palette() {
    const cs = getComputedStyle($('radio'));
    const g = (n, d) => (cs.getPropertyValue(n).trim() || d);
    colours = { a: g('--r-cyan', '#46e1ff'), b: g('--r-magenta', '#ff50be'), text: g('--r-text', '#eaedf4'), idle: g('--r-border', '#3a3f4e') };
  }
  const hex = (c) => [1, 3, 5].map((i) => parseInt(c.slice(i, i + 2), 16));
  function mixc(a, b, t) {
    const x = hex(a), y = hex(b);
    return 'rgb(' + x.map((v, i) => Math.round(v + (y[i] - v) * t)).join(',') + ')';
  }
  function paint(vals) {
    const cv = $('radio-wave');
    const g = cv.getContext('2d');
    if (!colours) palette();
    const w = cv.width, h = cv.height;
    g.clearRect(0, 0, w, h);
    const bw = w / BARS, gap = Math.max(3, bw * 0.28);
    for (let i = 0; i < BARS; i++) {
      const v = Math.min(1, Math.max(0, vals[i] || 0));
      const bh = Math.max(4, v * (h - 14));
      const x = i * bw + gap / 2, bwid = bw - gap, y = h - 4 - bh;
      const col = v > 0 ? mixc(colours.a, colours.b, i / (BARS - 1)) : colours.idle;
      if (v > 0.03) {
        g.globalAlpha = 0.16;
        g.fillStyle = col;
        g.beginPath(); g.roundRect(x - 2, y - 2, bwid + 4, bh + 4, 6); g.fill();
      }
      g.globalAlpha = v > 0 ? 1 : 0.8;
      g.fillStyle = col;
      g.beginPath(); g.roundRect(x, y, bwid, bh, 3); g.fill();
      if (v > 0.03) {
        g.globalAlpha = 0.67;
        g.fillStyle = colours.text;
        const py = h - 4 - Math.max(4, peaks[i] * (h - 14)) - 6;
        g.fillRect(x, Math.max(0, py), bwid, 2);
      }
    }
    g.globalAlpha = 1;
  }

  function sample(dt, now) {
    source = L.waveSource({ shell: !!shell, audioContext: !!analyser, state: playing.state, silentFrames });
    let next;
    if (source === 'real') {
      analyser.getByteFrequencyData(bytes);
      next = L.barsFromBytes(bytes, BARS);
      silentFrames = L.isSilent(next) ? silentFrames + 1 : 0;
      source = L.waveSource({ shell: !!shell, audioContext: true, state: playing.state, silentFrames });
    }
    if (source === 'level') next = L.levelWave(now, BARS, reduced());
    if (source === 'idle') next = new Array(BARS).fill(0);
    levels = L.smooth(levels, next, dt);
    peaks = L.smooth(peaks, levels, dt);
    for (let i = 0; i < BARS; i++) if (levels[i] > peaks[i]) peaks[i] = levels[i];
  }

  function labelWave() {
    const t = L.waveLabel(source);
    $('radio-wave-label').textContent = t;
    $('radio-wave').setAttribute('aria-label', source === 'idle' ? 'Level display, idle' : t);
  }

  function tick(ts) {
    raf = 0;
    const visible = !$('radio').hidden && !document.hidden;
    const iv = L.frameInterval({ hidden: !visible, playing: playing.state === 'playing', reduced: reduced() });
    if (!iv) {
      // nothing playing, hidden or off screen: one flat frame and no more frames (battery)
      if (visible) { sample(33, ts); levels.fill(0); peaks.fill(0); source = 'idle'; paint(levels); labelWave(); }
      return;
    }
    if (ts - last >= iv - 3) {
      sample(last ? ts - last : iv, ts);
      paint(levels);
      labelWave();
      window.IyakkiRadioFrames = (window.IyakkiRadioFrames || 0) + 1;
      last = ts;
    }
    raf = requestAnimationFrame(tick);
  }
  function loop() {
    if (!raf) { last = 0; raf = requestAnimationFrame(tick); }
  }

  // ------------------------------------------------------------------------------------------------ playing
  function stopBrowser() {
    if (!audio) return;
    audio.onerror = null;
    audio.pause();
    audio.removeAttribute('src');
    audio.load();
    audio = null;
    analyser = null;
    silentFrames = 0;
  }
  function browserPlay(c, cors) {
    stopBrowser();
    const a = new Audio();
    a.preload = 'none';
    a.volume = $('radio-vol').value / 100;
    if (cors) a.crossOrigin = 'anonymous';
    audio = a;
    silentFrames = 0;
    if (cors && (window.AudioContext || window.webkitAudioContext)) {
      try {
        ctx = ctx || new (window.AudioContext || window.webkitAudioContext)();
        const node = ctx.createMediaElementSource(a);
        analyser = ctx.createAnalyser();
        analyser.fftSize = 2048;
        analyser.smoothingTimeConstant = 0.55;
        bytes = new Uint8Array(analyser.frequencyBinCount);
        node.connect(analyser);
        analyser.connect(ctx.destination);
      } catch (e) {
        analyser = null;
      }
    }
    a.src = c.url;
    radioState('connecting', c.name);
    if (ctx && ctx.state === 'suspended') ctx.resume().catch(() => {});
    a.play().then(
      () => { if (audio === a) radioState('playing', c.name); },
      () => {
        if (audio !== a) return;
        if (cors) browserPlay(c, false); // the station allows no analysis: play it plainly, with the labelled level
        else radioState('error', c.name);
      },
    );
  }

  function play(name, url) {
    const c = core.stationCheck(name, url);
    if (!c.ok) return void ($('radio-status').textContent = c.error);
    $('radio-status').textContent = '';
    store.set('radiolast', JSON.stringify([c.name, c.url]));
    if (shell) return shell.radioPlay(c.name, c.url);
    browserPlay(c, true);
  }
  function stop() {
    if (shell) return shell.radioStop();
    stopBrowser();
    radioState('stopped', '');
  }
  function lastStation() {
    try {
      const l = JSON.parse(store.get('radiolast') || 'null');
      if (Array.isArray(l) && l.length === 2) return l;
    } catch (e) { /* none */ }
    return null;
  }
  function togglePlay() {
    if (playing.state === 'connecting' || playing.state === 'playing') return stop();
    const l = lastStation();
    const s = shown.find((x) => l && x.name === l[0]) || shown[0];
    if (s) play(s.name, s.url);
    else if (l) play(l[0], l[1]);
  }
  function skip(dir) {
    const l = lastStation();
    const s = L.neighbour(shown, playing.name || (l ? l[0] : ''), dir);
    if (s) play(s.name, s.url);
  }

  function add() {
    const c = core.stationCheck($('radio-name').value, $('radio-url').value);
    if (!c.ok) return void ($('radio-status').textContent = c.error);
    const l = myStations().filter(([, u]) => u !== c.url).slice(0, 49);
    l.push([c.name, c.url]);
    store.set('stations', JSON.stringify(l));
    $('radio-name').value = '';
    $('radio-url').value = '';
    $('radio-status').textContent = 'Added to My stations.';
    choice = 'mine';
    store.set('radiolang', 'mine');
    drawRadio();
  }

  // ------------------------------------------------------------------------------------------------ wiring
  function wire() {
    $('radio-burger').addEventListener('click', () => step({ type: 'open' }));
    $('radio-chip').addEventListener('click', () => step({ type: 'open' }));
    $('radio-scrim').addEventListener('click', () => step({ type: 'scrim' }));
    $('radio-find').addEventListener('input', drawLangs);
    $('radio-drawer').addEventListener('keydown', (e) => {
      if (e.key === 'Escape') { e.preventDefault(); step({ type: 'escape' }); return; }
      if (e.key !== 'Tab') return;
      const f = [...$('radio-drawer').querySelectorAll('button, input')];
      if (!f.length) return;
      const i = f.indexOf(document.activeElement);
      if (e.shiftKey && i <= 0) { e.preventDefault(); f[f.length - 1].focus(); } else if (!e.shiftKey && i === f.length - 1) { e.preventDefault(); f[0].focus(); }
    });
    // a swipe to the left on the drawer closes it; a swipe from the left edge of the page opens it
    let t0 = null;
    const begin = (e) => { const t = e.touches[0]; t0 = { x: t.clientX, y: t.clientY }; };
    const end = (e, kind) => {
      if (!t0) return;
      const t = e.changedTouches[0];
      const dx = t.clientX - t0.x, dy = t.clientY - t0.y;
      if (Math.abs(dx) > Math.abs(dy) * 1.5) step(kind === 'drawer' ? { type: 'swipe', dx } : { type: 'edge', x: t0.x, dx });
      t0 = null;
    };
    $('radio-drawer').addEventListener('touchstart', begin, { passive: true });
    $('radio-drawer').addEventListener('touchend', (e) => end(e, 'drawer'), { passive: true });
    $('radio').addEventListener('touchstart', (e) => { if (!drawer.open) begin(e); }, { passive: true });
    $('radio').addEventListener('touchend', (e) => { if (!drawer.open) end(e, 'page'); }, { passive: true });
    $('radio-back-top').addEventListener('click', () => show('home'));
    $('radio-back').addEventListener('click', () => show('home'));
    $('radio-path').addEventListener('change', () => {
      store.set('radiopath', $('radio-path').value);
      $('radio-path-now').textContent = (pathFacts().radio || '') + (playing.state === 'playing' ? ' It counts from the next station you start.' : '');
    });
    $('radio-play').addEventListener('click', togglePlay);
    $('radio-prev').addEventListener('click', () => skip(-1));
    $('radio-next').addEventListener('click', () => skip(1));
    $('radio-add').addEventListener('click', add);
    $('radio-vol').addEventListener('input', () => { if (audio) audio.volume = $('radio-vol').value / 100; });
    $('radio-phonevol').addEventListener('click', () => shell && shell.volume && shell.volume());
    document.addEventListener('visibilitychange', () => { if (!document.hidden) loop(); });
    if (window.matchMedia) {
      const q = window.matchMedia('(prefers-color-scheme: dark)');
      if (q.addEventListener) q.addEventListener('change', () => { colours = null; });
    }
    if (shell && shell.radioNow) {
      const now = shell.radioNow();
      const cut = now.indexOf('\n');
      if (cut > 0) playing = { state: now.slice(0, cut), name: now.slice(cut + 1) };
    }
  }

  function draw() {
    const phone = !!(shell && shell.volume);
    $('radio-vol').hidden = phone;
    $('radio-phonevol').hidden = !phone;
    $('radio-path').value = store.get('radiopath') === 'vpn' ? 'vpn' : 'direct';
    { const f = pathFacts(); $('radio-path-now').textContent = (f.radio || '') + (f.bypass === 'refused' ? ' ' + NO_BYPASS : ''); }
    choice = L.resolveChoice(store.get('radiolang'), L.languageList(stations, myStations()), stations);
    drawer = L.drawerStart();
    $('radio-drawer').classList.remove('open');
    $('radio-scrim').classList.remove('open');
    $('radio-burger').setAttribute('aria-expanded', 'false');
    colours = null;
    drawChoice();
    loop();
  }
  function redrawState() {
    drawList();
    drawCard();
    loop();
  }

  return { wire, draw, redrawState, back, play, stop, state: () => ({ choice, open: drawer.open, source, shown: shown.length }) };
})();

function drawRadio() { window.IyakkiRadioUi.draw(); }
function radioState(state, name) {
  playing = { state, name: name || playing.name };
  if (!$('radio').hidden) window.IyakkiRadioUi.redrawState();
}
function radioPlay(name, url) { window.IyakkiRadioUi.play(name, url); }
function radioStop() { window.IyakkiRadioUi.stop(); }
function radioWire() { window.IyakkiRadioUi.wire(); }
