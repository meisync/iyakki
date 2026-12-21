//! The permanent player's device sink: the mixer writes straight to the kernel's playback device with BLOCKING writes of one
//! period, and that write is its only wait (no `aplay`, no pipe, no pacing sleep). See `docs/development/AUDIO-PLAYER-DESIGN.md`.
//!
//! * [`PcmOpener`] / [`PcmDevice`]: the seam. The real one is `iyakki_core_local::pcmdev::KernelPcm`; [`FakePcm`] is the test
//!   device (an in-memory recorder on the mixer's clock: it holds a buffer, blocks a writer while it is full, runs dry on request).
//! * [`DeviceSink`]: a [`Sink`]. It lays the mixer's 16-bit stereo out in the format and channel count the card took, counts
//!   underruns and goes on, reopens when the chosen output changes, and falls back to the old sink (`aplay`) when the built-in
//!   player is switched off or the device cannot be opened, with a log line that says why.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use iyakki_core_local::pcmdev::{card_device, Got, PcmFormat, Want, WriteError};

use super::sink::Sink;

/// The buffer asked of the card, in periods of the mixer (10 periods of 20 ms are 200 ms: what a stalled mix thread may miss).
pub const BUFFER_PERIODS: u32 = 10;

/// An open playback device.
pub trait PcmDevice: Send {
    fn got(&self) -> Got;
    /// Whole frames in the device's format; blocks while the card is full.
    fn write(&mut self, bytes: &[u8]) -> Result<(), WriteError>;
    fn prepare(&mut self) -> Result<(), String>;
    fn drain(&mut self);
    fn drop_now(&mut self);
}

/// Opens the playback device of a card.
pub trait PcmOpener: Send {
    fn open(&self, card: u32, device: u32, want: Want) -> Result<Box<dyn PcmDevice>, String>;
}

/// The kernel's devices of this machine.
pub struct KernelOpener;

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
impl PcmDevice for iyakki_core_local::pcmdev::KernelPcm {
    fn got(&self) -> Got {
        iyakki_core_local::pcmdev::KernelPcm::got(self)
    }
    fn write(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
        iyakki_core_local::pcmdev::KernelPcm::write(self, bytes)
    }
    fn prepare(&mut self) -> Result<(), String> {
        iyakki_core_local::pcmdev::KernelPcm::prepare(self)
    }
    fn drain(&mut self) {
        iyakki_core_local::pcmdev::KernelPcm::drain(self)
    }
    fn drop_now(&mut self) {
        iyakki_core_local::pcmdev::KernelPcm::drop_now(self)
    }
}

impl PcmOpener for KernelOpener {
    #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
    fn open(&self, card: u32, device: u32, want: Want) -> Result<Box<dyn PcmDevice>, String> {
        Ok(Box::new(iyakki_core_local::pcmdev::KernelPcm::open(card, device, want)?))
    }
    #[cfg(not(all(target_os = "linux", target_pointer_width = "64")))]
    fn open(&self, _card: u32, _device: u32, _want: Want) -> Result<Box<dyn PcmDevice>, String> {
        Err("the built-in player's device sink runs on 64-bit Linux only".into())
    }
}

/// Lay interleaved 16-bit samples of `in_ch` channels out for a card that took `got`: stereo is fanned out to more channels
/// (left to the even ones, right to the odd ones, as `softvol::fan_route` does), folded to one, and each sample is placed in
/// the card's format at full scale. `out` is reused: no allocation once it has grown to a period.
pub fn lay_out(pcm: &[i16], in_ch: usize, got: &Got, out: &mut Vec<u8>) {
    out.clear();
    let (in_ch, out_ch) = (in_ch.max(1), got.channels.max(1) as usize);
    for frame in pcm.chunks_exact(in_ch) {
        for c in 0..out_ch {
            let s: i16 = if out_ch == 1 && in_ch > 1 {
                (frame.iter().map(|s| *s as i32).sum::<i32>() / in_ch as i32) as i16
            } else {
                frame[c % in_ch]
            };
            match got.format {
                PcmFormat::S16 => out.extend_from_slice(&s.to_le_bytes()),
                // the sample in the top bits of the 32-bit word
                PcmFormat::S32 => out.extend_from_slice(&((s as i32) << 16).to_le_bytes()),
                // the sample at full scale in the low 24 bits (sign kept in the top byte)
                PcmFormat::S24In32 => out.extend_from_slice(&((s as i32) << 8).to_le_bytes()),
                PcmFormat::S24Packed => out.extend_from_slice(&((s as i32) << 8).to_le_bytes()[..3]),
            }
        }
    }
}

