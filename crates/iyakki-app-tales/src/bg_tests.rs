//! Create story with a port that takes its time (written first, 2026-12-20; the owner's Lenovo held the mouse until the model answered): the press
//! returns at once, the heartbeat and the wheel stay quick while the port is busy, the page says what is happening with the seconds and a Cancel,
//! the story appears when the port answers, a refusal is a line on the Write tab, and Cancel, Back and Esc leave at once and stop what was started.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iyakki_testkit::sync::Watch;

use iyakki_ui_sdk::app::UiApp;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Phase, UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::jobs::{Job, ManualClock, Pool};
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::tales::{Block, Consent, ReadState, Story, StoryEntry, StoryOptions, TalesPort, Writing};

use super::*;

/// A port whose "start writing" (or whose "is a model set up") answers only when the test opens `answer`: a core that is busy, a model list read
/// over the network. A gate and not a pause: the test looks at the app for as long as it likes while the port is busy, then lets it answer.
#[derive(Clone)]
struct Slow {
    answer: Arc<Watch<bool>>,
    slow_ready: bool,
    armed: Arc<AtomicBool>,
    ready: Result<(), String>,
    start: Result<(), String>,
    started: Arc<AtomicBool>,
    calls: Arc<Mutex<Vec<String>>>,
}

impl Slow {
    fn new() -> Slow {
        Slow { answer: Arc::new(Watch::new(false)), slow_ready: false, armed: Arc::default(), ready: Ok(()), start: Ok(()), started: Arc::default(), calls: Arc::default() }
    }
    fn note(&self, c: &str) {
        self.calls.lock().unwrap().push(c.to_string());
    }
    fn parked(&self) {
        self.answer.wait("the test lets the port answer", BUDGET, |open| *open);
    }
    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

impl TalesPort for Slow {
    fn allowed(&mut self) -> bool {
        true
    }
    fn library(&mut self) -> Vec<StoryEntry> {
        Vec::new()
    }
    fn open(&mut self, _id: &str) -> Result<(StoryEntry, Story), String> {
        Err("no such story".into())
    }
    fn set_favourite(&mut self, _id: &str, _on: bool) -> Result<(), String> {
        Ok(())
    }
    fn delete(&mut self, _id: &str) -> Result<(), String> {
        Ok(())
    }
    fn save(&mut self, _story: &Story, _opts: &StoryOptions) -> Result<StoryEntry, String> {
        Err("not kept in this test".into())
    }
    fn pdf(&mut self, _id: &str) -> Result<String, String> {
        Err("no".into())
    }
    fn write_ready(&mut self) -> Result<(), String> {
        if self.slow_ready && self.armed.load(Ordering::SeqCst) {
            self.parked();
        }
        self.ready.clone()
    }
    fn write_start(&mut self, opts: &StoryOptions) -> Result<(), String> {
        self.note(&format!("write_start {}", opts.topic));
        self.parked();
        self.start.clone()?;
        self.started.store(true, Ordering::SeqCst);
        Ok(())
    }
    fn write_state(&mut self) -> Writing {
        if self.started.load(Ordering::SeqCst) {
            Writing::Done(Story { title: "The Fox Who Shared".into(), blocks: vec![Block::Para("A fox found a pear and gave half away.".into())], partial: String::new() })
        } else {
            Writing::Idle
        }
    }
    fn write_stop(&mut self) {
        self.note("write_stop");
        self.started.store(false, Ordering::SeqCst);
    }
    fn sound_output(&mut self) -> Result<(), String> {
        Err("no sound in this test".into())
    }
    fn consent(&mut self) -> Option<Consent> {
        None
    }
    fn allow_server(&mut self, _server: &str) -> Result<(), String> {
        Ok(())
    }
    fn read_start(&mut self, _text: &str, _from: usize) -> Result<usize, String> {
        Err("no sound in this test".into())
    }
    fn read_state(&mut self) -> ReadState {
        ReadState::idle()
    }
    fn read_pause(&mut self) {}
    fn read_resume(&mut self) {}
    fn read_stop(&mut self) {
        self.note("read_stop");
    }
}

fn host(p: &Slow) -> (Host<TalesApp>, Arc<ManualClock>) {
    let clock = ManualClock::new(0);
    let app = TalesApp::background_on(Box::new(p.clone()), Job::with(clock.clone(), Pool::new(1)));
    (Host::new(app, Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default())), clock)
}

