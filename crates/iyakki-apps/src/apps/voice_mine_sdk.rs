//! My IYAKKI on the UI SDK, the shell's side (F-SDK-7482): the VOICE app's `MinePort` over the pieces the older tile's Assistant tab uses
//! (`iyakki-tile-voice::voice_mine`): the assistant's session worker (`spawn_assistant`: the microphone, the speech engine, the speaker and the chat agent on a
//! thread of its own), the person's settings (`my_on`, `my_muted`), the pending-work waker (finished work is spoken about when the assistant is free) and the audit log.
//! Rules kept here, not only in the page: the microphone opens only after `talk` (the person's tap or key); the indicator is the worker's own `mic_open`, never a guess;
//! an approval card is answered only by `answer` (a tap or key), there is no other way in; the wake phrase is experimental, off by default and not in this port.
//! The "did you say ..." question of the worker is shown as a card too (its Allow means yes), so the page needs nothing new.
//! WHY: the page and the port trait were written first and tested over a fake; this reaches the real assistant. HOW TO REMOVE: delete this file, its `pub mod` line
//! and the `with_mine` call in `sdk_apps::make_voice` (the My IYAKKI button then hides).

use std::sync::Arc;

use super::voice_types::{Spawned, VoicePort as Old};
use iyakki_ui_sdk::mine::{failure_audit, Approval, IdleInfo, MinePort, MineState, MineStatus};
use iyakki_voice_model::facets::{MineWorker, PendingWaker, Wake};
use iyakki_voice_model::voiceassist::{State, Status};
use iyakki_voice_model::voiceassist_ports::Cmd;
use iyakki_voice_model::voicedesk::Recorders;

use super::voice_port::CxPort;
use super::AppCx;

/// The card id of the worker's "did you say ..." question (the approvals of the agent are numbered from 1).
const CONFIRM_ID: u32 = u32::MAX;

/// Starts the session worker (the shell's own; a test hands in a scripted one).
type Spawn = Box<dyn Fn(&AppCx, Arc<dyn Recorders>) -> Result<Spawned, String>>;

pub struct CoreMinePort {
    cx: AppCx,
    recorders: Arc<dyn Recorders>,
    spawn: Spawn,
    worker: Option<Box<dyn MineWorker>>,
    /// The model the running worker answers with (the core's words), and why the last start failed (the core's words).
    model: String,
    why: String,
    waker: Option<Box<dyn PendingWaker>>,
    /// The agent's approval ids (text) in the order they were first seen: the card number is the position + 1.
    seen: Vec<String>,
    /// The last failure line that was written to the audit log (one line per failure, not per refresh).
    audited: String,
    /// A speech engine is asked for before `talk` and `set_enabled(true)` (false only in tests, which have none).
    needs_engine: bool,
    /// The idle stop already written to the audit log (one line per stop).
    idle_audited: Option<u64>,
}

impl CoreMinePort {
    pub fn new(cx: &AppCx) -> CoreMinePort {
        let rig = CxPort(cx).rig();
        CoreMinePort::with_spawn(cx, rig.recorders, Box::new(|cx, rec| CxPort(cx).spawn_assistant(rec)))
    }

    /// The same port over another worker factory (tests).
    pub fn with_spawn(cx: &AppCx, recorders: Arc<dyn Recorders>, spawn: Spawn) -> CoreMinePort {
        CoreMinePort { cx: cx.clone(), recorders, spawn, worker: None, model: String::new(), why: String::new(), waker: None, seen: Vec::new(), audited: String::new(), needs_engine: true, idle_audited: None }
    }

    /// A waker that is not the shell's own (tests).
    pub fn with_waker(mut self, w: Box<dyn PendingWaker>) -> CoreMinePort {
        self.waker = Some(w);
        self
    }

    /// Do not ask for a speech engine (tests, which have none).
    pub fn without_engine_check(mut self) -> CoreMinePort {
        self.needs_engine = false;
        self
    }

