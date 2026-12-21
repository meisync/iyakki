//! Tests of the My IYAKKI state machine with fake audio, a fake speech engine, a fake speaker and a scripted agent.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use crate::voiceassist::*;

#[derive(Default)]
struct World {
    mic_level: f32,
    mic_open: bool,
    opens: u32,
    taken: u32,
    heard: VecDeque<Result<Heard, String>>,
    pcm_lens: Vec<usize>,
    spoken: Vec<String>,
    speaker_left: u32,
    speaker_level: f32,
    stops: u32,
    louder: u32,
    quieter: u32,
    asked: Vec<String>,
    events: VecDeque<AgentEvent>,
    decisions: Vec<(String, bool)>,
    cancels: u32,
    log: Vec<(Who, String)>,
    audits: Vec<(String, String, String)>,
}

type W = Arc<Mutex<World>>;

struct FakeAudio(W);
impl AudioIn for FakeAudio {
    fn open(&mut self) -> Result<(), String> {
        let mut w = self.0.lock().unwrap();
        if !w.mic_open {
            w.opens += 1;
        }
        w.mic_open = true;
        Ok(())
    }
    fn is_open(&self) -> bool {
        self.0.lock().unwrap().mic_open
    }
    fn level(&mut self) -> f32 {
        self.0.lock().unwrap().mic_level
    }
    fn alive(&mut self) -> bool {
        true
    }
    fn take(&mut self) -> Result<Vec<i16>, String> {
        let mut w = self.0.lock().unwrap();
        w.mic_open = false;
        w.taken += 1;
        Ok(vec![1000; 1600])
    }
    fn discard(&mut self) {
        self.0.lock().unwrap().mic_open = false;
    }
}
struct FakeStt(W);
impl Stt for FakeStt {
    fn hear(&mut self, pcm: &[i16]) -> Result<Heard, String> {
        let mut w = self.0.lock().unwrap();
        w.pcm_lens.push(pcm.len());
        w.heard.pop_front().unwrap_or_else(|| Err(crate::voicedesk::NO_SPEECH.into()))
    }
}
struct FakeSpeaker(W);
impl Speaker for FakeSpeaker {
    fn say(&mut self, text: &str) -> Result<(), String> {
        let mut w = self.0.lock().unwrap();
        w.spoken.push(text.to_string());
        w.speaker_left = 3;
        Ok(())
    }
    fn busy(&mut self) -> bool {
        let mut w = self.0.lock().unwrap();
        if w.speaker_left > 0 {
            w.speaker_left -= 1;
            true
        } else {
            false
        }
    }
    fn stop(&mut self) {
        let mut w = self.0.lock().unwrap();
        w.speaker_left = 0;
        w.stops += 1;
    }
    fn level(&self) -> f32 {
        self.0.lock().unwrap().speaker_level
    }
    fn louder(&mut self) {
        self.0.lock().unwrap().louder += 1;
    }
    fn quieter(&mut self) {
        self.0.lock().unwrap().quieter += 1;
    }
}
struct FakeAgent(W);
impl AgentPort for FakeAgent {
    fn ask(&mut self, text: &str) {
        self.0.lock().unwrap().asked.push(text.to_string());
    }
    fn poll(&mut self) -> Option<AgentEvent> {
        self.0.lock().unwrap().events.pop_front()
    }
    fn decide(&mut self, id: &str, yes: bool) {
        self.0.lock().unwrap().decisions.push((id.to_string(), yes));
    }
    fn cancel(&mut self) {
        self.0.lock().unwrap().cancels += 1;
    }
}
struct FakeLog(W);
impl TurnLog for FakeLog {
    fn record(&mut self, who: Who, text: &str) {
        self.0.lock().unwrap().log.push((who, text.to_string()));
    }
    fn audit(&mut self, asked: &str, heard: &str, decision: &str) {
        self.0.lock().unwrap().audits.push((asked.to_string(), heard.to_string(), decision.to_string()));
    }
}

struct Rig {
    a: Assistant,
    w: W,
    t: u64,
}

fn rig() -> Rig {
    rig_with(Config::default(), false)
}
fn rig_with(cfg: Config, muted: bool) -> Rig {
    let w: W = Arc::new(Mutex::new(World::default()));
    let ports = Ports { audio: Box::new(FakeAudio(w.clone())), stt: Box::new(FakeStt(w.clone())), speaker: Box::new(FakeSpeaker(w.clone())), agent: Box::new(FakeAgent(w.clone())), log: Box::new(FakeLog(w.clone())) };
    Rig { a: Assistant::new(ports, cfg, muted), w, t: 10_000 }
}

impl Rig {
    fn run(&mut self, ms: u64) {
        let end = self.t + ms;
        while self.t < end {
            self.t += 50;
            self.a.tick(self.t);
        }
    }
    fn level(&self, l: f32) {
        self.w.lock().unwrap().mic_level = l;
    }
    /// The person speaks: a quiet room, loud talking, then the pause that ends it.
    fn talk(&mut self, text: &str, conf: Option<f32>) {
        self.w.lock().unwrap().heard.push_back(Ok(Heard { text: text.into(), confidence: conf }));
        self.level(0.01);
        self.run(300);
        self.level(0.8);
        self.run(900);
        self.level(0.01);
        self.run(1800);
    }
    fn tap_and_talk(&mut self, text: &str, conf: Option<f32>) {
        self.a.tap(self.t);
        self.talk(text, conf);
    }
    fn state(&self) -> State {
        self.a.status().state
    }
    fn asked(&self) -> Vec<String> {
        self.w.lock().unwrap().asked.clone()
    }
    fn spoken(&self) -> Vec<String> {
        self.w.lock().unwrap().spoken.clone()
    }
    fn push(&self, e: AgentEvent) {
        self.w.lock().unwrap().events.push_back(e);
    }
    fn decisions(&self) -> Vec<(String, bool)> {
        self.w.lock().unwrap().decisions.clone()
    }
}

fn approval(id: &str, tool: &str) -> AgentEvent {
    AgentEvent::Approval { id: id.into(), name: tool.into(), summary: "do a thing".into() }
}