fn names(l: &DisplayList) -> Vec<String> {
    l.a11y().into_iter().map(|n| n.name).collect()
}

fn tap(h: &mut Host<TalesApp>, name: &str) {
    let l = h.record();
    let at = l.ops.iter().filter_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).last();
    let (x, y) = at.unwrap_or_else(|| panic!("no control named {name}: {:?}", names(&l)));
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

fn has(h: &mut Host<TalesApp>, part: &str) -> bool {
    h.record().texts().iter().any(|t| t.contains(part))
}

const BUDGET: Duration = Duration::from_secs(30);

/// Beat and scroll like a shell `n` times while the port is busy: the longest and the middle time one heartbeat or one wheel step took.
fn beats(h: &mut Host<TalesApp>, clock: &ManualClock, n: usize) -> (Duration, Duration) {
    let mut took: Vec<Duration> = Vec::new();
    for i in 0..n {
        let now = 100 + 16 * (i as u64 + 1);
        clock.set(now);
        let t = Instant::now();
        h.tick(now);
        took.push(t.elapsed());
        let t = Instant::now();
        h.event(&UiEvent::Wheel(1));
        took.push(t.elapsed());
        assert!(h.app.is_starting(), "heartbeat {i}: the port has not answered, the start is still on its way");
    }
    took.sort();
    (*took.last().unwrap(), took[took.len() / 2])
}

/// Let the port answer and beat until the app has it back: the longest heartbeat on the way.
fn home(h: &mut Host<TalesApp>, clock: &ManualClock, p: &Slow) -> Duration {
    p.answer.set(true);
    let (mut now, mut worst) = (10_000, Duration::ZERO);
    iyakki_testkit::wait::wait_until(BUDGET, || {
        now += 16;
        clock.set(now);
        let t = Instant::now();
        h.tick(now);
        worst = worst.max(t.elapsed());
        !h.app.is_starting()
    });
    worst
}

/// Wait (outside the app) until the worker is inside the port's slow call.
fn wait_asked(p: &Slow) {
    p.answer.wait_for_waiters(1, "the worker is inside the port's slow call", BUDGET);
}

fn ask(h: &mut Host<TalesApp>) -> Duration {
    h.event(&UiEvent::Text("a fox who learns to share".into()));
    let t = Instant::now();
    h.event(&UiEvent::Action(A_CREATE));
    t.elapsed()
}

#[test]
fn create_story_returns_at_once_and_the_heartbeat_stays_quick_while_the_port_takes_600_ms() {
    let p = Slow::new();
    let (mut h, clock) = host(&p);
    let press = ask(&mut h);
    assert!(press < Duration::from_millis(50), "the press waited {press:?} on a port that has not answered");
    assert!(h.app.is_starting() && !h.app.is_writing());
    assert_eq!(*h.app.view(), View::Story, "the story page is shown at once");
    clock.set(3400);
    let l = h.record();
    assert!(l.texts().iter().any(|t| *t == "Asking the model for the story... 3 s"), "{:?}", l.texts());
    assert!(names(&l).iter().any(|n| n == "In progress: Asking the model for the story, 3 seconds") && names(&l).iter().any(|n| n == "Cancel"), "{:?}", names(&l));
    assert!(h.app.wants_frames(), "the bar moves: the shell is asked for frames");
    wait_asked(&p);
    let (worst, middle) = beats(&mut h, &clock, 60);
    assert!(middle < Duration::from_millis(3), "a heartbeat or a wheel step took {middle:?} (middle of 120) while the port was busy");
    assert!(worst < Duration::from_millis(50), "the longest heartbeat or wheel step took {worst:?} of 120 while the port was busy");
    let worst = home(&mut h, &clock, &p);
    assert!(worst < Duration::from_millis(50), "the heartbeat that brought the port home took {worst:?}");
    // the port is home: the page follows the model as before
    assert!(h.app.is_writing());
    h.tick(20_000);
    assert!(!h.app.is_writing());
    assert_eq!(h.app.story_title().as_deref(), Some("The Fox Who Shared"));
    assert!(has(&mut h, "A fox found a pear"));
    assert!(h.app.message().is_some_and(|(m, good)| *good && m.contains("The story is written")));
    assert_eq!(p.calls(), vec!["read_stop", "write_start a fox who learns to share"]);
}

