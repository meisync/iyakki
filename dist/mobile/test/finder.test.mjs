// Node tests of the phone's Find computers rules (F-MOB-60): a pretend network, no phone. Same vectors as crates/iyakki-mobile-proto/tests/discover.rs.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
const F = createRequire(import.meta.url)('../app/finder.js');

const FP = '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef';
const answerText = (name, extra = {}) => JSON.stringify({ product: 'IYAKKI', version: '0.1.0', name, fingerprint: FP, clients: true, ...extra });

function network(up) {
  const asked = [];
  let live = 0, peak = 0;
  const probe = async (host, port) => {
    live++; peak = Math.max(peak, live);
    asked.push(host + ':' + port);
    await new Promise((r) => setTimeout(r, 1));
    live--;
    return up[host + ':' + port] || '';
  };
  return { probe, asked, peak: () => peak };
}

test('only private ranges are accepted and the size is bounded', () => {
  for (const ok of ['10.0.0.0/24', '192.168.68.0/24', '172.16.5.0/24', '172.31.255.0/24', '10.8.0.0/22', '192.168.1.7/32']) assert.ok(F.hosts(F.parseCidr(ok)).hosts, ok);
  for (const bad of ['8.8.8.0/24', '172.32.0.0/24', '172.15.0.0/24', '100.64.0.0/24', '1.1.1.1/32', '0.0.0.0/0', '192.169.0.0/24', '11.0.0.0/24']) assert.equal(F.hosts(F.parseCidr(bad)).error, 'private', bad);
  for (const big of ['10.0.0.0/8', '10.0.0.0/21', '192.168.0.0/16']) assert.equal(F.hosts(F.parseCidr(big)).error, 'big', big);
  const g = F.hosts(F.parseCidr('10.1.4.0/22')).hosts;
  assert.deepEqual([g.length, g[0], g[g.length - 1]], [1022, '10.1.4.1', '10.1.7.254']);
  const s = F.hosts(F.parseCidr('192.168.68.0/24')).hosts;
  assert.deepEqual([s.length, s[0], s[s.length - 1]], [254, '192.168.68.1', '192.168.68.254']);
  assert.deepEqual(F.hosts(F.parseCidr('192.168.1.7/32')).hosts, ['192.168.1.7']);
  assert.equal(F.hosts(F.parseCidr('192.168.68.77/24')).hosts.length, 254);
});

test('a range is read strictly', () => {
  for (const bad of ['', '10.0.0.0', '10.0.0.0/', '10.0.0.0/33', '10.0.0.0/-1', '10.0.0/24', '10.0.0.256/24', 'ten/24', '10.0.0.0/24 ', '10.0.0.0/24/1', '10.0.0.0/ 24', '::1/64']) assert.equal(F.parseCidr(bad), null, JSON.stringify(bad));
  assert.equal(F.cidrText(F.parseCidr('192.168.68.5/24')), '192.168.68.0/24');
  assert.ok(F.isPrivate('10.1.2.3') && F.isPrivate('172.20.0.1') && F.isPrivate('192.168.0.1'));
  assert.ok(!F.isPrivate('127.0.0.1') && !F.isPrivate('169.254.1.1') && !F.isPrivate('100.100.100.100') && !F.isPrivate('224.0.0.1') && !F.isPrivate('nonsense'));
  assert.ok(F.parseRanges('10.8.0.0/24, 192.168.1.0/24').ranges.length === 2);
  assert.match(F.parseRanges('8.8.8.0/24').error, /Only private/);
  assert.match(F.parseRanges('nonsense').error, /network range/);
  assert.match(F.parseRanges('').error, /no network/);
  assert.match(F.parseRanges('10.0.0.0/22, 10.0.4.0/22').error, /too many/, 'two ranges together may not pass the bound either');
});

test('the ranges come from the phone own private addresses as /24s and never a public one', () => {
  const r = F.rangesOfAddresses(['192.168.68.66', '10.8.0.5', '8.8.4.4', '127.0.0.1', '192.168.68.99', '172.20.1.2', '169.254.3.3']);
  assert.deepEqual(r.map(F.cidrText), ['192.168.68.0/24', '10.8.0.0/24', '172.20.1.0/24']);
  assert.deepEqual(F.rangesOfAddresses([]), []);
});

test('an answer is read for its five facts and nothing else', () => {
  const a = F.parseAnswer(answerText('Desk', { secret: 'x', users: ['ann'] }));
  assert.deepEqual(a, { name: 'Desk', version: '0.1.0', fingerprint: FP, clients: true });
  assert.ok(!JSON.stringify(a).includes('secret'));
  for (const bad of [answerText('D', { product: 'Other' }), answerText('D', { fingerprint: FP.toUpperCase() }), answerText('D', { fingerprint: FP.slice(0, 60) }), JSON.stringify({ product: 'IYAKKI', fingerprint: FP }), 'not json', '', '[]', answerText('n'.repeat(2100))]) assert.equal(F.parseAnswer(bad), null, bad.slice(0, 60));
  assert.ok(!/[<>\n\u0007]/.test(F.parseAnswer(answerText('<b>Desk\n\u0007 one</b>')).name));
  assert.equal(F.shortFingerprint(FP), '01:23:45:67:89:ab');
  assert.equal(F.shortFingerprint('zz'), '');
});