#[test]
fn the_whole_loop_with_a_follow_up_window() {
    let mut r = rig();
    assert_eq!(r.state(), State::Idle);
    r.a.tap(r.t);
    assert_eq!(r.state(), State::Listening);
    assert!(r.a.status().mic_open, "the indicator follows the open microphone");
    r.talk("what time is it", Some(0.9));
    assert_eq!(r.state(), State::Thinking);
    assert_eq!(r.asked(), vec!["what time is it"]);
    assert!(!r.a.status().mic_open, "the microphone is closed while the agent thinks");
    r.push(AgentEvent::Final("It is **ten past nine**. Anything else?".into()));
    r.run(100);
    assert_eq!(r.state(), State::Speaking);
    r.run(2000);
    assert_eq!(r.state(), State::FollowUp, "after the answer the follow-up window listens");
    assert!(r.a.status().mic_open);
    let spoken = r.spoken().join(" ");
    assert!(spoken.contains("ten past nine") && !spoken.contains('*'), "spoken without markdown: {spoken}");
    // silence for the whole window: back to idle, microphone closed
    r.level(0.01);
    r.run(DEFAULT_FOLLOW_MS + 500);
    assert_eq!(r.state(), State::Idle);
    assert!(!r.a.status().mic_open);
    let log = r.w.lock().unwrap().log.clone();
    assert_eq!(log[0], (Who::Person, "what time is it".into()));
    assert_eq!(log[1].0, Who::Assistant);
}

#[test]
fn a_follow_up_needs_no_second_tap() {
    let mut r = rig();
    r.tap_and_talk("what is the weather", Some(0.9));
    r.push(AgentEvent::Final("Sunny.".into()));
    r.run(2500);
    assert_eq!(r.state(), State::FollowUp);
    r.talk("and tomorrow please", Some(0.9));
    assert_eq!(r.asked(), vec!["what is the weather", "and tomorrow please"]);
}

#[test]
fn silence_after_a_tap_ends_with_a_note_and_nothing_is_sent() {
    let mut r = rig();
    r.a.tap(r.t);
    r.level(0.01);
    r.run(FIRST_WORD_MS + 500);
    assert_eq!(r.state(), State::Idle);
    assert!(r.a.status().note.contains("did not hear"));
    assert!(r.asked().is_empty());
}

#[test]
fn a_second_tap_ends_the_request_early() {
    let mut r = rig();
    r.a.tap(r.t);
    r.w.lock().unwrap().heard.push_back(Ok(Heard { text: "open the calendar".into(), confidence: Some(0.9) }));
    r.level(0.01);
    r.run(300);
    r.level(0.8);
    r.run(500);
    r.a.tap(r.t);
    assert_eq!(r.asked(), vec!["open the calendar"]);
}

#[test]
fn control_words_are_handled_locally_and_never_reach_the_agent() {
    // stop
    let mut r = rig();
    r.tap_and_talk("stop", Some(0.9));
    assert!(r.asked().is_empty());
    assert_eq!(r.state(), State::Idle);
    // cancel
    let mut r = rig();
    r.tap_and_talk("never mind", Some(0.9));
    assert!(r.asked().is_empty());
    assert_eq!(r.state(), State::Idle);
    // louder and quieter
    let mut r = rig();
    r.tap_and_talk("louder", Some(0.9));
    assert_eq!(r.w.lock().unwrap().louder, 1);
    assert!(r.asked().is_empty());
    let mut r = rig();
    r.tap_and_talk("quieter", Some(0.9));
    assert_eq!(r.w.lock().unwrap().quieter, 1);
    // that's all
    let mut r = rig();
    r.tap_and_talk("That's all.", Some(0.9));
    r.run(1500);
    assert!(r.asked().is_empty());
    assert_eq!(r.state(), State::Idle, "no follow-up window after that's all");
    // mute: the microphone closes and stays closed
    let mut r = rig();
    r.tap_and_talk("my IYAKKI, mute", Some(0.9));
    assert!(r.asked().is_empty());
    assert!(r.a.is_muted());
    assert_eq!(r.state(), State::Muted);
    assert!(!r.a.status().mic_open);
}

#[test]
fn repeat_says_the_last_answer_again_without_asking_the_agent() {
    let mut r = rig();
    r.tap_and_talk("tell me a fact", Some(0.9));
    r.push(AgentEvent::Final("Honey never spoils.".into()));
    r.run(2500);
    let before = r.spoken().len();
    r.talk("say that again", Some(0.9));
    r.run(1500);
    assert_eq!(r.asked().len(), 1, "repeat is local");
    assert!(r.spoken().len() > before);
    assert!(r.spoken().last().unwrap().contains("Honey never spoils"));
}

#[test]
fn a_stop_during_speech_stops_it_and_cancels_the_run() {
    let mut r = rig();
    r.tap_and_talk("tell me a long story", Some(0.9));
    r.push(AgentEvent::Final("Once upon a time. There was a king. He had a hat.".into()));
    r.run(200);
    assert_eq!(r.state(), State::Speaking);
    r.a.stop();
    assert_eq!(r.state(), State::Idle);
    assert!(r.w.lock().unwrap().stops > 0);
    assert!(!r.a.status().mic_open);
}

#[test]
fn unsure_transcripts_are_read_back_before_anything_runs() {
    // low confidence
    let mut r = rig();
    r.tap_and_talk("delete my photos", Some(0.3));
    assert!(r.asked().is_empty(), "nothing runs on a transcript the engine is unsure of");
    r.run(300);
    assert!(r.spoken().iter().any(|s| s.starts_with("Did you say: delete my photos")));
    assert_eq!(r.state(), State::Confirming);
    r.talk("yes", Some(0.9));
    assert_eq!(r.asked(), vec!["delete my photos"]);
    // a very short transcript
    let mut r = rig();
    r.tap_and_talk("weather", Some(0.95));
    assert!(r.asked().is_empty());
    r.run(300);
    assert!(r.spoken()[0].contains("Did you say: weather"));
    r.talk("no", Some(0.9));
    assert!(r.asked().is_empty(), "a no sends nothing");
    r.run(1500);
    assert_eq!(r.state(), State::Idle);
    // a tap or a key answers it too
    let mut r = rig();
    r.tap_and_talk("hmm", None);
    assert!(r.a.confirm(true));
    assert_eq!(r.asked(), vec!["hmm"]);
    // something else said instead is a new request
    let mut r = rig();
    r.tap_and_talk("weather", Some(0.95));
    r.run(300);
    r.talk("what is the weather today", Some(0.9));
    assert_eq!(r.asked(), vec!["what is the weather today"]);
}

