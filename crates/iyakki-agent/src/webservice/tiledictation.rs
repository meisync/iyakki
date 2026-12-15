//! The `dictation` domain of the browser tile host (F-SDK-8301, F-SDK-6006): what the CHAT tile's Dictate chip and the VOICE tile's Dictate page ask (`available`, `start`,
//! `stop`, `state`, `words`; the wire is written in `iyakki-app-chat`'s `core_port.rs` and `iyakki-sdk-tile`'s `voice.rs`), answered over the SDK's `DictationPort`.
//!
//! The owner allowed the microphone in a browser tile on 2026-12-03 with a card at EVERY use and the camera-style red sign. This file is the host's side of that rule, and the
//! page can do nothing but ask for the five calls:
//! * the card is asked in `tiledomain::card_for("dictation", "start")` before this domain sees the call (one yes is good for one start; the tile cannot answer it);
//! * the person's Voice right is judged here ([`Guard::right`]) and again by the port;
//! * from the start until the end the red sign is on ([`mic_open`], read by `clientmedia::indicator`);
//! * the end comes by the person's stop, by [`Limits::max_secs`], by [`Limits::quiet_secs`] without a call from the page, by a failure, or by leaving the tile (the domain
//!   is let go); the watchdog thread ([`DictationDomain::with_watchdog`]) makes the limits true even when the page never calls again;
//! * the audit line of the end holds the number of seconds and the outcome, and NEVER the words or the sound; the page never records or holds audio: the core's recorder
//!   and speech engine do everything, the page gets WORDS as text.
//! With no port (a machine that has no microphone door) the probe says no in words and nothing listens. The wake phrase stays EXPERIMENTAL and is not part of this.
//! To remove: delete this file, its `mod` line, the name in `DOMAINS`, the `dictation` arm in `real.rs`, the card line in `card_for` and the red-sign line in `clientmedia::indicator`.

use super::tiledomain::{args, TileDomain};
use iyakki_ui_sdk::dictation::{Dictating, DictationPort};
use serde_json::json;
#[cfg(test)]
use serde_json::Value;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak};

/// The sentence a browser page gets while it has no microphone door.
pub const NO_MICROPHONE: &str = "Dictation needs the microphone of this computer, which a page in a browser cannot use here. Type instead, or dictate at the computer.";

/// The sentence of a person whose account has no Voice.
pub const NO_RIGHT: &str = "Your account does not include Voice, so the microphone stays off.";

/// The name the red sign shows while a browser tile's dictation holds the microphone open (the same sign as the camera and the other microphone users).
pub const INDICATOR_NAME: &str = "the microphone for dictation in a browser tile";

/// How many dictations hold a microphone open now (one per person's open tile).
static OPEN: AtomicUsize = AtomicUsize::new(0);

/// Is a browser tile's dictation holding the microphone open now? Read by `clientmedia::indicator` for the red sign.
pub fn mic_open() -> bool {
    OPEN.load(Ordering::SeqCst) > 0
}

/// How long one dictation may last and how long it may go without the page asking after it.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub max_secs: u64,
    pub quiet_secs: u64,
}

/// Five minutes at most (the card says so); a page that does not ask for 30 seconds is gone.
pub const DEFAULT_LIMITS: Limits = Limits { max_secs: 300, quiet_secs: 30 };

/// What the host holds a dictation to: the person's Voice right, the limits, a clock (milliseconds) and where the end-of-listening audit line goes.
pub struct Guard {
    pub right: bool,
    pub limits: Limits,
    pub now: Arc<dyn Fn() -> u64 + Send + Sync>,
    pub audit: Arc<dyn Fn(&str, &str) + Send + Sync>,
}

impl Guard {
    /// The real guard: the default limits and the system clock.
    pub fn system(right: bool, audit: Arc<dyn Fn(&str, &str) + Send + Sync>) -> Guard {
        let t0 = std::time::Instant::now();
        Guard { right, limits: DEFAULT_LIMITS, now: Arc::new(move || t0.elapsed().as_millis() as u64), audit }
    }
}

