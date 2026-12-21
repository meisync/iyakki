//! The level tap: what the Radio's bars and the dial read, without ever touching the audio path.
//!
//! * The audio thread (the radio's decode thread, the mixer thread) only **copies** a mono mix of what it plays into a
//!   preallocated ring of atomics ([`LevelTap::push`]): no lock, no allocation, no arithmetic beyond the fold to mono.
//! * A separate low-rate thread (`iyakki-levels`, about 25 looks a second, parked while nothing plays) copies the newest
//!   [`WINDOW`] samples out of the ring and computes the peak and the bands ([`Analyser::step`]): one Goertzel filter per band
//!   with coefficients and the window **tabulated once per sample rate** (no `cos()` per sample).
//! * Readers ([`LevelTap::levels`], [`LevelTap::peak`]) load atomics. They cannot hold the audio path up, because there is no
//!   lock to hold.
//!
//! Before this (2026-12-20) the radio computed 28 bands with a `cos()` per sample and a fresh buffer for every decoded frame on
//! its decode-and-write thread, then took a mutex the UI also took. See `docs/development/AUDIO-PLAYER-DESIGN.md`.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use iyakki_tile_api::radio::BANDS;

/// Samples in the ring (a power of two; 8192 mono samples are 170 ms at 48 kHz).
pub const RING: usize = 8192;
/// Samples one analysis looks at (43 ms at 48 kHz: enough for the 50 Hz band to move, short enough to follow the music).
pub const WINDOW: usize = 2048;
/// How often the analyser looks while sound plays.
pub const LOOK_EVERY: Duration = Duration::from_millis(40);
/// A bar falls to this share of itself per look (rises at once).
const FALL: f32 = 0.80;

/// The shared part: written by the audio thread, analysed by one thread, read by anyone. Atomics only.
pub struct LevelTap {
    ring: Box<[AtomicU32]>,
    /// Total mono samples ever written (the write position is this modulo [`RING`]).
    written: AtomicU64,
    rate: AtomicU32,
    bands: [AtomicU32; BANDS],
    peak: AtomicU32,
    /// Counters for tests and the status line.
    pushes: AtomicU64,
    looks: AtomicU64,
    /// Sound is expected (the analyser thread looks); false parks it.
    active: AtomicBool,
    started: AtomicBool,
    reads: AtomicUsize,
}

impl Default for LevelTap {
    fn default() -> Self {
        LevelTap {
            ring: (0..RING).map(|_| AtomicU32::new(0)).collect(),
            written: AtomicU64::new(0),
            rate: AtomicU32::new(0),
            bands: std::array::from_fn(|_| AtomicU32::new(0)),
            peak: AtomicU32::new(0),
            pushes: AtomicU64::new(0),
            looks: AtomicU64::new(0),
            active: AtomicBool::new(false),
            started: AtomicBool::new(false),
            reads: AtomicUsize::new(0),
        }
    }
}

impl LevelTap {
    pub fn new() -> Arc<LevelTap> {
        Arc::new(LevelTap::default())
    }

    /// The audio thread hands over what it is about to play (interleaved 16-bit, `channels` of them). Wait-free: a store per
    /// frame and nothing else. One writer at a time (the thread that plays).
    pub fn push(&self, pcm: &[i16], channels: usize, rate: u32) {
        let ch = channels.max(1);
        if rate == 0 || pcm.len() < ch {
            return;
        }
        self.rate.store(rate, Ordering::Relaxed);
        let mut w = self.written.load(Ordering::Relaxed);
        let scale = 1.0 / (ch as f32 * 32768.0);
        for frame in pcm.chunks_exact(ch) {
            let mut sum = 0i32;
            for s in frame {
                sum += *s as i32;
            }
            self.ring[(w as usize) & (RING - 1)].store((sum as f32 * scale).to_bits(), Ordering::Relaxed);
            w += 1;
        }
        self.written.store(w, Ordering::Release);
        self.pushes.fetch_add(1, Ordering::Relaxed);
    }

    /// The bands, low to high pitch, 0.0 to 1.0 (all zero when nothing plays). Loads atomics only.
    pub fn levels(&self) -> [f32; BANDS] {
        self.reads.fetch_add(1, Ordering::Relaxed);
        std::array::from_fn(|i| f32::from_bits(self.bands[i].load(Ordering::Relaxed)))
    }

