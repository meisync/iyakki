//! The IYAKKI audio mixer: several sound sources share one sound card with low CPU, where ALSA's `dmix` spins a core (the T2
//! MacBook's `aaudio`, see `docs/development/AUDIO-MIXER.md`).
//!
//! * [`engine`]: the pure mix engine (sources, ring buffers, resampling, channel mapping, ducking, gain ramps, saturation).
//! * [`resample`]: the in-house windowed-sinc converter.
//! * [`sink`]: where the result goes (`aplay` on IYAKKI's output, or a fake in tests).
//! * this file: the [`Mixer`] service (one thread, paced at 20 ms periods, stops writing when idle), its statistics, the
//!   process-wide instance behind the `sound.mixer` setting and a helper that plays a WAV through it.
//!
//! Off by default. When it is off [`Mixer::open_source`] answers [`MixError::Disabled`] and every caller keeps its old path (one
//! program at a time, `Busy` for the SDK).

pub mod clock;
pub mod engine;
pub mod pcm;
pub mod pcm_selftest;
pub mod resample;
pub mod sink;
pub mod sink_audioqueue;
pub mod tee;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod stress_tests;

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub use clock::MixClock;
pub use engine::{Engine, EngineCfg, PeriodInfo, SourceKind, SourceWriter};
pub use sink::{AplaySink, FakeSink, Sink};

use engine::{SourceShared, Wake};

/// The most sources at once.
pub const MAX_SOURCES: usize = 16;
/// After the sink could not be opened, new sources are refused (`Busy`) for this long.
pub const OPEN_RETRY: Duration = Duration::from_secs(2);
/// KI-9997: a card that keeps refusing is asked again after 2 s, 4 s, 8 s ... and never later than this.
const OPEN_RETRY_MAX: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MixError {
    /// The mixer is switched off (Settings -> Sound): the caller keeps its one-program-at-a-time path.
    Disabled,
    /// The card could not be opened (another program holds it) or an exclusive source holds the mixer, or it is full of
    /// more important sources. `holder` is a label for the message.
    Busy { holder: String },
    Invalid(String),
    /// The mixer was shut down.
    Closed,
}

impl std::fmt::Display for MixError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MixError::Disabled => write!(f, "the sound mixer is off (Settings -> Sound)"),
            MixError::Busy { holder } => write!(f, "the speaker is in use by {holder}"),
            MixError::Invalid(e) => write!(f, "{e}"),
            MixError::Closed => write!(f, "the sound mixer stopped"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MixerCfg {
    pub engine: EngineCfg,
    /// No audio from any source for this long: the sink is closed so the card can sleep.
    pub idle_ms: u32,
    /// Periods of mixed audio kept written ahead of the card (absorbs scheduling stalls; adds this much latency to ducking and
    /// to a new source). 15 periods are 300 ms.
    pub lead_periods: u32,
    /// While a live source (the browser's sound) is open: periods kept written ahead of the card, and the device buffer and period
    /// asked of the sink, in ms. See [`MixerCfg::with_live_target_ms`].
    pub live_lead_periods: u32,
    pub live_sink_buffer_ms: u32,
    pub live_sink_period_ms: u32,
    /// Ask for a higher scheduling priority for the mixer thread (failure is ignored and noted in the status).
    pub raise_priority: bool,
    /// Sleep to the period clock. Tests turn this off to mix faster than real time.
    pub realtime: bool,
}

impl Default for MixerCfg {
    fn default() -> Self {
        MixerCfg { engine: EngineCfg::default(), idle_ms: 1500, lead_periods: 15, live_lead_periods: 2, live_sink_buffer_ms: 40, live_sink_period_ms: 10, raise_priority: true, realtime: true }
    }
}

/// The end-to-end budget for the browser's sound, ms (pipe + ring + device), before the page's own decoder. Settable with the
/// environment variable `IYAKKI_WEB_AUDIO_LATENCY_MS` (20 to 500), default [`DEFAULT_LIVE_TARGET_MS`].
pub const DEFAULT_LIVE_TARGET_MS: u32 = 100;

impl MixerCfg {
    /// Derive the live-source numbers from one target in ms: the device buffer 40 %, the source's ring 20 %, the lead of the mixer
    /// the same as the device buffer (rounded to periods, at least 1), the start level as the ring. At 100 ms: device 40 ms in 10 ms
    /// periods, ring 20 ms (one period), lead 2 periods, and the pipe of the web engine one page (4 KB, 21 ms).
    pub fn with_live_target_ms(mut self, target_ms: u32) -> MixerCfg {
        let t = target_ms.clamp(20, 500);
        let period_ms = self.engine.period().as_millis().max(1) as u32;
        self.live_sink_buffer_ms = (t * 40 / 100).max(10);
        self.live_sink_period_ms = (self.live_sink_buffer_ms / 4).clamp(5, 50);
        self.live_lead_periods = (self.live_sink_buffer_ms / period_ms).max(1);
        self.engine.live_ring_ms = (t * 20 / 100).max(period_ms);
        self.engine.live_prefill_ms = self.engine.live_ring_ms.min(period_ms);
        self
    }

    /// The configuration of the process-wide mixer: defaults, with the live target from the environment when it holds a number.
    pub fn from_env() -> MixerCfg {
        let t = std::env::var("IYAKKI_WEB_AUDIO_LATENCY_MS").ok().and_then(|v| v.trim().parse::<u32>().ok()).unwrap_or(DEFAULT_LIVE_TARGET_MS);
        MixerCfg::default().with_live_target_ms(t)
    }
}

/// What the sound doctor and the Devices popover read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    /// The thread has sources to serve.
    pub running: bool,
    pub sink_open: bool,
    pub sink: String,
    pub sources: usize,
    pub periods: u64,
    /// Times a source ran dry while sounding (network, decoder or TTS too slow). Silent and faded, never a click.
    pub underruns: u64,
    /// The same by kind (index = `SourceKind::priority()`: radio, media, notification, speech, alarm).
    pub starved: [u64; 5],
    /// Times the mixer thread came too late: the card had run out of mixed audio (a scheduling stall longer than the lead).
    pub sink_late: u64,
    /// Times the mixer thread went round its loop (its wake-ups), and how many of its waits were pacing sleeps on its own clock model. With
    /// the built-in player's device the loop goes round once per period and never sleeps to pace: the blocking write is its wait.
    pub loops: u64,
    pub pacing_sleeps: u64,
    /// The least queued time among the streams that are sounding, ms (how close the nearest underrun is).
    pub buffered_ms: u32,
    /// Mixed audio written ahead of the card, ms (by the mixer's clock).
    pub ahead_ms: u32,
    /// What the mixer thread itself used, percent of one core (mixing, resampling, writing).
    pub thread_cpu_percent: f32,
    /// How the thread was prioritised: "realtime 10", "nice -10", "normal (not permitted)".
    pub priority: String,
    /// Buffer sizes of the sink.
    pub sink_detail: String,
    pub clipped: u64,
    /// Time spent mixing, as a share of the time the periods cover (percent of one core, mixing only).
    pub cpu_percent: f32,
    pub mix_us_last: u32,
    pub ducking: bool,
    pub peak: f32,
    pub sink_opens: u64,
    pub last_error: Option<String>,
    mix_ns: u64,
}