/// One open dictation.
struct Run {
    since: u64,
    last_call: u64,
}

struct State {
    port: Option<Box<dyn DictationPort + Send>>,
    run: Option<Run>,
}

struct Inner {
    st: Mutex<State>,
    guard: Guard,
}

/// One person's dictation domain, over a port when the machine has one.
pub struct DictationDomain(Arc<Inner>);

fn no(why: &str) -> String {
    json!({ "ok": false, "error": why }).to_string()
}

impl Inner {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.st.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// End the open dictation, if there is one: the microphone is closed, the red sign goes, one line says how many seconds and why (never the words).
    fn close(guard: &Guard, st: &mut State, outcome: &str, audit: &dyn Fn(&str, &str)) {
        let Some(run) = st.run.take() else { return };
        if let Some(p) = st.port.as_mut() {
            p.stop();
        }
        OPEN.fetch_sub(1, Ordering::SeqCst);
        let secs = (guard.now)().saturating_sub(run.since) / 1000;
        audit("dictation.end", &format!("tile {secs} seconds {outcome}"));
    }

    /// Close what ran to the limit or whose page stopped asking.
    fn sweep_in(&self, st: &mut State, audit: &dyn Fn(&str, &str)) {
        let Some(run) = st.run.as_ref() else { return };
        let now = (self.guard.now)();
        let outcome = if now.saturating_sub(run.since) >= self.guard.limits.max_secs * 1000 {
            "limit"
        } else if now.saturating_sub(run.last_call) >= self.guard.limits.quiet_secs * 1000 {
            "page gone"
        } else {
            return;
        };
        Inner::close(&self.guard, st, outcome, audit);
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        // the tile is left: the microphone is let go
        let st = self.st.get_mut().unwrap_or_else(std::sync::PoisonError::into_inner);
        Inner::close(&self.guard, st, "tile closed", &*self.guard.audit);
    }
}

impl DictationDomain {
    #[cfg(test)]
    /// No microphone door: the probe says no and every start is refused in words.
    pub fn unavailable() -> DictationDomain {
        DictationDomain(Arc::new(Inner { st: Mutex::new(State { port: None, run: None }), guard: Guard::system(true, Arc::new(|_, _| {})) }))
    }

    #[cfg(test)]
    /// A domain over a port with the default limits and no audit sink of its own (the calls' own audit still gets the start and stop lines).
    pub fn over(port: Box<dyn DictationPort + Send>) -> DictationDomain {
        DictationDomain::guarded(port, Guard::system(true, Arc::new(|_, _| {})))
    }

    /// A domain over a port, held to a [`Guard`].
    pub fn guarded(port: Box<dyn DictationPort + Send>, guard: Guard) -> DictationDomain {
        DictationDomain(Arc::new(Inner { st: Mutex::new(State { port: Some(port), run: None }), guard }))
    }

    #[cfg(test)]
    /// Close what ran too long or whose page stopped asking (the watchdog's step; a test calls it on its own clock).
    pub fn sweep(&self) {
        let mut st = self.0.lock();
        self.0.sweep_in(&mut st, &*self.0.guard.audit);
    }

    /// Start the watchdog: a thread that sweeps twice a second until the domain is let go, so the limits hold even when the page never calls again.
    pub fn with_watchdog(self) -> DictationDomain {
        let weak: Weak<Inner> = Arc::downgrade(&self.0);
        let _ = std::thread::Builder::new().name("dictation-watch".into()).spawn(move || loop {
            std::thread::sleep(std::time::Duration::from_millis(500));
            match weak.upgrade() {
                Some(i) => {
                    let mut st = i.lock();
                    i.sweep_in(&mut st, &*i.guard.audit);
                }
                None => break,
            }
        });
        self
    }
}