    fn idle_info(&self) -> IdleInfo {
        let v = self.cx.voice_settings();
        IdleInfo { limit_s: v.my_idle_s, never_ok: v.my_idle_never_ok, ..IdleInfo::default() }
    }

    fn on(&self) -> bool {
        self.cx.voice_settings().my_on
    }

    /// The worker, started on first use and only when the person turned the assistant on.
    fn worker(&mut self) -> Option<&dyn MineWorker> {
        if self.worker.is_none() && self.on() && CxPort(&self.cx).voice_allowed() {
            match (self.spawn)(&self.cx, self.recorders.clone()) {
                Ok(s) => {
                    self.worker = Some(s.worker);
                    self.model = s.model;
                    self.why.clear();
                }
                Err(why) => {
                    // never silent: the audit log names the kind (and the status code), the page shows the words
                    CxPort(&self.cx).record("voice.mine", &failure_audit(&why));
                    self.why = why;
                }
            }
        }
        self.worker.as_deref()
    }

    /// The other models that are set up and enabled in Settings -> Models (`provider/model`, never the one in use); names only.
    fn other_models(&self) -> Vec<String> {
        let sref = self.cx.settings();
        let g = sref.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let st = g.get();
        let mut out = Vec::new();
        for p in st.providers.iter().filter(|p| p.enabled) {
            for m in &p.models {
                let id = format!("{}/{}", p.id, m);
                if !self.model.starts_with(&id) && !out.contains(&id) {
                    out.push(id);
                }
            }
        }
        out.truncate(5);
        out
    }

    fn card_of(&mut self, id: &str) -> u32 {
        match self.seen.iter().position(|s| s == id) {
            Some(i) => i as u32 + 1,
            None => {
                self.seen.push(id.to_string());
                self.seen.len() as u32
            }
        }
    }

    /// Work the person waited for has ended: the waker's text goes to the assistant, which says the answer when it is free.
    fn wake(&mut self) {
        if self.worker.is_none() {
            self.waker = None;
            return;
        }
        if self.waker.is_none() {
            self.waker = CxPort(&self.cx).pending_waker();
        }
        let Some(k) = &self.waker else { return };
        if k.ready() {
            if let Some(Wake::Turn { text, ids }) = k.take() {
                CxPort(&self.cx).record("pending.wake.voice", &ids.join(","));
                if let Some(w) = &self.worker {
                    w.wake(&text);
                }
            }
        }
    }
}

impl Drop for CoreMinePort {
    fn drop(&mut self) {
        // the app is closed: the worker is told to quit (its microphone closes with it)
        if let Some(w) = &self.worker {
            w.send(Cmd::Quit);
        }
    }
}

impl MinePort for CoreMinePort {
    fn ready(&mut self) -> Result<(), String> {
        let p = CxPort(&self.cx);
        if !p.voice_allowed() {
            p.record("voice.refused", "assistant");
            return Err("Voice is not enabled for your account.".into());
        }
        if self.needs_engine && p.voicedesk().stt_engine().is_none() {
            return Err("No speech engine is set up. Install one with Settings -> Models or choose one in Settings -> Voice.".into());
        }
        Ok(())
    }

    fn enabled(&mut self) -> bool {
        self.on()
    }

    fn set_enabled(&mut self, on: bool) -> Result<(), String> {
        if !CxPort(&self.cx).manage_settings() {
            return Err("Only an administrator can turn My IYAKKI on or off (Settings -> Voice).".into());
        }
        if on {
            self.ready()?;
        }
        let p = CxPort(&self.cx);
        p.update_voice(&mut |v| v.my_on = on)?;
        p.record("voice.assistant", if on { "on" } else { "off" });
        if !on {
            // the worker is let go: its microphone closes and its cards are gone
            if let Some(w) = self.worker.take() {
                w.send(Cmd::Quit);
            }
            self.model.clear();
            self.waker = None;
            self.seen.clear();
        }
        Ok(())
    }