impl Stats {
    /// One line for the doctor / Devices popover.
    pub fn line(&self) -> String {
        let state = if self.sink_open { "playing" } else if self.running { "waiting" } else { "idle" };
        let mut s = format!("mixer {state}: {} source(s), {:.1}% of a core, {} underrun(s)", self.sources, self.cpu_percent, self.underruns);
        if self.sink_late > 0 {
            s.push_str(&format!(", {} late period(s)", self.sink_late));
        }
        if self.ducking {
            s.push_str(", ducking");
        }
        if let Some(e) = &self.last_error {
            s.push_str(&format!("; last problem: {e}"));
        }
        s
    }
}

impl Stats {
    /// The longer text of Settings -> Sound: the line above with the numbers that tell a starved source from a late mixer.
    pub fn detail(&self) -> String {
        let k = |i: usize| self.starved[i];
        let mut s = format!(
            "{} source(s) · {:.1}% of a core · {} underrun(s) from sources (radio {}, media {}, speech {}, other {}) · {} late period(s) · {} ms buffered, {} ms ahead · mixer thread {:.1}% CPU",
            self.sources,
            self.cpu_percent,
            self.underruns,
            k(0),
            k(1),
            k(3),
            k(2) + k(4),
            self.sink_late,
            self.buffered_ms,
            self.ahead_ms,
            self.thread_cpu_percent
        );
        if !self.priority.is_empty() {
            s.push_str(&format!(" · priority {}", self.priority));
        }
        if !self.sink_detail.is_empty() {
            s.push_str(&format!(" · {}", self.sink_detail));
        }
        s
    }
}

/// A source as the UI lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceInfo {
    pub id: u64,
    pub kind: SourceKind,
    pub label: String,
    pub rate: u32,
    pub channels: usize,
    pub buffered_ms: u32,
    pub gain: f32,
}

type MasterFn = Arc<dyn Fn() -> f32 + Send + Sync>;

/// Where the per-person buses of the mixer go (F-CLIENT-03): `wanted` says whether anybody listens to them (the mixer builds them only then),
/// `put(owner, rate, channels, pcm)` takes one period of one owner's mix (`""` is the machine's own sounds).
pub struct BusTap {
    pub wanted: Box<dyn Fn() -> bool + Send + Sync>,
    pub put: Box<dyn Fn(&str, u32, u8, &[i16]) + Send + Sync>,
}

struct Inner {
    cfg: MixerCfg,
    wake: Arc<Wake>,
    pending: Mutex<Vec<Arc<SourceShared>>>,
    registry: Mutex<Vec<Arc<SourceShared>>>,
    evictions: Mutex<Vec<u64>>,
    next_id: AtomicU64,
    shutdown: AtomicBool,
    enabled: AtomicBool,
    stats: Mutex<Stats>,
    master: Mutex<Option<MasterFn>>,
    master_fixed: AtomicU32,
    bus_tap: Mutex<Option<Arc<BusTap>>>,
    open_error: Mutex<Option<(Duration, String)>>,
    clock: MixClock,
}