impl TileDomain for DictationDomain {
    fn call(&self, method: &str, json: &str, audit: &dyn Fn(&str, &str)) -> Result<String, String> {
        let _ = args(json)?;
        let i = &self.0;
        let mut st = i.lock();
        i.sweep_in(&mut st, audit);
        let now = (i.guard.now)();
        if let Some(r) = st.run.as_mut() {
            r.last_call = now;
        }
        let right = i.guard.right;
        Ok(match (method, st.port.is_some()) {
            ("available", false) => no(NO_MICROPHONE),
            ("available", true) if !right => no(NO_RIGHT),
            ("available", true) => json!({ "ok": true }).to_string(),
            ("start", false) => {
                audit("dictation.refused", "no microphone door");
                no(NO_MICROPHONE)
            }
            // the person's Voice right, judged by the host before the port is asked to open anything
            ("start", true) if !right => {
                audit("dictation.denied", "tile");
                no(NO_RIGHT)
            }
            ("start", true) if st.run.is_some() => json!({ "ok": true }).to_string(),
            ("start", true) => match st.port.as_mut().map(|p| p.start()) {
                Some(Ok(())) => {
                    st.run = Some(Run { since: now, last_call: now });
                    OPEN.fetch_add(1, Ordering::SeqCst);
                    // the call is named, the words never are
                    audit("dictation.start", "tile");
                    json!({ "ok": true }).to_string()
                }
                Some(Err(why)) => {
                    audit("dictation.refused", "port");
                    no(&why)
                }
                None => no(NO_MICROPHONE),
            },
            ("stop", false) => json!({}).to_string(),
            ("stop", true) => {
                Inner::close(&i.guard, &mut st, "stopped", audit);
                if let Some(p) = st.port.as_mut() {
                    p.stop();
                }
                audit("dictation.stop", "tile");
                json!({}).to_string()
            }
            ("state", false) => json!({ "state": "idle" }).to_string(),
            ("state", true) => match st.port.as_mut().map(|p| p.state()) {
                Some(Dictating::Listening) => json!({ "state": "listening" }).to_string(),
                Some(Dictating::Failed(e)) => {
                    // it stopped by itself: the microphone is closed here too
                    Inner::close(&i.guard, &mut st, "failed", audit);
                    json!({ "state": "failed", "error": e }).to_string()
                }
                _ => json!({ "state": "idle" }).to_string(),
            },
            ("words", false) => json!({ "words": "" }).to_string(),
            ("words", true) => json!({ "words": st.port.as_mut().map(|p| p.words()).unwrap_or_default() }).to_string(),
            _ => return Err("unknown method".into()),
        })
    }
}

/// The real port: the core's own recorder and speech engine for the signed-in person, over the SAME pieces the shell's dictation uses (`voiceassist_ports::open_capture`, the
/// Voice settings' speech-to-text engine and its consent rule, `voicedesk::transcribe`). The sound stays in this process: a recording ends on a pause (the person's setting) or
/// at the limit, is turned into text on a thread of its own and thrown away; the page gets the WORDS. While dictation is on the next recording starts at once after a pause.
/// Speech goes to another machine only when the person already agreed to that machine in Voice at the computer: a page never agrees for the person.
pub struct ServicesDictation {
    svc: Arc<crate::services::Services>,
    recorders: Arc<dyn crate::voicedesk::Recorders>,
    cap: Option<Box<dyn crate::voicedesk::Capture>>,
    pause: Option<crate::voicedesk::PauseDetector>,
    on: bool,
    heard: Vec<std::sync::mpsc::Receiver<Result<String, String>>>,
    pending: Vec<String>,
    failed: Option<String>,
}

impl ServicesDictation {
    pub fn new(svc: Arc<crate::services::Services>, recorders: Arc<dyn crate::voicedesk::Recorders>) -> ServicesDictation {
        ServicesDictation { svc, recorders, cap: None, pause: None, on: false, heard: Vec::new(), pending: Vec::new(), failed: None }
    }

