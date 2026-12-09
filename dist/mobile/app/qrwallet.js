// The phone QR wallet's pure rules (EXPERIMENTAL, F-MOB-156, D-MOB-QRWALLET-1): names, limits, the newest-first list, the lock timing and the
// refusal to save without a screen lock. No page, no Keystore here: node tests drive it (dist/mobile/test/qrwallet.test.mjs); app.js draws it and
// the Android shell (QrWallet.java) keeps the encrypted list.
'use strict';
(function (root) {
  const MAX_ITEMS = 100, MAX_BYTES = 4096, MAX_NAME = 40, AUTO_LOCK_MS = 60000;
  const utf8 = (s) => (typeof TextEncoder !== 'undefined' ? new TextEncoder().encode(s).length : Buffer.byteLength(s, 'utf8'));

  function suggestName(text) {
    const words = String(text || '').trim().split(/\s+/).filter(Boolean).slice(0, 4).join(' ');
    return words.slice(0, 30) || 'QR code';
  }
  function cleanName(name, text) {
    const n = String(name || '').replace(/\s+/g, ' ').trim().slice(0, MAX_NAME).trim();
    return n || suggestName(text);
  }
  function canAdd(list, text) {
    const t = String(text || '');
    if (!t) return { ok: false, error: 'There is nothing to save.' };
    if (utf8(t) > MAX_BYTES) return { ok: false, error: 'Too long for the wallet (4096 bytes at most).' };
    if ((list || []).length >= MAX_ITEMS) return { ok: false, error: 'The wallet is full (100 codes). Delete one first.' };
    return { ok: true };
  }
  function newId(list, now) {
    const used = new Set(list.map((x) => x.id));
    let id = 'q' + now.toString(36);
    for (let i = 1; used.has(id); i++) id = 'q' + now.toString(36) + '-' + i;
    return id;
  }
  const newestFirst = (l) => l.map((x, i) => [x, i]).sort((a, b) => b[0].at - a[0].at || b[1] - a[1]).map((p) => p[0]);
  // Expiry: an absolute time in the card (expiresAt, ms); none when the field is missing. Hours and days are exact, months and years follow the
  // calendar (UTC, a day that does not exist in the target month becomes its last day).
  const DAY = 86400000, UNITS = ['hours', 'days', 'months', 'years'];
  function expiryFrom(now, n, unit) {
    const k = typeof n === 'string' && /^\d{1,3}$/.test(n.trim()) ? Number(n) : n;
    if (typeof k !== 'number' || !Number.isInteger(k) || k < 1 || k > 999) return { ok: false, error: 'Use 1 to 999.' };
    if (!UNITS.includes(unit)) return { ok: false, error: 'Pick a unit.' };
    if (unit === 'hours') return { ok: true, at: now + k * 3600000 };
    if (unit === 'days') return { ok: true, at: now + k * DAY };
    const d = new Date(now), months = unit === 'years' ? k * 12 : k;
    const total = d.getUTCFullYear() * 12 + d.getUTCMonth() + months;
    const y = Math.floor(total / 12), m = total % 12;
    const last = new Date(Date.UTC(y, m + 1, 0)).getUTCDate();
    return { ok: true, at: Date.UTC(y, m, Math.min(d.getUTCDate(), last), d.getUTCHours(), d.getUTCMinutes(), d.getUTCSeconds(), d.getUTCMilliseconds()) };
  }
  const hasExpiry = (x) => !!x && typeof x.expiresAt === 'number';
  const isExpired = (x, now) => hasExpiry(x) && x.expiresAt <= now;
  function purgeExpired(list, now) {
    const keep = (list || []).filter((x) => !isExpired(x, now));
    return keep.length === (list || []).length ? { items: list || [], removed: 0 } : { items: keep, removed: list.length - keep.length };
  }
  function expiryLabel(x, now) {
    if (!hasExpiry(x)) return '';
    const left = x.expiresAt - now;
    if (left <= 0) return 'Expired';
    const u = (n, w) => 'Expires in ' + n + ' ' + w + (n === 1 ? '' : 's');
    if (left < DAY) return u(Math.max(1, Math.ceil(left / 3600000)), 'hour');
    const days = left / DAY;
    if (days < 30) return u(Math.ceil(days), 'day');
    if (days < 365) return u(Math.max(1, Math.round(days / 30.44)), 'month');
    return u(Math.max(1, Math.round(days / 365.25)), 'year');
  }
  function setExpiry(list, id, at) {
    return list.map((x) => {
      if (x.id !== id) return x;
      const { expiresAt, ...rest } = x;
      return typeof at === 'number' ? { ...rest, expiresAt: at } : rest;
    });
  }
  function add(list, name, text, now, expiresAt) {
    const l = list || [];
    const item = { id: newId(l, now), name: cleanName(name, text), text: String(text), at: now };
    if (typeof expiresAt === 'number') item.expiresAt = expiresAt;
    // the new one goes first, also when another has the same time
    return [item, ...newestFirst(l)];
  }
  const rename = (list, id, name) => list.map((x) => (x.id === id ? { ...x, name: cleanName(name, x.text) } : x));
  const remove = (list, id) => list.filter((x) => x.id !== id);
  function parse(s) {
    try {
      const o = JSON.parse(s);
      const items = o && Array.isArray(o.items) ? o.items : [];
      return items.filter((x) => x && typeof x.id === 'string' && typeof x.name === 'string' && typeof x.text === 'string' && typeof x.at === 'number').slice(0, MAX_ITEMS)
        .map((x) => { if (x.expiresAt === undefined || typeof x.expiresAt === 'number') return x; const { expiresAt, ...rest } = x; return rest; });
    } catch (e) { return []; }
  }
  const serialize = (list) => JSON.stringify({ v: 1, items: list });
  function shouldLock({ unlockedAt, now, hidden, lastActive }) {
    if (unlockedAt === null || unlockedAt === undefined || hidden) return true;
    return now - Math.max(unlockedAt, lastActive || 0) >= AUTO_LOCK_MS;
  }
  const saveGate = (hasLock) => (hasLock ? { ok: true } : { ok: false, message: 'Set a screen lock on this phone first.' });
  const showThumb = (unlocked) => unlocked === true;

  const api = { MAX_ITEMS, MAX_BYTES, AUTO_LOCK_MS, suggestName, cleanName, canAdd, add, rename, remove, expiryFrom, isExpired, purgeExpired, expiryLabel, setExpiry, parse, serialize, shouldLock, saveGate, showThumb };
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
  else root.IyakkiQrWallet = api;
})(typeof window !== 'undefined' ? window : globalThis);
