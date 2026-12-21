//! Seamless dictation (F-SDK-7510): the microphone is never stopped between phrases. A capture thread drains the sound as it comes (it is never blocked), the
//! [`Endpointer`] cuts it into chunks at the person's pauses (and at a longest chunk, with a small overlap so no word is lost), a bounded queue hands the chunks to
//! one worker that turns them into words in order, and the words land in a mailbox the screen reads on its heartbeat without ever waiting ([`Streamer::take_events`]).
//! Nothing is dropped silently: when the worker falls behind the audio waits in a backlog and the screen is told "catching up"; a chunk the engine cannot read becomes
//! [`StreamEvent::NotUnderstood`] and the rest goes on. Time is the sound itself (16 kHz samples), so a test needs no clock; the threads are a thin loop over
//! [`Streamer::pump`] and [`Streamer::work_one`], which a test calls by hand.

use std::collections::VecDeque;
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::voicedesk::Capture;

/// Samples per second of the recording.
pub const RATE: usize = 16_000;
/// One look at the sound is 20 ms.
pub const FRAME: usize = RATE / 50;
const FRAME_MS: u32 = 20;
/// The pause that ends a chunk unless the person chose another (0.6 s; the old pause that ended a whole dictation was 1.5 s).
pub const DEFAULT_PAUSE_MS: u32 = 600;
/// The shortest and longest pause the person may set.
pub const MIN_PAUSE_MS: u32 = 300;
pub const MAX_PAUSE_MS: u32 = 3000;
/// A chunk is cut at the latest after this long, at the quietest moment of its last two seconds.
pub const MAX_CHUNK_MS: u32 = 12_000;
/// The sound of the end of a cut chunk that starts the next one again, so a word on the seam is heard whole.
pub const OVERLAP_MS: u32 = 300;
/// Less talking than this in a chunk is a click or a bump, not words.
pub const MIN_VOICED_MS: u32 = 120;
/// Quiet before the first loud frame that is kept (the start of a word is soft).
const PRE_ROLL_FRAMES: usize = 10;
/// The quietest level (rms) that can be speech whatever the room.
const SPEECH_MIN_RMS: f32 = 200.0;
/// Speech is this many times the noise of the room.
const SPEECH_OVER_FLOOR: f32 = 3.0;
/// Chunks waiting for the worker before the rest wait in the backlog (never dropped).
pub const QUEUE_BOUND: usize = 4;
/// "Catching up" is said when this many chunks wait.
pub const BEHIND_AT: usize = 2;
/// The same words are not written twice on a seam: at most this many words are compared.
const SEAM_WORDS: usize = 4;

/// The pause choices on the Dictate page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PauseChoice {
    Fast,
    Normal,
    Patient,
}

impl PauseChoice {
    pub const ALL: [PauseChoice; 3] = [PauseChoice::Fast, PauseChoice::Normal, PauseChoice::Patient];

    pub fn ms(self) -> u32 {
        match self {
            PauseChoice::Fast => 400,
            PauseChoice::Normal => 600,
            PauseChoice::Patient => 1000,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            PauseChoice::Fast => "Fast",
            PauseChoice::Normal => "Normal",
            PauseChoice::Patient => "Patient",
        }
    }

    /// The choice whose pause is exactly `ms`, if there is one.
    pub fn from_ms(ms: u32) -> Option<PauseChoice> {
        PauseChoice::ALL.into_iter().find(|c| c.ms() == ms)
    }

    /// A choice by its word (any case), for the chat tool.
    pub fn parse(word: &str) -> Option<PauseChoice> {
        PauseChoice::ALL.into_iter().find(|c| c.label().eq_ignore_ascii_case(word.trim()))
    }
}

/// Why a chunk was cut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CutWhy {
    Pause,
    Longest,
    End,
}

/// One chunk of talking, 16 kHz mono.
#[derive(Clone, Debug, PartialEq)]
pub struct Cut {
    pub pcm: Vec<i16>,
    pub why: CutWhy,
}

