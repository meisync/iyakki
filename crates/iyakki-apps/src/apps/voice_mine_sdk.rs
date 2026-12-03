//! My IYAKKI on the UI SDK, the shell's side (F-SDK-7482): the VOICE app's `MinePort` over the pieces the older tile's Assistant tab uses
//! (`iyakki-tile-voice::voice_mine`): the assistant's session worker (`spawn_assistant`: the microphone, the speech engine, the speaker and the chat agent on a
//! thread of its own), the person's settings (`my_on`, `my_muted`), the pending-work waker (finished work is spoken about when the assistant is free) and the audit log.
//! Rules kept here, not only in the page: the microphone opens only after `talk` (the person's tap or key); the indicator is the worker's own `mic_open`, never a guess;
//! an approval card is answered only by `answer` (a tap or key), there is no other way in; the wake phrase is experimental, off by default and not in this port.
//! The "did you say ..." question of the worker is shown as a card too (its Allow means yes), so the page needs nothing new.
//! WHY: the page and the port trait were written first and tested over a fake; this reaches the real assistant. HOW TO REMOVE: delete this file, its `pub mod` line
//! and the `with_mine` call in `sdk_apps::make_voice` (the My IYAKKI button then hides).

use std::sync::Arc;

use iyakki_tile_voice::port::VoicePort as Old;
use iyakki_ui_sdk::mine::{Approval, MinePort, MineState, MineStatus};
use iyakki_voice_model::facets::{MineWorker, PendingWaker, Wake};
use iyakki_voice_model::voiceassist::{State, Status};
use iyakki_voice_model::voiceassist_ports::Cmd;
use iyakki_voice_model::voicedesk::Recorders;

use super::voice_port::CxPort;
use super::AppCx;

/// The card id of the worker's "did you say ..." question (the approvals of the agent are numbered from 1).
const CONFIRM_ID: u32 = u32::MAX;

/// Starts the session worker (the shell's own; a test hands in a scripted one).
type Spawn = Box<dyn Fn(&AppCx, Arc<dyn Recorders>) -> Option<Box<dyn MineWorker>>>;

pub struct CoreMinePort {
    cx: AppCx,
    recorders: Arc<dyn Recorders>,
    spawn: Spawn,
    worker: Option<Box<dyn MineWorker>>,
    waker: Option<Box<dyn PendingWaker>>,
    /// The agent's approval ids (text) in the order they were first seen: the card number is the position + 1.
    seen: Vec<String>,
    /// A speech engine is asked for before `talk` and `set_enabled(true)` (false only in tests, which have none).
    needs_engine: bool,
}

impl CoreMinePort {
    pub fn new(cx: &AppCx) -> CoreMinePort {
        let rig = CxPort(cx).rig();
        CoreMinePort::with_spawn(cx, rig.recorders, Box::new(|cx, rec| CxPort(cx).spawn_assistant(rec)))
    }

    /// The same port over another worker factory (tests).
    pub fn with_spawn(cx: &AppCx, recorders: Arc<dyn Recorders>, spawn: Spawn) -> CoreMinePort {
        CoreMinePort { cx: cx.clone(), recorders, spawn, worker: None, waker: None, seen: Vec::new(), needs_engine: true }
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

    fn on(&self) -> bool {
        self.cx.voice_settings().my_on
    }

    /// The worker, started on first use and only when the person turned the assistant on.
    fn worker(&mut self) -> Option<&dyn MineWorker> {
        if self.worker.is_none() && self.on() && CxPort(&self.cx).voice_allowed() {
            self.worker = (self.spawn)(&self.cx, self.recorders.clone());
        }
        self.worker.as_deref()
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
            self.waker = None;
            self.seen.clear();
        }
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
            return MineStatus { state, mic_open: false, heard: String::new(), said: String::new(), approvals: Vec::new() };
        };
        mapped(self, st, v.my_on)
    }

    fn talk(&mut self) -> Result<(), String> {
        self.ready()?;
        if !self.on() {
            return Err("My IYAKKI is off. Turn it on first.".into());
        }
        if self.cx.voice_settings().my_muted {
            return Err("My IYAKKI is muted. Unmute it first.".into());
        }
        match self.worker() {
            Some(w) => {
                // the microphone opens now, by the person's own act; the indicator follows the worker's answer
                w.send(Cmd::Tap);
                Ok(())
            }
            None => Err("The assistant could not be started. Check Settings -> Models for a chat model.".into()),
        }
    }

    fn stop(&mut self) {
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
    MineStatus { state, mic_open: st.mic_open, heard: st.heard, said: st.said, approvals }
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
        Status { state: State::Idle, muted: false, mic_open: false, level: 0.0, heard: String::new(), said: String::new(), note: String::new(), approval: None, confirm: None }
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
                Some(Box::new(Worker { sent: s2.clone(), st: t2.clone() }))
            }),
        );
        Bench { port: port.without_engine_check(), sent, st, started }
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
        b.port.worker = (b.port.spawn)(&b.port.cx, b.port.recorders.clone());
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
        b.port.worker = (b.port.spawn)(&b.port.cx, b.port.recorders.clone());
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
        port.worker = (port.spawn)(&port.cx, port.recorders.clone());
        port.status();
        port.status();
        assert_eq!(sent.lock().unwrap().as_slice(), ["wake The backup ended."], "told once");
        // off: the admin of the test store may; the worker gets Quit and is let go
        port.set_enabled(false).unwrap();
        assert!(sent.lock().unwrap().iter().any(|l| l == "quit") && port.worker.is_none());
        assert_eq!(port.status().state, MineState::Off);
    }
}
