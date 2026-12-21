// The per-computer menu of the phone's page (EXPERIMENTAL, F-MOB-154, D-MOB-MENU-1): plain functions with no page, so a node test drives them
// (dist/mobile/test/computermenu.test.mjs). The Settings page and its gear are gone; what that page had per computer (Open as, how it connects, Watching,
// Forget, the addresses) is the computer's menu, drawn by app.js as radio rows like the VPN screen. What was global moved to the first screen's tiles.
'use strict';
(function (root) {
  const VP = typeof require === 'function' ? require('./vpnprofiles.js') : root.IyakkiVpnProfiles;

  /** The one small line under a computer's name on the list: how it connects, never an address list. */
  function face({ way }) {
    return 'Connects: ' + way;
  }

  const MAX_NAME = 40;
  /** A custom name: plain text, blanks collapsed and trimmed, at most 40 characters. Empty means "use the host name". */
  function cleanName(s) {
    // eslint-disable-next-line no-control-regex
    return String(s == null ? '' : s).replace(/[\u0000-\u001f\u007f\s]+/g, ' ').trim().slice(0, MAX_NAME).trim();
  }
  /** The name shown everywhere: the custom name, else the host name, else the first address. */
  function nameOf(c) {
    return cleanName(c.custom) || c.name || (c.direct && c.direct[0]) || 'Computer';
  }
  const header = nameOf;
  const bannerName = nameOf;
  /** The `name` the Mobile view asks for (the bar): the custom name, at most 40 characters. */
  function barName(c) {
    return nameOf(c).slice(0, MAX_NAME);
  }

  /** The draft of the More options sheet: a copy of the computer plus the watching switch; nothing is applied until save(). */
  function draftOf(c, watching) {
    return { c: { ...c }, watching: !!(watching && watching.on), watching0: !!(watching && watching.on) };
  }
  /** Change the draft: { name, view, connection: { profile, mode }, watching }. */
  function edit(d, ch) {
    const out = { ...d, c: { ...d.c } };
    if ('name' in ch) out.c.custom = ch.name;
    if ('view' in ch) out.c.view = ch.view === 'screen' ? 'screen' : 'mobile';
    if (ch.connection) Object.assign(out.c, VP.setComputerChoice(out.c, ch.connection.profile, ch.connection.mode));
    if ('tiles' in ch) out.c.tiles = !!ch.tiles;
    if ('watching' in ch) out.watching = !!ch.watching;
    return out;
  }
  const viewOf = (c) => (c.view === 'screen' ? 'screen' : 'mobile');
  const tilesOf = (c) => c.tiles === true;
  function isDirty(orig, d, vpn) {
    const a = VP.computerChoice(orig, vpn);
    const b = VP.computerChoice(d.c, vpn);
    return cleanName(orig.custom) !== cleanName(d.c.custom) || viewOf(orig) !== viewOf(d.c) || tilesOf(orig) !== tilesOf(d.c) || a.profile !== b.profile || a.mode !== b.mode || d.watching !== d.watching0;
  }
  /** What leaving the sheet asks: nothing unless something changed. */
  function leaveAsk(orig, d, vpn) {
    return isDirty(orig, d, vpn) ? 'Discard changes?' : '';
  }
  /** Save: the computer to store, and what to do about watching ('on', 'off' or null). The host name is never touched. */
  function save(orig, d, vpn) {
    if (!isDirty(orig, d, vpn)) return { computer: orig, watching: null, changed: false };
    const computer = { ...d.c };
    computer.tiles = tilesOf(computer);
    if (!computer.tiles && !('tiles' in orig)) delete computer.tiles;
    const n = cleanName(computer.custom);
    if (n) computer.custom = n; else delete computer.custom;
    return { computer, watching: d.watching === d.watching0 ? null : d.watching ? 'on' : 'off', changed: true };
  }

  /** The query word that asks the computer's page for the menu of the phone's tiles: only for the Mobile view (not a panel, not the Remote screen) and only when the setting is exactly on. */
  function tilesParam(c, mobile) {
    return mobile && c.tiles === true ? 'tiles=1' : '';
  }

  /** The sections of the menu, in order. `watching` is { available, on, line }: only where the shell has Watching. */
  function sections({ c, vpn, watching }) {
    const name = nameOf(c);
    const out = [];
    out.push({ id: 'name', title: 'Name', value: cleanName(c.custom), max: MAX_NAME, placeholder: c.name || '' });
    const addrs = [...(c.direct || []), ...(c.vpn || []).map((a) => a + ' (through the VPN)')];
    out.push({
      id: 'details',
      title: 'Details',
      facts: [['Host name', c.name || ''], ['Addresses', addrs.join(', ')], ['Fingerprint', String(c.pin || '').slice(0, 10)]].filter((r) => r[1]),
    });
    const view = c.view === 'screen' ? 'screen' : 'mobile';
    out.push({ id: 'openas', title: 'Open as', choices: [['mobile', 'Mobile view'], ['screen', 'Remote screen']].map(([value, label]) => ({ value, label, picked: view === value })) });
    // EXPERIMENTAL (F-MOB-181, F-MOB-188): the workspace browser and the feature browser as tiles of the Mobile view; off unless chosen
    if (view === 'mobile') out.push({ id: 'tiles', title: 'Phone tiles (experimental)', choices: [['off', 'Off'], ['on', 'Workspaces and Features tiles']].map(([value, label]) => ({ value, label, picked: tilesOf(c) === (value === 'on') })) });
    const ch = VP.computerChoice(c, vpn);
    const profiles = VP.computerProfiles(vpn);
    out.push({
      id: 'connection',
      title: 'Connection',
      choices: [{ value: '', label: 'Direct (no VPN)', picked: !ch.profile }, ...profiles.map((p) => ({ value: p.id, label: p.name, picked: ch.profile === p.id }))],
      use: ch.profile ? [['when', 'When connecting'], ['always', 'Always on']].map(([value, label]) => ({ value, label, picked: ch.mode === value })) : [],
    });
    if (watching && watching.available) {
      out.push({
        id: 'watching',
        title: 'Watching',
        on: !!watching.on,
        line: watching.line || '',
        choices: [{ value: 'off', label: 'Off', picked: !watching.on }, { value: 'on', label: 'Tell me when an agent needs me', picked: !!watching.on }],
      });
    }
    out.push({
      id: 'forget',
      title: 'Forget',
      ask: `Forget ${name}?`,
      buttons: ['Forget', 'Cancel'],
    });
    return out;
  }

  /** Where each global control of the old Settings page is now (a tile of the first screen, or the VPN screen). */
  function globalEntries() {
    return {
      scan: 'Tile: Scan a code', address: 'Tile: By address', find: 'Tile: Find computers', vpn: 'Tile: VPN profile', paste: 'Tile: Paste a link',
      qr: 'Tile: QR', clipboard: 'Tile: Clipboard', files: 'Tile: Files', radio: 'Tile: Radio', mode: 'VPN screen: Connect choice',
    };
  }

  /** The banner of a computer that did not answer: the plain next step is added on Wi-Fi. */
  function failureWords(sentence, { wifi }) {
    return wifi && /did not answer \(\d+ address/.test(sentence) ? sentence + ' Try Find computers.' : sentence;
  }

  const api = { MAX_NAME, cleanName, nameOf, header, bannerName, barName, tilesParam, draftOf, edit, isDirty, leaveAsk, save, face, sections, globalEntries, failureWords };
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
  else root.IyakkiComputerMenu = api;
})(typeof window !== 'undefined' ? window : globalThis);