pub struct Mixer {
    inner: Arc<Inner>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl std::fmt::Debug for Mixer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Mixer")
    }
}

impl Mixer {
    /// Start the mixer thread (it sleeps until the first source arrives).
    pub fn start(cfg: MixerCfg, sink: Box<dyn Sink>) -> Mixer {
        Self::start_with_clock(cfg, sink, MixClock::real())
    }

    /// The same on a given clock. With [`MixClock::manual`] the thread mixes only what [`Mixer::advance`] lets time cover (tests).
    pub fn start_with_clock(cfg: MixerCfg, sink: Box<dyn Sink>, clock: MixClock) -> Mixer {
        let inner = Arc::new(Inner {
            cfg,
            wake: Wake::with_clock(clock.clone()),
            pending: Mutex::new(Vec::new()),
            registry: Mutex::new(Vec::new()),
            evictions: Mutex::new(Vec::new()),
            next_id: AtomicU64::new(1),
            shutdown: AtomicBool::new(false),
            enabled: AtomicBool::new(true),
            stats: Mutex::new(Stats::default()),
            master: Mutex::new(None),
            master_fixed: AtomicU32::new(1.0f32.to_bits()),
            bus_tap: Mutex::new(None),
            open_error: Mutex::new(None),
            clock,
        });
        let i2 = inner.clone();
        let handle = std::thread::Builder::new().name("iyakki-mixer".into()).spawn(move || run(i2, sink)).ok();
        Mixer { inner, thread: Mutex::new(handle) }
    }

    /// The clock the mixer paces itself on.
    pub fn clock(&self) -> &MixClock {
        &self.inner.clock
    }

    /// Manual clock only: lets `by` of time pass and returns when the mixer thread has mixed every period that time covers and
    /// is asleep again. One period at a time models a thread that is always on time; a larger step models a stall of that length.
    pub fn advance(&self, by: Duration) {
        assert!(self.inner.clock.is_manual(), "Mixer::advance needs a mixer started with MixClock::manual()");
        self.inner.clock.advance(by);
        self.settle();
    }

    /// Manual clock only: returns when the mixer thread has done all it can at the current time (after a write, a finish or an open).
    pub fn settle(&self) {
        self.inner.clock.settle(Duration::from_secs(120));
    }

