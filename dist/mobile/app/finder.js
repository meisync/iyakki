// Find computers on this network (EXPERIMENTAL, F-MOB-60): the phone's side. The same rules as crates/iyakki-mobile-proto/src/discover.rs, written
// here in plain JavaScript because they run in the app's page (the page has no sockets: the shell makes each look, and re-checks the address).
// Private ranges only (10/8, 172.16/12, 192.168/16), at most 1022 hosts, 32 looks at once, 1500 ms each, a cancel that stops soon, one plain
// request that carries no credential. The look is passed in as `probe(host, port)` so a node test drives this with a pretend network.
'use strict';
(function (root) {
  const MAX_HOSTS = 1024, PARALLEL = 32, TIMEOUT_MS = 1500, DEFAULT_PORT = 8443, MAX_NAME = 40;

  const ipNum = (s) => {
    const m = /^(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})$/.exec(s);
    if (!m) return null;
    const o = m.slice(1).map(Number);
    if (o.some((x) => x > 255)) return null;
    return ((o[0] << 24) | (o[1] << 16) | (o[2] << 8) | o[3]) >>> 0;
  };
  const ipText = (n) => [n >>> 24, (n >>> 16) & 255, (n >>> 8) & 255, n & 255].join('.');
  const isPrivateNum = (n) => {
    const a = n >>> 24, b = (n >>> 16) & 255;
    return a === 10 || (a === 172 && b >= 16 && b <= 31) || (a === 192 && b === 168);
  };
  const isPrivate = (s) => { const n = ipNum(s); return n !== null && isPrivateNum(n); };

  // 'a.b.c.d/n' and nothing else; host bits are cleared. Returns { net, prefix } or null.
  function parseCidr(text) {
    const m = /^([0-9.]+)\/(\d{1,2})$/.exec(text);
    if (!m) return null;
    const ip = ipNum(m[1]), prefix = Number(m[2]);
    if (ip === null || prefix > 32) return null;
    const mask = prefix === 0 ? 0 : (0xffffffff << (32 - prefix)) >>> 0;
    return { net: (ip & mask) >>> 0, prefix };
  }
  const cidrText = (c) => ipText(c.net) + '/' + c.prefix;

  // The hosts of a range, or an error word: 'private' (not a private range) or 'big' (more than 1022 hosts).
  function hosts(c) {
    const size = 2 ** (32 - c.prefix);
    const last = c.net + size - 1;
    if (!isPrivateNum(c.net) || !isPrivateNum(last >>> 0)) return { error: 'private' };
    const first = c.prefix >= 31 ? c.net : c.net + 1;
    const count = c.prefix >= 31 ? size : size - 2;
    if (count > MAX_HOSTS) return { error: 'big' };
    const out = [];
    for (let i = 0; i < count; i++) out.push(ipText(first + i));
    return { hosts: out };
  }

  const ERRORS = {
    range: 'That is not a network range. Write it like 192.168.1.0/24.',
    private: 'Only private networks are looked at (10.x.x.x, 172.16.x.x to 172.31.x.x, 192.168.x.x): never the internet.',
    big: 'That is too many addresses to look at (the most is 1022: a /22 or smaller).',
    nothing: 'There is no network to look at.',
  };

  // "10.8.0.0/24, 192.168.1.0/24" -> { ranges } or { error }
  function parseRanges(text) {
    const parts = String(text || '').split(',').map((s) => s.trim()).filter(Boolean);
    if (!parts.length) return { error: ERRORS.nothing };
    const ranges = [];
    for (const p of parts) {
      const c = parseCidr(p);
      if (!c) return { error: ERRORS.range };
      const h = hosts(c);
      if (h.error) return { error: ERRORS[h.error] };
      ranges.push(c);
    }
    let n = 0;
    const seen = new Set();
    for (const r of ranges) for (const h of hosts(r).hosts) if (!seen.has(h)) { seen.add(h); n++; }
    if (n > MAX_HOSTS) return { error: ERRORS.big };
    return { ranges };
  }

  // The /24 of each private address (the order given, no doubles).
  function rangesOfAddresses(addrs) {
    const out = [];
    for (const a of addrs) {
      const n = ipNum(a);
      if (n === null || !isPrivateNum(n)) continue;
      const c = { net: (n & 0xffffff00) >>> 0, prefix: 24 };
      if (!out.some((x) => x.net === c.net && x.prefix === c.prefix)) out.push(c);
    }
    return out;
  }

  // ---- one range as From and To, and which range to offer first (owner 2026-12-06; the same rules as discover.rs) ----
  const block = (n) => { if (!isPrivateNum(n)) return 0; const a = n >>> 24; return a === 10 ? 1 : a === 172 ? 2 : 3; };
  const spanText = (s) => ipText(s.from) + ' to ' + ipText(s.to);
  // From and To as typed -> { span } or { error }: plain dotted addresses, one private block, From not after To.
  function parseSpan(from, to) {
    const read = (t) => (/^[0-9.]+$/.test(t) ? ipNum(t) : null);
    const f = read(String(from)), t = read(String(to));
    if (f === null || t === null) return { error: ERRORS.range };
    if (!block(f) || block(f) !== block(t)) return { error: ERRORS.private };
    if (f > t) return { error: 'From must not be after To.' };
    return { span: { from: f, to: t } };
  }
  // The hosts of a span (own address left out), or { error: 'big' } past 1024.
  function spanHosts(span, skip) {
    if (span.to - span.from >= MAX_HOSTS) return { error: ERRORS.big };
    const own = skip ? ipNum(skip) : null;
    const out = [];
    for (let n = span.from; n <= span.to; n++) if (n !== own) out.push(ipText(n));
    return { hosts: out };
  }
  // The /24 of an address from .2 to .254 (not the network, the gateway at .1 or the broadcast address), or null for a public address.
  function defaultSpan(addr) {
    const n = ipNum(addr);
    if (n === null || !isPrivateNum(n)) return null;
    const net = (n & 0xffffff00) >>> 0;
    return { from: net + 2, to: net + 254 };
  }
  const MAX_CANDIDATES = 4;
  // Ranges to offer, best first: a saved computer's /24, a private route the VPN pushed (/22 to /30), the Wi-Fi's /24, the tunnel's /24.
  // src = { saved: [addr], routes: ['net/prefix'], wifi: [addr], tunnel: [addr] }. Each /24 once, under its first reason.
  function candidates(src) {
    const out = [];
    const add = (own, why, words) => {
      const span = defaultSpan(own);
      if (span && out.length < MAX_CANDIDATES && !out.some((c) => c.span.from === span.from)) out.push({ span, why, words });
    };
    for (const a of src.saved || []) add(a, 'saved', 'around your saved computer ' + a);
    for (const r of src.routes || []) {
      const c = parseCidr(r);
      if (c && c.prefix >= 22 && c.prefix <= 30 && isPrivateNum(c.net)) add(ipText(c.net), 'route', 'the network ' + cidrText(c) + ' that the VPN adds');
    }
    for (const a of src.wifi || []) add(a, 'wifi', "this phone's Wi-Fi network (" + a + ')');
    for (const a of src.tunnel || []) add(a, 'tunnel', "the VPN tunnel's own network (" + a + ')');
    return out;
  }

  const plain = (s) => String(s).replace(/[\u0000-\u001f\u007f<>&"']/g, ' ').split(/\s+/).filter(Boolean).join(' ').slice(0, MAX_NAME);

  // The five facts of an answer, or null. Unknown members are ignored.
  function parseAnswer(text) {
    if (typeof text !== 'string' || !text.length || text.length > 2048) return null;
    let v;
    try { v = JSON.parse(text); } catch { return null; }
    if (!v || typeof v !== 'object' || Array.isArray(v)) return null;
    const name = typeof v.name === 'string' ? plain(v.name) : '';
    if (v.product !== 'IYAKKI' || !name || typeof v.fingerprint !== 'string' || !/^[0-9a-f]{64}$/.test(v.fingerprint)) return null;
    return { name, version: typeof v.version === 'string' ? plain(v.version) : '', fingerprint: v.fingerprint, clients: v.clients === true };
  }
  const shortFingerprint = (fp) => (/^[0-9a-fA-F]{64}$/.test(fp) ? fp.slice(0, 12).toLowerCase().match(/../g).join(':') : '');

  // Look at every host of `ranges` on every port: at most PARALLEL at once, `cancel.cancelled` is looked at before each look.
  // `probe(host, port)` resolves to the answer's text or ''. Resolves { found, probed, cancelled }.
  async function scan({ probe, ranges, hosts: list, ports, cancel, onProgress, parallel = PARALLEL }) {
    if (list) {
      if (!list.length || !ports || !ports.length || ports.some((p) => !(p >= 1 && p <= 65535))) return { error: ERRORS.nothing };
      if (list.some((h) => !isPrivate(h))) return { error: ERRORS.private };
      if (list.length > MAX_HOSTS) return { error: ERRORS.big };
      ranges = [];
    }
    if (!list && (!ranges || !ranges.length || !ports || !ports.length || ports.some((p) => !(p >= 1 && p <= 65535)))) return { error: ERRORS.nothing };
    const all = [];
    const seen = new Set();
    if (list) for (const h of list) if (!seen.has(h)) { seen.add(h); all.push(h); }
    for (const r of ranges) {
      const h = hosts(r);
      if (h.error) return { error: ERRORS[h.error] };
      for (const x of h.hosts) if (!seen.has(x)) { seen.add(x); all.push(x); }
    }
    if (all.length > MAX_HOSTS) return { error: ERRORS.big };
    const jobs = [];
    for (const h of all) for (const p of ports) jobs.push([h, p]);
    let next = 0, done = 0;
    const found = [];
    const worker = async () => {
      for (;;) {
        if (cancel && cancel.cancelled) return;
        const i = next++;
        if (i >= jobs.length) return;
        const [host, port] = jobs[i];
        let text = '';
        try { text = await probe(host, port); } catch { text = ''; }
        const a = parseAnswer(text);
        if (a) found.push({ addr: host + ':' + port, ...a });
        done++;
        if (onProgress) onProgress({ done, total: jobs.length });
      }
    };
    await Promise.all(Array.from({ length: Math.min(parallel, jobs.length) }, worker));
    found.sort((a, b) => (ipNum(a.addr.split(':')[0]) - ipNum(b.addr.split(':')[0])) || (Number(a.addr.split(':')[1]) - Number(b.addr.split(':')[1])));
    return { found, probed: done, cancelled: !!(cancel && cancel.cancelled) && done < jobs.length };
  }

  function resultSentence(r) {
    const n = r.found.length;
    const found = n === 1 ? 'Found 1 computer.' : 'Found ' + n + ' computers.';
    if (r.cancelled) return n ? 'Stopped. ' + found : 'Stopped. Nothing found yet.';
    return n ? found : 'None found: is the VPN routing your home network? Check the address range, that the computer is on, and that Connect a client is switched on there.';
  }

  const api = { MAX_HOSTS, PARALLEL, TIMEOUT_MS, DEFAULT_PORT, ERRORS, isPrivate, parseCidr, cidrText, hosts, parseRanges, parseSpan, spanHosts, defaultSpan, candidates, spanText, MAX_CANDIDATES, rangesOfAddresses, parseAnswer, shortFingerprint, scan, resultSentence };
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
  else root.IyakkiFinder = api;
})(typeof window !== 'undefined' ? window : globalThis);
