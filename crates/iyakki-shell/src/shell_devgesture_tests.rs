//! F-DEV-27..31 through the real shell: a paired computer's wheel, pinch and held drag reach the open app as the events a hand makes, with the
//! time between them; the test surface changes the size the shell draws at and gives it back; a smaller picture is served under its own name.
//! The queue is the agent's real one (`devmode::input`); the app records what it hears. To remove: this file and its `mod` lines in `shell.rs`.

use super::tests::*;
use super::*;
use iyakki_agent::devmode::input::{self, InputEv};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct Recorder(Arc<Mutex<Vec<Event>>>);

impl App for Recorder {
    fn title(&self) -> &'static str {
        "REC"
    }
    fn icon(&self) -> Icon {
        Icon::Chat
    }
    fn accent(&self) -> [u8; 4] {
        [10, 200, 10, 255]
    }
    fn hint(&self) -> String {
        "rec".into()
    }
    fn handle(&mut self, ev: &Event, _cx: &AppCx) -> Flow {
        if !matches!(ev, Event::Tick | Event::MouseMove(..)) {
            self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(ev.clone());
        }
        Flow::Stay
    }
    fn render(&mut self, _g: &mut Gfx, _area: R, _s: f32, _cx: &AppCx, _tick: u64) {}
}

fn world(tag: &str) -> (Shell, Arc<Mutex<Vec<Event>>>) {
    let (mut sh, _) = shell_with_users(tag);
    login(&mut sh, "alice", "alicepass1");
    let heard = Arc::new(Mutex::new(Vec::new()));
    sh.show_app_for_test(Box::new(Recorder(heard.clone())), PApp::Browser);
    crate::devgesture::clear();
    (sh, heard)
}

fn heard(h: &Arc<Mutex<Vec<Event>>>) -> Vec<Event> {
    h.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
}

/// A few beats: what a paired computer queued is taken and what is due is played.
fn beat(sh: &mut Shell) {
    for _ in 0..12 {
        sh.handle(&Event::Tick);
    }
}

fn presses(h: &Arc<Mutex<Vec<Event>>>) -> (usize, usize) {
    let got = heard(h);
    (got.iter().filter(|e| matches!(e, Event::MouseDown(..))).count(), got.iter().filter(|e| matches!(e, Event::MouseUp(..))).count())
}

/// Beat the shell until nothing waits for its time (at most `ms`), the way the heartbeat does on a device.
fn play(sh: &mut Shell, ms: u64) {
    let end = Instant::now() + Duration::from_millis(ms);
    beat(sh);
    while crate::devgesture::pending() > 0 && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(10));
        sh.handle(&Event::Tick);
    }
    assert_eq!(crate::devgesture::pending(), 0, "every event was played within {ms} ms");
}

#[test]
fn a_wheel_and_a_pinch_from_a_paired_computer_reach_the_open_app() {
    let (mut sh, h) = world("devtools-wheel");
    let dd = sh.env.data_dir().to_path_buf();
    input::push(&dd, &[InputEv::Wheel(640, 400, -3, 0)]).unwrap();
    play(&mut sh, 3000);
    let scroll: i32 = heard(&h).iter().map(|e| if let Event::Scroll(n) = e { *n } else { 0 }).sum();
    assert_eq!(scroll, -3, "three notches down: {:?}", heard(&h));
    h.lock().unwrap().clear();
    input::push(&dd, &[InputEv::Pinch(640, 400, 1000, 1600, 120)]).unwrap();
    play(&mut sh, 3000);
    let got = heard(&h);
    assert!(got.iter().any(|e| matches!(e, Event::Pinch { .. })), "{got:?}");
    assert!(got.contains(&Event::Key(Key::Ctrl('+'))), "the zoom key of the same gesture: {got:?}");
    assert_eq!(got.iter().filter(|e| matches!(e, Event::PinchEnd { scale_milli: 1600 })).count(), 1, "{got:?}");
    assert!(!got.iter().any(|e| matches!(e, Event::MouseDown(..))), "neither clicked: {got:?}");
}

#[test]
fn a_held_drag_keeps_the_button_down_for_its_time_before_it_moves_and_releases() {
    let (mut sh, h) = world("devtools-drag");
    let dd = sh.env.data_dir().to_path_buf();
    let t0 = Instant::now();
    input::push(&dd, &[InputEv::Drag(600, 400, 700, 450, 250, 100, false)]).unwrap();
    beat(&mut sh);
    if t0.elapsed() < Duration::from_millis(200) {
        assert_eq!(presses(&h), (1, 0), "the button is down and has not come up: {:?}", heard(&h));
        assert_eq!(heard(&h).iter().find(|e| matches!(e, Event::MouseDown(..))), Some(&Event::MouseDown(600, 400)));
        assert!(crate::devgesture::pending() > 0, "the moves and the release wait for their time");
    }
    play(&mut sh, 3000);
    assert!(t0.elapsed() >= Duration::from_millis(350), "the release came after the hold and the travel, not at once");
    assert_eq!(presses(&h).0, 1, "one press: {:?}", heard(&h));
    assert!(presses(&h).1 <= 1, "at most one release reaches the app: {:?}", heard(&h));
    if let Some(up) = heard(&h).iter().find(|e| matches!(e, Event::MouseUp(..))) {
        assert_eq!(up, &Event::MouseUp(700, 450), "where the drag ended");
    }
}