    /// Tests: `(sources that are sounding, how many of them have less than `min_ms` queued and are not finished)`. A test that drives a
    /// manual clock lets a period pass only when the second number is 0, so a slow decoder thread never leaves the card a gap.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn feed_state(&self, min_ms: u32) -> (usize, usize) {
        let reg = self.inner.registry.lock().unwrap_or_else(|e| e.into_inner());
        let live: Vec<_> = reg.iter().filter(|s| !s.is_gone() && !s.is_paused()).collect();
        (live.len(), live.iter().filter(|s| !s.is_closed() && s.buffered_ms() < min_ms).count())
    }

    pub fn set_enabled(&self, on: bool) {
        self.inner.enabled.store(on, Ordering::SeqCst);
    }
    pub fn enabled(&self) -> bool {
        self.inner.enabled.load(Ordering::SeqCst)
    }

    /// The master volume as a fixed factor (0.0 to 1.0).
    pub fn set_master(&self, g: f32) {
        self.inner.master_fixed.store(g.clamp(0.0, 4.0).to_bits(), Ordering::SeqCst);
    }

    /// The master volume as a function read every period (the global mixer follows Settings -> Sound with it).
    pub fn set_master_fn(&self, f: impl Fn() -> f32 + Send + Sync + 'static) {
        *self.inner.master.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(f));
    }

    /// Hand each person's own mix to `tap` (F-CLIENT-03): while `tap.wanted` says yes, every period also builds one bus per owner of a sound
    /// (`SourceWriter::set_owner`), and each is given to `tap.put` after the period is written to the output.
    pub fn set_bus_tap(&self, tap: BusTap) {
        *self.inner.bus_tap.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(tap));
    }

    pub fn open_source(&self, kind: SourceKind, rate: u32, channels: usize) -> Result<SourceWriter, MixError> {
        self.open_source_with(kind, rate, channels, kind.label(), false)
    }

    /// `label` names the holder in messages; `exclusive` refuses every other source except alarms while this one is open (and,
    /// at unity gain, same rate and channels, passes its samples through unchanged).
    pub fn open_source_with(&self, kind: SourceKind, rate: u32, channels: usize, label: &str, exclusive: bool) -> Result<SourceWriter, MixError> {
        self.open_inner(kind, rate, channels, label, exclusive, false)
    }

    /// A low-latency source for sound that must stay with a picture (the browser): a ring of a few ms, a start level of one
    /// period, a short write-ahead of the mixer and a small device buffer while it is open (`MixerCfg::live_*`). The writer waits
    /// when the ring is full, so the program is paced by the speaker with at most the ring queued.
    pub fn open_live_source(&self, kind: SourceKind, rate: u32, channels: usize, label: &str) -> Result<SourceWriter, MixError> {
        self.open_inner(kind, rate, channels, label, false, true)
    }

    fn open_inner(&self, kind: SourceKind, rate: u32, channels: usize, label: &str, exclusive: bool, live: bool) -> Result<SourceWriter, MixError> {
        let i = &self.inner;
        if i.shutdown.load(Ordering::SeqCst) {
            return Err(MixError::Closed);
        }
        if !self.enabled() {
            return Err(MixError::Disabled);
        }
        if !(8_000..=192_000).contains(&rate) || !(1..=8).contains(&channels) {
            return Err(MixError::Invalid(format!("{rate} Hz with {channels} channel(s) is not a supported sound format")));
        }
        if let Some((at, why)) = i.open_error.lock().unwrap_or_else(|e| e.into_inner()).clone() {
            if i.clock.now().saturating_sub(at) < OPEN_RETRY {
                return Err(MixError::Busy { holder: why });
            }
        }
        let mut reg = i.registry.lock().unwrap_or_else(|e| e.into_inner());
        reg.retain(|s| !s.is_gone());
        if let Some(x) = reg.iter().find(|s| s.exclusive) {
            if kind != SourceKind::Alarm {
                return Err(MixError::Busy { holder: x.label.clone() });
            }
        }
        if exclusive && !reg.is_empty() {
            return Err(MixError::Busy { holder: reg[0].label.clone() });
        }
        if reg.len() >= MAX_SOURCES {
            // the least important (oldest first) gives way to a more important one
            let victim = reg.iter().filter(|s| s.kind.priority() < kind.priority()).min_by_key(|s| (s.kind.priority(), s.id)).map(|s| (s.id, s.clone()));
            match victim {
                Some((id, s)) => {
                    s.mark_gone(true);
                    i.evictions.lock().unwrap_or_else(|e| e.into_inner()).push(id);
                    reg.retain(|x| x.id != id);
                }
                None => return Err(MixError::Busy { holder: "too many sounds at once".into() }),
            }
        }
        let id = i.next_id.fetch_add(1, Ordering::SeqCst);
        let shared = SourceShared::new_with(id, kind, label, rate, channels, exclusive, i.wake.clone(), live.then_some(i.cfg.engine.live_ring_ms));
        shared.set_level(level_of(label));
        reg.push(shared.clone());
        drop(reg);
        i.pending.lock().unwrap_or_else(|e| e.into_inner()).push(shared.clone());
        i.wake.notify();
        Ok(SourceWriter { s: shared })
    }

    pub fn stats(&self) -> Stats {
        self.inner.stats.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn sources(&self) -> Vec<SourceInfo> {
        let reg = self.inner.registry.lock().unwrap_or_else(|e| e.into_inner());
        reg.iter()
            .filter(|s| !s.is_gone())
            .map(|s| SourceInfo {
                id: s.id,
                kind: s.kind,
                label: s.label.clone(),
                rate: s.rate,
                channels: s.channels,
                buffered_ms: s.buffered_ms(),
                gain: s.gain(),
            })
            .collect()
    }

    /// Play a WAV through the mixer and return when it has been mixed (or why it could not be).
    pub fn play_wav(&self, kind: SourceKind, wav: &[u8], label: &str) -> Result<(), MixError> {
        let w16 = crate::audioout::to_pcm16_wav(wav);
        let w = crate::voice::parse_wav(w16.as_deref().unwrap_or(wav)).map_err(MixError::Invalid)?;
        let src = self.open_source_with(kind, w.rate, w.channels as usize, label, false)?;
        let secs = w.samples.len() as f64 / (w.rate as f64 * w.channels as f64);
        src.write_i16_wait(&w.samples, Duration::from_secs_f64(secs + 3.0)).map_err(|e| MixError::Busy { holder: e })?;
        src.finish_and_wait(Duration::from_secs_f64(secs + 3.0));
        Ok(())
    }

    /// Stop the thread and let go of the device. Sources end.
    pub fn shutdown(&self) {
        self.inner.shutdown.store(true, Ordering::SeqCst);
        self.inner.clock.stop();
        self.inner.wake.cv.notify_all();
        let h = self.thread.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(h) = h {
            let _ = h.join();
        }
    }
}

impl Drop for Mixer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn set_error(inner: &Inner, e: Option<String>) {
    *inner.open_error.lock().unwrap_or_else(|x| x.into_inner()) = e.clone().map(|e| (inner.clock.now(), e.clone()));
    inner.stats.lock().unwrap_or_else(|x| x.into_inner()).last_error = e;
}

/// The thread's CPU time, ns.
fn thread_cpu_ns() -> u64 {
    let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: clock_gettime writes the timespec we pass
    if unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut ts) } != 0 {
        return 0;
    }
    ts.tv_sec as u64 * 1_000_000_000 + ts.tv_nsec as u64
}

