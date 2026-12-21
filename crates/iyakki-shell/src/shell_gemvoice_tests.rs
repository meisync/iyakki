//! The Gemini voice assistant in the shell (EXPERIMENTAL): the start key, a whole manual turn against a FAKE live connection (no
//! network, no Google), the consent refusal, a tool's card answered by a press, Esc, the microphone button and the card's size.
use super::tests::*;
use super::*;
use iyakki_shared::gemini;
use iyakki_shared::geminilive::{ConnectErr, LiveConnector, LiveLink, Recv};
use iyakki_agent::wakelisten as wl;
use iyakki_apps::apps::gemvoice::{set_test_parts, TestParts};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex as M;

/// The test parts and the stop key are process wide: these tests take turns.
pub(crate) static TURN: M<()> = M::new(());

#[derive(Default)]
struct Wire {
    inbox: M<VecDeque<String>>,
    sent: M<Vec<String>>,
    connects: AtomicUsize,
}

/// A fake live connection: answers the setup, and a scripted answer when the person is done talking.
struct Fake {
    w: Arc<Wire>,
    on_end: Vec<Value>,
    on_audio: M<Option<Vec<Value>>>,
}

impl LiveLink for Fake {
    fn send_text(&mut self, t: &str) -> Result<(), String> {
        self.w.sent.lock().unwrap().push(t.to_string());
        let v: Value = serde_json::from_str(t).unwrap_or(Value::Null);
        let mut q = self.w.inbox.lock().unwrap();
        if v.get("setup").is_some() {
            q.push_back(json!({"setupComplete": {}}).to_string());
        }
        if v.pointer("/realtimeInput/audio").is_some() {
            if let Some(list) = self.on_audio.lock().unwrap().take() {
                q.extend(list.into_iter().map(|x| x.to_string()));
            }
        }
        if v.pointer("/realtimeInput/audioStreamEnd").is_some() || v.pointer("/realtimeInput/text").and_then(Value::as_str).is_some_and(|t| t.contains("approved on the screen")) {
            q.extend(self.on_end.iter().map(Value::to_string));
        }
        Ok(())
    }
    fn recv(&mut self, wait: std::time::Duration) -> Result<Recv, String> {
        if let Some(t) = self.w.inbox.lock().unwrap().pop_front() {
            return Ok(Recv::Text(t));
        }
        std::thread::sleep(wait.min(std::time::Duration::from_millis(5)));
        Ok(Recv::Timeout)
    }
    fn close(&mut self) {}
}

struct Conn {
    w: Arc<Wire>,
    on_end: Vec<Value>,
    on_audio: Vec<Value>,
}
impl LiveConnector for Conn {
    fn connect(&self, _url: &str) -> Result<Box<dyn LiveLink>, ConnectErr> {
        self.w.connects.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(Fake { w: self.w.clone(), on_end: self.on_end.clone(), on_audio: M::new(Some(self.on_audio.clone())) }))
    }
}

#[derive(Default)]
struct MicLog {
    opens: u32,
    open: bool,
}
#[derive(Clone, Default)]
struct FakeMic(Arc<M<MicLog>>);
impl wl::Mic for FakeMic {
    fn open(&mut self) -> Result<(), String> {
        let mut l = self.0.lock().unwrap();
        l.opens += 1;
        l.open = true;
        Ok(())
    }
    fn is_open(&self) -> bool {
        self.0.lock().unwrap().open
    }
    fn drain(&mut self) -> Vec<i16> {
        vec![30; 1600]
    }
    fn alive(&mut self) -> bool {
        self.0.lock().unwrap().open
    }
    fn close(&mut self) {
        self.0.lock().unwrap().open = false;
    }
}

struct Say(Arc<M<Vec<String>>>);
impl iyakki_agent::voiceassist::Speaker for Say {
    fn say(&mut self, t: &str) -> Result<(), String> {
        self.0.lock().unwrap().push(t.to_string());
        Ok(())
    }
    fn busy(&mut self) -> bool {
        false
    }
    fn stop(&mut self) {}
    fn level(&self) -> f32 {
        0.0
    }
    fn louder(&mut self) {}
    fn quieter(&mut self) {}
}