#[test]
fn a_test_surface_changes_the_size_the_shell_draws_at_and_reset_gives_the_real_screen_back() {
    let (mut sh, _h) = world("devtools-surface");
    let dd = sh.env.data_dir().to_path_buf();
    // the surface lives only while developer mode is on
    let dm = iyakki_agent::devmode::DevMode::open(&dd);
    dm.enable(&iyakki_sec::policy::Role::Admin.template(), "root", 0).unwrap();
    let mut g = Gfx::new(1280, 800);
    sh.render(&mut g);
    assert_eq!(sh.size, (1280, 800));
    input::push(&dd, &[InputEv::Surface(640, 480, 60)]).unwrap();
    beat(&mut sh);
    sh.render(&mut g);
    assert_eq!(sh.size, (640, 480), "the shell lays the screen out for the surface");
    assert_eq!((g.width(), g.height()), (1280, 800), "the real screen keeps its size");
    // outside the surface the real screen is black
    let px = |g: &Gfx, x: u32, y: u32| {
        let i = ((y * g.width() + x) * 4) as usize;
        g.rgba()[i..i + 3].to_vec()
    };
    assert_eq!(px(&g, 1000, 700), vec![0, 0, 0]);
    assert_eq!(px(&g, 700, 100), vec![0, 0, 0]);
    // a surface bigger than the screen is the screen
    input::push(&dd, &[InputEv::Surface(4000, 3000, 60)]).unwrap();
    beat(&mut sh);
    sh.render(&mut g);
    assert_eq!(sh.size, (1280, 800));
    input::push(&dd, &[InputEv::Surface(360, 740, 60)]).unwrap();
    beat(&mut sh);
    sh.render(&mut g);
    assert_eq!(sh.size, (360, 740));
    input::push(&dd, &[InputEv::Surface(0, 0, 0)]).unwrap();
    beat(&mut sh);
    sh.render(&mut g);
    assert_eq!(sh.size, (1280, 800), "reset: the real screen again");
    // developer mode goes off: the surface ends with it, within a second of beats
    input::push(&dd, &[InputEv::Surface(800, 480, 60)]).unwrap();
    beat(&mut sh);
    sh.render(&mut g);
    assert_eq!(sh.size, (800, 480));
    dm.disable(&iyakki_sec::policy::Role::Admin.template(), "root").unwrap();
    for _ in 0..31 {
        sh.handle(&Event::Tick);
    }
    sh.render(&mut g);
    assert_eq!(sh.size, (1280, 800), "no test surface without developer mode");
    crate::devgesture::clear();
}

#[test]
fn a_smaller_picture_is_made_in_the_shell_and_served_under_its_own_name() {
    let (mut sh, _h) = world("devtools-shot");
    let dd = sh.env.data_dir().to_path_buf();
    let screen = sh.env.screen();
    screen.set_present(true);
    let mut g = Gfx::new(1280, 800);
    sh.render(&mut g);
    let asker = {
        let screen = screen.clone();
        std::thread::spawn(move || screen.request(crate::devgesture::SCREEN_SMALL, Duration::from_secs(5)))
    };
    // the request is waiting before the wish arrives, as on a device (the core queues the wish, then asks)
    let end = Instant::now() + Duration::from_secs(5);
    while !screen.wanted(crate::devgesture::SCREEN_SMALL) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(5));
    }
    // without the wish the shell does not answer that name
    beat(&mut sh);
    sh.render(&mut g);
    assert!(screen.wanted(crate::devgesture::SCREEN_SMALL), "nothing was served yet");
    input::push(&dd, &[InputEv::Shot(4, [0; 4])]).unwrap();
    beat(&mut sh);
    sh.render(&mut g);
    let f = asker.join().unwrap().expect("the picture came");
    assert_eq!((f.w, f.h), (320, 200), "a quarter of 1280 x 800");
    assert_eq!(f.rgba.len(), 320 * 200 * 4);
    assert!(crate::devgesture::shot_wanted(Instant::now()).is_none(), "the wish is used up");
    crate::devgesture::clear();
}

/// Lane devverbs (KI-19102): the text size a paired computer asks for is kept for the signed-in person and drawn at once (no new sign-in).
#[test]
fn a_text_size_from_a_paired_computer_is_kept_for_the_person_and_applies_at_once() {
    let (mut sh, h) = world("devverbs-textsize");
    let dd = sh.env.data_dir().to_path_buf();
    let before = iyakki_uikit::ui::ui_size();
    input::push(&dd, &[InputEv::TextSize(3)]).unwrap();
    beat(&mut sh);
    assert_eq!(crate::uisize::load(&dd, "alice"), 3, "kept for the person");
    assert!((iyakki_uikit::ui::ui_size() - 1.5).abs() < 0.001, "drawn at 150 percent now");
    assert!(heard(&h).is_empty(), "no app heard it: {:?}", heard(&h));
    input::push(&dd, &[InputEv::TextSize(crate::uisize::NORMAL as u8)]).unwrap();
    beat(&mut sh);
    assert!((iyakki_uikit::ui::ui_size() - 1.0).abs() < 0.001, "and back");
    crate::uisize::apply(Some(crate::uisize::NORMAL));
    let _ = before;
}

/// A mouse drag with its own steps reaches the app as one press, the steps and one release where it ends.
#[test]
fn a_stepped_drag_reaches_the_app_as_a_press_the_steps_and_a_release() {
    let (mut sh, h) = world("devverbs-stepped");
    let dd = sh.env.data_dir().to_path_buf();
    input::push(&dd, &[InputEv::Stepped(330, 152, 800, 200, 6, 120)]).unwrap();
    play(&mut sh, 3000);
    assert_eq!(presses(&h), (1, 1), "{:?}", heard(&h));
    assert_eq!(heard(&h).first(), Some(&Event::MouseDown(330, 152)));
    assert_eq!(heard(&h).last(), Some(&Event::MouseUp(800, 200)));
    input::push(&dd, &[InputEv::RightClick(300, 200)]).unwrap();
    play(&mut sh, 3000);
    assert_eq!(presses(&h), (1, 1), "a right click is no left press: {:?}", heard(&h));
}