/// Nice -10 and, if permitted, round-robin real time at a low priority, for the calling thread. Returns what worked.
fn raise_thread_priority() -> String {
    // SAFETY: plain scheduling calls on the calling thread
    unsafe {
        let mut what = String::from("normal (not permitted)");
        if libc::setpriority(libc::PRIO_PROCESS, 0, -10) == 0 {
            what = "nice -10".into();
        }
        let mut sp: libc::sched_param = std::mem::zeroed();
        sp.sched_priority = 10;
        if crate::oscompat::sched_setscheduler(0, libc::SCHED_RR, &sp) == 0 {
            what = "realtime 10".into();
        }
        what
    }
}

fn run(inner: Arc<Inner>, mut sink: Box<dyn Sink>) {
    let cfg = inner.cfg;
    let priority = if cfg.raise_priority { raise_thread_priority() } else { "normal".into() };
    log::info!("mixer: thread priority {priority}");
    inner.stats.lock().unwrap_or_else(|e| e.into_inner()).priority = priority;
    let mut engine = Engine::new(cfg.engine);
    let period = cfg.engine.period();
    let period_ms = period.as_secs_f32() * 1000.0;
    let normal_lead = period * cfg.lead_periods;
    let live_lead = period * cfg.live_lead_periods.max(1).min(cfg.lead_periods.max(1));
    let live_profile = (cfg.live_sink_buffer_ms, cfg.live_sink_period_ms);
    let mut lead: Duration;
    let mut out: Vec<i16> = Vec::with_capacity(cfg.engine.period_frames * cfg.engine.channels);
    // the card's timeline: it began playing at `anchor` and has been given `written` of audio since
    let clock = inner.clock.clone();
    let mut anchor = clock.now();
    let mut written = Duration::ZERO;
    let mut late = 0u64;
    let (mut loops, mut pacing_sleeps) = (0u64, 0u64);
    let mut cpu_win = (Instant::now(), thread_cpu_ns());
    let mut thread_cpu = 0.0f32;
    let mut idle_ms = 0.0f32;
    let mut retry_at: Option<Duration> = None;
    // KI-9997: how many opens failed in a row, and the sentence of the last one (the same sentence is logged once)
    let mut open_fails: u32 = 0;
    let mut open_fail_text: Option<String> = None;
    let nap = |inner: &Inner, d: Duration, events_seen: u64| {
        if clock.is_manual() {
            // the nap is `d` of the manual clock, or until something arrives that the thread has not looked at yet
            clock.nap(d, events_seen);
            return;
        }
        inner.wake.sleeping.store(true, Ordering::SeqCst);
        let g = inner.wake.m.lock().unwrap_or_else(|e| e.into_inner());
        if !inner.shutdown.load(Ordering::SeqCst) && inner.pending.lock().unwrap_or_else(|e| e.into_inner()).is_empty() {
            let _ = inner.wake.cv.wait_timeout(g, d);
        }
        inner.wake.sleeping.store(false, Ordering::SeqCst);
    };
    while !inner.shutdown.load(Ordering::SeqCst) {
        let events_seen = clock.events();
        loops += 1;
        for s in inner.pending.lock().unwrap_or_else(|e| e.into_inner()).drain(..) {
            engine.add(s);
        }
        for id in inner.evictions.lock().unwrap_or_else(|e| e.into_inner()).drain(..) {
            engine.evict(id);
        }
        if engine.source_count() == 0 {
            if sink.is_open() {
                sink.close();
            }
            inner.wake.end_us.store(0, Ordering::SeqCst);
            {
                let mut st = inner.stats.lock().unwrap_or_else(|e| e.into_inner());
                st.running = false;
                st.sink_open = false;
                st.sources = 0;
                st.ducking = false;
                st.buffered_ms = 0;
                st.ahead_ms = 0;
            }
            nap(&inner, Duration::from_millis(250), events_seen);
            idle_ms = 0.0;
            continue;
        }
        // the chosen output changed while sound plays (Settings → Sound, a monitor plugged in): close the card, the branch below opens
        // it again on the new device; the sources keep their queues, so what plays goes on after a short gap
        if sink.is_open() && sink.stale() {
            log::info!("mixer: the sound output changed; playing on the new one");
            sink.close();
            inner.wake.end_us.store(0, Ordering::SeqCst);
        }
        // a live source (the browser) wants a short lead and a small device buffer: a device opened with the big one is closed
        // without play-out and opened again (a gap of a few tens of ms, once). The big one comes back only after the card slept
        let want_live = engine.has_live();
        if want_live && sink.is_open() && sink.low_latency().is_none() {
            log::info!("mixer: a live source arrived; the sound device is reopened with a small buffer");
            sink.abort();
            inner.wake.end_us.store(0, Ordering::SeqCst);
        }
        if !sink.is_open() {
            sink.set_low_latency(want_live.then_some(live_profile));
        }
        lead = if sink.is_open() && sink.low_latency().is_some() { live_lead } else { normal_lead };
        // the card must be open before audio is taken from the sources
        if !sink.is_open() && engine.wants_sink() {
            if retry_at.is_none_or(|t| clock.now() >= t) {
                match sink.open(cfg.engine.rate, cfg.engine.channels) {
                    Ok(()) => {
                        retry_at = None;
                        open_fails = 0;
                        open_fail_text = None;
                        // pre-roll: the whole lead is written at once as silence, so the card never starts empty and the sources
                        // (some may hold less than the lead) are drained at the pace of the clock from the first sound on
                        anchor = clock.now();
                        written = Duration::ZERO;
                        lead = if sink.low_latency().is_some() { live_lead } else { normal_lead };
                        if cfg.realtime && !sink.paces() {
                            let zeros = vec![0i16; cfg.engine.period_frames * cfg.engine.channels];
                            for _ in 0..(lead.as_micros() / period.as_micros().max(1)) as u32 {
                                if sink.write(&zeros).is_err() {
                                    break;
                                }
                                written += period;
                            }
                        }
                        idle_ms = 0.0;
                        set_error(&inner, None);
                        let mut st = inner.stats.lock().unwrap_or_else(|e| e.into_inner());
                        st.sink_opens += 1;
                        st.sink_detail = sink.detail();
                    }
                    Err(e) => {
                        open_fails = open_fails.saturating_add(1);
                        if open_fail_text.as_deref() != Some(e.as_str()) {
                            log::info!("mixer: cannot open the sound device: {e} (asking again later, and less often while it keeps failing)");
                            open_fail_text = Some(e.clone());
                        }
                        let wait = OPEN_RETRY.saturating_mul(1u32 << (open_fails - 1).min(5)).min(OPEN_RETRY_MAX);
                        retry_at = Some(clock.now() + wait);
                        set_error(&inner, Some(e));
                    }
                }
            }
            if !sink.is_open() {
                nap(&inner, Duration::from_millis(100), events_seen);
                continue;
            }
        }
        // pace by what the card has in hand: stay `lead` ahead of it, no further (the sources are drained as late as possible,
        // so ducking and new sources are heard soon); a thread that was stalled mixes the periods it missed back to back
        // a device that paces (the built-in player: the write blocks until the card has room) is its own clock: no model, no sleep here
        let paced_by_device = sink.is_open() && sink.paces();
        if paced_by_device {
            late = sink.xruns();
        }
        if cfg.realtime && sink.is_open() && !paced_by_device {
            let elapsed = clock.now().saturating_sub(anchor);
            if written > Duration::ZERO && elapsed > written {
                // the card ran out of mixed audio before this period was ready
                late += 1;
                if late <= 5 {
                    log::info!("mixer: late by {} ms (the mixer thread was not scheduled in time)", (elapsed - written).as_millis());
                }
                anchor = clock.now().checked_sub(written).unwrap_or_else(|| clock.now());
            } else if written > elapsed + lead {
                pacing_sleeps += 1;
                clock.sleep(written - elapsed - lead);
                if inner.shutdown.load(Ordering::SeqCst) {
                    break;
                }
            }
        }
        let master = inner.master.lock().unwrap_or_else(|e| e.into_inner()).clone().map_or_else(|| f32::from_bits(inner.master_fixed.load(Ordering::SeqCst)), |f| f());
        // when the end of this period is heard: the mixer's own clock says `written + period` after the anchor, and the card starts only
        // once its buffer is full, so what it holds beyond the lead is a delay the clock does not know
        let card_extra_us = (sink.latency_ms() as u64 * 1000).saturating_sub(lead.as_micros() as u64);
        let end = if paced_by_device {
            // the card holds at most its buffer: what is mixed now is heard that much later (less while the buffer is not full)
            clock.now_us() + sink.latency_ms() as u64 * 1000
        } else if sink.is_open() { clock.now_us() + (written + period).saturating_sub(clock.now().saturating_sub(anchor)).as_micros() as u64 + card_extra_us } else { 0 };
        inner.wake.end_us.store(end, Ordering::SeqCst);
        // what mixing cost is this thread's CPU time (a thread kept off the CPU by a busy machine is waiting, not mixing); where the system
        // has no per-thread CPU clock the wall time stands in
        let (t0, cpu0) = (Instant::now(), thread_cpu_ns());
        let bus_tap = inner.bus_tap.lock().unwrap_or_else(|e| e.into_inner()).clone();
        engine.set_buses(bus_tap.as_ref().is_some_and(|t| (t.wanted)()));
        let info = engine.mix_period(master, &mut out);
        let cpu1 = thread_cpu_ns();
        let spent = if cpu0 > 0 && cpu1 >= cpu0 { Duration::from_nanos(cpu1 - cpu0) } else { t0.elapsed() };
        if info.supplying > 0 {
            idle_ms = 0.0;
        } else {
            idle_ms += period_ms;
        }
        if sink.is_open() {
            if idle_ms >= cfg.idle_ms as f32 {
                // nothing to play for a while: let the card sleep (the sources stay registered)
                sink.close();
                inner.wake.end_us.store(0, Ordering::SeqCst);
            } else if let Err(e) = sink.write(&out) {
                log::info!("mixer: the sound device stopped: {e}");
                sink.close();
                inner.wake.end_us.store(0, Ordering::SeqCst);
                set_error(&inner, Some(e));
                retry_at = Some(clock.now() + OPEN_RETRY);
            } else {
                written += period;
                if let Some(t) = &bus_tap {
                    for (owner, pcm) in &engine.bus_out {
                        (t.put)(owner, cfg.engine.rate, cfg.engine.channels as u8, pcm);
                    }
                }
            }
        }
        if cpu_win.0.elapsed() >= Duration::from_secs(1) {
            let ns = thread_cpu_ns();
            thread_cpu = ((ns.saturating_sub(cpu_win.1)) as f64 / cpu_win.0.elapsed().as_nanos().max(1) as f64 * 100.0) as f32;
            cpu_win = (Instant::now(), ns);
        }
        let is_open = sink.is_open();
        let ahead = if is_open && cfg.realtime { written.saturating_sub(clock.now().saturating_sub(anchor)).as_millis() as u32 } else { 0 };
        let name = sink.name();
        {
            let mut st = inner.stats.lock().unwrap_or_else(|e| e.into_inner());
            st.running = true;
            st.sources = info.sources;
            st.periods = engine.periods;
            st.underruns = engine.underruns;
            st.starved = engine.starved;
            st.sink_late = late;
            st.loops = loops;
            st.pacing_sleeps = pacing_sleeps;
            st.buffered_ms = engine.buffered_ms();
            st.ahead_ms = ahead;
            st.thread_cpu_percent = thread_cpu;
            st.clipped = engine.clipped;
            st.mix_ns += spent.as_nanos() as u64;
            st.mix_us_last = spent.as_micros() as u32;
            st.cpu_percent = (st.mix_ns as f64 / (st.periods.max(1) as f64 * period.as_nanos() as f64) * 100.0) as f32;
            st.ducking = info.ducking;
            st.peak = info.peak;
            st.sink_open = is_open;
            st.sink = name;
        }
        if !is_open {
            // nothing is playing: do not tick at the period rate
            nap(&inner, Duration::from_millis(50), events_seen);
        }
    }
    sink.close();
    engine.clear();
    for s in inner.registry.lock().unwrap_or_else(|e| e.into_inner()).iter() {
        s.mark_gone(false);
    }
}