/// One tool that asks (a stand-in for radio_play).
struct Radio(M<Vec<String>>);
impl iyakki_shared::agent::Tools for Radio {
    fn defs(&self) -> Vec<iyakki_shared::agent::ToolDef> {
        vec![iyakki_shared::agent::ToolDef { spec: iyakki_shared::chat::ToolSpec { name: "radio_play".into(), description: "Play a station.".into(), schema: json!({"type": "object", "properties": {"query": {"type": "string"}}}) }, risk: iyakki_shared::agent::Risk::Ask, untrusted: false }]
    }
    fn call(&self, name: &str, args: &Value) -> Result<String, String> {
        self.0.lock().unwrap().push(format!("{name} {args}"));
        Ok("Playing jazz.".into())
    }
    fn describe(&self, name: &str, _: &Value) -> String {
        format!("Run {name}?")
    }
}

pub(crate) struct Rig {
    pub(crate) sh: Shell,
    mic: FakeMic,
    said: Arc<M<Vec<String>>>,
    wire: Arc<Wire>,
    tools: Arc<Radio>,
    _turn: std::sync::MutexGuard<'static, ()>,
}

fn rig(tag: &str, yes: bool, on_audio: Vec<Value>, on_end: Vec<Value>) -> Rig {
    let turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    // the session of the test before (stopped by its Drop) may still be closing its microphone
    let __wall = std::time::Instant::now();
    while __wall.elapsed() < std::time::Duration::from_secs(30) {
        if !iyakki_shared::geminilive::mic_open() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    iyakki_shared::geminilive::clear_latency();
    let (mut sh, _) = shell_with_users(tag);
    login(&mut sh, "root", "rootpass12");
    let dir = sh.env.data_dir().to_path_buf();
    gemini::update(&dir, |c| {
        c.voice.enabled = true;
        Ok(())
    })
    .unwrap();
    if yes {
        gemini::grant_live_on(&dir, "root", "2026-11-15").unwrap();
    }
    let (wire, mic, said, tools) = (Arc::new(Wire::default()), FakeMic::default(), Arc::new(M::new(Vec::new())), Arc::new(Radio(M::new(Vec::new()))));
    let (m2, s2) = (mic.clone(), said.clone());
    set_test_parts(Some(TestParts {
        connector: Some(Arc::new(Conn { w: wire.clone(), on_end, on_audio })),
        mic: Some(Arc::new(move || Box::new(m2.clone()))),
        speaker: Some(Arc::new(move || Box::new(Say(s2.clone())))),
        tools: Some(tools.clone()),
        key: Some("AIzaSyFAKE-KEY-0123456789".into()),
        ..Default::default()
    }));
    Rig { sh, mic, said, wire, tools, _turn: turn }
}

impl Drop for Rig {
    fn drop(&mut self) {
        iyakki_shared::geminilive::request_stop();
        set_test_parts(None);
    }
}

fn until(sh: &mut Shell, ok: impl Fn(&Shell) -> bool) -> bool {
    for _ in 0..400 {
        sh.handle(&Event::Tick);
        if ok(sh) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    false
}

fn press_key(sh: &mut Shell) {
    sh.handle(&Event::Fn(crate::fnkeys::FnKey::VoiceAssist, true));
}

fn reply(text: &str) -> Vec<Value> {
    vec![json!({"serverContent": {"inputTranscription": {"text": "hello there"}}}), json!({"serverContent": {"outputTranscription": {"text": text}}}), json!({"serverContent": {"turnComplete": true}})]
}

pub(crate) fn toast(sh: &Shell) -> String {
    sh.toast.as_ref().map(|t| t.0.clone()).unwrap_or_default()
}

#[test]
fn the_start_key_runs_a_whole_manual_turn_and_the_local_voice_reads_the_answer() {
    let mut r = rig("gv-turn", true, vec![], reply("It is ten o'clock."));
    let before = iyakki_agent::clientmedia::indicator();
    assert!(!before.active());
    press_key(&mut r.sh);
    assert!(until(&mut r.sh, |s| s.gv.open() && iyakki_shared::geminilive::mic_open()), "the session opens and the red sign is on");
    assert!(iyakki_agent::clientmedia::indicator().text().is_some_and(|t| t.contains("Gemini voice")), "the one red band names it");
    assert!(until(&mut r.sh, |_| r.wire.sent.lock().unwrap().iter().any(|m| m.contains("\"audio\""))), "the microphone goes in as audio");
    // "I am done talking" (the button) hands the turn over; the answer is read by the local voice and the session ends
    r.sh.handle(&Event::Tab(gv_impl::DONE));
    assert!(until(&mut r.sh, |s| !s.gv.open() && !iyakki_shared::geminilive::mic_open()), "it ends after the answer");
    assert_eq!(r.said.lock().unwrap().join(" "), "It is ten o'clock.");
    assert!(!r.mic.0.lock().unwrap().open, "the microphone was closed");
    assert!(std::fs::read_to_string(r.sh.env.audit.path_buf()).unwrap_or_default().contains("voice.session"), "audited");
    assert!(!iyakki_agent::clientmedia::indicator().active());
}

#[test]
fn without_the_persons_yes_nothing_is_sent_the_line_is_shown_and_the_microphone_never_opens() {
    let mut r = rig("gv-refuse", false, vec![], vec![]);
    press_key(&mut r.sh);
    assert!(until(&mut r.sh, |s| toast(s).contains("no sound was sent to Google")), "{}", toast(&r.sh));
    assert!(toast(&r.sh).contains("EXPERIMENTAL") && toast(&r.sh).contains("local voice answers instead"));
    assert_eq!(r.wire.connects.load(Ordering::SeqCst), 0, "not even a connection");
    assert_eq!(r.mic.0.lock().unwrap().opens, 0, "the microphone never opened");
    assert!(r.wire.sent.lock().unwrap().is_empty());
}

#[test]
fn gemini_is_off_by_default_and_the_key_goes_to_my_iyakki_with_its_consent_card() {
    let mut r = rig("gv-off", true, vec![], vec![]);
    gemini::update(r.sh.env.data_dir(), |c| {
        c.voice.enabled = false;
        Ok(())
    })
    .unwrap();
    r.sh.gv.looked = 0;
    press_key(&mut r.sh);
    assert!(toast(&r.sh).contains("My IYAKKI (default)"), "{}", toast(&r.sh));
    assert!(r.sh.gv.consent && !r.sh.env.voice_settings().my_on, "asked, never turned on silently");
    assert!(!r.sh.gv.open() && r.wire.connects.load(Ordering::SeqCst) == 0);
}

#[test]
fn a_tool_that_asks_shows_a_card_and_only_the_press_on_allow_runs_it() {
    let call = vec![json!({"toolCall": {"functionCalls": [{"id": "k1", "name": "radio_play", "args": {"query": "jazz"}}]}})];
    let mut r = rig("gv-card", true, call, reply("Playing jazz now."));
    press_key(&mut r.sh);
    assert!(until(&mut r.sh, |s| !s.gv.board.pending().is_empty()), "the card is on the board");
    assert!(r.tools.0.lock().unwrap().is_empty(), "nothing ran before the press");
    // the card is drawn with Allow and Deny, inside the window, at several sizes
    for (w, h) in [(360u32, 740u32), (800, 480), (1280, 720), (2560, 1600)] {
        let mut g = Gfx::new(w, h);
        gv_impl::render(&r.sh.gv, &mut g, w, h, crate::ui::scale_for(w, h), false);
        for id in [gv_impl::ALLOW, gv_impl::DENY] {
            let hit = g.hits.iter().find(|x| x.ev == Event::Tab(id)).unwrap_or_else(|| panic!("{w}x{h}: button {id}"));
            assert!(hit.rect.x >= -0.5 && hit.rect.x + hit.rect.w <= w as f32 + 0.5 && hit.rect.y >= -0.5 && hit.rect.y + hit.rect.h <= h as f32 + 0.5, "{w}x{h}: {:?}", hit.rect);
        }
    }
    r.sh.handle(&Event::Tab(gv_impl::ALLOW));
    assert!(until(&mut r.sh, |_| !r.said.lock().unwrap().is_empty()), "the answer follows the result");
    assert!(r.tools.0.lock().unwrap().iter().any(|x| x.starts_with("radio_play")), "it ran after the press");
    assert!(std::fs::read_to_string(r.sh.env.audit.path_buf()).unwrap_or_default().contains("voice.card"));
}

#[test]
fn deny_runs_nothing() {
    let call = vec![json!({"toolCall": {"functionCalls": [{"id": "k2", "name": "radio_play", "args": {}}]}})];
    let mut r = rig("gv-deny", true, call, vec![]);
    press_key(&mut r.sh);
    assert!(until(&mut r.sh, |s| !s.gv.board.pending().is_empty()));
    r.sh.handle(&Event::Tab(gv_impl::DENY));
    assert!(until(&mut r.sh, |s| s.gv.board.pending().is_empty()));
    std::thread::sleep(std::time::Duration::from_millis(150));
    assert!(r.tools.0.lock().unwrap().is_empty());
}

#[test]
fn esc_ends_the_session_and_closes_the_microphone_and_the_key_again_does_too() {
    let mut r = rig("gv-esc", true, vec![], vec![]);
    press_key(&mut r.sh);
    assert!(until(&mut r.sh, |s| s.gv.open() && iyakki_shared::geminilive::mic_open()));
    r.sh.handle(&Event::Key(Key::Esc));
    assert!(until(&mut r.sh, |s| !s.gv.open() && !iyakki_shared::geminilive::mic_open()), "Esc ends it");
    assert!(!r.mic.0.lock().unwrap().open);
    // the key again starts one, and again ends it
    press_key(&mut r.sh);
    assert!(until(&mut r.sh, |s| s.gv.open()));
    // the same key reported twice within a heartbeat acts once (the Fn-key rule): a person's second press is later than that
    for _ in 0..3 {
        r.sh.handle(&Event::Tick);
    }
    press_key(&mut r.sh);
    let ok = until(&mut r.sh, |s| !s.gv.open());
    assert!(ok, "audit: {} state: {:?}", std::fs::read_to_string(r.sh.env.audit.path_buf()).unwrap_or_default(), r.sh.gv.running.as_ref().map(|x| x.state()));
}

#[test]
fn the_microphone_button_is_offered_only_when_the_assistant_is_on_and_starts_a_session() {
    let mut r = rig("gv-mic", true, vec![], vec![]);
    for _ in 0..70 {
        r.sh.handle(&Event::Tick);
    }
    assert!(r.sh.gv.offered);
    let mut g = Gfx::new(1280, 720);
    r.sh.render(&mut g);
    let hit = r.sh.hits().iter().find(|x| x.ev == Event::Tab(gv_impl::MIC)).expect("the Mic button");
    assert!(hit.rect.x + hit.rect.w <= 1280.0 && hit.rect.y + hit.rect.h <= 720.0);
    r.sh.handle(&Event::Tab(gv_impl::MIC));
    assert!(until(&mut r.sh, |s| s.gv.open()));
    // once open, the same corner shows Done talking and Stop
    let mut g = Gfx::new(1280, 720);
    r.sh.render(&mut g);
    assert!(r.sh.hits().iter().any(|x| x.ev == Event::Tab(gv_impl::STOP)) && r.sh.hits().iter().any(|x| x.ev == Event::Tab(gv_impl::DONE)));
    r.sh.handle(&Event::Tab(gv_impl::STOP));
    assert!(until(&mut r.sh, |s| !s.gv.open()));
    // switched off: no button
    gemini::update(r.sh.env.data_dir(), |c| {
        c.voice.enabled = false;
        Ok(())
    })
    .unwrap();
    r.sh.gv.looked = 0;
    for _ in 0..3 {
        r.sh.handle(&Event::Tick);
    }
    let mut g = Gfx::new(1280, 720);
    r.sh.render(&mut g);
    // Gemini switched off: the button stays, for the default agent (My IYAKKI, consent first)
    assert!(r.sh.hits().iter().any(|x| x.ev == Event::Tab(gv_impl::MIC)));
    assert!(!r.sh.gv.offered && r.sh.voice_agent() == gv_impl::VoiceAgent::MyIyakki);
}

#[test]
fn the_microphone_button_sits_in_the_top_bar_on_the_home_screen_and_only_while_the_assistant_is_on() {
    let mut r = rig("gv-bar", true, vec![], vec![]);
    // My IYAKKI is the default agent and voice is allowed: the button has its place from the first frame (KI-35302), not a few beats later
    assert!(r.sh.bar_order().contains(&BarButton::GemVoice), "voice allowed: the button is there at once");
    let before = r.sh.bar_order();
    for _ in 0..70 {
        r.sh.handle(&Event::Tick);
    }
    assert_eq!(r.sh.bar_order(), before, "the bar did not change as the beats settled");
    let mut g = Gfx::new(1280, 720);
    r.sh.render(&mut g);
    let hit = r.sh.hits().iter().find(|x| x.ev == Event::Tab(gv_impl::MIC)).expect("the Mic button");
    assert!(hit.rect.y < 100.0, "in the top bar, not the bottom right corner");
    assert_eq!(r.sh.hits().iter().filter(|x| x.ev == Event::Tab(gv_impl::MIC)).count(), 1);
}

#[test]
fn the_wake_phrase_hands_off_only_when_everything_is_opted_in_and_chimes() {
    let mut r = rig("gv-wake", true, vec![], vec![]);
    assert!(!r.sh.gv_wake_handoff(), "the hand-off is off by default: the Voice tile gets the wake as before");
    gemini::update(r.sh.env.data_dir(), |c| {
        c.voice.wake_handoff = true;
        Ok(())
    })
    .unwrap();
    for _ in 0..70 {
        r.sh.handle(&Event::Tick);
    }
    assert!(r.sh.gv_wake_handoff());
    assert!(until(&mut r.sh, |s| s.gv.open()));
    assert!(std::fs::read_to_string(r.sh.env.audit.path_buf()).unwrap_or_default().contains("opened by the wake phrase"));
}

fn release_key(sh: &mut Shell) {
    sh.handle(&Event::Fn(crate::fnkeys::FnKey::VoiceAssist, false));
}

#[test]
fn a_start_key_held_down_is_press_to_talk_and_its_release_hands_the_turn_over() {
    let mut r = rig("gv-hold", true, vec![], reply("It is ten o'clock."));
    press_key(&mut r.sh);
    assert!(until(&mut r.sh, |s| s.gv.open() && iyakki_shared::geminilive::mic_open()), "the press starts the session");
    assert!(until(&mut r.sh, |_| r.wire.sent.lock().unwrap().iter().any(|m| m.contains("\"audio\""))), "the microphone goes in as audio");
    // kept down long enough, then let go: the same as pressing Done talking
    for _ in 0..gv_impl::HOLD_TICKS + 1 {
        r.sh.handle(&Event::Tick);
    }
    release_key(&mut r.sh);
    assert!(until(&mut r.sh, |s| !s.gv.open() && !iyakki_shared::geminilive::mic_open()), "it ends after the answer");
    assert_eq!(r.said.lock().unwrap().join(" "), "It is ten o'clock.");
}

#[test]
fn a_tap_on_the_start_key_leaves_the_session_open_and_a_release_with_no_session_does_nothing() {
    let mut r = rig("gv-tap", true, vec![], reply("Never said."));
    release_key(&mut r.sh);
    assert!(!r.sh.gv.open(), "a release alone starts nothing");
    press_key(&mut r.sh);
    release_key(&mut r.sh);
    assert!(until(&mut r.sh, |s| s.gv.open() && iyakki_shared::geminilive::mic_open()), "a tap starts a session that stays open");
    for _ in 0..gv_impl::HOLD_TICKS + 1 {
        r.sh.handle(&Event::Tick);
    }
    assert!(r.sh.gv.open(), "nothing ended it");
    // a second press ends it (and its release does not hand over a turn that is already gone)
    press_key(&mut r.sh);
    release_key(&mut r.sh);
    assert!(until(&mut r.sh, |s| !s.gv.open()), "the second press ends the session");
}

// ---- the split UI program (KI-25400, KI-25401) ----------------------------------------------------------------------------------------------
// In the UI program the agent facade answers its quiet defaults for the Gemini facet (nothing serves it), so the shell must read the assistant's
// settings from the data folder, like the Settings page does, and never from `agent.b0().gemini()`.

fn as_the_ui_program(sh: &mut Shell) {
    sh.agent = Arc::new(iyakki_agent_api::FakeAgentApi::default());
}

fn raw_key(st: &mut iyakki_apps::input::InputState, code: u16, value: i32) -> Vec<Event> {
    st.feed(iyakki_apps::input::Raw { typ: iyakki_apps::input::EV_KEY, code, value }, None)
}

#[test]
fn in_the_ui_program_the_microphone_button_is_in_the_top_bar_when_the_page_says_the_assistant_is_on() {
    let mut r = rig("gv-ui-bar", true, vec![], vec![]);
    as_the_ui_program(&mut r.sh);
    for _ in 0..70 {
        r.sh.handle(&Event::Tick);
    }
    assert!(r.sh.gv.offered, "the page reads 'On' from the data folder; the shell must too");
    assert!(r.sh.bar_order().contains(&BarButton::GemVoice), "the microphone button is in the top bar");
}

#[test]
fn in_the_ui_program_the_start_chord_is_the_shells_and_never_reaches_the_focused_widget() {
    let mut r = rig("gv-ui-chord", true, vec![], vec![]);
    as_the_ui_program(&mut r.sh);
    for _ in 0..70 {
        r.sh.handle(&Event::Tick);
    }
    let mut st = iyakki_apps::input::InputState::new(100, 50);
    raw_key(&mut st, 125, 1);
    let evs = raw_key(&mut st, 47, 1);
    assert!(evs.contains(&Event::Fn(crate::fnkeys::FnKey::VoiceAssist, true)), "Super+V is the start key: {evs:?}");
    assert!(!evs.iter().any(|e| matches!(e, Event::Key(_))), "no key is delivered to the focused widget: {evs:?}");
    for e in &evs {
        r.sh.handle(e);
    }
    assert!(until(&mut r.sh, |s| s.gv.open()), "the chord starts a session through the core");
    raw_key(&mut st, 47, 0);
    raw_key(&mut st, 125, 0);
}

#[test]
fn the_start_chord_is_swallowed_with_one_line_even_while_the_assistant_is_off() {
    let mut r = rig("gv-ui-off", true, vec![], vec![]);
    as_the_ui_program(&mut r.sh);
    gemini::update(r.sh.env.data_dir(), |c| {
        c.voice.enabled = false;
        Ok(())
    })
    .unwrap();
    r.sh.gv.looked = 0;
    r.sh.handle(&Event::Tick);
    let mut st = iyakki_apps::input::InputState::new(100, 50);
    raw_key(&mut st, 125, 1);
    let evs = raw_key(&mut st, 47, 1);
    assert!(evs.contains(&Event::Fn(crate::fnkeys::FnKey::VoiceAssist, true)), "still the shell's: {evs:?}");
    assert!(!evs.iter().any(|e| matches!(e, Event::Key(_))), "{evs:?}");
    for e in &evs {
        r.sh.handle(e);
    }
    assert!(toast(&r.sh).contains("My IYAKKI (default)"), "{}", toast(&r.sh));
    assert!(!r.sh.gv.open());
    raw_key(&mut st, 47, 0);
    raw_key(&mut st, 125, 0);
    iyakki_apps::input::set_voice_chord(None);
}

// ---- the split UI program: the core serves no Gemini session (KI-30000) ----------------------------------------------------------------------
// `RemoteGeminiLive` has no served call (the session's microphone, speaker and tools are objects that cannot cross the socket), so `spawn` answers the
// trait's default `Fallback("unavailable: this core does not serve this call")` and the Home microphone button showed that sentence in red.

fn unserved_session() -> iyakki_shared::geminilive_host::Running {
    use iyakki_shared::geminilive_host::RunState;
    iyakki_shared::geminilive_host::Running::new(
        Arc::new(M::new(RunState::Fallback(iyakki_agent_api::facets_b6::UNAVAILABLE_B6.into()))),
        Arc::new(std::sync::atomic::AtomicBool::new(false)),
        None,
        Arc::new(|| {}),
    )
}

#[test]
fn an_unserved_gemini_session_says_what_it_means_and_never_the_raw_core_sentence() {
    let mut r = rig("gv-unserved-words", true, vec![], vec![]);
    r.sh.gv.running = Some(unserved_session());
    r.sh.handle(&Event::Tick);
    let t = toast(&r.sh);
    assert!(!t.contains("does not serve this call"), "{t}");
    assert!(t.contains("Gemini live voice (experimental)") && t.contains("My IYAKKI"), "{t}");
}

#[test]
fn one_tap_goes_straight_to_my_iyakki_when_gemini_live_is_not_served_and_says_why() {
    // KI-31800: the first tap used to show a toast and a second tap was needed; now the first tap lands on the My IYAKKI page
    let mut r = rig("gv-one-tap", true, vec![], vec![]);
    r.sh.env.settings().lock().unwrap().update(|s| s.voice.my_on = true).unwrap();
    r.sh.gv.my_on = true;
    r.sh.gv.looked = r.sh.tick.max(1);
    r.sh.gv.running = Some(unserved_session());
    r.sh.handle(&Event::Tick);
    assert!(matches!(r.sh.screen, Screen::App(_, PApp::Voice)), "the first tap already opened the Voice app");
    let t = toast(&r.sh);
    assert!(t.contains("not served by this program") && t.contains("My IYAKKI (default)"), "{t}");
    assert!(!t.contains("tap the microphone button again") && !t.contains("Tap the microphone button again"), "{t}");
}

#[test]
fn with_my_iyakki_off_the_unserved_answer_opens_the_page_with_the_consent_card_and_never_a_dead_end_toast() {
    let mut r = rig("gv-one-tap-off", true, vec![], vec![]);
    r.sh.gv.running = Some(unserved_session());
    r.sh.handle(&Event::Tick);
    assert!(matches!(r.sh.screen, Screen::App(_, PApp::Voice)), "the page opens");
    assert!(r.sh.gv.consent, "the consent card is up");
    assert!(!r.sh.env.voice_settings().my_on, "never turned on silently");
    let t = toast(&r.sh);
    assert!(t.contains("My IYAKKI (default)") && !t.contains("not available in this program yet"), "{t}");
}

/// Gemini live off (never turned on in Settings -> Gemini voice), My IYAKKI as given.
pub(crate) fn default_rig(tag: &str, my_on: bool) -> Rig {
    let mut r = rig(tag, true, vec![], vec![]);
    let dir = r.sh.env.data_dir().to_path_buf();
    gemini::update(&dir, |c| {
        c.voice.enabled = false;
        Ok(())
    })
    .unwrap();
    r.sh.env.settings().lock().unwrap().update(|s| s.voice.my_on = my_on).unwrap();
    r.sh.gv.looked = 0;
    r.sh.handle(&Event::Tick);
    assert!(!r.sh.gv.offered, "Gemini live is off");
    r
}

#[test]
fn the_mic_with_gemini_off_and_my_iyakki_on_opens_the_page_on_the_talk_path_and_names_the_agent() {
    let mut r = default_rig("gv-default-on", true);
    assert_eq!(r.sh.voice_agent(), gv_impl::VoiceAgent::MyIyakki);
    assert!(r.sh.voice_button_offered());
    r.sh.voice_tap();
    assert!(matches!(r.sh.screen, Screen::App(_, PApp::Voice)));
    assert!(!r.sh.gv.consent, "already on: no card");
    assert!(toast(&r.sh).contains("My IYAKKI (default)"), "{}", toast(&r.sh));
    assert!(r.sh.gv.running.is_none(), "no Gemini session");
}

#[test]
fn the_mic_with_my_iyakki_off_shows_one_consent_not_now_leaves_it_off_and_turn_on_turns_it_on() {
    let mut r = default_rig("gv-default-off", false);
    assert!(r.sh.voice_button_offered(), "the button is there for the default agent even when it is off");
    r.sh.voice_tap();
    assert!(r.sh.gv.consent && matches!(r.sh.screen, Screen::App(_, PApp::Voice)));
    assert!(gv_impl::consent_question("", 60).contains("Turn on My IYAKKI voice assistant?") && gv_impl::consent_question("m1", 60).contains("answers with m1") && gv_impl::consent_question("", 60).contains("keeps listening until you stop it or it has been idle for 1 minute"));
    r.sh.handle(&Event::Tab(gv_impl::CONSENT_NOT_NOW));
    assert!(!r.sh.gv.consent && !r.sh.env.voice_settings().my_on, "Not now leaves it off");
    r.sh.voice_tap();
    assert!(r.sh.gv.consent, "asked again on the next tap");
    r.sh.handle(&Event::Key(Key::Esc));
    assert!(!r.sh.gv.consent && !r.sh.env.voice_settings().my_on, "Esc is Not now");
    r.sh.voice_tap();
    r.sh.handle(&Event::Tab(gv_impl::CONSENT_ON));
    assert!(!r.sh.gv.consent && r.sh.env.voice_settings().my_on, "Turn on turns it on");
    r.sh.gv.looked = 0;
    r.sh.handle(&Event::Tick);
    assert!(r.sh.gv.my_on);
}

#[test]
fn turn_on_and_start_listening_turns_it_on_and_takes_the_talk_path() {
    let mut r = default_rig("gv-default-listen", false);
    r.sh.voice_tap();
    r.sh.handle(&Event::Tab(gv_impl::CONSENT_LISTEN));
    assert!(r.sh.env.voice_settings().my_on && !r.sh.gv.consent);
    assert!(matches!(r.sh.screen, Screen::App(_, PApp::Voice)));
    assert!(toast(&r.sh).contains("My IYAKKI (default)"), "{}", toast(&r.sh));
}

#[test]
fn the_start_key_follows_the_same_rule_as_the_button() {
    let mut r = default_rig("gv-default-key", false);
    press_key(&mut r.sh);
    assert!(r.sh.gv.consent, "key with My IYAKKI off: the consent card");
    r.sh.handle(&Event::Tab(gv_impl::CONSENT_NOT_NOW));
    r.sh.env.settings().lock().unwrap().update(|s| s.voice.my_on = true).unwrap();
    r.sh.gv.looked = 0;
    r.sh.handle(&Event::Tick);
    r.sh.go_home();
    for _ in 0..5 {
        r.sh.handle(&Event::Tick);
    }
    press_key(&mut r.sh);
    assert!(matches!(r.sh.screen, Screen::App(_, PApp::Voice)) && !r.sh.gv.consent && r.sh.gv.running.is_none());
}

#[test]
fn with_gemini_on_and_served_the_mic_stays_on_gemini_live() {
    let mut r = rig("gv-default-gemini", true, vec![], vec![]);
    r.sh.gv.looked = 0;
    r.sh.handle(&Event::Tick);
    assert!(r.sh.gv.offered);
    assert_eq!(r.sh.voice_agent(), gv_impl::VoiceAgent::GeminiLive);
    r.sh.voice_tap();
    assert!(r.sh.gv.running.is_some() && !r.sh.gv.consent);
    assert!(toast(&r.sh).contains("Gemini voice (EXPERIMENTAL)"), "{}", toast(&r.sh));
}

#[test]
fn after_an_unserved_gemini_session_the_microphone_button_opens_my_iyakki_when_it_is_on() {
    let mut r = rig("gv-unserved-my", true, vec![], vec![]);
    r.sh.env.settings().lock().unwrap().update(|s| s.voice.my_on = true).unwrap();
    r.sh.gv.running = Some(unserved_session());
    r.sh.handle(&Event::Tick);
    r.sh.gv.my_on = true;
    r.sh.gv.looked = r.sh.tick.max(1);
    r.sh.voice_tap();
    assert!(matches!(r.sh.screen, Screen::App(_, PApp::Voice)), "the Voice tile opens");
    assert!(!toast(&r.sh).contains("does not serve this call"), "{}", toast(&r.sh));
}