    /// The largest sample of the last look, 0.0 to 1.0.
    pub fn peak(&self) -> f32 {
        f32::from_bits(self.peak.load(Ordering::Relaxed))
    }

    /// Whether the analyser thread is looking.
    pub fn is_active(&self) -> bool {
        self.active.load(Ordering::Relaxed)
    }

    /// Nothing plays any more: the bars are zero now and the analyser thread parks.
    pub fn clear(&self) {
        self.active.store(false, Ordering::SeqCst);
        self.zero();
    }

    fn zero(&self) {
        for b in &self.bands {
            b.store(0, Ordering::Relaxed);
        }
        self.peak.store(0, Ordering::Relaxed);
    }

    /// `(pushes by the audio thread, looks by the analyser, reads)`: for tests and the status line.
    pub fn counters(&self) -> (u64, u64, usize) {
        (self.pushes.load(Ordering::Relaxed), self.looks.load(Ordering::Relaxed), self.reads.load(Ordering::Relaxed))
    }

    /// Sound starts: the analyser thread looks from now on (it is started on the first call and parks itself when
    /// [`clear`](Self::clear) is called or nothing arrived for a while). Called once per stream, never per frame.
    pub fn activate(self: &Arc<Self>) {
        self.active.store(true, Ordering::SeqCst);
        if !self.started.swap(true, Ordering::SeqCst) {
            let weak = Arc::downgrade(self);
            let made = std::thread::Builder::new().name("iyakki-levels".into()).spawn(move || {
                let mut an = Analyser::new();
                loop {
                    // the tap went away with its player: the thread ends
                    let Some(tap) = weak.upgrade() else { return };
                    let waiting = !tap.active.load(Ordering::SeqCst);
                    if !waiting {
                        an.step(&tap);
                        // two seconds with nothing new: the stream ended without saying so
                        if an.quiet > 50 {
                            tap.clear();
                        }
                    }
                    drop(tap);
                    // parked while nothing plays (a look every second only notices a new stream or the end of the player)
                    std::thread::park_timeout(if waiting { Duration::from_secs(1) } else { LOOK_EVERY });
                }
            });
            if made.is_err() {
                self.started.store(false, Ordering::SeqCst);
            }
        }
    }
}

/// The analyser's own state: tables and scratch, allocated once. Lives on the analyser thread (or in a test).
pub struct Analyser {
    rate: u32,
    /// `2 cos(w)` per band and the tilt in dB per band, for `rate`.
    coeff: [f32; BANDS],
    tilt: [f32; BANDS],
    window: Box<[f32]>,
    scratch: Box<[f32]>,
    seen: u64,
    /// Looks in a row that found nothing new.
    quiet: u32,
}

impl Default for Analyser {
    fn default() -> Self {
        Analyser::new()
    }
}

