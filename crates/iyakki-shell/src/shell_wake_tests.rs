//! The wake phrase on every screen: off by default (nothing opened, no sign), a red sign on every screen while the microphone is open
//! to the spotter, a click on it switches the wake phrase off (audited), a Voice tile takes the microphone, and a detection opens the
//! Voice tile. A fake microphone and a fake spotter stand in for the machine's.
use iyakki_agent::facets_h::RealServices as _;
use super::tests::*;
use super::*;
use iyakki_agent::wakelisten as wl;
use std::sync::Mutex as M;

const LABEL: &str = "Switch the wake phrase off";

/// The wake request flag is process wide: these tests take turns.
pub(crate) static TURN: M<()> = M::new(());

#[derive(Default)]
struct MicLog {
    opens: u32,
    open: bool,
    frames: Vec<Vec<i16>>,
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
        let mut l = self.0.lock().unwrap();
        if l.frames.is_empty() { Vec::new() } else { l.frames.remove(0) }
    }
    fn alive(&mut self) -> bool {
        true
    }
    fn close(&mut self) {
        self.0.lock().unwrap().open = false;
    }
}

fn setup(tag: &str) -> (Shell, Gfx, FakeMic, std::sync::MutexGuard<'static, ()>) {
    let turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (mut sh, _) = shell_with_users(tag);
    login(&mut sh, "root", "rootpass12");
    let mic = FakeMic::default();
    let m2 = mic.clone();
    sh.wake.listener_maker = Some(Arc::new(move || iyakki_agent_api::WakeListenerBox(Box::new(wl::testing::listener(Box::new(m2.clone()))))));
    let _ = wl::take_session_request();
    (sh, Gfx::new(1280, 720), mic, turn)
}

fn put_model(sh: &Shell) {
    wl::testing::write_model(sh.env.data_dir());
}

fn opt_in(sh: &Shell) {
    sh.env.settings().lock().unwrap().update(|s| s.voice.my_on = true).unwrap();
    wl::set_opt_in(sh.env.services.real(), true).unwrap();
}

fn sign(sh: &mut Shell, g: &mut Gfx) -> Option<R> {
    *g = Gfx::new(1280, 720);
    sh.render(g);
    sh.hits().iter().find(|h| h.label == LABEL).map(|h| h.rect)
}