    fn set_idle(&mut self, secs: u32, confirmed: bool) -> Result<(), String> {
        if !CxPort(&self.cx).manage_settings() {
            return Err("Only an administrator can change the idle timeout (Settings -> Voice).".into());
        }
        if !iyakki_voice_model::voice::IDLE_CHOICES_S.contains(&secs) {
            return Err("Choose 30 seconds, 1 minute, 5 minutes or never (0).".into());
        }
        if secs == 0 && !self.cx.voice_settings().my_idle_never_ok && !confirmed {
            return Err("Never stopping needs your confirmation first.".into());
        }
        let p = CxPort(&self.cx);
        p.update_voice(&mut |v| {
            v.my_idle_s = secs;
            if secs == 0 {
                v.my_idle_never_ok = true;
            }
        })?;
        p.record("voice.mine", &format!("idle-timeout {secs} s"));
        Ok(())
    }

    fn status(&mut self) -> MineStatus {
        self.wake();
        let v = self.cx.voice_settings();
        let Some(st) = self.worker.as_ref().map(|w| w.status()) else {
            let state = if !v.my_on {
                MineState::Off
            } else if v.my_muted {
                MineState::Muted
            } else {
                MineState::Idle
            };
            return MineStatus { state, mic_open: false, heard: String::new(), said: String::new(), approvals: Vec::new(), model: String::new(), note: String::new(), failed: false, others: Vec::new(), idle: self.idle_info(), listen_left_ms: None };
        };
        mapped(self, st, v.my_on)
    }

    fn talk(&mut self) -> Result<(), String> {
        if let Err(e) = self.ready() {
            // never silent: the audit log gets the kind (no keys, no sound)
            CxPort(&self.cx).record("voice.mine", &failure_audit(&e));
            return Err(e);
        }
        if !self.on() {
            return Err("My IYAKKI is off. Turn it on first.".into());
        }
        if self.cx.voice_settings().my_muted {
            return Err("My IYAKKI is muted. Unmute it first.".into());
        }
        if self.worker().is_none() {
            // `worker()` has audited the reason when it was the core's
            return Err(if self.why.is_empty() { "The assistant could not be started and the core gave no reason.".to_string() } else { self.why.clone() });
        }
        // the microphone opens now, by the person's own act; the indicator follows the worker's answer
        // a readable trace for a device test: the audit log says the tap was made and what the core answered (KI-30000)
        CxPort(&self.cx).record("voice.mine", &format!("listen: tap sent (model {})", if self.model.is_empty() { "none" } else { &self.model }));
        if let Some(w) = &self.worker {
            w.send(Cmd::Tap);
        }
        Ok(())
    }

    fn type_message(&mut self, text: &str) -> Result<(), String> {
        let text = text.trim();
        if text.is_empty() {
            return Err("Type a message first.".into());
        }
        // typing needs the Voice right but no speech engine to listen with (nothing is heard)
        if !CxPort(&self.cx).voice_allowed() {
            CxPort(&self.cx).record("voice.refused", "assistant");
            return Err("Voice is not enabled for your account.".into());
        }
        if !self.on() {
            return Err("My IYAKKI is off. Turn it on first.".into());
        }
        if self.cx.voice_settings().my_muted {
            return Err("My IYAKKI is muted. Unmute it first.".into());
        }
        if self.worker().is_none() {
            return Err(if self.why.is_empty() { "The assistant could not be started and the core gave no reason.".to_string() } else { self.why.clone() });
        }
        // the audit log says a typed message was sent and how long it was, never the words; the microphone stays closed
        CxPort(&self.cx).record("voice.mine", &format!("typed: message sent ({} characters, model {})", text.chars().count(), if self.model.is_empty() { "none" } else { &self.model }));
        if let Some(w) = &self.worker {
            w.send(Cmd::Typed(text.to_string()));
        }
        Ok(())
    }

    fn stop(&mut self) {
        CxPort(&self.cx).record("voice.mine", "listen: stop sent");
        if let Some(w) = &self.worker {
            w.send(Cmd::Stop);
        }
    }