    /// Open the microphone for one recording.
    fn open(&mut self) -> Result<(), String> {
        let v = self.svc.voice_settings();
        let cap = crate::voiceassist_ports::open_capture(&*self.recorders, &self.svc, crate::voicedesk::MAX_RECORD_SECS).map_err(|e| format!("The microphone could not be opened: {e}"))?;
        self.cap = Some(cap);
        self.pause = crate::voicedesk::PauseDetector::from_auto(v.auto_stop, v.pause_ms);
        Ok(())
    }

    /// The recording is over: the sound is turned into text on a thread of its own and is gone afterwards.
    fn end(&mut self) {
        self.pause = None;
        let Some(cap) = self.cap.take() else { return };
        let Some(engine) = crate::voicedesk::stt_engine(&self.svc) else {
            self.failed = Some("No speech-to-text is set up.".into());
            return;
        };
        let svc = self.svc.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let spawned = std::thread::Builder::new().name("dictation-hear".into()).spawn(move || {
            let r = cap.stop().and_then(|pcm| crate::voicedesk::transcribe(&svc, &engine, &pcm));
            let _ = tx.send(r);
        });
        if spawned.is_ok() {
            self.heard.push(rx);
        }
    }

    /// Take what the recorder and the speech engine finished: a pause starts the next recording while dictation is on, text goes to the pending words.
    fn pump(&mut self) {
        if let Some(c) = self.cap.as_mut() {
            let (alive, full, level, ms) = (c.is_alive(), c.is_full(), c.level(), c.elapsed().as_millis() as u64);
            let paused = alive && self.pause.as_mut().is_some_and(|p| p.tick(level, ms));
            if paused || full || !alive {
                self.end();
                if !alive {
                    // the recording program ended by itself (no device, busy): what it caught is still heard, nothing more is
                    self.on = false;
                    self.failed.get_or_insert_with(|| "The microphone stopped by itself.".to_string());
                } else if self.on {
                    if let Err(why) = self.open() {
                        self.on = false;
                        self.failed = Some(why);
                    }
                }
            }
        }
        let mut i = 0;
        while i < self.heard.len() {
            match self.heard[i].try_recv() {
                Ok(Ok(text)) => {
                    self.heard.remove(i);
                    if !text.trim().is_empty() {
                        self.pending.push(text.trim().to_string());
                    }
                }
                Ok(Err(e)) => {
                    self.heard.remove(i);
                    // a silent stretch is not a failure
                    if !crate::voicedesk::is_no_words(&e) {
                        self.on = false;
                        self.failed = Some(e);
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => i += 1,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.heard.remove(i);
                    self.on = false;
                    self.failed = Some("The speech engine stopped without an answer.".into());
                }
            }
        }
    }
}

impl DictationPort for ServicesDictation {
    fn start(&mut self) -> Result<(), String> {
        if self.on {
            return Ok(());
        }
        let engine = crate::voicedesk::stt_engine(&self.svc).ok_or("No speech-to-text is set up. Install Whisper with Settings -> Models or set one in Settings -> Voice.")?;
        // the words would be recognised on a machine the person has not agreed to yet: nothing records, and the page never agrees for the person
        if let Some((dest, _)) = crate::voicedesk::consent_text(&self.svc, &engine, true) {
            return Err(format!("Your speech would be sent to {} to be turned into text. Agree to that in Voice at the computer first.", dest.server));
        }
        self.failed = None;
        self.open()?;
        self.on = true;
        Ok(())
    }

    fn stop(&mut self) {
        // what was said until now is still turned into text and handed out by `words`
        self.on = false;
        self.end();
    }

    fn state(&mut self) -> Dictating {
        self.pump();
        match (&self.failed, self.on) {
            (Some(why), _) => Dictating::Failed(why.clone()),
            (None, true) => Dictating::Listening,
            (None, false) => Dictating::Idle,
        }
    }

