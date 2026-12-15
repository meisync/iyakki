use super::*;
use std::cell::RefCell;
use std::rc::Rc;

use iyakki_uikit::look::Look;

use crate::app::{Flow, UiApp};
use crate::cx::UiCx;
use crate::desktop::{Arrangement, MemDock, MemWallpaper};
use crate::event::{Phase, Pointer, UiEvent, UiKey};
use crate::host::Host;

fn ptr(id: u32, x: f32, y: f32, phase: Phase, t_ms: u64) -> Pointer {
    Pointer { id, x, y, phase, t_ms }
}

#[test]
fn a_pointer_is_written_as_id_phase_x_y_and_time() {
    let line = to_line(&Input::Pointer(ptr(3, 1.5, 2.0, Phase::Down, 99)));
    assert_eq!(line.as_deref(), Some("ptr 3 down 1.5 2 99"));
    assert_eq!(to_line(&Input::Pointer(ptr(0, -4.0, 0.5, Phase::Move, 7))).as_deref(), Some("ptr 0 move -4 0.5 7"));
    assert_eq!(to_line(&Input::Pointer(ptr(1, 0.0, 0.0, Phase::Up, 0))).as_deref(), Some("ptr 1 up 0 0 0"));
    assert_eq!(to_line(&Input::Pointer(ptr(1, 0.0, 0.0, Phase::Cancel, 0))).as_deref(), Some("ptr 1 cancel 0 0 0"));
}

#[test]
fn keys_are_written_by_name_and_a_character_is_escaped() {
    assert_eq!(to_line(&Input::Event(UiEvent::Key(UiKey::Enter))).as_deref(), Some("key enter"));
    assert_eq!(to_line(&Input::Event(UiEvent::Key(UiKey::Right))).as_deref(), Some("key right"));
    assert_eq!(to_line(&Input::Event(UiEvent::Key(UiKey::Char('x')))).as_deref(), Some("key char x"));
    assert_eq!(to_line(&Input::Event(UiEvent::Key(UiKey::Char('%')))).as_deref(), Some("key char %25"));
}

#[test]
fn text_is_escaped_and_an_empty_text_is_a_tilde() {
    assert_eq!(to_line(&Input::Event(UiEvent::Text("a b".into()))).as_deref(), Some("text a%20b"));
    assert_eq!(to_line(&Input::Event(UiEvent::Text(String::new()))).as_deref(), Some("text ~"));
}

#[test]
fn actions_wheel_resize_and_tick_have_one_line_each() {
    assert_eq!(to_line(&Input::Event(UiEvent::Action(7))).as_deref(), Some("action 7"));
    assert_eq!(to_line(&Input::Event(UiEvent::Wheel(-3))).as_deref(), Some("wheel -3"));
    assert_eq!(to_line(&Input::Resize(640.5, 480.0)).as_deref(), Some("resize 640.5 480"));
    assert_eq!(to_line(&Input::Tick(42)).as_deref(), Some("tick 42"));
}

#[test]
fn every_written_input_reads_back_to_the_same_input() {
    let inputs = vec![
        Input::Pointer(ptr(7, 0.25, -4.5, Phase::Cancel, 5)),
        Input::Event(UiEvent::Key(UiKey::Char('x'))),
        Input::Event(UiEvent::Key(UiKey::Esc)),
        Input::Event(UiEvent::Text("h\u{e9} llo%".into())),
        Input::Event(UiEvent::Action(3)),
        Input::Event(UiEvent::Wheel(-7)),
        Input::Resize(640.5, 480.0),
        Input::Tick(9),
    ];
    for i in inputs {
        let line = to_line(&i).expect("a travelling input has a line");
        assert_eq!(parse_line(&line, 1), Ok(i), "line was {line:?}");
    }
}

#[test]
fn a_pointer_with_an_unknown_phase_names_its_line() {
    assert_eq!(parse_line("ptr 1 hover 0 0 0", 4), Err("line 4: unknown pointer phase".to_string()));
}

#[test]
fn a_pointer_with_a_bad_or_infinite_number_is_refused() {
    assert_eq!(parse_line("ptr 1 down x 0 0", 1), Err("line 1: bad number".to_string()));
    assert_eq!(parse_line("ptr 1 down NaN 0 0", 1), Err("line 1: bad number".to_string()));
    assert_eq!(parse_line("ptr 1 down inf 0 0", 1), Err("line 1: bad number".to_string()));
}

#[test]
fn key_names_are_read_back_and_an_unknown_key_is_named() {
    assert_eq!(parse_line("key backspace", 1), Ok(Input::Event(UiEvent::Key(UiKey::Backspace))));
    assert_eq!(parse_line("key tab", 1), Ok(Input::Event(UiEvent::Key(UiKey::Tab))));
    // F5 was an unknown key until F-SDK-342 gave the function keys names; F1 to F12 only
    assert_eq!(parse_line("key f5", 2), Ok(Input::Event(UiEvent::Key(UiKey::F(5)))));
    assert_eq!(parse_line("key f13", 2), Err("line 2: unknown key 'f13'".to_string()));
}