#[test]
fn cancel_leaves_at_once_and_what_the_port_started_is_stopped_when_it_comes_home() {
    let p = Slow::new();
    let (mut h, clock) = host(&p);
    ask(&mut h);
    wait_asked(&p);
    // no clock: the port is parked on its gate (opened only by `home` below), so a Cancel that waited for it would hang until BUDGET and fail there
    tap(&mut h, "Cancel");
    assert_eq!(*h.app.view(), View::Home);
    assert_eq!(h.app.idea(), "a fox who learns to share", "the idea is kept");
    assert!(h.app.message().is_some_and(|(m, _)| m.contains("Stopped")));
    // the port is still busy: a second press is not a second story, and it does not wait
    h.event(&UiEvent::Action(A_CREATE)); // returns at once: the port is still parked on its gate
    let (worst, _) = beats(&mut h, &clock, 20);
    assert!(worst < Duration::from_millis(50), "{worst:?}");
    home(&mut h, &clock, &p);
    assert_eq!(p.calls(), vec!["read_stop", "write_start a fox who learns to share", "write_stop"], "the story the port began is stopped");
    assert!(!h.app.is_writing() && h.app.story_title().is_none());
    assert_eq!(*h.app.view(), View::Home);
    // and the next press works
    ask(&mut h);
    assert!(h.app.is_starting());
}

#[test]
fn back_and_esc_cancel_the_start_too() {
    for ev in [UiEvent::Key(UiKey::Esc), UiEvent::Action(A_BACK)] {
        let p = Slow::new();
        let (mut h, clock) = host(&p);
        ask(&mut h);
        wait_asked(&p);
        h.event(&ev);
        assert_eq!(*h.app.view(), View::Home, "{ev:?}");
        home(&mut h, &clock, &p);
        assert_eq!(p.calls().last().map(String::as_str), Some("write_stop"));
    }
}

#[test]
fn a_refusal_of_the_port_is_a_line_on_the_write_tab_with_the_idea_kept() {
    let mut p = Slow::new();
    p.start = Err("The model server did not answer.".into());
    let (mut h, clock) = host(&p);
    ask(&mut h);
    home(&mut h, &clock, &p);
    assert_eq!(*h.app.view(), View::Home);
    assert_eq!(h.app.message(), Some(&("The model server did not answer.".to_string(), false)));
    assert!(has(&mut h, "The model server did not answer."));
    assert_eq!(h.app.idea(), "a fox who learns to share");
    assert!(!h.app.is_writing() && h.app.story_title().is_none());
}

#[test]
fn a_slow_no_model_answer_does_not_hold_the_press_and_is_shown() {
    let mut p = Slow::new();
    p.slow_ready = true;
    p.ready = Err("No writing model is set up yet.".into());
    let (mut h, clock) = host(&p);
    // from now on the port answers "no model" slowly
    p.armed.store(true, Ordering::SeqCst);
    let press = ask(&mut h);
    assert!(press < Duration::from_millis(50), "{press:?}");
    assert!(h.app.is_starting());
    wait_asked(&p);
    let (worst, _) = beats(&mut h, &clock, 20);
    assert!(worst < Duration::from_millis(50), "{worst:?}");
    home(&mut h, &clock, &p);
    assert_eq!(*h.app.view(), View::Home);
    assert!(h.app.message().is_some_and(|(m, good)| !*good && m.contains("No writing model")));
    assert!(!p.calls().iter().any(|c| c.starts_with("write_start")));
}

#[test]
fn a_tool_asked_while_the_port_is_away_is_told_so_at_once() {
    let p = Slow::new();
    let (mut h, clock) = host(&p);
    ask(&mut h);
    let r = h.app.run_tool("tales_library_list", "{}"); // returns at once: the port is parked on its gate until `home`
    assert_eq!(r, Err(bg::STARTING.to_string()));
    home(&mut h, &clock, &p);
}

#[test]
fn a_port_that_cannot_change_threads_works_as_before() {
    let mem = MemTales::demo();
    let mut app = TalesApp::new(Box::new(mem.clone()));
    app.set_idea("a fox who learns to share");
    app.create();
    assert!(!app.is_starting() && app.is_writing());
}