    fn words(&mut self) -> String {
        self.pump();
        self.pending.drain(..).collect::<Vec<_>>().join(" ")
    }
}

/// F-SDK-9949: a port that holds the one microphone (`crate::micgate`) from a successful start until it stops, fails or ends, so a dictation never listens while a recording
/// holds the microphone and the other way round. Words are still handed out after the hold is gone (what was said is only text by then).
pub struct MicGated {
    inner: Box<dyn DictationPort + Send>,
    hold: Option<crate::micgate::MicHold>,
}

impl MicGated {
    pub fn new(inner: Box<dyn DictationPort + Send>) -> MicGated {
        MicGated { inner, hold: None }
    }
}

impl DictationPort for MicGated {
    fn start(&mut self) -> Result<(), String> {
        if self.hold.is_none() {
            self.hold = Some(crate::micgate::take(crate::micgate::Holder::Dictation)?);
        }
        let r = self.inner.start();
        if r.is_err() {
            self.hold = None;
        }
        r
    }

    fn stop(&mut self) {
        self.inner.stop();
        self.hold = None;
    }

    fn state(&mut self) -> Dictating {
        let s = self.inner.state();
        if !matches!(s, Dictating::Listening) {
            self.hold = None;
        }
        s
    }

    fn words(&mut self) -> String {
        self.inner.words()
    }
}

impl Drop for ServicesDictation {
    fn drop(&mut self) {
        // the tile is gone: the microphone is let go and what was heard is thrown away
        self.cap = None;
        self.heard.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn j(r: Result<String, String>) -> Value {
        serde_json::from_str(&r.unwrap()).unwrap()
    }

    struct Fake {
        listening: bool,
        heard: Vec<String>,
        fail: Option<String>,
        refuse: Option<String>,
    }

    impl DictationPort for Fake {
        fn start(&mut self) -> Result<(), String> {
            if let Some(why) = &self.refuse {
                return Err(why.clone());
            }
            self.listening = true;
            Ok(())
        }
        fn stop(&mut self) {
            self.listening = false;
        }
        fn state(&mut self) -> Dictating {
            match (&self.fail, self.listening) {
                (Some(e), _) => Dictating::Failed(e.clone()),
                (None, true) => Dictating::Listening,
                (None, false) => Dictating::Idle,
            }
        }
        fn words(&mut self) -> String {
            self.heard.drain(..).collect::<Vec<_>>().join(" ")
        }
    }

    /// F-SDK-9949 (test first): a dictation holds the microphone from its start to its stop, a recording keeps it out and the other way round, a refused start or a
    /// failure lets the microphone go.
    #[test]
    fn a_dictation_and_a_recording_never_hold_the_microphone_together() {
        let _t = crate::micgate::TEST_TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let fake = |refuse: Option<&str>| Fake { listening: false, heard: vec![], fail: None, refuse: refuse.map(String::from) };
        let mut a = MicGated::new(Box::new(fake(None)));
        a.start().unwrap();
        assert!(crate::micgate::take(crate::micgate::Holder::Recorder).unwrap_err().contains("Dictation"));
        let mut b = MicGated::new(Box::new(fake(None)));
        assert!(b.start().unwrap_err().contains("Dictation"), "a second dictation is refused too");
        a.stop();
        let rec = crate::micgate::take(crate::micgate::Holder::Recorder).unwrap();
        assert!(b.start().unwrap_err().contains("recording"));
        drop(rec);
        let mut refused = MicGated::new(Box::new(fake(Some("no right"))));
        assert_eq!(refused.start().unwrap_err(), "no right");
        assert!(crate::micgate::take(crate::micgate::Holder::Recorder).is_ok(), "a refused start holds nothing");
        // a failure ends the hold when the page asks how it stands
        let mut f = MicGated::new(Box::new(Fake { listening: true, heard: vec![], fail: Some("device gone".into()), refuse: None }));
        f.start().unwrap();
        assert!(matches!(f.state(), Dictating::Failed(_)));
        assert!(crate::micgate::take(crate::micgate::Holder::Recorder).is_ok());
    }

    /// F-SDK-8301 (test first): with no microphone door the probe says no in words, a start is refused, nothing listens, and an unknown call is an error.
    #[test]
    fn a_browser_with_no_microphone_door_says_no_in_words_and_listens_to_nothing() {
        let lines = Mutex::new(Vec::<String>::new());
        let audit = |a: &str, s: &str| lines.lock().unwrap().push(format!("{a} {s}"));
        let d = DictationDomain::unavailable();
        let v = j(d.call("available", "{}", &audit));
        assert_eq!(v["ok"], false);
        assert!(v["error"].as_str().unwrap().contains("microphone"), "{v}");
        let s = j(d.call("start", "{}", &audit));
        assert_eq!(s["ok"], false);
        assert_eq!(s["error"], NO_MICROPHONE);
        assert_eq!(j(d.call("state", "{}", &audit))["state"], "idle");
        assert_eq!(j(d.call("words", "{}", &audit))["words"], "");
        assert_eq!(j(d.call("stop", "{}", &audit)), json!({}));
        assert!(d.call("nope", "{}", &audit).is_err());
        assert!(d.call("start", "not json", &audit).is_err());
        assert!(lines.lock().unwrap().iter().any(|l| l.starts_with("dictation.refused")), "a refused start is one audit line: {:?}", lines.lock().unwrap());
    }

    /// F-SDK-8301 (test first): over a port the chip is offered, a start listens, the words come out once, a stop closes it, a failure and a refusal are sentences, and the audit
    /// lines name the call and never the words.
    #[test]
    fn over_a_port_the_domain_starts_listens_hands_over_the_words_once_and_stops() {
        let lines = Mutex::new(Vec::<String>::new());
        let audit = |a: &str, s: &str| lines.lock().unwrap().push(format!("{a} {s}"));
        let d = DictationDomain::over(Box::new(Fake { listening: false, heard: vec![], fail: None, refuse: None }));
        assert_eq!(j(d.call("available", "{}", &audit))["ok"], true);
        assert_eq!(j(d.call("start", "{}", &audit))["ok"], true);
        assert_eq!(j(d.call("state", "{}", &audit))["state"], "listening");
        assert_eq!(j(d.call("stop", "{}", &audit)), json!({}));
        assert_eq!(j(d.call("state", "{}", &audit))["state"], "idle");
        let said = lines.lock().unwrap().join("|");
        assert!(said.contains("dictation.start") && said.contains("dictation.stop"), "{said}");
        // a refusal of the port and a failure of the recogniser are sentences
        let r = DictationDomain::over(Box::new(Fake { listening: false, heard: vec![], fail: None, refuse: Some("Your account may not use the microphone.".into()) }));
        let v = j(r.call("start", "{}", &audit));
        assert_eq!((v["ok"].as_bool(), v["error"].as_str()), (Some(false), Some("Your account may not use the microphone.")));
        let f = DictationDomain::over(Box::new(Fake { listening: true, heard: vec!["hello world".into()], fail: Some("The recogniser stopped.".into()), refuse: None }));
        let st = j(f.call("state", "{}", &audit));
        assert_eq!((st["state"].as_str(), st["error"].as_str()), (Some("failed"), Some("The recogniser stopped.")));
        assert_eq!(j(f.call("words", "{}", &audit))["words"], "hello world");
        assert_eq!(j(f.call("words", "{}", &audit))["words"], "", "the words come out once");
        assert!(!lines.lock().unwrap().join("|").contains("hello world"), "never the words in an audit line");
    }
}

/// F-SDK-8301 / F-SDK-6006 (test first): the host's guard over the microphone. Everything here runs on made-up ports and a made-up clock; the real recorder is not touched.
#[cfg(test)]
mod guard_tests {
    use super::*;
    use std::sync::atomic::AtomicU64;