test('a scan looks at every host and port once, 32 at a time, and finds the computers', async () => {
  const n = network({ '192.168.68.20:8443': answerText('Desk'), '192.168.68.31:9443': answerText('Laptop') });
  const progress = [];
  const r = await F.scan({ probe: n.probe, ranges: [F.parseCidr('192.168.68.0/24')], ports: [8443, 9443], cancel: { cancelled: false }, onProgress: (p) => progress.push(p.done) });
  assert.equal(r.probed, 508);
  assert.deepEqual(r.found.map((f) => [f.addr, f.name]), [['192.168.68.20:8443', 'Desk'], ['192.168.68.31:9443', 'Laptop']]);
  assert.equal(new Set(n.asked).size, 508, 'each host and port once');
  assert.ok(n.asked.every((a) => F.isPrivate(a.split(':')[0])), 'only private addresses');
  assert.ok(n.peak() <= 32 && n.peak() > 1, 'peak ' + n.peak());
  assert.equal(progress[progress.length - 1], 508);
  assert.ok(progress.every((d, i) => i === 0 || d >= progress[i - 1]), 'progress rises');
  assert.equal(F.resultSentence(r), 'Found 2 computers.');
});

test('a public or too large range is refused before anything is asked', async () => {
  const n = network({});
  assert.match((await F.scan({ probe: n.probe, ranges: [F.parseCidr('8.8.8.0/24')], ports: [8443], cancel: {} })).error, /Only private/);
  assert.match((await F.scan({ probe: n.probe, ranges: [F.parseCidr('10.0.0.0/16')], ports: [8443], cancel: {} })).error, /too many/);
  assert.ok((await F.scan({ probe: n.probe, ranges: [], ports: [8443], cancel: {} })).error);
  assert.ok((await F.scan({ probe: n.probe, ranges: [F.parseCidr('10.0.0.0/24')], ports: [0], cancel: {} })).error, 'port 0 is not a port');
  assert.equal(n.asked.length, 0);
});

test('cancel stops the scan soon and keeps what was found', async () => {
  const n = network({ '10.8.0.2:8443': answerText('Home') });
  const cancel = { cancelled: false };
  const r = await F.scan({ probe: n.probe, ranges: [F.parseCidr('10.8.0.0/22')], ports: [8443], cancel, onProgress: (p) => { if (p.done >= 100) cancel.cancelled = true; } });
  assert.ok(r.cancelled && r.probed >= 100 && r.probed < 164, 'probed ' + r.probed);
  assert.equal(n.asked.length, r.probed);
  const n2 = network({});
  const r2 = await F.scan({ probe: n2.probe, ranges: [F.parseCidr('10.8.0.0/24')], ports: [8443], cancel: { cancelled: true } });
  assert.ok(r2.cancelled && r2.probed === 0 && n2.asked.length === 0);
  assert.match(F.resultSentence(r2), /Stopped/);
});

test('a look that fails or answers nonsense is not a computer and the words are plain', async () => {
  const n = network({ '192.168.1.5:8443': 'nonsense', '192.168.1.6:8443': answerText('Desk') });
  n.probe2 = async (h, p) => { if (h === '192.168.1.7') throw new Error('boom'); return n.probe(h, p); };
  const r = await F.scan({ probe: n.probe2, ranges: [F.parseCidr('192.168.1.0/24')], ports: [8443], cancel: {} });
  assert.deepEqual(r.found.map((f) => f.addr), ['192.168.1.6:8443']);
  assert.equal(F.resultSentence(r), 'Found 1 computer.');
  assert.match(F.resultSentence({ found: [], cancelled: false }), /^None found.*VPN/);
});

// ---- default range and From / To (same vectors as discover.rs) ----
const spanOf = (s) => F.spanText(s);

test('the default range is the one /24 of the own address, .2 to .254', () => {
  for (const [a, t] of [['192.168.68.64', '192.168.68.2 to 192.168.68.254'], ['192.168.68.1', '192.168.68.2 to 192.168.68.254'], ['10.8.0.5', '10.8.0.2 to 10.8.0.254'], ['172.20.3.255', '172.20.3.2 to 172.20.3.254']]) {
    const s = F.defaultSpan(a);
    assert.equal(spanOf(s), t, a);
    const h = F.spanHosts(s).hosts;
    assert.deepEqual([h.length, h[0], h[h.length - 1]], [253, ...t.split(' to ')]);
  }
  const h = F.spanHosts(F.defaultSpan('192.168.68.64'), '192.168.68.64').hosts;
  assert.ok(h.length === 252 && !h.includes('192.168.68.64') && !h.includes('192.168.68.1') && !h.includes('192.168.68.0') && !h.includes('192.168.68.255'));
  for (const p of ['8.8.8.8', '100.64.0.5', '127.0.0.1', '169.254.1.1', 'nonsense']) assert.equal(F.defaultSpan(p), null, p);
});