// ------------------------------------------------------------------------------------------------ the process-wide mixer

static GLOBAL: OnceLock<Mixer> = OnceLock::new();

/// What the person set for each kind of sound (by source name, percent 0 to 100; absent is 100). A source takes its level when it
/// opens, and [`set_source_levels`] moves the ones already playing.
static LEVELS: Mutex<BTreeMap<String, u32>> = Mutex::new(BTreeMap::new());

fn level_of(label: &str) -> f32 {
    LEVELS.lock().unwrap_or_else(|e| e.into_inner()).get(label).map_or(1.0, |p| (*p).min(100) as f32 / 100.0)
}

/// Replace the per-source levels (from the saved sound settings) and apply them to what is playing now.
pub fn set_source_levels(levels: &BTreeMap<String, u32>) {
    *LEVELS.lock().unwrap_or_else(|e| e.into_inner()) = levels.clone();
    if let Some(m) = GLOBAL.get() {
        let reg = m.inner.registry.lock().unwrap_or_else(|e| e.into_inner());
        for s in reg.iter().filter(|s| !s.is_gone()) {
            s.set_level(level_of(&s.label));
        }
    }
}

/// The sounds playing now, one entry per name, with the person's level for each: what the speaker dropdown lists.
pub fn active_sources() -> Vec<(String, u32)> {
    let Some(m) = GLOBAL.get() else { return Vec::new() };
    let mut seen: Vec<(String, u32)> = Vec::new();
    for i in m.sources() {
        if !seen.iter().any(|(l, _)| *l == i.label) {
            let pct = LEVELS.lock().unwrap_or_else(|e| e.into_inner()).get(&i.label).copied().unwrap_or(100).min(100);
            seen.push((i.label, pct));
        }
    }
    seen
}
static ENABLED: AtomicBool = AtomicBool::new(false);