#[test]
fn an_action_is_a_whole_number_and_a_negative_one_is_refused() {
    assert_eq!(parse_line("action 5", 1), Ok(Input::Event(UiEvent::Action(5))));
    assert_eq!(parse_line("action -1", 1), Err("line 1: bad number".to_string()));
}

#[test]
fn a_sideways_wheel_step_has_its_own_line_and_the_same_clamp() {
    assert_eq!(to_line(&Input::Event(UiEvent::WheelX(-3))).as_deref(), Some("wheelx -3"));
    assert_eq!(parse_line("wheelx -3", 1), Ok(Input::Event(UiEvent::WheelX(-3))));
    assert_eq!(parse_line("wheelx 5000", 1), Ok(Input::Event(UiEvent::WheelX(1000))));
    assert_eq!(parse_line("wheelx x", 1), Err("line 1: bad number".to_string()));
}

#[test]
fn a_wheel_step_is_clamped_to_a_thousand_each_way() {
    assert_eq!(parse_line("wheel 5000", 1), Ok(Input::Event(UiEvent::Wheel(1000))));
    assert_eq!(parse_line("wheel -5000", 1), Ok(Input::Event(UiEvent::Wheel(-1000))));
    assert_eq!(parse_line("wheel -12", 1), Ok(Input::Event(UiEvent::Wheel(-12))));
    assert_eq!(parse_line("wheel x", 1), Err("line 1: bad number".to_string()));
}

#[test]
fn a_resize_must_be_a_pane_between_100_and_4096_each_way() {
    assert_eq!(parse_line("resize 100 4096", 1), Ok(Input::Resize(100.0, 4096.0)));
    assert_eq!(parse_line("resize 50 600", 3), Err("line 3: the pane must be 100 to 4096 units each way".to_string()));
    assert_eq!(parse_line("resize 800 4097", 3), Err("line 3: the pane must be 100 to 4096 units each way".to_string()));
}

#[test]
fn a_line_longer_than_the_limit_is_refused_before_it_is_read() {
    let long = format!("text {}", "a".repeat(MAX_LINE));
    assert_eq!(parse_line(&long, 1), Err("line 1: too long".to_string()));
    let at_limit = format!("text {}", "a".repeat(MAX_LINE - 5));
    assert_eq!(parse_line(&at_limit, 1), Ok(Input::Event(UiEvent::Text("a".repeat(MAX_LINE - 5)))));
}

#[test]
fn a_batch_of_256_lines_is_allowed_and_257_is_refused() {
    let ok = vec!["tick 1"; MAX_LINES].join("\n");
    assert_eq!(parse_batch(&ok).map(|v| v.len()), Ok(256));
    let too_many = vec!["tick 1"; MAX_LINES + 1].join("\n");
    assert_eq!(parse_batch(&too_many), Err("too many input lines (at most 256)".to_string()));
}

#[test]
fn one_bad_line_refuses_the_whole_batch_and_is_numbered_among_the_non_empty_lines() {
    assert_eq!(parse_batch("tick 1\n\nbogus\ntick 3"), Err("line 2: unknown or malformed input 'bogus'".to_string()));
}

struct Recorder {
    seen: Rc<RefCell<Vec<UiEvent>>>,
}

impl UiApp for Recorder {
    fn id(&self) -> &'static str {
        "wire-test"
    }
    fn title(&self) -> String {
        "Wire test".into()
    }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        self.seen.borrow_mut().push(ev.clone());
        if *ev == UiEvent::Action(9) {
            Flow::Back
        } else {
            Flow::Stay
        }
    }
    fn view(&mut self, _c: &mut dyn crate::canvas::Canvas, _cx: &UiCx) {}
}

fn session(seen: &Rc<RefCell<Vec<UiEvent>>>) -> Session<Recorder> {
    let app = Recorder { seen: seen.clone() };
    Session::new(Host::new(app, Look::default(), Arrangement::single(360, 740), Box::new(MemDock::default()), Box::new(MemWallpaper::default())))
}

#[test]
fn a_session_applies_each_line_to_the_app_in_order() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let mut s = session(&seen);
    assert!(s.apply("action 2\nkey tab").is_ok());
    assert_eq!(*seen.borrow(), vec![UiEvent::Action(2), UiEvent::Key(UiKey::Tab)]);
    assert!(!s.left());
}

#[test]
fn a_bad_batch_applies_nothing_to_the_app() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let mut s = session(&seen);
    assert_eq!(s.apply("action 2\nbogus"), Err("line 2: unknown or malformed input 'bogus'".to_string()));
    assert!(seen.borrow().is_empty());
}