/// Tick until `ok` holds (the listener runs on its own thread).
fn until(sh: &mut Shell, ok: impl Fn(&Shell) -> bool) -> bool {
    for _ in 0..300 {
        sh.handle(&Event::Tick);
        if ok(sh) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    false
}

fn audit_text(sh: &Shell) -> String {
    std::fs::read_to_string(sh.env.audit.path_buf()).unwrap_or_default()
}

#[test]
fn off_by_default_nothing_is_opened_and_no_sign_shows() {
    let (mut sh, mut g, mic, _t) = setup("wk-off");
    put_model(&sh);
    for _ in 0..40 {
        sh.handle(&Event::Tick);
    }
    assert!(sign(&mut sh, &mut g).is_none());
    assert_eq!(mic.0.lock().unwrap().opens, 0, "the microphone was never opened");
}

#[test]
fn opted_in_without_a_model_nothing_listens_and_the_switch_refuses_with_the_reason() {
    let (mut sh, mut g, mic, _t) = setup("wk-nomodel");
    sh.env.settings().lock().unwrap().update(|s| s.voice.my_on = true).unwrap();
    let why = wl::set_opt_in(sh.env.services.real(), true).unwrap_err();
    assert!(why.contains("no wake phrase model yet"), "{why}");
    assert!(!sh.env.voice_settings().my_wake, "the switch stays off");
    for _ in 0..40 {
        sh.handle(&Event::Tick);
    }
    assert!(sign(&mut sh, &mut g).is_none() && mic.0.lock().unwrap().opens == 0);
}

#[test]
fn the_sign_is_on_every_screen_while_listening_and_gone_in_the_voice_tile_which_has_the_microphone() {
    let (mut sh, mut g, mic, _t) = setup("wk-sign");
    put_model(&sh);
    opt_in(&sh);
    assert!(until(&mut sh, |s| s.wake.sign), "the microphone opens for the spotter");
    let r = sign(&mut sh, &mut g).expect("launcher");
    assert!(r.x >= 0.0 && r.y + r.h <= 720.0 && r.x + r.w <= 1280.0, "{r:?}");
    for app in [PApp::Chat, PApp::Browser, PApp::Camera, PApp::Settings] {
        sh.open_for_test(app);
        assert!(until(&mut sh, |s| s.wake.sign), "{app:?}");
        assert!(sign(&mut sh, &mut g).is_some(), "{app:?}: a tile cannot hide the sign");
        sh.handle(&Event::Key(Key::Esc));
    }
    sh.open_for_test(PApp::Voice);
    assert!(until(&mut sh, |s| !s.wake.sign), "the Voice tile has the microphone");
    assert!(!mic.0.lock().unwrap().open, "and the spotter's microphone is really closed");
    assert!(sign(&mut sh, &mut g).is_none());
}

#[test]
fn muting_closes_the_microphone_and_the_sign() {
    let (mut sh, mut g, mic, _t) = setup("wk-mute");
    put_model(&sh);
    opt_in(&sh);
    assert!(until(&mut sh, |s| s.wake.sign));
    sh.env.settings().lock().unwrap().update(|s| s.voice.my_muted = true).unwrap();
    assert!(until(&mut sh, |s| !s.wake.sign));
    assert!(!mic.0.lock().unwrap().open && sign(&mut sh, &mut g).is_none());
}

#[test]
fn a_click_on_the_sign_switches_the_wake_phrase_off_and_audits_it() {
    let (mut sh, mut g, mic, _t) = setup("wk-click");
    put_model(&sh);
    opt_in(&sh);
    assert!(until(&mut sh, |s| s.wake.sign));
    assert!(sign(&mut sh, &mut g).is_some());
    sh.handle(&Event::Tab(916));
    assert!(!sh.env.voice_settings().my_wake);
    assert!(sign(&mut sh, &mut g).is_none() && !mic.0.lock().unwrap().open);
    assert!(audit_text(&sh).contains("wake-off"), "the audit log has the off line");
}

#[test]
fn signing_out_stops_the_listener() {
    let (mut sh, _g, mic, _t) = setup("wk-signout");
    put_model(&sh);
    opt_in(&sh);
    assert!(until(&mut sh, |s| s.wake.sign));
    sh.session = None;
    assert!(until(&mut sh, |s| !s.wake.sign));
    assert!(!mic.0.lock().unwrap().open, "nothing listens at the sign-in screen");
}

#[test]
fn a_real_sign_out_closes_the_listener_through_the_registry_and_audits_it() {
    let (mut sh, _g, mic, _t) = setup("wk-endreg");
    put_model(&sh);
    opt_in(&sh);
    assert!(until(&mut sh, |s| s.wake.sign));
    assert!(mic.0.lock().unwrap().open);
    sh.sign_out();
    assert!(!mic.0.lock().unwrap().open, "the microphone is closed when sign-out returns, not on a later beat");
    assert!(!sh.wake.sign);
    assert!(audit_text(&sh).contains("\"session.end\",\"detail\":\"wake-listener\""), "{}", audit_text(&sh));
}

#[test]
fn a_lock_leaves_the_listener_to_its_own_pause() {
    let (mut sh, _g, mic, _t) = setup("wk-lockreg");
    put_model(&sh);
    opt_in(&sh);
    assert!(until(&mut sh, |s| s.wake.sign));
    let rep = sh.end_session("root", iyakki_shared::sessionend::Why::Lock, false);
    assert!(!rep.stopped.iter().any(|n| n == "wake-listener"), "{:?}", rep.stopped);
    assert!(mic.0.lock().unwrap().open);
}

#[test]
fn a_detection_opens_the_voice_tile_and_asks_for_the_session_once() {
    let (mut sh, _g, mic, _t) = setup("wk-detect");
    put_model(&sh);
    opt_in(&sh);
    // a harmless record command: the tap that follows must never open the machine's real microphone
    sh.env.settings().lock().unwrap().update(|s| s.voice.record_cmd = "cat /dev/zero".into()).unwrap();
    assert!(until(&mut sh, |s| s.wake.sign));
    mic.0.lock().unwrap().frames.push(vec![32000; 1600]);
    assert!(until(&mut sh, |s| s.screen_name() == "app:voice"), "the Voice tile opened for the detection");
    assert!(audit_text(&sh).contains("voice.wake"), "the detection is audited (no sound)");
    // the tile consumed the request on its first beat: a later tile does not tap by itself
    for _ in 0..10 {
        sh.handle(&Event::Tick);
    }
    assert!(!wl::take_session_request(), "one detection, one request, taken once");
}

// ---- the top-bar microphone button and its listening mode (F-VOICE-60) ----

fn mic_hit(sh: &mut Shell, g: &mut Gfx) -> Option<iyakki_uikit::ui::Hit> {
    *g = Gfx::new(1280, 720);
    sh.render(g);
    sh.hits().iter().find(|h| h.ev == Event::Tab(gv_impl::MIC)).cloned()
}

fn mode_hit(sh: &mut Shell, g: &mut Gfx) -> Option<iyakki_uikit::ui::Hit> {
    *g = Gfx::new(1280, 720);
    sh.render(g);
    sh.hits().iter().find(|h| h.ev == Event::Tab(gv_impl::MODE)).cloned()
}

fn my_iyakki_on(sh: &mut Shell) {
    sh.env.settings().lock().unwrap().update(|s| s.voice.my_on = true).unwrap();
    for _ in 0..70 {
        sh.handle(&Event::Tick);
    }
}

#[test]
fn the_labels_say_the_state_and_the_mode_and_name_the_wake_phrase_experimental() {
    use gv_impl::{listen_label, mode_label, ListenState::*};
    assert!(listen_label(Idle, false).contains("idle") && listen_label(Idle, false).contains("by tap"));
    assert!(listen_label(Listening, false).contains("listening") && listen_label(Listening, false).contains("Tap to stop"));
    let armed = listen_label(WakeArmed, true);
    assert!(armed.contains("wake phrase") && armed.contains("experimental") && armed.contains("Tap to listen now"), "{armed}");
    assert!(mode_label(false).contains("by tap") && mode_label(false).contains("experimental"), "{}", mode_label(false));
    assert!(mode_label(true).contains("wake phrase (experimental)") && mode_label(true).contains("Switch to tap"), "{}", mode_label(true));
}

#[test]
fn the_button_shows_only_while_a_voice_assistant_is_on_and_my_iyakki_alone_is_enough() {
    let (mut sh, mut g, _mic, _t) = setup("vb-show");
    for _ in 0..70 {
        sh.handle(&Event::Tick);
    }
    assert!(sh.bar_order().contains(&BarButton::GemVoice), "off by default: the button is there for the default agent (consent first)");
    my_iyakki_on(&mut sh);
    assert!(sh.bar_order().contains(&BarButton::GemVoice), "My IYAKKI on: the button is in the top bar");
    let h = mic_hit(&mut sh, &mut g).expect("the microphone button");
    assert!(h.rect.y < 100.0, "in the top bar");
    assert!(h.label.contains("idle") && h.label.contains("by tap"), "{}", h.label);
    sh.env.settings().lock().unwrap().update(|s| s.voice.my_on = false).unwrap();
    for _ in 0..70 {
        sh.handle(&Event::Tick);
    }
    assert!(sh.bar_order().contains(&BarButton::GemVoice), "off again: the button stays (My IYAKKI is the default agent, opt-in)");
}

#[test]
fn a_tap_with_only_my_iyakki_on_starts_listening_now_by_opening_the_voice_tile() {
    let (mut sh, _g, _mic, _t) = setup("vb-tap");
    sh.env.settings().lock().unwrap().update(|s| s.voice.record_cmd = "cat /dev/zero".into()).unwrap();
    my_iyakki_on(&mut sh);
    sh.handle(&Event::Tab(gv_impl::MIC));
    assert_eq!(sh.screen_name(), "app:voice", "the tap opens the Voice tile");
    for _ in 0..10 {
        sh.handle(&Event::Tick);
    }
}

#[test]
fn the_mode_badge_says_it_is_experimental_and_switches_to_the_wake_phrase_through_the_settings() {
    let (mut sh, mut g, _mic, _t) = setup("vb-mode");
    put_model(&sh);
    my_iyakki_on(&mut sh);
    let b = mode_hit(&mut sh, &mut g).expect("the mode badge");
    assert!(b.label.contains("by tap") && b.label.contains("experimental"), "{}", b.label);
    sh.handle(&Event::Tab(gv_impl::MODE));
    assert!(sh.env.voice_settings().my_wake, "stored in the voice settings");
    assert!(audit_text(&sh).contains("wake-on"), "audited");
    assert!(sh.toast.as_ref().is_some_and(|t| t.0.contains("EXPERIMENTAL")), "{:?}", sh.toast);
    assert!(until(&mut sh, |s| s.wake.sign), "the wake listener armed");
    let h = mic_hit(&mut sh, &mut g).expect("button");
    assert!(h.label.contains("waiting for the wake phrase (experimental)"), "{}", h.label);
    sh.handle(&Event::Tab(gv_impl::MODE));
    assert!(!sh.env.voice_settings().my_wake, "back to tap");
    assert!(audit_text(&sh).contains("wake-off"));
}

#[test]
fn without_a_wake_model_the_mode_stays_on_tap_and_says_why_in_words() {
    let (mut sh, _g, mic, _t) = setup("vb-nomodel");
    my_iyakki_on(&mut sh);
    sh.handle(&Event::Tab(gv_impl::MODE));
    assert!(!sh.env.voice_settings().my_wake, "stays on tap");
    let t = sh.toast.as_ref().map(|t| t.0.clone()).unwrap_or_default();
    assert!(t.contains("no wake phrase model yet") && t.contains("tap"), "{t}");
    assert_eq!(mic.0.lock().unwrap().opens, 0, "nothing listened");
}
