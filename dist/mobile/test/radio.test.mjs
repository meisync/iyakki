// Node tests of the phone Radio page's pure rules (F-MOB-150): the language list and filter, the remembered choice, the side drawer's state
// machine with Back, the waveform's bars and smoothing, and the decision between the real analyser and the labelled animated level.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
const R = createRequire(import.meta.url)('../app/radio-logic.js');

const DATA = [
  { lang: 'Tamil', stations: [['A', 'https://a'], ['B', 'https://b'], ['C', 'https://c']] },
  { lang: 'English', stations: [['D', 'https://d']] },
  { lang: 'Hindi', stations: [['E', 'https://e'], ['F', 'https://f']] },
  { lang: 'Arabic', stations: [['G', 'https://g'], ['H', 'https://h']] },
];
const MINE = [['Mine1', 'https://m1']];

test('the language list starts with All and My stations, then languages by station count and name, each with its count', () => {
  const l = R.languageList(DATA, MINE);
  assert.deepEqual(l.map((x) => x.key), ['all', 'mine', 'Tamil', 'Arabic', 'Hindi', 'English']);
  assert.deepEqual(l.map((x) => x.count), [8, 1, 3, 2, 2, 1]);
  assert.equal(l[0].label, 'All languages');
  assert.equal(l[1].label, 'My stations');
});

test('old or empty data still reads', () => {
  assert.deepEqual(R.languageList([], []).map((x) => x.key), ['all', 'mine']);
  assert.deepEqual(R.languageList(null, undefined).map((x) => x.count), [0, 0]);
  // an entry with no stations array, or with no lang, is skipped
  assert.deepEqual(R.languageList([{ lang: 'X' }, { stations: [['a', 'b']] }], []).map((x) => x.key), ['all', 'mine']);
});

test('the filter of the list keeps the matching languages (case-insensitive) and drops the pinned rows while a word is typed', () => {
  const l = R.languageList(DATA, MINE);
  assert.equal(R.filterLanguages(l, '').length, 6);
  assert.deepEqual(R.filterLanguages(l, 'HI').map((x) => x.key), ['Hindi']);
  assert.deepEqual(R.filterLanguages(l, ' ta ').map((x) => x.key), ['Tamil']);
  assert.deepEqual(R.filterLanguages(l, 'zzz'), []);
});

test('the stations of a choice: all, mine, or one language, each carrying its language', () => {
  assert.equal(R.stationsFor('all', DATA, MINE).length, 8);
  assert.deepEqual(R.stationsFor('mine', DATA, MINE), [{ name: 'Mine1', url: 'https://m1', lang: '' }]);
  assert.deepEqual(R.stationsFor('English', DATA, MINE), [{ name: 'D', url: 'https://d', lang: 'English' }]);
  assert.deepEqual(R.stationsFor('Gone', DATA, MINE), []);
});

test('the remembered choice is kept while it exists and falls back to the first language when it is gone', () => {
  const l = R.languageList(DATA, MINE);
  assert.equal(R.resolveChoice('Hindi', l, DATA), 'Hindi');
  assert.equal(R.resolveChoice('all', l, DATA), 'all');
  assert.equal(R.resolveChoice('mine', l, DATA), 'mine');
  assert.equal(R.resolveChoice('Klingon', l, DATA), 'Tamil');
  assert.equal(R.resolveChoice('', l, DATA), 'Tamil');
  assert.equal(R.resolveChoice(null, R.languageList([], []), []), 'mine');
});

test('the drawer: opens, a choice closes it, Back closes it first and only then goes up', () => {
  let s = R.drawerStart();
  assert.equal(s.open, false);
  assert.deepEqual(R.drawerBack(s), { state: s, handled: false });
  s = R.drawerStep(s, { type: 'open' });
  assert.equal(s.open, true);
  let b = R.drawerBack(s);
  assert.equal(b.handled, true);
  assert.equal(b.state.open, false);
  s = R.drawerStep(s, { type: 'choose', key: 'Hindi' });
  assert.equal(s.open, false);
  assert.equal(s.chosen, 'Hindi');
  // scrim tap and Escape close; a swipe to the left closes only when far enough; a swipe from the left edge opens
  s = R.drawerStep(s, { type: 'open' });
  assert.equal(R.drawerStep(s, { type: 'scrim' }).open, false);
  assert.equal(R.drawerStep(s, { type: 'escape' }).open, false);
  assert.equal(R.drawerStep(s, { type: 'swipe', dx: -20 }).open, true);
  assert.equal(R.drawerStep(s, { type: 'swipe', dx: -90 }).open, false);
  assert.equal(R.drawerStep(s, { type: 'swipe', dx: 90 }).open, true);
  const closed = R.drawerStart();
  assert.equal(R.drawerStep(closed, { type: 'edge', x: 8, dx: 80 }).open, true);
  assert.equal(R.drawerStep(closed, { type: 'edge', x: 200, dx: 80 }).open, false);
  assert.equal(R.drawerStep(closed, { type: 'edge', x: 8, dx: 20 }).open, false);
  // events while closed that only close do nothing
  assert.equal(R.drawerStep(closed, { type: 'scrim' }).open, false);
  // the state is never changed in place
  const a = R.drawerStart();
  R.drawerStep(a, { type: 'open' });
  assert.equal(a.open, false);
});