    /// The tests read and change the one process-wide red sign, so they run one after another.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

    #[derive(Default)]
    struct Seen {
        listening: bool,
        starts: usize,
        stops: usize,
        heard: Vec<String>,
        fail: Option<String>,
    }

    struct Port(Arc<Mutex<Seen>>);

    impl DictationPort for Port {
        fn start(&mut self) -> Result<(), String> {
            let mut s = self.0.lock().unwrap();
            s.listening = true;
            s.starts += 1;
            Ok(())
        }
        fn stop(&mut self) {
            let mut s = self.0.lock().unwrap();
            if s.listening {
                s.stops += 1;
            }
            s.listening = false;
        }
        fn state(&mut self) -> Dictating {
            let s = self.0.lock().unwrap();
            match (&s.fail, s.listening) {
                (Some(e), _) => Dictating::Failed(e.clone()),
                (None, true) => Dictating::Listening,
                (None, false) => Dictating::Idle,
            }
        }
        fn words(&mut self) -> String {
            self.0.lock().unwrap().heard.drain(..).collect::<Vec<_>>().join(" ")
        }
    }

    struct Rig {
        d: DictationDomain,
        port: Arc<Mutex<Seen>>,
        clock: Arc<AtomicU64>,
        lines: Arc<Mutex<Vec<String>>>,
    }