test('a typed From and To are private, ordered and at most 1022 hosts', () => {
  assert.equal(F.spanHosts(F.parseSpan('192.168.68.10', '192.168.68.20').span).hosts.length, 11);
  assert.equal(F.spanHosts(F.parseSpan('192.168.68.5', '192.168.68.5').span).hosts.length, 1);
  assert.match(F.parseSpan('192.168.68.20', '192.168.68.10').error, /From must not be after To/);
  for (const [a, b] of [['8.8.8.1', '8.8.8.9'], ['192.168.68.1', '8.8.8.9'], ['100.64.0.1', '100.64.0.9'], ['172.15.255.250', '172.16.0.5'], ['10.255.255.1', '172.16.0.5']]) assert.match(F.parseSpan(a, b).error, /Only private/, a + b);
  for (const [a, b] of [['', '10.0.0.5'], ['10.0.0.5', ''], ['10.0.0', '10.0.0.5'], ['10.0.0.5', 'ten'], ['10.0.0.5 ', '10.0.0.9'], ['10.0.0.256', '10.0.1.9']]) assert.match(F.parseSpan(a, b).error, /network range/, a + b);
  assert.equal(F.spanHosts(F.parseSpan('10.0.0.1', '10.0.3.254').span).hosts.length, 1022);
  assert.match(F.spanHosts(F.parseSpan('10.0.0.1', '10.0.4.1').span).error, /too many/);
  assert.equal(F.spanHosts(F.parseSpan('10.0.0.0', '10.0.3.255').span).hosts.length, 1024);
  assert.match(F.spanHosts(F.parseSpan('10.0.0.0', '10.0.4.0').span).error, /too many/);
});

test('the order of the ranges: saved computer, VPN route, Wi-Fi, tunnel', () => {
  const src = { saved: ['192.168.68.102'], routes: ['192.168.68.0/22', '10.9.0.0/24'], wifi: ['192.168.1.40'], tunnel: ['10.8.0.6'] };
  const c = F.candidates(src);
  assert.deepEqual(c.map((x) => x.why + ':' + spanOf(x.span)), ['saved:192.168.68.2 to 192.168.68.254', 'route:10.9.0.2 to 10.9.0.254', 'wifi:192.168.1.2 to 192.168.1.254', 'tunnel:10.8.0.2 to 10.8.0.254']);
  assert.ok(c[0].words.includes('192.168.68.102') && /vpn/i.test(c[1].words));
  const r = F.candidates({ ...src, saved: [] });
  assert.deepEqual([r[0].why, spanOf(r[0].span)], ['route', '192.168.68.2 to 192.168.68.254']);
  const w = F.candidates({ saved: [], routes: [], wifi: src.wifi, tunnel: src.tunnel });
  assert.deepEqual([w[0].why, w.length], ['wifi', 2]);
  assert.equal(F.candidates({ tunnel: src.tunnel })[0].why, 'tunnel');
});

test('only private /22 to /30 routes count, a saved address inside a route wins, and doubles and public addresses are dropped', () => {
  const bad = ['0.0.0.0/0', '8.8.8.0/24', '100.64.0.0/10', '192.168.0.0/16', '10.0.0.0/8'];
  const c = F.candidates({ saved: [], routes: bad, wifi: ['192.168.68.64'], tunnel: [] });
  assert.deepEqual(c.map((x) => x.why), ['wifi']);
  const c2 = F.candidates({ saved: ['192.168.70.5'], routes: ['192.168.68.0/22'], wifi: [], tunnel: [] });
  assert.deepEqual(c2.map((x) => spanOf(x.span)), ['192.168.70.2 to 192.168.70.254', '192.168.68.2 to 192.168.68.254']);
  assert.deepEqual(F.candidates({ saved: ['8.8.8.8'], wifi: ['127.0.0.1'], tunnel: ['100.64.1.1'] }), []);
  const many = Array.from({ length: 9 }, (_, i) => `10.1.${i + 1}.5`);
  const c3 = F.candidates({ saved: many });
  assert.equal(c3.length, F.MAX_CANDIDATES);
  assert.equal(spanOf(c3[0].span), '10.1.1.2 to 10.1.1.254');
});

test('a scan of a host list keeps the bounds', async () => {
  const n = network({ '192.168.68.20:8443': answerText('Desk') });
  const hs = F.spanHosts(F.defaultSpan('192.168.68.64'), '192.168.68.64').hosts;
  const r = await F.scan({ probe: n.probe, hosts: hs, ports: [8443], cancel: {} });
  assert.deepEqual([r.probed, r.found.length], [252, 1]);
  assert.ok(n.peak() <= 32);
  const n2 = network({});
  assert.match((await F.scan({ probe: n2.probe, hosts: ['8.8.8.8'], ports: [8443], cancel: {} })).error, /Only private/);
  assert.match((await F.scan({ probe: n2.probe, hosts: Array.from({ length: 1025 }, (_, i) => '10.0.' + (i >> 8) + '.' + (i & 255)), ports: [8443], cancel: {} })).error, /too many/);
  assert.ok((await F.scan({ probe: n2.probe, hosts: [], ports: [8443], cancel: {} })).error);
  assert.equal(n2.asked.length, 0);
});