#[test]
fn a_yes_that_answers_the_assistants_question_needs_no_read_back() {
    let mut r = rig();
    r.tap_and_talk("remind me about the dentist", Some(0.9));
    r.push(AgentEvent::Final("Shall I put it in your calendar?".into()));
    r.run(2500);
    r.talk("yes", Some(0.9));
    assert_eq!(r.asked().last().unwrap(), "yes");
}

#[test]
fn an_ordinary_approval_can_be_given_by_voice_when_the_person_turned_spoken_approvals_on() {
    let mut r = rig_with(Config { spoken_approvals: true, ..Config::default() }, false);
    r.tap_and_talk("set a timer for ten minutes", Some(0.9));
    r.push(approval("c1", "calendar_add"));
    r.run(200);
    assert_eq!(r.a.status().approval.as_ref().map(|a| a.hard), Some(false));
    r.run(1500);
    assert!(r.spoken().iter().any(|s| s.contains("do a thing") && s.contains("yes")));
    assert_eq!(r.state(), State::AwaitApproval);
    r.talk("yes, do it", Some(0.9));
    assert_eq!(r.decisions(), vec![("c1".to_string(), true)]);
    assert_eq!(r.state(), State::Thinking);
    assert!(r.a.status().approval.is_none());
}

#[test]
fn by_default_a_spoken_yes_does_not_approve_even_an_ordinary_ask_but_a_spoken_no_denies_it() {
    let mut r = rig();
    assert!(!Config::default().spoken_approvals);
    r.tap_and_talk("set a timer for ten minutes", Some(0.9));
    r.push(approval("c1", "calendar_add"));
    r.run(200);
    let a = r.a.status().approval.unwrap();
    assert!(!a.hard && !a.voice_ok, "ordinary, but voice cannot approve it while the setting is off");
    r.run(1500);
    assert!(r.spoken().iter().any(|s| s.contains("Tap Allow or press Y")), "{:?}", r.spoken());
    r.talk("yes, do it", Some(0.99));
    assert!(r.decisions().is_empty(), "a spoken yes must not approve: {:?}", r.decisions());
    assert!(r.spoken().iter().any(|s| s == SAID_TAP_ONLY));
    assert_eq!(r.state(), State::AwaitApproval);
    // a tap does, and a spoken no denies
    assert!(r.a.approve("c1", true));
    assert_eq!(r.decisions(), vec![("c1".to_string(), true)]);
    let mut r = rig();
    r.tap_and_talk("set a timer", Some(0.9));
    r.push(approval("c2", "calendar_add"));
    r.run(1800);
    r.talk("no", Some(0.9));
    assert_eq!(r.decisions(), vec![("c2".to_string(), false)]);
}

#[test]
fn with_spoken_approvals_on_the_hard_ask_list_still_refuses_a_spoken_yes() {
    for tool in ["vpn_delete", "store_install", "voice_assistant_set", "voice_session_settings_set", "camera_photo", "screen_capture", "vault_request", "some_new_delete_thing"] {
        assert!(is_hard(tool), "{tool}");
        let mut r = rig_with(Config { spoken_approvals: true, ..Config::default() }, false);
        r.tap_and_talk("please do it now", Some(0.9));
        r.push(approval("h1", tool));
        r.run(1800);
        let a = r.a.status().approval.unwrap();
        assert!(a.hard && !a.voice_ok, "{tool}");
        r.talk("yes, do it", Some(0.99));
        assert!(r.decisions().is_empty(), "{tool}: {:?}", r.decisions());
        r.talk("yes", Some(0.99));
        r.talk("approve", Some(0.99));
        assert!(r.decisions().is_empty(), "{tool}");
        assert!(r.a.approve("h1", true), "a tap does");
        assert_eq!(r.decisions(), vec![("h1".to_string(), true)]);
    }
}

#[test]
fn a_spoken_no_denies_even_a_hard_ask_tool() {
    let mut r = rig();
    r.tap_and_talk("remove the vpn", Some(0.9));
    r.push(approval("c1", "vpn_delete"));
    r.run(1800);
    r.talk("no", Some(0.9));
    assert_eq!(r.decisions(), vec![("c1".to_string(), false)]);
}

#[test]
fn a_spoken_yes_never_approves_the_hard_ask_list() {
    // the hard rule, for a spread of tools on the list (and the word list for unknown names)
    for tool in ["vpn_delete", "store_install", "message_send", "share_create", "driver_install", "k8s_delete", "dictation_wording_set", "voice_assistant_set", "some_new_delete_thing", "something_sendmail"] {
        assert!(is_hard(tool), "{tool} must be hard");
        let mut r = rig();
        r.tap_and_talk("please do it now", Some(0.9));
        r.push(approval("c9", tool));
        r.run(1800);
        assert_eq!(r.state(), State::AwaitApproval, "{tool}");
        // a spoken yes in any way it could arrive: a stray tap-to-talk, a barge-in, the follow-up
        r.a.tap(r.t);
        r.run(100);
        r.talk("yes, do it", Some(0.99));
        assert!(r.decisions().is_empty(), "{tool}: a spoken yes must not approve: {:?}", r.decisions());
        assert!(r.a.status().approval.is_some());
        // a tap or a key does
        assert!(!r.a.approve("wrong-id", true));
        assert!(r.a.approve("c9", true));
        assert_eq!(r.decisions(), vec![("c9".to_string(), true)]);
    }
}

#[test]
fn a_hard_ask_that_is_listening_still_refuses_a_spoken_yes() {
    // barge in over the question, then say yes: the microphone is open, the answer is still refused
    let mut r = rig();
    r.tap_and_talk("do the thing", Some(0.9));
    r.push(approval("h1", "store_install"));
    r.run(100);
    assert_eq!(r.state(), State::Speaking);
    r.level(0.9);
    r.run(300);
    assert_eq!(r.state(), State::AwaitApproval, "interrupted, listening for an answer");
    r.w.lock().unwrap().heard.push_back(Ok(Heard { text: "yes do it".into(), confidence: Some(0.99) }));
    r.level(0.01);
    r.run(100);
    r.level(0.8);
    r.run(800);
    r.level(0.01);
    r.run(1800);
    assert!(r.decisions().is_empty());
    assert!(r.spoken().iter().any(|s| s == SAID_TAP_ONLY));
    assert!(r.a.approve("h1", false));
    assert_eq!(r.decisions(), vec![("h1".to_string(), false)]);
}