/// The switch "Player: built-in (new) / aplay (old)" of Settings -> Sound (`sound_player_engine`). Off by default.
static BUILT_IN: AtomicBool = AtomicBool::new(false);
/// The built-in player holds the kernel device right now (so the software volume plugin is not in the path and the mixer's master
/// gain carries the volume and mute).
static DIRECT: AtomicBool = AtomicBool::new(false);

/// `IYAKKI_SOUND_ENGINE=builtin` (or `aplay`) in the environment decides before any setting is read.
pub fn built_in_from_env() -> Option<bool> {
    engine_word(&std::env::var("IYAKKI_SOUND_ENGINE").ok()?)
}

/// `builtin` (the new player) or `aplay` (the old path), as the environment, the chat tool and the settings name them.
pub fn engine_word(word: &str) -> Option<bool> {
    match word.trim().to_ascii_lowercase().as_str() {
        "builtin" | "built-in" | "built in" | "new" | "on" | "1" => Some(true),
        "aplay" | "old" | "off" | "0" => Some(false),
        _ => None,
    }
}

pub fn set_built_in(on: bool) {
    if !super::may_change_switches() {
        return;
    }
    let on = built_in_from_env().unwrap_or(on);
    if BUILT_IN.swap(on, Ordering::SeqCst) != on {
        log::info!("sound: player engine is now {}", if on { "built-in (the kernel device, blocking writes)" } else { "aplay (the old path)" });
    }
}

pub fn built_in() -> bool {
    BUILT_IN.load(Ordering::SeqCst)
}

/// The kernel device is open by the built-in player now.
pub fn direct() -> bool {
    DIRECT.load(Ordering::SeqCst)
}

/// What the status line and the chat tool say about the engine.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EngineStatus {
    /// What the person chose.
    pub built_in: bool,
    /// What plays now: "kernel device hw:0,0 S16_LE 2 ch, buffer 200 ms, period 20 ms", "aplay", or "" when nothing is open.
    pub playing_through: String,
    /// Why the built-in player is not used although it is chosen (the device could not be opened, the output is not a kernel card).
    pub fallback_reason: Option<String>,
    pub underruns: u64,
}

static STATUS: Mutex<Option<EngineStatus>> = Mutex::new(None);
static XRUNS: AtomicU64 = AtomicU64::new(0);

/// The engine as it is now (the process-wide player).
pub fn engine_status() -> EngineStatus {
    let mut s = STATUS.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default();
    s.built_in = built_in();
    s.underruns = XRUNS.load(Ordering::SeqCst);
    s
}

fn publish(through: &str, reason: Option<String>) {
    *STATUS.lock().unwrap_or_else(|e| e.into_inner()) = Some(EngineStatus { built_in: built_in(), playing_through: through.to_string(), fallback_reason: reason, underruns: 0 });
}

/// The mixer's sink of the permanent player.
pub struct DeviceSink {
    opener: Box<dyn PcmOpener>,
    fallback: Box<dyn Sink>,
    /// The hardware device of the chosen output (`plughw:C,D`), and the generation that changes when it does.
    target: Box<dyn Fn() -> Option<String> + Send>,
    generation: Box<dyn Fn() -> u64 + Send>,
    wanted: Box<dyn Fn() -> bool + Send>,
    /// Tells the process (the mixer's master gain) whether the kernel device is in use; a test's sink tells nobody.
    global: bool,
    dev: Option<Box<dyn PcmDevice>>,
    label: String,
    in_ch: usize,
    rate: u32,
    opened_gen: u64,
    opened_wanted: bool,
    scratch: Vec<u8>,
    xruns: u64,
    reason: Option<String>,
}