fn rms(frame: &[i16]) -> f32 {
    if frame.is_empty() {
        return 0.0;
    }
    let sum: f64 = frame.iter().map(|&s| f64::from(s) * f64::from(s)).sum();
    (sum / frame.len() as f64).sqrt() as f32
}

/// Cuts a stream of sound into chunks of talking. It learns the noise of the room (the quietest recent frames, following a louder room slowly) and calls speech
/// only what is clearly above it; a chunk ends when the quiet after talking lasts the pause, so the little dips between words never cut a word.
#[derive(Clone, Debug)]
pub struct Endpointer {
    pause_ms: u32,
    max_ms: u32,
    carry: Vec<i16>,
    floor: Option<f32>,
    /// The quiet frames before talking (the soft start of a word).
    pre: VecDeque<Vec<i16>>,
    /// The chunk being gathered: its frames and whether each was speech.
    frames: Vec<Vec<i16>>,
    voiced: Vec<bool>,
    quiet_ms: u32,
    /// The room as it was at the last quiet frame (talking may raise the floor only to twice this).
    quiet_floor: f32,
}

impl Endpointer {
    pub fn new(pause_ms: u32, max_chunk_ms: u32) -> Endpointer {
        Endpointer { pause_ms: pause_ms.clamp(MIN_PAUSE_MS, MAX_PAUSE_MS), max_ms: max_chunk_ms.max(2_000), carry: Vec::new(), floor: None, pre: VecDeque::new(), frames: Vec::new(), voiced: Vec::new(), quiet_ms: 0, quiet_floor: 0.0 }
    }

    pub fn pause_ms(&self) -> u32 {
        self.pause_ms
    }

    /// The pause changes for the chunks to come.
    pub fn set_pause_ms(&mut self, ms: u32) {
        self.pause_ms = ms.clamp(MIN_PAUSE_MS, MAX_PAUSE_MS);
    }

    /// The noise of the room as learned (rms), if any sound was seen.
    pub fn floor(&self) -> Option<f32> {
        self.floor
    }

    fn voiced_ms(&self) -> u32 {
        self.voiced.iter().filter(|v| **v).count() as u32 * FRAME_MS
    }

    /// More sound: the chunks that ended in it.
    pub fn feed(&mut self, pcm: &[i16]) -> Vec<Cut> {
        self.carry.extend_from_slice(pcm);
        let mut out = Vec::new();
        while self.carry.len() >= FRAME {
            let frame: Vec<i16> = self.carry.drain(..FRAME).collect();
            self.frame(frame, &mut out);
        }
        out
    }

    /// The recording ends: what is being gathered is the last chunk (if it holds talking).
    pub fn finish(&mut self) -> Option<Cut> {
        let rest = std::mem::take(&mut self.carry);
        if !rest.is_empty() && !self.frames.is_empty() {
            self.frames.push(rest);
            self.voiced.push(false);
        }
        self.take(CutWhy::End)
    }

    fn frame(&mut self, f: Vec<i16>, out: &mut Vec<Cut>) {
        let r = rms(&f);
        let floor = self.floor.unwrap_or(r.max(1.0));
        let speech = r > (floor * SPEECH_OVER_FLOOR).max(SPEECH_MIN_RMS);
        // the room: follows a quieter moment at once and a louder one slowly; while talking it may rise only a little (a long sentence must not become the room)
        self.floor = Some(if !speech {
            self.quiet_floor = floor;
            if r < floor { r.max(1.0) } else { floor + (r - floor) * 0.02 }
        } else {
            let cap = (self.quiet_floor * 2.0).max(150.0);
            (floor + (r - floor) * 0.0005).min(cap.max(floor))
        });
        if self.frames.is_empty() {
            if speech {
                self.frames = self.pre.drain(..).collect();
                self.voiced = vec![false; self.frames.len()];
                self.frames.push(f);
                self.voiced.push(true);
                self.quiet_ms = 0;
            } else {
                self.pre.push_back(f);
                if self.pre.len() > PRE_ROLL_FRAMES {
                    self.pre.pop_front();
                }
            }
            return;
        }
        self.frames.push(f);
        self.voiced.push(speech);
        self.quiet_ms = if speech { 0 } else { self.quiet_ms + FRAME_MS };
        if self.quiet_ms >= self.pause_ms {
            out.extend(self.take(CutWhy::Pause));
        } else if self.frames.len() as u32 * FRAME_MS >= self.max_ms {
            out.extend(self.cut_longest());
        }
    }