#[test]
fn an_unclear_answer_twice_denies_an_ordinary_ask() {
    let mut r = rig_with(Config { spoken_approvals: true, ..Config::default() }, false);
    r.tap_and_talk("do something useful", Some(0.9));
    r.push(approval("c2", "calendar_add"));
    r.run(1800);
    r.talk("banana", Some(0.9));
    r.run(1500);
    assert!(r.spoken().iter().any(|s| s.contains("yes or no")));
    r.talk("banana again", Some(0.9));
    assert_eq!(r.decisions(), vec![("c2".to_string(), false)]);
}

#[test]
fn no_answer_in_time_denies_an_ordinary_ask_but_keeps_a_hard_card_waiting() {
    let mut r = rig_with(Config { spoken_approvals: true, ..Config::default() }, false);
    r.tap_and_talk("do something useful", Some(0.9));
    r.push(approval("c3", "calendar_add"));
    r.run(1800);
    r.level(0.01);
    r.run(APPROVAL_WAIT_MS * 3);
    assert_eq!(r.decisions(), vec![("c3".to_string(), false)], "silence is never a yes");
    let mut r = rig();
    r.tap_and_talk("do something useful", Some(0.9));
    r.push(approval("c4", "store_install"));
    r.run(60_000);
    assert!(r.decisions().is_empty());
    assert_eq!(r.state(), State::AwaitApproval, "the card waits for the person");
    assert!(!r.a.status().mic_open, "after two unanswered questions the microphone closes and only a tap answers");
}

#[test]
fn speaking_over_the_answer_stops_it_but_its_own_echo_does_not() {
    let mut r = rig();
    r.tap_and_talk("tell me a story", Some(0.9));
    r.push(AgentEvent::Final("One. Two. Three. Four. Five.".into()));
    r.run(100);
    assert_eq!(r.state(), State::Speaking);
    // the assistant is loud and the microphone hears the same loudness: echo
    r.w.lock().unwrap().speaker_level = 0.3;
    r.level(0.3);
    r.run(600);
    assert_eq!(r.state(), State::Speaking, "echo of its own voice is not a barge-in");
    // a person talks over it, clearly louder than the echo
    r.level(0.95);
    r.run(300);
    assert_eq!(r.state(), State::Listening, "barge-in");
    assert!(r.w.lock().unwrap().stops > 0);
    assert!(r.a.status().mic_open);
    // a click shorter than the barge-in time does not count
    let mut r = rig();
    r.tap_and_talk("tell me a story", Some(0.9));
    r.push(AgentEvent::Final("One. Two. Three. Four. Five.".into()));
    r.run(100);
    r.level(0.95);
    r.run(100);
    r.level(0.01);
    r.run(200);
    assert_eq!(r.state(), State::Speaking);
}

#[test]
fn barge_in_off_keeps_the_microphone_closed_while_speaking() {
    let mut r = rig_with(Config { barge_in: false, ..Config::default() }, false);
    r.tap_and_talk("tell me a story", Some(0.9));
    r.push(AgentEvent::Final("One. Two.".into()));
    r.run(100);
    assert_eq!(r.state(), State::Speaking);
    assert!(!r.a.status().mic_open);
}

#[test]
fn a_tap_while_speaking_interrupts_and_listens() {
    let mut r = rig();
    r.tap_and_talk("tell me a story", Some(0.9));
    r.push(AgentEvent::Final("One. Two. Three.".into()));
    r.run(100);
    r.a.tap(r.t);
    assert_eq!(r.state(), State::Listening);
}

#[test]
fn muted_never_opens_the_microphone() {
    let mut r = rig_with(Config::default(), true);
    r.a.tap(r.t);
    r.run(2000);
    assert_eq!(r.w.lock().unwrap().opens, 0);
    assert_eq!(r.state(), State::Muted);
    assert!(r.a.status().note.contains("Muted"));
    r.a.set_muted(false);
    r.a.tap(r.t);
    assert_eq!(r.state(), State::Listening);
    // muting while listening closes the microphone at once
    r.a.set_muted(true);
    assert!(!r.a.status().mic_open);
    assert_eq!(r.state(), State::Muted);
}

#[test]
fn a_failed_run_is_said_briefly_and_shown() {
    let mut r = rig();
    r.tap_and_talk("do the thing now", Some(0.9));
    r.push(AgentEvent::Failed("the model did not answer".into()));
    r.run(1500);
    assert!(r.a.status().note.contains("did not answer"));
    assert!(r.spoken().iter().any(|s| s.contains("did not work")));
    assert_eq!(r.state(), State::Idle);
}

#[test]
fn a_provider_error_is_a_failure_with_its_words_and_a_tap_clears_it() {
    let mut r = rig();
    r.tap_and_talk("do the thing now", Some(0.9));
    r.push(AgentEvent::Failed("Google answered with an unexpected status (402). Google said: Your prepayment credits are depleted.".into()));
    r.run(1500);
    let st = r.a.status();
    assert!(st.failed && st.note.contains("402") && st.note.contains("depleted"), "{st:?}");
    assert_eq!(st.state, State::Idle);
    r.a.tap(r.t);
    assert!(!r.a.status().failed && r.a.status().note.is_empty());
}

#[test]
fn a_speech_engine_error_is_a_failure_but_no_words_is_only_information() {
    let mut r = rig();
    r.w.lock().unwrap().heard.push_back(Err("The speech engine answered with status 401: bad key".into()));
    r.a.tap(r.t);
    r.level(0.01);
    r.run(300);
    r.level(0.8);
    r.run(900);
    r.level(0.01);
    r.run(2500);
    let st = r.a.status();
    assert!(st.failed && st.note.contains("401"), "{st:?}");
    let mut q = rig();
    q.a.tap(q.t);
    q.level(0.01);
    q.run(300);
    q.level(0.8);
    q.run(900);
    q.level(0.01);
    q.run(2500);
    let st = q.a.status();
    assert!(!st.failed && !st.note.is_empty(), "{st:?}");
}

#[test]
fn a_run_that_never_answers_is_stopped() {
    let mut r = rig();
    r.tap_and_talk("do the thing now", Some(0.9));
    r.run(THINK_MAX_MS + 1000);
    assert!(r.w.lock().unwrap().cancels > 0);
}