impl DeviceSink {
    /// The machine's: the kernel's devices, the selector's chosen output, `aplay` as the fallback.
    pub fn system(fallback: Box<dyn Sink>) -> DeviceSink {
        let mut s = DeviceSink::new(Box::new(KernelOpener), fallback, Box::new(|| crate::audioout::global().hw_target()), Box::new(|| crate::audioout::output_state().generation()), Box::new(built_in));
        s.global = true;
        s
    }

    pub fn new(opener: Box<dyn PcmOpener>, fallback: Box<dyn Sink>, target: Box<dyn Fn() -> Option<String> + Send>, generation: Box<dyn Fn() -> u64 + Send>, wanted: Box<dyn Fn() -> bool + Send>) -> DeviceSink {
        DeviceSink { opener, fallback, target, generation, wanted, global: false, dev: None, label: String::new(), in_ch: 2, rate: 48_000, opened_gen: 0, opened_wanted: false, scratch: Vec::new(), xruns: 0, reason: None }
    }

    pub fn fallback_reason(&self) -> Option<&str> {
        self.reason.as_deref()
    }

    fn open_device(&mut self, rate: u32, channels: usize) -> Result<(), String> {
        let name = (self.target)().ok_or("no sound output is chosen")?;
        let (card, device) = card_device(&name).ok_or_else(|| format!("the output {name} is not a sound card of this machine"))?;
        let period = rate / 50;
        let dev = self.opener.open(card, device, Want { rate, period_frames: period, buffer_frames: period * BUFFER_PERIODS })?;
        let got = dev.got();
        if got.rate != rate || got.period_frames == 0 || got.buffer_frames < got.period_frames {
            return Err(format!("the sound device answered {} Hz, period {}, buffer {}", got.rate, got.period_frames, got.buffer_frames));
        }
        self.scratch.reserve(period as usize * got.channels as usize * got.format.bytes());
        self.label = format!("kernel device hw:{card},{device} {} {} ch, buffer {} ms, period {} ms", got.format.name(), got.channels, got.buffer_frames as u64 * 1000 / rate as u64, got.period_frames as u64 * 1000 / rate as u64);
        self.dev = Some(dev);
        self.in_ch = channels;
        self.rate = rate;
        Ok(())
    }

    fn let_go(&mut self, play_out: bool) {
        if let Some(mut d) = self.dev.take() {
            if play_out {
                d.drain();
            } else {
                d.drop_now();
            }
            if self.global {
                DIRECT.store(false, Ordering::SeqCst);
            }
        }
    }
}

impl Sink for DeviceSink {
    fn open(&mut self, rate: u32, channels: usize) -> Result<(), String> {
        self.opened_gen = (self.generation)();
        self.opened_wanted = (self.wanted)();
        self.reason = None;
        if self.opened_wanted {
            match self.open_device(rate, channels) {
                Ok(()) => {
                    log::info!("sound: built-in player on the {}", self.label);
                    if self.global {
                        DIRECT.store(true, Ordering::SeqCst);
                        publish(&self.label, None);
                    }
                    return Ok(());
                }
                Err(e) => {
                    // said once per open, never silently: the old path plays
                    log::info!("sound: the built-in player cannot use the device ({e}); aplay plays instead");
                    self.reason = Some(e);
                }
            }
        }
        let r = self.fallback.open(rate, channels);
        if self.global {
            publish(if r.is_ok() { "aplay" } else { "" }, self.reason.clone());
        }
        r
    }