    fn mute(&mut self, on: bool) -> Result<(), String> {
        let p = CxPort(&self.cx);
        if !self.on() {
            return Err("My IYAKKI is off.".into());
        }
        p.update_voice(&mut |v| v.my_muted = on)?;
        p.record("voice.assistant", if on { "muted" } else { "unmuted" });
        Ok(())
    }

    fn answer(&mut self, id: u32, allow: bool) -> Result<(), String> {
        let Some(st) = self.worker.as_ref().map(|w| w.status()) else { return Err("That card is already answered.".into()) };
        let Some(w) = &self.worker else { return Err("That card is already answered.".into()) };
        if id == CONFIRM_ID {
            if st.confirm.is_none() {
                return Err("That card is already answered.".into());
            }
            w.send(Cmd::Confirm(allow));
            return Ok(());
        }
        // the card is answered only if it is still the one the worker waits on
        let waiting = st.approval.as_ref().map(|a| a.id.clone());
        let Some(real) = waiting.filter(|r| self.seen.iter().position(|s| s == r).map(|i| i as u32 + 1) == Some(id)) else { return Err("That card is already answered.".into()) };
        if let Some(w) = &self.worker {
            w.send(Cmd::Approve(real, allow));
        }
        Ok(())
    }
}

/// The worker's status in the SDK's words.
fn mapped(p: &mut CoreMinePort, st: Status, on: bool) -> MineStatus {
    let state = match st.state {
        _ if !on => MineState::Off,
        State::Idle => MineState::Idle,
        State::Muted => MineState::Muted,
        State::Listening | State::FollowUp => MineState::Listening,
        State::Speaking => MineState::Speaking,
        State::Confirming | State::AwaitApproval | State::Thinking => MineState::Thinking,
    };
    let mut approvals = Vec::new();
    if let Some(a) = &st.approval {
        let id = p.card_of(&a.id);
        approvals.push(Approval { id, tool: a.name.clone(), summary: a.summary.clone() });
    }
    if let Some(t) = &st.confirm {
        approvals.push(Approval { id: CONFIRM_ID, tool: "Did you say".into(), summary: t.clone() });
    }
    // a failed step (the model, the speech or the microphone) is carried to the page and written once to the audit log: the kind and the status code only
    if st.failed && !st.note.is_empty() && p.audited != st.note {
        p.audited = st.note.clone();
        CxPort(&p.cx).record("voice.mine", &failure_audit(&st.note));
    }
    if !st.failed {
        p.audited.clear();
    }
    let others = if st.failed { p.other_models() } else { Vec::new() };
    // the idle stop: said once in the audit log (a number of seconds, never any sound or words)
    if let Some(n) = st.idle_stopped_s {
        if p.idle_audited != Some(n) {
            p.idle_audited = Some(n);
            CxPort(&p.cx).record("voice.mine", &format!("idle-stop {n} s"));
        }
    } else {
        p.idle_audited = None;
    }
    let idle = IdleInfo { session: st.session, left_ms: st.idle_left_ms, stopped_s: st.idle_stopped_s, ..p.idle_info() };
    MineStatus { state, mic_open: st.mic_open, heard: st.heard, said: st.said, approvals, model: p.model.clone(), note: st.note, failed: st.failed, others, idle, listen_left_ms: st.listen_left_ms }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::tests::cx_with_admin_store;
    use iyakki_voice_model::voiceassist::PendingApproval;
    use iyakki_voice_model::voicedesk::{Capture, Mic};
    use std::sync::Mutex;

    /// A worker that the test moves: what it was sent and the status it reports.
    struct Worker {
        sent: Arc<Mutex<Vec<String>>>,
        st: Arc<Mutex<Status>>,
    }

    fn label(c: &Cmd) -> String {
        match c {
            Cmd::Tap => "tap".into(),
            Cmd::Stop => "stop".into(),
            Cmd::Approve(i, y) => format!("approve {i} {y}"),
            Cmd::Confirm(y) => format!("confirm {y}"),
            Cmd::Wake(t) => format!("wake {t}"),
            Cmd::Typed(t) => format!("typed {t}"),
            Cmd::Quit => "quit".into(),
        }
    }

    impl MineWorker for Worker {
        fn send(&self, cmd: Cmd) {
            let l = label(&cmd);
            // a tap opens the microphone only as the worker would: by its own state
            if l == "tap" {
                let mut s = self.st.lock().unwrap();
                s.state = State::Listening;
                s.mic_open = true;
            }
            self.sent.lock().unwrap().push(l);
        }
        fn status(&self) -> Status {
            self.st.lock().unwrap().clone()
        }
        fn wake(&self, text: &str) {
            self.sent.lock().unwrap().push(format!("wake {text}"));
        }
    }

    struct NoMics;
    impl Recorders for NoMics {
        fn mics(&self) -> Vec<Mic> {
            vec![]
        }
        fn product(&self) -> String {
            String::new()
        }
        fn start(&self, _c: &str, _m: usize) -> Result<Box<dyn Capture>, String> {
            Err("none".into())
        }
    }

    fn idle() -> Status {
        Status { state: State::Idle, muted: false, mic_open: false, level: 0.0, heard: String::new(), said: String::new(), note: String::new(), failed: false, approval: None, confirm: None, session: false, idle_left_ms: None, idle_stopped_s: None, listen_left_ms: None }
    }

    struct Bench {
        port: CoreMinePort,
        sent: Arc<Mutex<Vec<String>>>,
        st: Arc<Mutex<Status>>,
        started: Arc<Mutex<u32>>,
    }

    /// The port over a scripted worker; My IYAKKI is switched on in the person's settings the way Settings -> Voice does.
    fn bench(tag: &str, on: bool) -> Bench {
        let cx = cx_with_admin_store(tag);
        CxPort(&cx).update_voice(&mut |v| v.my_on = on).unwrap();
        let (sent, st, started) = (Arc::new(Mutex::new(vec![])), Arc::new(Mutex::new(idle())), Arc::new(Mutex::new(0u32)));
        let (s2, t2, n2) = (sent.clone(), st.clone(), started.clone());
        let port = CoreMinePort::with_spawn(
            &cx,
            Arc::new(NoMics),
            Box::new(move |_, _| {
                *n2.lock().unwrap() += 1;
                Ok(Spawned { worker: Box::new(Worker { sent: s2.clone(), st: t2.clone() }), model: "test/model (the chat model of Settings -> Models)".into() })
            }),
        );
        Bench { port: port.without_engine_check(), sent, st, started }
    }

    #[test]
    fn the_idle_timeout_is_saved_checked_audited_and_never_needs_one_confirmation() {
        let mut b = bench("mine-sdk-idle", true);
        assert_eq!(b.port.status().idle.limit_s, 60, "the default is one minute");
        assert!(b.port.set_idle(45, false).unwrap_err().contains("Choose"));
        b.port.set_idle(30, false).unwrap();
        assert_eq!(b.port.status().idle.limit_s, 30);
        assert!(b.port.set_idle(0, false).unwrap_err().contains("confirmation"));
        assert_eq!(b.port.status().idle.limit_s, 30, "unchanged without the yes");
        b.port.set_idle(0, true).unwrap();
        assert!(b.port.status().idle.never_ok && b.port.status().idle.limit_s == 0);
        b.port.set_idle(300, false).unwrap();
        b.port.set_idle(0, false).unwrap();
        assert_eq!(b.port.status().idle.limit_s, 0, "confirmed once: not asked again");
    }

    #[test]
    fn the_workers_idle_stop_is_carried_to_the_page_and_written_once_to_the_audit_log() {
        let mut b = bench("mine-sdk-idle-stop", true);
        b.port.talk().unwrap();
        {
            let mut st = b.st.lock().unwrap();
            st.session = true;
            st.idle_left_ms = Some(8_000);
        }
        let s = b.port.status();
        assert!(s.idle.session && s.idle.left_ms == Some(8_000), "{s:?}");
        {
            let mut st = b.st.lock().unwrap();
            st.session = false;
            st.idle_left_ms = None;
            st.idle_stopped_s = Some(60);
            st.note = "Stopped listening after 1 minute idle.".into();
        }
        let s = b.port.status();
        assert_eq!(s.idle.stopped_s, Some(60));
        assert_eq!(s.note, "Stopped listening after 1 minute idle.");
        let _ = b.port.status();
        let log = b.port.cx.audit.recent(50).join("\n");
        assert_eq!(log.matches("idle-stop 60 s").count(), 1, "one line per stop, no words: {log}");
    }

    #[test]
    fn nothing_starts_and_the_microphone_is_closed_until_the_person_talks() {
        let mut b = bench("mine-sdk-closed", true);
        assert_eq!(*b.started.lock().unwrap(), 0, "no worker is made by opening the app");
        let s = b.port.status();
        assert!(!s.mic_open && s.state == MineState::Idle, "{s:?}");
        assert!(b.sent.lock().unwrap().is_empty());
        b.port.talk().unwrap();
        assert_eq!(*b.started.lock().unwrap(), 1, "the worker is made on the first talk");
        assert!(b.port.status().mic_open, "the indicator follows the worker's own answer");
        b.port.stop();
        assert_eq!(b.sent.lock().unwrap().as_slice(), ["tap", "stop"]);
        // a refusal: no speech engine (the real check) says so in words and opens nothing
        let mut strict = bench("mine-sdk-strict", true);
        strict.port.needs_engine = true;
        let e = strict.port.talk().unwrap_err();
        assert!(e.contains("No speech engine"), "{e}");
        assert!(strict.sent.lock().unwrap().is_empty() && !strict.port.status().mic_open);
    }

    /// KI-48321: typing goes to the worker as a `Typed` command, needs no speech engine, opens no microphone and never writes the words to the audit log.
    #[test]
    fn a_typed_message_is_sent_to_the_worker_without_a_microphone_and_the_words_are_not_audited() {
        let mut b = bench("mine-sdk-typed", true);
        b.port.needs_engine = true;
        assert!(b.port.talk().unwrap_err().contains("No speech engine"), "listening still needs an engine");
        b.port.type_message("Hello, open the browser and play YouTube Tamil").unwrap();
        assert_eq!(*b.started.lock().unwrap(), 1, "the worker is made on the first message");
        assert_eq!(b.sent.lock().unwrap().as_slice(), ["typed Hello, open the browser and play YouTube Tamil"]);
        assert!(!b.port.status().mic_open, "typing opens no microphone");
        let log = b.port.cx.audit.recent(50).join("\n");
        assert!(log.contains("typed: message sent (46 characters") && !log.contains("YouTube"), "{log}");
        assert!(b.port.type_message("   ").unwrap_err().contains("Type a message"));
        // off and muted say so in words and send nothing
        let mut off = bench("mine-sdk-typed-off", false);
        assert!(off.port.type_message("hi").unwrap_err().contains("off") && off.sent.lock().unwrap().is_empty());
        let mut muted = bench("mine-sdk-typed-muted", true);
        muted.port.mute(true).unwrap();
        assert!(muted.port.type_message("hi").unwrap_err().contains("muted") && muted.sent.lock().unwrap().is_empty());
    }

    #[test]
    fn when_the_assistant_cannot_start_talk_says_why_in_the_cores_words_not_one_generic_sentence() {
        let cx = cx_with_admin_store("mine-sdk-why");
        CxPort(&cx).update_voice(&mut |v| v.my_on = true).unwrap();
        for why in [iyakki_voice_model::minemodel::NO_MODEL, "No microphone was found on this computer.", "This core did not serve My IYAKKI: update the core."] {
            let mut port = CoreMinePort::with_spawn(&cx, Arc::new(NoMics), Box::new(move |_, _| Err(why.to_string()))).without_engine_check();
            let e = port.talk().unwrap_err();
            assert_eq!(e, why, "the sentence is the core's own");
            assert!(!e.contains("could not be started"), "{e}");
            assert!(port.status().model.is_empty() && !port.status().mic_open);
        }
    }

    #[test]
    fn the_status_names_the_model_once_the_worker_runs() {
        let mut b = bench("mine-sdk-model", true);
        assert!(b.port.status().model.is_empty(), "nothing runs yet");
        b.port.talk().unwrap();
        let m = b.port.status().model;
        assert!(m.contains("test/model") && m.contains("Settings -> Models"), "{m}");
    }

    #[test]
    fn off_and_muted_say_so_and_the_switches_are_the_voice_settings() {
        let mut b = bench("mine-sdk-switch", false);
        assert!(!b.port.enabled() && b.port.status().state == MineState::Off);
        assert!(b.port.talk().is_err(), "off: no microphone");
        assert!(b.port.mute(true).unwrap_err().contains("off"));
        b.port.set_enabled(true).unwrap();
        assert!(b.port.enabled() && b.port.status().state == MineState::Idle, "the setting is the one Settings -> Voice shows");
        let mut on = bench("mine-sdk-mute", true);
        on.port.mute(true).unwrap();
        assert_eq!(on.port.status().state, MineState::Muted);
        assert!(on.port.cx.voice_settings().my_muted, "the usual screen reads the same setting");
        on.port.mute(false).unwrap();
        assert_eq!(on.port.status().state, MineState::Idle);
    }

    #[test]
    fn an_approval_card_is_answered_only_by_answer_and_only_while_it_is_the_one_waiting() {
        let mut b = bench("mine-sdk-cards", true);
        // the worker is made when the port first needs it: ask for status after a talk would; here we make it through the spawn path
        b.port.worker = (b.port.spawn)(&b.port.cx, b.port.recorders.clone()).ok().map(|s| s.worker);
        b.st.lock().unwrap().approval = Some(PendingApproval { id: "run1:call7".into(), name: "files_delete".into(), summary: "Delete notes.txt".into(), hard: true, voice_ok: false });
        let s = b.port.status();
        assert_eq!(s.approvals.len(), 1);
        assert_eq!((s.approvals[0].id, s.approvals[0].tool.as_str()), (1, "files_delete"));
        // a wrong card number is refused and sends nothing
        assert!(b.port.answer(9, true).unwrap_err().contains("already"));
        assert!(b.sent.lock().unwrap().is_empty());
        b.port.answer(1, false).unwrap();
        assert_eq!(b.sent.lock().unwrap().as_slice(), ["approve run1:call7 false"]);
        // the card is gone when the worker no longer waits on it
        b.st.lock().unwrap().approval = None;
        assert!(b.port.status().approvals.is_empty());
        assert!(b.port.answer(1, true).unwrap_err().contains("already"));
    }

    #[test]
    fn the_did_you_say_question_is_a_card_whose_allow_is_yes() {
        let mut b = bench("mine-sdk-confirm", true);
        b.port.worker = (b.port.spawn)(&b.port.cx, b.port.recorders.clone()).ok().map(|s| s.worker);
        {
            let mut s = b.st.lock().unwrap();
            s.state = State::Confirming;
            s.confirm = Some("open the calendar".into());
        }
        let s = b.port.status();
        assert_eq!((s.approvals[0].tool.as_str(), s.approvals[0].summary.as_str()), ("Did you say", "open the calendar"));
        b.port.answer(s.approvals[0].id, true).unwrap();
        assert_eq!(b.sent.lock().unwrap().as_slice(), ["confirm true"]);
    }

    #[test]
    fn finished_work_is_given_to_the_assistant_once_and_switching_off_lets_the_worker_go() {
        struct Waker(Mutex<Option<Wake>>);
        impl PendingWaker for Waker {
            fn ready(&self) -> bool {
                self.0.lock().unwrap().is_some()
            }
            fn take(&self) -> Option<Wake> {
                self.0.lock().unwrap().take()
            }
        }
        let b = bench("mine-sdk-wake", true);
        let Bench { port, sent, .. } = b;
        let mut port = port.with_waker(Box::new(Waker(Mutex::new(Some(Wake::Turn { text: "The backup ended.".into(), ids: vec!["j1".into()] })))));
        port.worker = (port.spawn)(&port.cx, port.recorders.clone()).ok().map(|s| s.worker);
        port.status();
        port.status();
        assert_eq!(sent.lock().unwrap().as_slice(), ["wake The backup ended."], "told once");
        // off: the admin of the test store may; the worker gets Quit and is let go
        port.set_enabled(false).unwrap();
        assert!(sent.lock().unwrap().iter().any(|l| l == "quit") && port.worker.is_none());
        assert_eq!(port.status().state, MineState::Off);
    }

    const PAID_OUT: &str = "Google answered with an unexpected status (402). Google said: Your prepayment credits are depleted.";

    #[test]
    fn a_failed_step_of_the_worker_reaches_the_page_with_its_words_and_one_audit_line_without_keys() {
        let mut b = bench("mine-sdk-failed", true);
        b.port.talk().unwrap();
        {
            let mut s = b.st.lock().unwrap();
            s.state = State::Idle;
            s.mic_open = false;
            s.note = PAID_OUT.into();
            s.failed = true;
        }
        let s = b.port.status();
        assert!(s.failed && s.note.contains("402") && s.state == MineState::Idle, "{s:?}");
        b.port.status();
        let log: Vec<String> = b.port.cx.audit.recent(60).into_iter().filter(|l| l.contains("voice.mine") && l.contains("failed")).collect();
        assert_eq!(log.len(), 1, "one line per failure, not one per refresh: {log:?}");
        assert!(log[0].contains("billing status 402") && !log[0].contains("prepayment"), "{log:?}");
        // the next talk clears it
        b.port.talk().unwrap();
        b.st.lock().unwrap().note.clear();
        b.st.lock().unwrap().failed = false;
        assert!(!b.port.status().failed);
    }

    #[test]
    fn an_informing_note_without_a_failure_is_carried_too() {
        let mut b = bench("mine-sdk-note", true);
        b.port.talk().unwrap();
        b.st.lock().unwrap().note = "I did not hear anything. Tap and try again.".into();
        let s = b.port.status();
        assert!(!s.failed && s.note.contains("did not hear"), "{s:?}");
    }

    #[test]
    fn a_refused_talk_and_a_worker_that_cannot_start_are_audited_with_the_kind() {
        let cx = cx_with_admin_store("mine-sdk-refused");
        CxPort(&cx).update_voice(&mut |v| v.my_on = true).unwrap();
        let mut port = CoreMinePort::with_spawn(&cx, Arc::new(NoMics), Box::new(|_, _| Err("No microphone was found on this computer.".to_string()))).without_engine_check();
        assert!(port.talk().is_err());
        assert!(cx.audit.recent(40).iter().any(|l| l.contains("voice.mine") && l.contains("failed: setup")), "{:?}", cx.audit.recent(40));
    }

    #[test]
    fn other_configured_models_are_named_never_chosen() {
        let mut b = bench("mine-sdk-others", true);
        b.port.talk().unwrap();
        {
            b.port.cx.settings().lock().unwrap().update(|st| {
                let mut p = iyakki_shared::providers::ProviderCfg::new("openai", iyakki_provider_kind::Kind::Ollama);
                p.models = vec!["gpt-4o".into()];
                st.providers.push(p);
            }).unwrap();
        }
        assert!(b.port.status().others.is_empty(), "offered only after a failure");
        {
            let mut w = b.st.lock().unwrap();
            w.failed = true;
            w.note = PAID_OUT.into();
        }
        assert_eq!(b.port.status().others, vec!["openai/gpt-4o".to_string()]);
    }
}