#[test]
fn nothing_is_written_to_disk() {
    // the machine and the real ports touch no file; the samples go microphone -> speech engine -> dropped
    for (name, src) in [("voiceassist.rs", include_str!("voiceassist.rs")), ("voiceassist_ports.rs", include_str!("voiceassist_ports.rs"))] {
        for bad in ["std::fs", "File::create", "File::open", "OpenOptions", "write_all", "encode_wav", "create_dir", "tempfile", "temp_dir"] {
            assert!(!src.contains(bad), "{name} must not touch files ({bad})");
        }
    }
    // and the samples of a whole conversation are only ever handed to the speech engine
    let mut r = rig();
    r.tap_and_talk("what time is it", Some(0.9));
    assert_eq!(r.w.lock().unwrap().pcm_lens.len(), 1);
    assert!(!r.a.status().mic_open);
}

#[test]
fn spoken_form_is_short_plain_and_points_to_the_screen() {
    let l = spoken_form("# Title\n\nSome *bold* text with a [link](https://a.b/c). See https://x.y now.\n```\ncode\n```\n");
    let j = l.join(" ");
    assert!(!j.contains('*') && !j.contains('#') && !j.contains("http") && !j.contains("code"), "{j}");
    assert!(j.contains(SAID_SCREEN), "a code block is left on the screen");
    let long = "This is a sentence about nothing in particular. ".repeat(40);
    let l = spoken_form(&long);
    assert!(l.last().unwrap() == SAID_SCREEN);
    assert!(l.iter().map(|s| s.len()).sum::<usize>() < SPOKEN_CHARS + 120);
    assert_eq!(spoken_form("   "), vec!["Done."]);
}

#[test]
fn words_are_matched_whole_not_inside_requests() {
    assert_eq!(normalize("Hey, My IYAKKI: That's all!"), "thats all");
    assert_eq!(control(&normalize("Stop.")), Some(Control::Stop));
    assert_eq!(control(&normalize("stop the music")), None, "a request, not a control");
    assert_eq!(control(&normalize("mute")), Some(Control::Mute));
    assert!(is_yes(&normalize("Yes, do it!")) && is_no(&normalize("No, don't.")));
    assert!(!is_yes("yes but delete everything"));
}

#[test]
fn the_voice_session_prompt_asks_for_spoken_style() {
    for w in ["short", "no markdown", "screen", "clarifying", "speech recognition"] {
        assert!(SESSION_PROMPT.contains(w), "{w}");
    }
    assert!(!THREAD_TITLE.is_empty());
}