    fn write(&mut self, pcm: &[i16]) -> Result<(), String> {
        let Some(dev) = self.dev.as_mut() else { return self.fallback.write(pcm) };
        lay_out(pcm, self.in_ch, &dev.got(), &mut self.scratch);
        match dev.write(&self.scratch) {
            Ok(()) => Ok(()),
            Err(WriteError::Underrun) => {
                // the card ran dry: counted, prepared, and this period is played (once; a second failure closes the device)
                self.xruns += 1;
                if self.global {
                    XRUNS.fetch_add(1, Ordering::SeqCst);
                }
                dev.prepare()?;
                dev.write(&self.scratch).map_err(|e| match e {
                    WriteError::Underrun => "the sound device ran dry again at once".to_string(),
                    WriteError::Failed(t) => t,
                })
            }
            Err(WriteError::Failed(t)) => Err(t),
        }
    }

    fn close(&mut self) {
        if self.dev.is_some() {
            self.let_go(true);
        } else {
            self.fallback.close();
        }
        if self.global {
            publish("", self.reason.clone());
        }
    }

    fn abort(&mut self) {
        if self.dev.is_some() {
            self.let_go(false);
        } else {
            self.fallback.abort();
        }
    }

    fn is_open(&self) -> bool {
        self.dev.is_some() || self.fallback.is_open()
    }

    fn name(&self) -> String {
        if self.dev.is_some() { "the built-in player".into() } else { self.fallback.name() }
    }

    fn detail(&self) -> String {
        match (&self.dev, &self.reason) {
            (Some(_), _) => format!("{}, {} underrun(s)", self.label, self.xruns),
            (None, Some(r)) => format!("{} (built-in player not used: {r})", self.fallback.detail()),
            (None, None) => self.fallback.detail(),
        }
    }

    fn latency_ms(&self) -> u32 {
        match &self.dev {
            Some(d) => (d.got().buffer_frames as u64 * 1000 / self.rate.max(1) as u64) as u32,
            None => self.fallback.latency_ms(),
        }
    }

    fn set_low_latency(&mut self, profile: Option<(u32, u32)>) {
        self.fallback.set_low_latency(profile);
    }

    fn low_latency(&self) -> Option<(u32, u32)> {
        // the kernel device's 200 ms buffer starts playing at the first frame: it is short enough for a live source as it is
        if self.dev.is_some() { Some((BUFFER_PERIODS * 20, 20)) } else { self.fallback.low_latency() }
    }

    fn stale(&self) -> bool {
        if !self.is_open() {
            return false;
        }
        (self.generation)() != self.opened_gen || (self.wanted)() != self.opened_wanted || (self.dev.is_none() && self.fallback.stale())
    }

    fn paces(&self) -> bool {
        self.dev.is_some()
    }

    fn xruns(&self) -> u64 {
        self.xruns
    }
}

impl Drop for DeviceSink {
    fn drop(&mut self) {
        self.let_go(false);
    }
}

// ------------------------------------------------------------------------------------------------ the fake device

/// What a [`FakePcm`] saw and how it behaves.
#[derive(Default)]
pub struct FakeCard {
    /// What the card offers.
    pub formats: Vec<PcmFormat>,
    pub channels: (u32, u32),
    /// Its own period, when it does not take the one asked for (a T2 Mac).
    pub own_period: Option<u32>,
    pub fail_open: Option<String>,
    pub opens: u32,
    pub open_names: Vec<(u32, u32)>,
    /// Everything written, as bytes in the device's format, and the frames of each write.
    pub bytes: Vec<u8>,
    pub writes: u64,
    pub got: Option<Got>,
    /// Answer the next write with an underrun (once).
    pub underrun_next: bool,
    pub prepares: u32,
    pub drains: u32,
    pub drops: u32,
    /// When (on the clock, us) the card will have played everything it was given.
    dry_at_us: u64,
    /// Times a writer had to wait for room.
    pub waits: u64,
}

/// A card for tests. Clones share one card. On a manual [`super::MixClock`] it plays at the clock's pace: a write into a full buffer waits
/// (on the clock) until a period has been played, as the kernel's blocking write does.
#[derive(Clone)]
pub struct FakePcm {
    pub card: Arc<Mutex<FakeCard>>,
    clock: super::MixClock,
}