    fn rig(right: bool) -> Rig {
        let port = Arc::new(Mutex::new(Seen::default()));
        let clock = Arc::new(AtomicU64::new(1_000));
        let lines = Arc::new(Mutex::new(Vec::<String>::new()));
        let (c, l) = (clock.clone(), lines.clone());
        let guard = Guard { right, limits: Limits { max_secs: 300, quiet_secs: 30 }, now: Arc::new(move || c.load(std::sync::atomic::Ordering::SeqCst)), audit: Arc::new(move |a, s| l.lock().unwrap().push(format!("{a} {s}"))) };
        Rig { d: DictationDomain::guarded(Box::new(Port(port.clone())), guard), port, clock, lines }
    }

    fn call(r: &Rig, m: &str) -> Value {
        let l = r.lines.clone();
        serde_json::from_str(&r.d.call(m, "{}", &move |a: &str, s: &str| l.lock().unwrap().push(format!("{a} {s}"))).unwrap()).unwrap()
    }

    fn advance(r: &Rig, secs: u64) {
        r.clock.fetch_add(secs * 1000, std::sync::atomic::Ordering::SeqCst);
    }

    fn said(r: &Rig) -> String {
        r.lines.lock().unwrap().join("|")
    }

    fn red_sign() -> bool {
        mic_open() && crate::clientmedia::indicator().microphones.contains(&INDICATOR_NAME.to_string())
    }

    /// The card is asked at every start, says who asks, that the microphone listens and for how long; no other call asks.
    #[test]
    fn only_the_start_asks_the_person_and_the_card_says_what_listens_and_for_how_long() {
        let words = crate::webservice::tiledomain::card_for("dictation", "start").expect("a start asks");
        assert!(words.contains("microphone") && words.contains("5 minutes") && words.to_lowercase().contains("page"), "{words}");
        assert!(!words.contains('{'), "{words}");
        for m in ["available", "stop", "state", "words"] {
            assert!(crate::webservice::tiledomain::card_for("dictation", m).is_none(), "{m} does not ask");
        }
    }

    /// A person without the Voice right: the probe says no, a start is one sentence, the port is never started and the audit line names the refusal.
    #[test]
    fn a_person_without_the_voice_right_is_refused_in_words_and_nothing_listens() {
        let _g = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let r = rig(false);
        assert_eq!(call(&r, "available")["ok"], false);
        let v = call(&r, "start");
        assert_eq!(v["ok"], false);
        assert!(v["error"].as_str().unwrap().contains("Voice"), "{v}");
        assert_eq!(r.port.lock().unwrap().starts, 0, "the port was never asked to open the microphone");
        assert!(said(&r).contains("dictation.denied"), "{}", said(&r));
        assert!(!red_sign());
    }