    /// The chunk gathered so far becomes a [`Cut`] (with 0.1 s of the quiet that followed it), unless it held too little talking to be words.
    fn take(&mut self, why: CutWhy) -> Option<Cut> {
        let voiced = self.voiced_ms();
        let mut frames = std::mem::take(&mut self.frames);
        let voiced_flags = std::mem::take(&mut self.voiced);
        self.quiet_ms = 0;
        self.pre.clear();
        if voiced < MIN_VOICED_MS || frames.is_empty() {
            return None;
        }
        let last_voiced = voiced_flags.iter().rposition(|v| *v).unwrap_or(0);
        frames.truncate((last_voiced + 1 + 5).min(frames.len()));
        Some(Cut { pcm: frames.concat(), why })
    }

    /// The chunk is too long: cut it at the quietest frame of its last two seconds; the next chunk starts with a little of the sound before the cut.
    fn cut_longest(&mut self) -> Option<Cut> {
        let n = self.frames.len();
        let from = n.saturating_sub(100);
        let at = (from..n).min_by(|a, b| rms(&self.frames[*a]).total_cmp(&rms(&self.frames[*b])).then(b.cmp(a))).unwrap_or(n - 1);
        let head: Vec<Vec<i16>> = self.frames[..=at].to_vec();
        let overlap = (OVERLAP_MS / FRAME_MS) as usize;
        let keep_from = (at + 1).saturating_sub(overlap);
        let tail_frames: Vec<Vec<i16>> = self.frames[keep_from..].to_vec();
        let tail_voiced: Vec<bool> = self.voiced[keep_from..].to_vec();
        let head_voiced = self.voiced[..=at].iter().filter(|v| **v).count() as u32 * FRAME_MS;
        self.frames = tail_frames;
        self.voiced = tail_voiced;
        self.quiet_ms = self.voiced.iter().rev().take_while(|v| !**v).count() as u32 * FRAME_MS;
        if head_voiced < MIN_VOICED_MS {
            return None;
        }
        Some(Cut { pcm: head.concat(), why: CutWhy::Longest })
    }
}