/// The mixer of this computer (started on first use, on IYAKKI's output).
pub fn global() -> &'static Mixer {
    GLOBAL.get_or_init(|| {
        // the sound also goes to the web pages that listen to the session (nothing is sent when none does)
        #[cfg(target_os = "macos")]
        let device: Box<dyn Sink> = Box::new(sink_audioqueue::AudioQueueSink::new());
        #[cfg(not(target_os = "macos"))]
        // the permanent player: the kernel device with blocking writes when Settings -> Sound says built-in, else (and when the device cannot be
        // opened) the one `aplay` as before
        let device: Box<dyn Sink> = Box::new(pcm::DeviceSink::system(Box::new(AplaySink::system())));
        let m = Mixer::start(MixerCfg::from_env(), Box::new(tee::TeeSink::browser(device)));
        // a client that hears only its own person's sound (Settings, chat tool `client_sound_mode`): the per-person buses go to its route
        let (w, p) = (crate::clientmedia::audio_routes(), crate::clientmedia::audio_routes());
        m.set_bus_tap(BusTap { wanted: Box::new(move || w.per_person()), put: Box::new(move |o, r, c, pcm| { p.tap_bus(o, r, c, pcm); }) });
        // the software volume lives in the `iyakki` PCM the mixer plays into; where players must scale themselves
        // (no softvol), the factor is applied here
        // (the built-in player writes to the kernel device itself, past the software volume: the volume and mute of Settings -> Sound are applied here)
        m.set_master_fn(|| if pcm::direct() { crate::audioout::global().prefs_gain() as f32 / 100.0 } else { crate::audioout::output_state().gain() as f32 / 100.0 });
        m
    })
}