test('bars from the analyser bytes: the count asked for, 0 to 1, low pitch first, silence is zero', () => {
  const bytes = new Uint8Array(1024).fill(0);
  assert.deepEqual(R.barsFromBytes(bytes, 28), new Array(28).fill(0));
  bytes.fill(255);
  const full = R.barsFromBytes(bytes, 28);
  assert.equal(full.length, 28);
  assert.ok(full.every((v) => v > 0.99 && v <= 1));
  // sound only at low pitch lights the first bars and not the last
  const low = new Uint8Array(1024);
  for (let i = 0; i < 20; i++) low[i] = 220;
  const b = R.barsFromBytes(low, 28);
  assert.ok(b[0] > 0.5 && b[27] === 0, JSON.stringify(b));
  // no data and bad counts do not throw
  assert.deepEqual(R.barsFromBytes(new Uint8Array(0), 4), [0, 0, 0, 0]);
  assert.deepEqual(R.barsFromBytes(bytes, 0), []);
});

test('smoothing rises at once and falls slowly, by time, never below the new value', () => {
  assert.deepEqual(R.smooth([0, 0.2], [0.8, 0.9], 33), [0.8, 0.9]);
  const down = R.smooth([0.8, 0.5], [0, 0.5], 33);
  assert.ok(down[0] < 0.8 && down[0] > 0.7, String(down[0]));
  assert.equal(down[1], 0.5);
  // twice the time falls twice as far; it stops at the new value
  const a = 0.8 - R.smooth([0.8], [0], 33)[0], b = 0.8 - R.smooth([0.8], [0], 66)[0];
  assert.ok(Math.abs(b - 2 * a) < 1e-9);
  assert.equal(R.smooth([0.01], [0], 1000)[0], 0);
  // a first frame with nothing before it
  assert.deepEqual(R.smooth(null, [0.3, 0.4], 33), [0.3, 0.4]);
});

test('silence is told from sound', () => {
  assert.equal(R.isSilent([0, 0, 0.01]), true);
  assert.equal(R.isSilent([0, 0.2]), false);
  assert.equal(R.isSilent([]), true);
});

test('the analyser decision: the native player and a silent or missing analyser give the labelled animated level, never a silent "real" wave', () => {
  const base = { shell: false, audioContext: true, state: 'playing', silentFrames: 0, started: true };
  assert.equal(R.waveSource(base), 'real');
  assert.equal(R.waveSource({ ...base, shell: true }), 'level');
  assert.equal(R.waveSource({ ...base, audioContext: false }), 'level');
  assert.equal(R.waveSource({ ...base, silentFrames: 89 }), 'real');
  assert.equal(R.waveSource({ ...base, silentFrames: 90 }), 'level');
  assert.equal(R.waveSource({ ...base, state: 'stopped' }), 'idle');
  assert.equal(R.waveSource({ ...base, state: 'error' }), 'idle');
  assert.equal(R.waveSource({ ...base, state: 'connecting' }), 'idle');
  assert.ok(/not the sound itself/i.test(R.waveLabel('level')));
  assert.ok(/live/i.test(R.waveLabel('real')));
  assert.equal(R.waveLabel('idle'), '');
});

test('the animated level moves with time, stays 0 to 1, differs between bars and is flat when asked to stand still', () => {
  const a = R.levelWave(1000, 28, false), b = R.levelWave(1400, 28, false);
  assert.equal(a.length, 28);
  assert.ok(a.every((v) => v >= 0 && v <= 1));
  assert.notDeepEqual(a, b);
  assert.ok(new Set(a.map((v) => v.toFixed(3))).size > 10);
  const still = R.levelWave(1000, 28, true), still2 = R.levelWave(5000, 28, true);
  assert.deepEqual(still, still2);
});

test('the frame interval: 30 fps while it plays and shows, none when hidden or not playing, slow with reduced motion', () => {
  assert.equal(R.frameInterval({ hidden: false, playing: true, reduced: false }), 33);
  assert.equal(R.frameInterval({ hidden: true, playing: true, reduced: false }), 0);
  assert.equal(R.frameInterval({ hidden: false, playing: false, reduced: false }), 0);
  assert.ok(R.frameInterval({ hidden: false, playing: true, reduced: true }) >= 250);
});

test('the station neighbours for Previous and Next wrap round', () => {
  const l = [{ name: 'a' }, { name: 'b' }, { name: 'c' }];
  assert.equal(R.neighbour(l, 'a', 1).name, 'b');
  assert.equal(R.neighbour(l, 'c', 1).name, 'a');
  assert.equal(R.neighbour(l, 'a', -1).name, 'c');
  assert.equal(R.neighbour(l, 'zzz', 1).name, 'a');
  assert.equal(R.neighbour([], 'a', 1), null);
});