    /// Open: the red sign shows for the whole time; the person's stop closes the microphone, drops the sign and writes one line with the seconds and the outcome.
    #[test]
    fn the_red_sign_shows_while_the_microphone_is_open_and_a_stop_ends_it_with_seconds_and_outcome() {
        let _g = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let r = rig(true);
        assert_eq!(call(&r, "start")["ok"], true);
        assert!(red_sign(), "the sign is on from the start");
        assert_eq!(call(&r, "start")["ok"], true, "a second start changes nothing");
        assert_eq!(r.port.lock().unwrap().starts, 1);
        advance(&r, 12);
        assert_eq!(call(&r, "state")["state"], "listening");
        assert!(red_sign());
        call(&r, "stop");
        assert!(!red_sign() && !r.port.lock().unwrap().listening, "stop closes the microphone and the sign");
        assert_eq!(call(&r, "state")["state"], "idle");
        assert!(said(&r).contains("dictation.end tile 12 seconds stopped"), "{}", said(&r));
    }

    /// A page that never stops: at the limit the host closes the microphone by itself (the sweep is the watchdog's), the line says "limit".
    #[test]
    fn a_dictation_that_runs_to_the_limit_is_closed_by_the_host() {
        let _g = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let r = rig(true);
        call(&r, "start");
        for _ in 0..20 {
            advance(&r, 15);
            call(&r, "state");
        }
        advance(&r, 1);
        r.d.sweep();
        assert!(!r.port.lock().unwrap().listening && !red_sign());
        assert!(said(&r).contains("seconds limit"), "{}", said(&r));
        assert_eq!(call(&r, "state")["state"], "idle");
    }

    /// A page that went away (no call for a while) does not keep the microphone: the sweep closes it and says why.
    #[test]
    fn a_page_that_stops_asking_loses_the_microphone() {
        let _g = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let r = rig(true);
        call(&r, "start");
        advance(&r, 20);
        r.d.sweep();
        assert!(r.port.lock().unwrap().listening, "twenty quiet seconds is still fine");
        advance(&r, 11);
        r.d.sweep();
        assert!(!r.port.lock().unwrap().listening && !red_sign());
        assert!(said(&r).contains("page gone"), "{}", said(&r));
    }

    /// Leaving the tile (the domain is let go) closes the microphone, the sign and writes the line.
    #[test]
    fn leaving_the_tile_closes_the_microphone() {
        let _g = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let r = rig(true);
        call(&r, "start");
        advance(&r, 3);
        let (port, lines) = (r.port.clone(), r.lines.clone());
        drop(r);
        assert!(!port.lock().unwrap().listening && !red_sign());
        assert!(lines.lock().unwrap().join("|").contains("dictation.end tile 3 seconds tile closed"), "{:?}", lines.lock().unwrap());
    }

    /// The recogniser failing closes the microphone too, the page gets the sentence, and the words are handed out once as text only and never reach an audit line.
    #[test]
    fn a_failure_closes_it_and_the_words_are_text_only_and_never_audited() {
        let _g = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let r = rig(true);
        call(&r, "start");
        r.port.lock().unwrap().heard.push("secret words".into());
        assert_eq!(call(&r, "words")["words"], "secret words");
        assert_eq!(call(&r, "words")["words"], "");
        r.port.lock().unwrap().fail = Some("The recogniser stopped.".into());
        let st = call(&r, "state");
        assert_eq!((st["state"].as_str(), st["error"].as_str()), (Some("failed"), Some("The recogniser stopped.")));
        assert!(!r.port.lock().unwrap().listening && !red_sign());
        assert!(said(&r).contains("failed") && !said(&r).contains("secret"), "{}", said(&r));
        // what the page can ask is the five names and nothing that carries sound
        assert!(r.d.call("audio", "{}", &|_, _| {}).is_err() && r.d.call("pcm", "{}", &|_, _| {}).is_err());
    }
}