#[test]
fn the_worker_follows_taps_and_the_mute_setting() {
    use crate::voiceassist_ports::{spawn, Cmd, Live};
    use std::sync::atomic::{AtomicBool, Ordering};
    let w: W = Arc::new(Mutex::new(World::default()));
    let ports = Ports { audio: Box::new(FakeAudio(w.clone())), stt: Box::new(FakeStt(w.clone())), speaker: Box::new(FakeSpeaker(w.clone())), agent: Box::new(FakeAgent(w.clone())), log: Box::new(FakeLog(w.clone())) };
    let muted = Arc::new(AtomicBool::new(false));
    let m2 = muted.clone();
    let worker = spawn(ports, Config::default(), Box::new(move || Live { muted: m2.load(Ordering::SeqCst), follow_ms: 8000, pause_ms: 1500, spoken_approvals: false, confirm_voice: ConfirmVoice::Low, idle_s: 60 }), 5);
    let wait = |f: &dyn Fn(&Status) -> bool| {
        let __wall = std::time::Instant::now();
        while __wall.elapsed() < std::time::Duration::from_secs(30) {
            if f(&worker.status()) {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        false
    };
    worker.send(Cmd::Tap);
    assert!(wait(&|s| s.state == State::Listening && s.mic_open), "a tap opens the microphone");
    // the chat tool or Settings mutes: the worker closes the microphone by itself
    muted.store(true, Ordering::SeqCst);
    assert!(wait(&|s| s.muted && !s.mic_open && s.state == State::Muted), "muting closes the microphone");
    assert!(!w.lock().unwrap().mic_open);
    drop(worker);
    assert!(!w.lock().unwrap().mic_open, "dropping the worker closes the microphone");
}

#[test]
fn the_top_bar_glyph_follows_the_real_microphone_and_the_mute_and_the_strongest_worker_wins() {
    use crate::voiceassist::{glyph_of, mic_glyph, new_worker_id, set_worker_glyph, MicGlyph};
    let st = |mic_open: bool, muted: bool| Status { state: State::Idle, muted, mic_open, level: 0.0, heard: String::new(), said: String::new(), note: String::new(), failed: false, approval: None, confirm: None, session: false, idle_left_ms: None, listen_left_ms: None, idle_stopped_s: None };
    assert_eq!(glyph_of(&st(false, false)), MicGlyph::Off);
    assert_eq!(glyph_of(&st(true, false)), MicGlyph::Listening);
    assert_eq!(glyph_of(&st(false, true)), MicGlyph::Muted);
    assert_eq!(glyph_of(&st(true, true)), MicGlyph::Listening, "an open microphone is always shown");
    assert!(MicGlyph::Listening > MicGlyph::Muted && MicGlyph::Muted > MicGlyph::Off);
    let id = new_worker_id();
    set_worker_glyph(id, MicGlyph::Listening);
    assert_eq!(mic_glyph(), MicGlyph::Listening);
    set_worker_glyph(id, MicGlyph::Off);
}

#[test]
fn a_spoken_turn_is_marked_once_and_an_assistant_turn_is_not() {
    use crate::voiceassist::{is_spoken_turn, spoken_turn, SPOKEN_MARK};
    assert_eq!(spoken_turn("  what is the weather  "), "(spoken) what is the weather");
    assert_eq!(spoken_turn(&spoken_turn("hello")), "(spoken) hello", "never marked twice");
    assert!(is_spoken_turn(&spoken_turn("hello")) && !is_spoken_turn("typed later in the same thread"));
    assert!(SPOKEN_MARK.starts_with('(') && SPOKEN_MARK.ends_with(' '));
}

#[test]
fn finished_work_is_asked_of_the_agent_and_answered_aloud_only_when_the_assistant_is_free_and_not_muted() {
    let mut r = rig();
    assert!(r.a.wake_turn(r.t, "The backup you waited for has finished."));
    assert_eq!(r.a.status().state, State::Thinking);
    assert!(!r.a.status().mic_open, "no microphone opens for it");
    {
        let w = r.w.lock().unwrap();
        assert_eq!(w.asked, ["The backup you waited for has finished."]);
        assert!(w.log.is_empty(), "the system text is not a turn the person spoke");
    }
    // busy: a second wake is refused and nothing more is asked
    assert!(!r.a.wake_turn(r.t, "another"));
    r.w.lock().unwrap().events.push_back(AgentEvent::Final("Your backup finished without errors.".into()));
    r.run(2_000);
    assert!(r.w.lock().unwrap().spoken.iter().any(|s| s.contains("backup finished")), "{:?}", r.w.lock().unwrap().spoken);
    // muted: never
    let mut m = rig_with(Config::default(), true);
    assert!(!m.a.wake_turn(m.t, "x") && m.w.lock().unwrap().asked.is_empty());
    // empty text: nothing
    let mut e = rig();
    assert!(!e.a.wake_turn(e.t, "  "));
}

// ------------------------------------------------------------------------------------------------ continuous session and idle stop

fn session_rig(idle_ms: u64) -> Rig {
    rig_with(Config { continuous: true, idle_ms, ..Config::default() }, false)
}

#[test]
fn a_session_stops_itself_at_exactly_the_idle_limit_and_says_so() {
    let mut r = session_rig(60_000);
    r.a.tap(r.t);
    r.level(0.01);
    r.run(59_900);
    let st = r.a.status();
    assert!(st.session && st.mic_open, "still listening one tick before the limit: {st:?}");
    r.run(100);
    let st = r.a.status();
    assert!(!st.session && !st.mic_open, "stopped at the limit: {st:?}");
    assert_eq!(st.state, State::Idle);
    assert_eq!(st.note, "Stopped listening after 1 minute idle.");
    assert!(!st.failed);
    assert_eq!(st.idle_stopped_s, Some(60));
    assert_eq!(r.a.status().idle_left_ms, None);
    // the red sign follows the open microphone: it is off now
    assert_eq!(glyph_of(&st), MicGlyph::Off);
}

#[test]
fn hearing_speech_resets_the_idle_timer() {
    let mut r = session_rig(60_000);
    r.a.tap(r.t);
    r.level(0.01);
    r.run(40_000);
    r.level(0.8);
    r.run(600);
    r.level(0.01);
    r.run(55_000);
    assert!(r.a.status().session, "55 s after the last speech: still on");
    r.run(6_000);
    assert!(!r.a.status().session, "stopped 60 s after the last speech");
}

#[test]
fn the_override_is_honoured_30_seconds_and_never() {
    let mut r = session_rig(30_000);
    r.a.tap(r.t);
    r.level(0.01);
    r.run(30_100);
    let st = r.a.status();
    assert!(!st.session && st.note == "Stopped listening after 30 seconds idle." && st.idle_stopped_s == Some(30), "{st:?}");
    let mut n = session_rig(0);
    n.a.tap(n.t);
    n.level(0.01);
    n.run(600_000);
    let st = n.a.status();
    assert!(st.session && st.mic_open && st.idle_left_ms.is_none() && st.idle_stopped_s.is_none(), "never means never: {st:?}");
}

#[test]
fn it_listens_again_after_the_answer_without_a_tap_and_a_second_question_works() {
    let mut r = session_rig(60_000);
    r.tap_and_talk("what time is it", Some(0.9));
    r.push(AgentEvent::Final("Ten past nine.".into()));
    r.run(2500);
    r.level(0.01);
    r.run(DEFAULT_FOLLOW_MS + 500);
    let st = r.a.status();
    assert!(st.session && st.mic_open && st.state != State::Idle, "after the follow-up window it keeps listening: {st:?}");
    r.talk("and the date", Some(0.9));
    assert_eq!(r.asked(), vec!["what time is it", "and the date"]);
}

#[test]
fn thinking_and_speaking_are_not_idle() {
    let mut r = session_rig(30_000);
    r.tap_and_talk("do something long", Some(0.9));
    r.run(29_000);
    assert_eq!(r.state(), State::Thinking);
    r.push(AgentEvent::Final("Done.".into()));
    r.run(500);
    r.level(0.01);
    r.run(20_000);
    assert!(r.a.status().session, "the timer started again after the answer, not at the tap");
}

#[test]
fn the_ten_second_warning_shows_the_time_left() {
    let mut r = session_rig(60_000);
    r.a.tap(r.t);
    r.level(0.01);
    r.run(40_000);
    assert!(r.a.status().idle_left_ms.unwrap() > IDLE_WARN_MS);
    r.run(12_000);
    let left = r.a.status().idle_left_ms.unwrap();
    assert!(left <= IDLE_WARN_MS && left >= 7_000, "{left}");
}

#[test]
fn muted_time_counts_as_idle_and_the_session_still_stops_at_the_limit() {
    let mut r = session_rig(60_000);
    r.a.tap(r.t);
    r.level(0.01);
    r.run(20_000);
    r.a.set_muted(true);
    assert!(r.a.status().session, "mute keeps the session");
    assert_eq!(r.state(), State::Muted);
    r.run(39_900);
    assert!(r.a.status().session);
    r.run(200);
    let st = r.a.status();
    assert!(!st.session && st.idle_stopped_s == Some(60) && st.note.contains("Stopped listening after 1 minute idle"), "{st:?}");
    assert!(!st.mic_open);
}

#[test]
fn stop_ends_the_session_and_it_does_not_listen_again() {
    let mut r = session_rig(60_000);
    r.a.tap(r.t);
    r.run(500);
    r.a.stop();
    r.run(5_000);
    let st = r.a.status();
    assert!(!st.session && !st.mic_open && st.state == State::Idle, "{st:?}");
}

#[test]
fn without_the_continuous_flag_nothing_changes() {
    let mut r = rig();
    r.a.tap(r.t);
    assert!(!r.a.status().session);
}

// ------------------------------------------------------------------------------------------------ the same tools as the chat

struct OneTool(&'static str, bool);
impl crate::agent::Tools for OneTool {
    fn defs(&self) -> Vec<crate::agent::ToolDef> {
        vec![crate::agent::ToolDef { spec: crate::chat::ToolSpec { name: self.0.into(), description: "x".into(), schema: serde_json::json!({"type": "object"}) }, risk: if self.1 { crate::agent::Risk::Ask } else { crate::agent::Risk::Safe }, untrusted: false }]
    }
    fn call(&self, name: &str, _a: &serde_json::Value) -> Result<String, String> {
        Ok(format!("ran {name}"))
    }
    fn describe(&self, name: &str, _a: &serde_json::Value) -> String {
        name.to_string()
    }
}

struct Plus(Arc<dyn crate::agent::Tools>, &'static str, bool);
impl crate::agent::Tools for Plus {
    fn defs(&self) -> Vec<crate::agent::ToolDef> {
        let mut d = self.0.defs();
        d.extend(OneTool(self.1, self.2).defs());
        d
    }
    fn call(&self, name: &str, a: &serde_json::Value) -> Result<String, String> {
        if name == self.1 { Ok(format!("ran {name}")) } else { self.0.call(name, a) }
    }
    fn describe(&self, name: &str, a: &serde_json::Value) -> String {
        self.0.describe(name, a)
    }
}

#[test]
fn the_voice_run_offers_the_chat_chain_on_top_of_the_account_tools_and_keeps_asks_asking() {
    let base: Arc<dyn crate::agent::Tools> = Arc::new(OneTool("radio_start", false));
    // the chat's wrappers (here: an app tool that is free and one that asks)
    let wrap: crate::voiceassist_ports::ToolWrap = Arc::new(|t| Arc::new(Plus(Arc::new(Plus(t, "news__top", false)), "news__send", true)));
    let tools = crate::voiceassist_ports::voice_run_tools(base.clone(), Some(&wrap));
    let defs = tools.defs();
    let names: Vec<&str> = defs.iter().map(|d| d.spec.name.as_str()).collect();
    assert!(names.contains(&"radio_start") && names.contains(&"news__top") && names.contains(&"news__send"), "{names:?}");
    let risk = |n: &str| defs.iter().find(|d| d.spec.name == n).unwrap().risk;
    assert_eq!(risk("news__top"), crate::agent::Risk::Safe, "a free tool runs");
    assert_eq!(risk("news__send"), crate::agent::Risk::Ask, "an asking tool still asks");
    assert_eq!(tools.call("news__top", &serde_json::json!({})).unwrap(), "ran news__top");
    // without the wrapper (a program with no core chain) the account tools are all there is
    let plain = crate::voiceassist_ports::voice_run_tools(base, None);
    assert_eq!(plain.defs().len(), 1);
}

/// KI-48321: a typed message is asked of the agent like a heard one, answered aloud, and never opens the microphone (not for the answer, not for a follow-up).
#[test]
fn a_typed_turn_asks_the_agent_answers_aloud_and_never_opens_the_microphone() {
    let mut r = rig();
    assert!(r.a.typed_turn(r.t, "  Hello, open the browser and play YouTube Tamil  "));
    assert_eq!(r.asked(), vec!["Hello, open the browser and play YouTube Tamil"], "typed words are exact: no read-back question for a short or unsure text");
    assert_eq!(r.state(), State::Thinking);
    assert!(!r.a.status().mic_open);
    assert!(r.w.lock().unwrap().log.iter().any(|(w, t)| matches!(w, Who::Person) && t.contains("play YouTube Tamil")), "the turn is logged like a spoken one");
    r.push(AgentEvent::Final("Opening YouTube for you.".into()));
    r.run(100);
    assert_eq!(r.state(), State::Speaking, "the answer is spoken");
    r.run(3000);
    assert_eq!(r.state(), State::Idle, "no follow-up window: only a tap opens the microphone");
    assert!(!r.a.status().mic_open);
    assert!(r.spoken().join(" ").contains("Opening YouTube"), "{:?}", r.spoken());
    // a card the tool raised is a card to tap: it does not listen for a spoken answer
    assert!(r.a.typed_turn(r.t, "open the settings"));
    r.push(approval("c1", "app_open"));
    r.run(100);
    r.run(3000);
    assert!(!r.a.status().mic_open, "an approval of a typed turn waits for the tap");
    assert_eq!(r.state(), State::AwaitApproval);
    assert!(r.a.approve("c1", true));
    // not now: it is thinking, muted, or the text is empty
    assert!(!r.a.typed_turn(r.t, "again"), "busy");
    let mut m = rig_with(Config::default(), true);
    assert!(!m.a.typed_turn(m.t, "x") && m.w.lock().unwrap().asked.is_empty());
    let mut e = rig();
    assert!(!e.a.typed_turn(e.t, "  "));
    // a control word is the control, not a question for the model
    let mut c = rig();
    assert!(c.a.typed_turn(c.t, "stop"));
    assert!(c.asked().is_empty());
}

// Lenovo 2026-12-19: the model answered with nothing, the page showed "Idle" and nothing was said. An empty answer is said in words.
#[test]
fn an_empty_answer_is_said_in_words_and_not_in_silence() {
    let mut r = rig();
    r.tap_and_talk("open the browser", Some(0.9));
    r.push(AgentEvent::Final("   ".into()));
    r.run(100);
    assert_eq!(r.state(), State::Speaking);
    let spoken = r.spoken().join(" ");
    assert!(spoken.contains("did not answer"), "{spoken}");
    let log = r.w.lock().unwrap().log.clone();
    assert!(log.iter().any(|(w, t)| *w == Who::Assistant && t.contains("did not answer")), "{log:?}");
}

// ---------------------------------------------------------------------------------------- confirm by voice (Lenovo 2026-12-20)

fn audits(r: &Rig) -> Vec<(String, String, String)> {
    r.w.lock().unwrap().audits.clone()
}

#[test]
fn the_default_is_low_risk_only_and_open_the_browser_is_confirmed_by_a_spoken_yes_with_a_countdown() {
    assert_eq!(Config::default().confirm_voice, ConfirmVoice::Low);
    let mut r = rig();
    r.tap_and_talk("open the browser", Some(0.9));
    r.push(approval("c1", "app_open"));
    r.run(200);
    let a = r.a.status().approval.unwrap();
    assert!(!a.hard && a.voice_ok, "app_open is low risk");
    r.run(1500);
    assert!(r.spoken().iter().any(|s| s.contains("Say yes") && !s.contains("Tap Allow")), "{:?}", r.spoken());
    assert_eq!(r.state(), State::AwaitApproval);
    assert!(r.a.status().mic_open);
    let left = r.a.status().listen_left_ms.expect("a countdown shows while the answer is awaited");
    assert!(left <= CONFIRM_LISTEN_MS && left > 0, "{left}");
    assert_eq!(iyakki_shared::voiceassist::listen_line(CONFIRM_LISTEN_MS), "Listening for yes or no (8 s)");
    assert_eq!(iyakki_shared::voiceassist::listen_line(left), format!("Listening for yes or no ({} s)", left.div_ceil(1000)));
    r.talk("yes", Some(0.9));
    assert_eq!(r.decisions(), vec![("c1".to_string(), true)]);
    let au = audits(&r);
    assert_eq!(au.len(), 1);
    assert!(au[0].0.contains("do a thing") && au[0].1 == "yes" && au[0].2.contains("approved"), "{au:?}");
}

#[test]
fn only_the_exact_words_count_and_local_ones_too() {
    for (word, want) in [("yeah", Some(true)), ("yep", Some(true)), ("ok go", Some(true)), ("do it", Some(true)), ("OK.", Some(true)), ("haan", Some(true)), ("aam", Some(true)), ("no", Some(false)), ("stop", Some(false)), ("cancel", Some(false)), ("nahi", Some(false)), ("illai", Some(false)), ("sure why not maybe", None), ("approve", None), ("yes and also delete everything", None)] {
        assert_eq!(confirm_word(&normalize(word)), want, "{word}");
    }
}

#[test]
fn off_means_a_spoken_yes_never_approves_and_all_ordinary_covers_more_than_low_risk() {
    let mut r = rig_with(Config { confirm_voice: ConfirmVoice::Off, ..Config::default() }, false);
    r.tap_and_talk("open the browser", Some(0.9));
    r.push(approval("c1", "app_open"));
    r.run(1800);
    assert!(!r.a.status().approval.unwrap().voice_ok);
    r.talk("yes", Some(0.9));
    assert!(r.decisions().is_empty());
    assert!(r.spoken().iter().any(|s| s.contains("needs a tap on the screen")), "{:?}", r.spoken());
    // Low: an ordinary but not low-risk tool still needs the tap
    let mut r = rig();
    r.tap_and_talk("add a thing", Some(0.9));
    r.push(approval("c2", "calendar_add"));
    r.run(1800);
    assert!(!r.a.status().approval.unwrap().voice_ok);
    r.talk("yes", Some(0.9));
    assert!(r.decisions().is_empty());
    // All ordinary: it counts
    let mut r = rig_with(Config { confirm_voice: ConfirmVoice::All, ..Config::default() }, false);
    r.tap_and_talk("add a thing", Some(0.9));
    r.push(approval("c3", "calendar_add"));
    r.run(1800);
    r.talk("yes", Some(0.9));
    assert_eq!(r.decisions(), vec![("c3".to_string(), true)]);
}

#[test]
fn a_vault_or_other_hard_tool_is_never_confirmed_by_voice_even_with_all_ordinary_actions() {
    for tool in ["vault_request", "vault_secret_get", "http_request_pay", "updates_bundle_open", "updates_check_now", "ssh_login", "domain_route_add", "firewall_open", "vpn_delete", "store_install", "camera_photo", "file_delete", "voice_confirm_set", "trust_pin_set", "permission_grant", "devmode_set", "password_change"] {
        let mut r = rig_with(Config { confirm_voice: ConfirmVoice::All, ..Config::default() }, false);
        r.tap_and_talk("do it", Some(0.9));
        r.push(approval("h1", tool));
        r.run(1800);
        let a = r.a.status().approval.unwrap();
        assert!(!a.voice_ok, "{tool} must not be voice-confirmable");
        r.talk("yes", Some(0.99));
        r.talk("do it", Some(0.99));
        assert!(r.decisions().is_empty(), "{tool}: {:?}", r.decisions());
        assert!(r.spoken().iter().any(|s| s.contains("needs a tap on the screen")), "{tool}: {:?}", r.spoken());
        assert!(r.a.approve("h1", true), "the card still works by tap");
    }
}

#[test]
fn the_assistants_own_speech_never_counts_as_the_answer() {
    let mut r = rig();
    r.tap_and_talk("open the browser", Some(0.9));
    r.push(approval("c1", "app_open"));
    r.run(200);
    assert_eq!(r.state(), State::Speaking);
    // a "yes" is waiting in the recogniser; the computer is playing sound and the microphone hears something loud
    r.w.lock().unwrap().heard.push_back(Ok(Heard { text: "yes".into(), confidence: Some(0.99) }));
    r.w.lock().unwrap().speaker_left = 100_000;
    r.w.lock().unwrap().speaker_level = 0.0;
    r.level(0.9);
    r.run(3000);
    assert_eq!(r.state(), State::Speaking, "no listen window opens while sound is playing out");
    assert!(r.decisions().is_empty());
    assert!(r.a.status().listen_left_ms.is_none());
}

#[test]
fn a_typed_or_woken_turn_has_no_microphone_so_a_spoken_yes_cannot_confirm() {
    let mut r = rig();
    assert!(r.a.typed_turn(r.t, "open the browser"));
    r.push(approval("c1", "app_open"));
    r.run(300);
    assert!(!r.a.status().approval.unwrap().voice_ok, "the person did not open the microphone with Talk in this turn");
}

#[test]
fn no_clear_answer_asks_once_more_then_says_cancelled_and_denies_with_an_audit_line() {
    let mut r = rig();
    r.tap_and_talk("open the browser", Some(0.9));
    r.push(approval("c1", "app_open"));
    r.run(1800);
    r.talk("banana", Some(0.9));
    r.run(1500);
    assert!(r.spoken().iter().any(|s| s.contains("yes or no")), "{:?}", r.spoken());
    r.level(0.01);
    r.run(CONFIRM_LISTEN_MS + 1500);
    assert_eq!(r.decisions(), vec![("c1".to_string(), false)]);
    r.push(AgentEvent::Final("Okay, I did not open it.".into()));
    r.run(300);
    assert!(r.spoken().iter().any(|s| s.to_lowercase().contains("cancelled")), "{:?}", r.spoken());
    let au = audits(&r);
    assert!(au.iter().any(|a| a.2.contains("cancelled")), "{au:?}");
}

#[test]
fn a_spoken_no_denies_and_is_audited_and_the_card_still_works_by_tap() {
    let mut r = rig();
    r.tap_and_talk("open the browser", Some(0.9));
    r.push(approval("c1", "app_open"));
    r.run(1800);
    r.talk("no", Some(0.9));
    assert_eq!(r.decisions(), vec![("c1".to_string(), false)]);
    assert!(audits(&r)[0].2.contains("denied"));
    let mut r = rig();
    r.tap_and_talk("open the browser", Some(0.9));
    r.push(approval("c2", "app_open"));
    r.run(1800);
    assert!(r.a.approve("c2", true));
    assert_eq!(r.decisions(), vec![("c2".to_string(), true)]);
}