fn norm(w: &str) -> String {
    w.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// The words of `after` that are new on a seam: the words the overlap heard twice (the same words at the end of `before` and the start of `after`) are left out.
pub fn trim_seam(before: &str, after: &str) -> String {
    let b: Vec<&str> = before.split_whitespace().collect();
    let a: Vec<&str> = after.split_whitespace().collect();
    let most = SEAM_WORDS.min(b.len()).min(a.len());
    for k in (1..=most).rev() {
        if (0..k).all(|i| {
            let (x, y) = (norm(b[b.len() - k + i]), norm(a[i]));
            !x.is_empty() && x == y
        }) {
            return a[k..].join(" ");
        }
    }
    a.join(" ")
}

/// Join the words of the chunk before and the chunk after a seam, without writing twice the words the overlap heard twice.
pub fn join_overlap(before: &str, after: &str) -> String {
    let rest = trim_seam(before, after);
    match (before.trim().is_empty(), rest.is_empty()) {
        (_, true) => before.trim().to_string(),
        (true, _) => rest,
        _ => format!("{} {}", before.trim(), rest),
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// the pipeline
// ---------------------------------------------------------------------------------------------------------------------

/// What the screen is told, in order.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum StreamEvent {
    /// Chunk `n` is with the engine now: its words are provisional.
    Working { n: usize },
    /// The words of chunk `n`.
    Text { n: usize, text: String },
    /// The engine could not read chunk `n` (the sentence says why); the rest goes on.
    NotUnderstood { n: usize, why: String },
    /// This many chunks wait for the engine ("catching up"); 0 says it caught up.
    Behind { queued: usize },
}

/// What turns a chunk into words (the speech engine of the core).
pub type Transcribe = Arc<dyn Fn(&[i16]) -> Result<String, String> + Send + Sync>;

/// How a stream is cut.
#[derive(Clone, Copy, Debug)]
pub struct StreamCfg {
    pub pause_ms: u32,
    pub max_chunk_ms: u32,
    /// The longest recording, seconds.
    pub max_secs: u32,
}

impl Default for StreamCfg {
    fn default() -> Self {
        StreamCfg { pause_ms: DEFAULT_PAUSE_MS, max_chunk_ms: MAX_CHUNK_MS, max_secs: 300 }
    }
}

/// A chunk waiting for the engine: its number, its sound and whether the chunk before it was cut for length (so the two share a seam).
type Item = (usize, Vec<i16>, bool);

struct Inner {
    cap: Mutex<Option<Box<dyn Capture>>>,
    ep: Mutex<Endpointer>,
    tx: Mutex<Option<SyncSender<Item>>>,
    rx: Mutex<Receiver<Item>>,
    /// Chunks the bounded queue had no room for yet: kept, in order, never dropped.
    backlog: Mutex<VecDeque<Item>>,
    mailbox: Mutex<Vec<StreamEvent>>,
    next_n: Mutex<usize>,
    /// The last cut was a cut for length, and the words of the chunk before it.
    seam: Mutex<bool>,
    last_text: Mutex<String>,
    /// Chunks cut and not yet answered.
    waiting: Mutex<usize>,
    transcribe: Transcribe,
    cancelled: std::sync::atomic::AtomicBool,
    started: std::time::Instant,
    max_secs: u32,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A recording that is turned into words while it goes on.
pub struct Streamer {
    inner: Arc<Inner>,
    threads: Vec<std::thread::JoinHandle<()>>,
}

impl Streamer {
    /// No threads yet: a test drives [`Streamer::pump`] and [`Streamer::work_one`] by hand; [`Streamer::spawn`] starts the two threads.
    pub fn new(cap: Box<dyn Capture>, cfg: StreamCfg, transcribe: Transcribe) -> Streamer {
        let (tx, rx) = sync_channel(QUEUE_BOUND);
        let inner = Inner {
            cap: Mutex::new(Some(cap)),
            ep: Mutex::new(Endpointer::new(cfg.pause_ms, cfg.max_chunk_ms)),
            tx: Mutex::new(Some(tx)),
            rx: Mutex::new(rx),
            backlog: Mutex::new(VecDeque::new()),
            mailbox: Mutex::new(Vec::new()),
            next_n: Mutex::new(0),
            seam: Mutex::new(false),
            last_text: Mutex::new(String::new()),
            waiting: Mutex::new(0),
            transcribe,
            cancelled: std::sync::atomic::AtomicBool::new(false),
            started: std::time::Instant::now(),
            max_secs: cfg.max_secs,
        };
        Streamer { inner: Arc::new(inner), threads: Vec::new() }
    }

    /// The capture thread and the worker thread.
    pub fn spawn(mut self) -> Streamer {
        let a = self.inner.clone();
        self.threads.push(std::thread::spawn(move || {
            while !a.cancelled.load(std::sync::atomic::Ordering::SeqCst) && lock(&a.cap).is_some() {
                Streamer::pump_in(&a);
                std::thread::sleep(Duration::from_millis(40));
            }
        }));
        let b = self.inner.clone();
        self.threads.push(std::thread::spawn(move || {
            while !b.cancelled.load(std::sync::atomic::Ordering::SeqCst) {
                if !Streamer::work_in(&b) {
                    if lock(&b.tx).is_none() && lock(&b.backlog).is_empty() && *lock(&b.waiting) == 0 {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
        }));
        self
    }

    fn push_event(a: &Inner, e: StreamEvent) {
        lock(&a.mailbox).push(e);
    }

    fn enqueue(a: &Inner, cuts: Vec<Cut>) {
        for c in cuts {
            let n = {
                let mut k = lock(&a.next_n);
                *k += 1;
                *k
            };
            *lock(&a.waiting) += 1;
            let after_longest = std::mem::replace(&mut *lock(&a.seam), c.why == CutWhy::Longest);
            lock(&a.backlog).push_back((n, c.pcm, after_longest));
        }
        Streamer::refill(a);
        let q = *lock(&a.waiting);
        if q >= BEHIND_AT {
            Streamer::push_event(a, StreamEvent::Behind { queued: q });
        }
    }

    /// Move chunks from the backlog into the bounded queue as far as there is room.
    fn refill(a: &Inner) {
        let tx = lock(&a.tx);
        let Some(tx) = tx.as_ref() else { return };
        let mut backlog = lock(&a.backlog);
        while let Some(item) = backlog.pop_front() {
            match tx.try_send(item) {
                Ok(()) => {}
                Err(TrySendError::Full(item)) => {
                    backlog.push_front(item);
                    break;
                }
                Err(TrySendError::Disconnected(item)) => {
                    backlog.push_front(item);
                    break;
                }
            }
        }
    }

    fn pump_in(a: &Inner) {
        let samples = match lock(&a.cap).as_mut() {
            Some(c) => c.drain(),
            None => return,
        };
        if !samples.is_empty() {
            let cuts = lock(&a.ep).feed(&samples);
            Streamer::enqueue(a, cuts);
        } else {
            Streamer::refill(a);
        }
    }

    /// One look at the microphone: the sound since the last look goes to the endpointer and the chunks it cut are queued. Never waits for the engine.
    pub fn pump(&self) {
        Streamer::pump_in(&self.inner);
    }

    fn work_in(a: &Inner) -> bool {
        Streamer::refill(a);
        let item = lock(&a.rx).try_recv().ok();
        let Some((n, pcm, after_longest)) = item else { return false };
        Streamer::push_event(a, StreamEvent::Working { n });
        let r = (a.transcribe)(&pcm);
        let left = {
            let mut w = lock(&a.waiting);
            *w = w.saturating_sub(1);
            *w
        };
        if !a.cancelled.load(std::sync::atomic::Ordering::SeqCst) {
            match r {
                Ok(t) if !t.trim().is_empty() => {
                    let mut last = lock(&a.last_text);
                    let text = if after_longest { trim_seam(&last, t.trim()) } else { t.trim().to_string() };
                    *last = t.trim().to_string();
                    if !text.is_empty() {
                        Streamer::push_event(a, StreamEvent::Text { n, text });
                    }
                }
                Ok(_) => Streamer::push_event(a, StreamEvent::NotUnderstood { n, why: "no words".into() }),
                Err(e) if crate::voicedesk::is_no_words(&e) => Streamer::push_event(a, StreamEvent::NotUnderstood { n, why: e }),
                Err(e) => Streamer::push_event(a, StreamEvent::NotUnderstood { n, why: e }),
            }
            if left < BEHIND_AT {
                Streamer::push_event(a, StreamEvent::Behind { queued: 0 });
            }
        }
        true
    }

    /// The worker takes one waiting chunk and turns it into words (true when there was one).
    pub fn work_one(&self) -> bool {
        Streamer::work_in(&self.inner)
    }

    /// What arrived since the last call. Never waits for the engine: the mailbox is only ever held for a push.
    pub fn take_events(&self) -> Vec<StreamEvent> {
        std::mem::take(&mut *lock(&self.inner.mailbox))
    }

    /// Chunks cut and not yet answered.
    pub fn waiting(&self) -> usize {
        *lock(&self.inner.waiting)
    }

    /// The pause that ends a chunk changes for the chunks to come.
    pub fn set_pause_ms(&self, ms: u32) {
        lock(&self.inner.ep).set_pause_ms(ms);
    }

    /// The recording ends and keeps what was said: the rest of the sound is cut, every waiting chunk is turned into words and ALL the events not yet taken come back.
    pub fn finish(mut self) -> Vec<StreamEvent> {
        let a = self.inner.clone();
        // the capture thread stops first so nothing else drains
        let cap = lock(&a.cap).take();
        for t in self.threads.drain(..1.min(self.threads.len())) {
            let _ = t.join();
        }
        if let Some(c) = cap {
            let rest = c.stop().unwrap_or_default();
            let mut cuts = Vec::new();
            if !rest.is_empty() {
                cuts.extend(lock(&a.ep).feed(&rest));
            }
            cuts.extend(lock(&a.ep).finish());
            Streamer::enqueue(&a, cuts);
        }
        // no more chunks: the worker finishes those waiting (a manual streamer is finished here)
        if self.threads.is_empty() {
            while *lock(&a.waiting) > 0 {
                if !Streamer::work_in(&a) {
                    Streamer::refill(&a);
                }
            }
        } else {
            while *lock(&a.waiting) > 0 {
                std::thread::sleep(Duration::from_millis(10));
            }
            *lock(&a.tx) = None;
            for t in self.threads.drain(..) {
                let _ = t.join();
            }
        }
        let out = std::mem::take(&mut *lock(&a.mailbox));
        out
    }

    /// The recording is thrown away: nothing is kept and nothing is turned into words.
    pub fn cancel(mut self) {
        self.inner.cancelled.store(true, std::sync::atomic::Ordering::SeqCst);
        if let Some(c) = lock(&self.inner.cap).take() {
            c.cancel();
        }
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

impl Drop for Streamer {
    fn drop(&mut self) {
        self.inner.cancelled.store(true, std::sync::atomic::Ordering::SeqCst);
        if let Some(c) = lock(&self.inner.cap).take() {
            c.cancel();
        }
    }
}

/// The words of the events not yet taken, in order, joined (what a plain stop-and-take-words caller gets).
pub fn words_of(events: &[StreamEvent]) -> String {
    let mut out = String::new();
    for e in events {
        match e {
            StreamEvent::Text { text, .. } => {
                if !out.is_empty() {
                    out.push(' ');
                }
                out.push_str(text);
            }
            StreamEvent::NotUnderstood { .. } => {
                if !out.is_empty() {
                    out.push(' ');
                }
                out.push_str("[not understood]");
            }
            _ => {}
        }
    }
    out
}

impl Capture for Streamer {
    fn level(&self) -> f32 {
        lock(&self.inner.cap).as_ref().map_or(0.0, |c| c.level())
    }
    fn elapsed(&self) -> Duration {
        self.inner.started.elapsed()
    }
    fn is_full(&self) -> bool {
        self.inner.started.elapsed().as_secs() >= u64::from(self.inner.max_secs)
    }
    fn is_alive(&mut self) -> bool {
        lock(&self.inner.cap).as_mut().is_some_and(|c| c.is_alive())
    }
    fn stop(self: Box<Self>) -> Result<Vec<i16>, String> {
        self.cancel();
        Err("The sound is turned into words as it goes: this recording gives words, not sound.".into())
    }
    fn keeps_sound(&self) -> bool {
        false
    }
    fn streams(&self) -> bool {
        true
    }
    fn take_words(&mut self) -> Vec<StreamEvent> {
        self.take_events()
    }
    fn finish_words(self: Box<Self>) -> Result<Vec<StreamEvent>, String> {
        Ok((*self).finish())
    }
    fn stop_words(self: Box<Self>, _t: &dyn Fn(&[i16]) -> Result<String, String>) -> Result<String, String> {
        let w = words_of(&(*self).finish());
        if w.is_empty() { Err(crate::voicedesk::NO_SPEECH.into()) } else { Ok(w) }
    }
    fn cancel(self: Box<Self>) {
        Streamer::cancel(*self);
    }
}

#[cfg(test)]
#[path = "dictstream_tests.rs"]
mod tests;