/// `sound.mixer` of Settings -> Sound.
pub fn set_enabled(on: bool) {
    // a test holding [`exclusive_route`] owns the switch: other tests' settings changes do not reach it
    if !may_change_switches() {
        return;
    }
    ENABLED.store(on, Ordering::SeqCst);
    if let Some(m) = GLOBAL.get() {
        m.set_enabled(on);
    }
}

pub fn enabled() -> bool {
    // a page that listens to the session needs the mixer, whatever Settings -> Sound says: it is where the browser gets its sound
    // on a Mac the mixer is the only way to the speakers (there is no aplay): it is always on
    PINNED_OFF.load(Ordering::SeqCst) == 0 && (cfg!(target_os = "macos") || ENABLED.load(Ordering::SeqCst) || pcm::built_in() || crate::browsermedia::audio_listeners())
}

// Test isolation. The switch is process-wide and any test that changes sound settings flips it, so tests that need a known
// route say so: many can pin it off together (players use the play command), or one can own it (and assert what it set).
// Nothing in the product calls these.
static ROUTE_GATE: std::sync::RwLock<()> = std::sync::RwLock::new(());
static PINNED_OFF: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static OWNER: Mutex<Option<std::thread::ThreadId>> = Mutex::new(None);

/// False while another thread's test owns the sound switches ([`exclusive_route`]).
pub(crate) fn may_change_switches() -> bool {
    OWNER.lock().unwrap_or_else(|e| e.into_inner()).is_none_or(|o| o == std::thread::current().id())
}

/// Tests only: one real-time mixer test at a time. Their mixer threads are paced by the wall clock (a period every 20 ms) and their
/// assertions are about what the card heard in that time; several of them starting at once, with everything else the test run does,
/// moves each other's timing by tens of milliseconds, so they take turns.
#[cfg(test)]
pub(crate) fn rt_serial() -> std::sync::MutexGuard<'static, ()> {
    static RT: Mutex<()> = Mutex::new(());
    RT.lock().unwrap_or_else(|e| e.into_inner())
}

/// While alive, the mixer is off for every thread, whatever other tests set: sounds go to the play command.
#[doc(hidden)]
pub struct CommandRoute(#[allow(dead_code)] std::sync::RwLockReadGuard<'static, ()>);

#[doc(hidden)]
pub fn pin_command_route() -> CommandRoute {
    let g = ROUTE_GATE.read().unwrap_or_else(|e| e.into_inner());
    PINNED_OFF.fetch_add(1, Ordering::SeqCst);
    CommandRoute(g)
}

impl Drop for CommandRoute {
    fn drop(&mut self) {
        PINNED_OFF.fetch_sub(1, Ordering::SeqCst);
    }
}

/// While alive, no pinned test runs and only this thread's [`set_enabled`] changes the switch.
#[doc(hidden)]
pub struct ExclusiveRoute(#[allow(dead_code)] std::sync::RwLockWriteGuard<'static, ()>);

#[doc(hidden)]
pub fn exclusive_route() -> ExclusiveRoute {
    let g = ROUTE_GATE.write().unwrap_or_else(|e| e.into_inner());
    *OWNER.lock().unwrap_or_else(|e| e.into_inner()) = Some(std::thread::current().id());
    ExclusiveRoute(g)
}

impl Drop for ExclusiveRoute {
    fn drop(&mut self) {
        *OWNER.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

/// The global mixer when the setting is on, else None (callers then use their old path).
pub fn global_if_enabled() -> Option<&'static Mixer> {
    enabled().then(|| {
        let m = global();
        m.set_enabled(true);
        m
    })
}

/// The mixer's numbers for the Sound page: None while the setting is off or the mixer was never used.
pub fn stats_if_enabled() -> Option<Stats> {
    if enabled() { GLOBAL.get().map(Mixer::stats) } else { None }
}

impl crate::services::Services {
    /// A place on the speaker for a program: `Disabled` while the mixer is off (the caller says `Busy`/keeps its own player).
    pub fn open_audio_source(&self, kind: SourceKind, rate: u32, channels: usize, label: &str) -> Result<SourceWriter, MixError> {
        global_if_enabled().ok_or(MixError::Disabled)?.open_source_with(kind, rate, channels, label, false)
    }

    /// The mixer's numbers (None while it is off or was never used).
    pub fn mixer_stats(&self) -> Option<Stats> {
        stats_if_enabled()
    }
}