impl FakePcm {
    pub fn new(clock: &super::MixClock) -> FakePcm {
        FakePcm { card: Arc::new(Mutex::new(FakeCard { formats: vec![PcmFormat::S16], channels: (2, 2), ..FakeCard::default() })), clock: clock.clone() }
    }
    pub fn offering(self, formats: &[PcmFormat], channels: (u32, u32)) -> FakePcm {
        {
            let mut c = self.lock();
            c.formats = formats.to_vec();
            c.channels = channels;
        }
        self
    }
    pub fn lock(&self) -> std::sync::MutexGuard<'_, FakeCard> {
        self.card.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// The 16-bit samples the card was given (first channel pair), whatever its format.
    pub fn samples(&self) -> Vec<i16> {
        let c = self.lock();
        let Some(got) = c.got else { return Vec::new() };
        let b = got.format.bytes();
        c.bytes
            .chunks_exact(b)
            .map(|s| match got.format {
                PcmFormat::S16 => i16::from_le_bytes([s[0], s[1]]),
                PcmFormat::S32 => (i32::from_le_bytes([s[0], s[1], s[2], s[3]]) >> 16) as i16,
                PcmFormat::S24In32 => (i32::from_le_bytes([s[0], s[1], s[2], s[3]]) >> 8) as i16,
                PcmFormat::S24Packed => i16::from_le_bytes([s[1], s[2]]),
            })
            .collect()
    }
}

impl PcmOpener for FakePcm {
    fn open(&self, card: u32, device: u32, want: Want) -> Result<Box<dyn PcmDevice>, String> {
        let mut c = self.lock();
        c.open_names.push((card, device));
        if let Some(e) = c.fail_open.clone() {
            return Err(e);
        }
        let format = PcmFormat::pick(&|k| c.formats.iter().any(|f| f.kernel() == k)).ok_or("the sound device takes none of S16_LE, S32_LE, S24_LE, S24_3LE")?;
        let channels = iyakki_core_local::pcmdev::pick_channels(c.channels.0, c.channels.1);
        let period = c.own_period.unwrap_or(want.period_frames);
        let buffer = if c.own_period.is_some() { period * BUFFER_PERIODS } else { want.buffer_frames };
        c.got = Some(Got { format, channels, rate: want.rate, period_frames: period, buffer_frames: buffer });
        c.opens += 1;
        c.dry_at_us = 0;
        Ok(Box::new(self.clone()))
    }
}

impl PcmDevice for FakePcm {
    fn got(&self) -> Got {
        self.lock().got.expect("an open fake card")
    }
    fn write(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
        let (got, wait_us) = {
            let mut c = self.lock();
            if std::mem::take(&mut c.underrun_next) {
                return Err(WriteError::Underrun);
            }
            let got = c.got.expect("an open fake card");
            let frames = bytes.len() / (got.format.bytes() * got.channels as usize);
            let us = frames as u64 * 1_000_000 / got.rate as u64;
            let now = self.clock.now_us();
            let buffer_us = got.buffer_frames as u64 * 1_000_000 / got.rate as u64;
            // what the card still holds, and how long until there is room for this write
            let held = c.dry_at_us.saturating_sub(now);
            let wait = (held + us).saturating_sub(buffer_us);
            c.dry_at_us = c.dry_at_us.max(now) + us;
            c.writes += 1;
            c.bytes.extend_from_slice(bytes);
            if wait > 0 {
                c.waits += 1;
            }
            (got, wait)
        };
        let _ = got;
        if wait_us > 0 {
            // the blocking write: the writer sleeps on the card's clock
            self.clock.sleep(std::time::Duration::from_micros(wait_us));
        }
        Ok(())
    }
    fn prepare(&mut self) -> Result<(), String> {
        let mut c = self.lock();
        c.prepares += 1;
        c.dry_at_us = 0;
        Ok(())
    }
    fn drain(&mut self) {
        self.lock().drains += 1;
    }
    fn drop_now(&mut self) {
        self.lock().drops += 1;
    }
}

#[cfg(test)]
#[path = "pcm_tests.rs"]
mod tests;