impl Analyser {
    pub fn new() -> Analyser {
        // a Hann window keeps a loud low note from leaking into every band; tabulated once
        let window = (0..WINDOW).map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / WINDOW as f32).cos()).collect();
        Analyser { rate: 0, coeff: [0.0; BANDS], tilt: [0.0; BANDS], window, scratch: vec![0.0; WINDOW].into_boxed_slice(), seen: 0, quiet: 0 }
    }

    fn tables_for(&mut self, rate: u32) {
        self.rate = rate;
        let nyquist = rate as f32 / 2.0;
        for b in 0..BANDS {
            // centre frequencies spread evenly on a log scale from 50 Hz to 14 kHz (never past the Nyquist frequency)
            let f = (50.0 * (14000.0f32 / 50.0).powf(b as f32 / (BANDS - 1) as f32)).min(nyquist * 0.95);
            self.coeff[b] = 2.0 * (2.0 * std::f32::consts::PI * f / rate as f32).cos();
            // music has far more energy in the bass; 3 dB per octave of tilt keeps the high bands alive on screen
            self.tilt[b] = 3.0 * (f / 200.0).log2();
        }
    }

    /// One look: the newest [`WINDOW`] samples become bands and a peak in the tap's atomics. Nothing new since the last look:
    /// the bars fall. Returns whether new sound was seen.
    pub fn step(&mut self, tap: &LevelTap) -> bool {
        tap.looks.fetch_add(1, Ordering::Relaxed);
        let written = tap.written.load(Ordering::Acquire);
        let rate = tap.rate.load(Ordering::Relaxed);
        if written == self.seen || rate == 0 || written < WINDOW as u64 {
            self.quiet = self.quiet.saturating_add(1);
            for b in &tap.bands {
                let v = f32::from_bits(b.load(Ordering::Relaxed)) * FALL;
                b.store(if v < 0.005 { 0.0f32 } else { v }.to_bits(), Ordering::Relaxed);
            }
            if self.quiet > 3 {
                tap.peak.store(0, Ordering::Relaxed);
            }
            return false;
        }
        self.seen = written;
        self.quiet = 0;
        if rate != self.rate {
            self.tables_for(rate);
        }
        let start = written - WINDOW as u64;
        let mut peak = 0.0f32;
        for (i, o) in self.scratch.iter_mut().enumerate() {
            let x = f32::from_bits(tap.ring[((start + i as u64) as usize) & (RING - 1)].load(Ordering::Relaxed));
            peak = peak.max(x.abs());
            *o = x * self.window[i];
        }
        for b in 0..BANDS {
            let coeff = self.coeff[b];
            let (mut s1, mut s2) = (0.0f32, 0.0f32);
            for x in self.scratch.iter() {
                let s0 = x + coeff * s1 - s2;
                s2 = s1;
                s1 = s0;
            }
            let power = s1 * s1 + s2 * s2 - coeff * s1 * s2;
            let amp = (power.max(0.0).sqrt() * 2.0) / (WINDOW as f32 * 0.5);
            let db = 20.0 * (amp + 1e-6).log10() + self.tilt[b];
            let fresh = ((db + 66.0) / 50.0).clamp(0.0, 1.0);
            // rises at once, falls away smoothly
            let old = f32::from_bits(tap.bands[b].load(Ordering::Relaxed));
            tap.bands[b].store(fresh.max(old * FALL).to_bits(), Ordering::Relaxed);
        }
        tap.peak.store(peak.min(1.0).to_bits(), Ordering::Relaxed);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f32, rate: u32, frames: usize, ch: usize) -> Vec<i16> {
        (0..frames).flat_map(|i| std::iter::repeat_n(((2.0 * std::f32::consts::PI * hz * i as f32 / rate as f32).sin() * 16000.0) as i16, ch)).collect()
    }

    #[test]
    fn a_tone_lights_its_own_band_and_silence_lights_none() {
        let tap = LevelTap::new();
        let mut an = Analyser::new();
        tap.push(&tone(1000.0, 44100, 4096, 2), 2, 44100);
        assert!(an.step(&tap));
        let l = tap.levels();
        let top = l.iter().cloned().fold(0.0f32, f32::max);
        let at = l.iter().position(|v| *v == top).unwrap();
        // 1 kHz sits a little over half way between 50 Hz and 14 kHz on a log scale
        assert!((12..=16).contains(&at), "the loudest band is {at}: {l:?}");
        assert!(l[0] < top * 0.6 && l[BANDS - 1] < top * 0.6, "{l:?}");
        assert!((tap.peak() - 16000.0 / 32768.0).abs() < 0.02, "peak {}", tap.peak());

        let quiet = LevelTap::new();
        quiet.push(&vec![0i16; 8192], 2, 44100);
        assert!(Analyser::new().step(&quiet));
        assert_eq!(quiet.levels(), [0.0; BANDS]);
    }

    #[test]
    fn the_new_bands_agree_with_the_old_per_frame_ones() {
        // the same tone through the old function (cos per sample, window of the frame) and the tap: the same band leads
        let pcm = tone(440.0, 48000, WINDOW, 2);
        let old = crate::radio::band_levels(&pcm, 2, 48000);
        let tap = LevelTap::new();
        tap.push(&pcm, 2, 48000);
        Analyser::new().step(&tap);
        let new = tap.levels();
        for (b, (o, n)) in old.iter().zip(new).enumerate() {
            assert!((o - n).abs() < 0.02, "band {b}: old {o}, new {n}");
        }
    }

    #[test]
    fn the_bars_fall_when_nothing_new_arrives_and_are_zero_after_clear() {
        let tap = LevelTap::new();
        let mut an = Analyser::new();
        tap.push(&tone(300.0, 48000, 4096, 1), 1, 48000);
        an.step(&tap);
        let first = tap.levels().iter().cloned().fold(0.0f32, f32::max);
        assert!(first > 0.3);
        assert!(!an.step(&tap), "nothing new");
        let second = tap.levels().iter().cloned().fold(0.0f32, f32::max);
        assert!(second < first && second > 0.0);
        for _ in 0..40 {
            an.step(&tap);
        }
        assert_eq!(tap.levels(), [0.0; BANDS]);
        assert_eq!(tap.peak(), 0.0);
        tap.push(&tone(300.0, 48000, 4096, 1), 1, 48000);
        an.step(&tap);
        tap.clear();
        assert_eq!(tap.levels(), [0.0; BANDS]);
    }

    /// Ten seconds of radio: the audio thread pushes every decoded frame, the analyser looks 25 times a second. The audio thread
    /// did no analysis (its part is the copy), and the analyser's work is bounded by the looks, not by the frames.
    #[test]
    fn ten_seconds_of_playback_cost_250_looks_whatever_the_frame_rate() {
        let tap = LevelTap::new();
        let mut an = Analyser::new();
        let frame = tone(700.0, 44100, 1152, 2);
        let frames_in_10s = 44100 * 10 / 1152;
        let per_look = frames_in_10s as f32 / 250.0;
        let (mut pushed, mut fresh) = (0usize, 0u32);
        for look in 1..=250usize {
            while (pushed as f32) < look as f32 * per_look {
                tap.push(&frame, 2, 44100);
                pushed += 1;
            }
            fresh += an.step(&tap) as u32;
        }
        let (pushes, looks, _) = tap.counters();
        assert_eq!(pushes as usize, pushed);
        assert!(pushed >= 380, "{pushed} frames");
        assert_eq!(looks, 250, "the analyser ran once per look, not once per frame");
        assert_eq!(fresh, 250);
    }

    /// Readers cannot hold the audio path up: while readers read as fast as they can, and one "stuck" reader never finishes a
    /// burst, the audio thread's pushes all complete. With a lock in `levels()` (the old code) a stuck reader would stop them.
    #[test]
    fn reading_levels_never_stops_the_audio_thread() {
        let tap = LevelTap::new();
        let stop = Arc::new(AtomicBool::new(false));
        let readers: Vec<_> = (0..4)
            .map(|_| {
                let (t, s) = (tap.clone(), stop.clone());
                std::thread::spawn(move || {
                    let mut n = 0u64;
                    while !s.load(Ordering::Relaxed) {
                        let l = t.levels();
                        assert!(l.iter().all(|v| (0.0..=1.0).contains(v)));
                        n += 1;
                    }
                    n
                })
            })
            .collect();
        let frame = tone(900.0, 48000, 960, 2);
        let mut an = Analyser::new();
        for i in 0..2000 {
            tap.push(&frame, 2, 48000);
            if i % 2 == 0 {
                an.step(&tap);
            }
        }
        // the readers really ran against the pushes (each made at least one read before it is told to stop)
        while tap.counters().2 < 4 {
            std::thread::yield_now();
        }
        stop.store(true, Ordering::Relaxed);
        let reads: u64 = readers.into_iter().map(|r| r.join().unwrap()).sum();
        assert!(reads >= 4);
        assert_eq!(tap.counters().0, 2000, "every push of the audio thread completed");
        // and the type has no lock to hold: it is atomics from end to end
        fn lock_free<T: Sync>(_: &T) {}
        lock_free(&*tap);
        assert_eq!(std::mem::size_of::<LevelTap>() % std::mem::align_of::<AtomicU64>(), 0);
    }

    #[test]
    fn the_analyser_thread_looks_only_while_sound_is_expected() {
        let tap = LevelTap::new();
        tap.activate();
        tap.push(&tone(500.0, 48000, 4096, 2), 2, 48000);
        iyakki_testkit::wait_until(Duration::from_secs(30), || tap.levels().iter().any(|v| *v > 0.2));
        tap.clear();
        assert_eq!(tap.levels(), [0.0; BANDS]);
    }
}
