// Watching on the app's page (EXPERIMENTAL, F-MOB-122, F-MOB-123): per saved computer, a row that says whether the phone is kept watching it in the
// background (to tell the person when an agent needs them) and switches it on or off. OFF until the person switches it on, with the consent text first.
// The service itself is Android's (WatchService); this file only asks the shell. Small hooks in app.js: `IyakkiWatchUi.row(c, redraw)` in the
// computer's list entry, and `IyakkiApp.watchOpen` which a tap on a notice calls.
'use strict';
(function () {
  const shell = window.IyakkiShell || null;
  if (!shell || !shell.watchState) return; // a browser test, or an older shell: no Watching, nothing shown
  const mk = (tag, text, cls) => { const e = document.createElement(tag); if (text !== undefined) e.textContent = text; if (cls) e.className = cls; return e; };
  const WORDS = {
    connecting: 'connecting', watching: 'watching', reconnecting: 'reconnecting (the computer or the network is not reachable now)', paused: 'paused while you have this computer open',
    signin: 'signed out: open this computer and sign in again', stopped: 'stopped: see the notice', off: 'off',
  };

  function states() {
    const lines = String(shell.watchState() || '').split('\n').filter(Boolean);
    const perm = lines.shift() || 'na';
    const by = new Map(lines.map((l) => { const [a, p, s] = l.split('\t'); return [a + '|' + p, s]; }));
    return { perm, by };
  }
  const keyOf = (c) => (c.direct && c.direct[0] ? c.direct[0] : '') + '|' + (c.pin || '');
  const words = (st, c) => {
    const s = st.by.get(keyOf(c));
    return 'Watching: ' + (s ? WORDS[s] || s : 'off') + (s && st.perm === 'denied' ? '. Android is not letting this app show notices: switch them on in the phone\'s settings for this app.' : '');
  };

  function consent(c, done) {
    const name = c.name || (c.direct && c.direct[0]) || 'Computer';
    const box = document.getElementById('csheet-box');
    document.getElementById('csheet-title').textContent = 'Watch ' + name + '?';
    const ask = document.getElementById('csheet-ask');
    ask.textContent = shell.watchConsent ? shell.watchConsent() : '';
    ask.hidden = false;
    document.getElementById('csheet-facts').replaceChildren();
    const close = () => { document.getElementById('csheet').hidden = true; };
    const b = (label, fn, cls) => { const e = mk('button', label, cls); e.type = 'button'; e.addEventListener('click', fn); return e; };
    document.getElementById('csheet-buttons').replaceChildren(
      b('Switch watching on', () => { close(); shell.watchSet(name, c.direct[0], c.pin || '', true); done(); }, 'main'),
      b('Cancel', close),
    );
    document.getElementById('csheet-back').onclick = close;
    document.getElementById('csheet').hidden = false;
    const first = box.querySelector('button');
    if (first) first.focus();
  }

  /** The row of one computer's entry: the state in words and the one button. `redraw` is the list's own redraw. */
  function row(c, redraw) {
    const wrap = mk('div', undefined, 'watchrow');
    const line = mk('span', '', 'quiet');
    const btn = mk('button', '');
    btn.type = 'button';
    const paint = () => {
      const st = states();
      const on = st.by.has(keyOf(c));
      line.textContent = words(st, c) + '. ';
      btn.textContent = on ? 'Switch watching off' : 'Tell me when an agent needs me...';
      btn.onclick = on ? () => { shell.watchSet(c.name || c.direct[0], c.direct[0], c.pin || '', false); paint(); } : () => consent(c, () => { paint(); });
    };
    paint();
    // the service's state changes by itself (connected, reconnecting): the words follow while the row is on the screen
    const timer = setInterval(() => { if (!wrap.isConnected) clearInterval(timer); else paint(); }, 4000);
    wrap.append(line, btn);
    return wrap;
  }

  /** A tap on a notice asked for a computer: open it (in the Mobile view, where the agents waiting for the person come first). */
  function open() {
    const t = String(shell.takeOpen ? shell.takeOpen() : '');
    if (!t) return;
    const [addr, pin] = t.split('\t');
    const c = (typeof computers === 'function' ? computers() : []).find((x) => (x.direct || []).includes(addr) && (x.pin || '') === (pin || ''));
    if (c && typeof connect === 'function') connect(c, '');
  }

  /** For the computer's menu: is it watched, and the state in words. */
  function info(c) {
    const st = states();
    return { on: st.by.has(keyOf(c)), line: words(st, c) };
  }
  function off(c) { shell.watchSet(c.name || c.direct[0], c.direct[0], c.pin || '', false); }

  window.IyakkiWatchUi = { row, open, words, states, info, off, consent };
  window.IyakkiApp = window.IyakkiApp || {};
  window.IyakkiApp.watchOpen = open;
  // the app was started by a tap on a notice: the saved computers are read by now
  setTimeout(open, 900);
}());
