//! KI-35600 and KI-41400 (written first, seen red): the mouse of a person reaches an app that takes it. A right click over the picture of a program in
//! LINUX WINDOW is the program's own (the shell drew its own `Clipboard history` menu there before), and a drag of the primary button over a graph pans
//! it, moves a box and joins by the handle as a finger does (the shell only clicked before).
use super::access_tests::signed_in;
use super::*;
use std::sync::{Arc, Mutex};

/// A stand-in app: owns the right button over the right half of its pane, takes a mouse drag as a finger's, and has one control that answers at the
/// release (like the graph's boxes). Records every event it is given except ticks, moves and lifts.
struct Probe {
    owns_right: bool,
    drag: bool,
    log: Arc<Mutex<Vec<String>>>,
    area: R,
}

impl App for Probe {
    fn title(&self) -> &'static str {
        "Probe"
    }
    fn icon(&self) -> Icon {
        Icon::Chat
    }
    fn accent(&self) -> [u8; 4] {
        [0, 100, 0, 255]
    }
    fn hint(&self) -> String {
        "probe".into()
    }
    fn wants_touch(&self) -> bool {
        true
    }
    fn wants_mouse_drag(&self) -> bool {
        self.drag
    }
    fn owns_right_click(&self, x: i32, _y: i32) -> bool {
        self.owns_right && x as f32 >= self.area.x + self.area.w / 2.0
    }
    fn handle(&mut self, ev: &Event, _cx: &AppCx) -> Flow {
        if !matches!(ev, Event::Tick | Event::MouseMove(..) | Event::MouseUp(..)) {
            self.log.lock().unwrap().push(format!("{ev:?}"));
        }
        Flow::Stay
    }
    fn render(&mut self, g: &mut Gfx, area: R, _s: f32, _cx: &AppCx, _tick: u64) {
        self.area = area;
        g.rect(area.x, area.y, area.w, area.h, [0, 100, 0, 255]);
        g.hit_on_release(R { x: area.x + 20.0, y: area.y + 200.0, w: 120.0, h: 60.0 }, Event::Row(7), "Step one");
    }
}

fn open(tag: &str, owns_right: bool, drag: bool) -> (Shell, Gfx, Arc<Mutex<Vec<String>>>) {
    let mut sh = signed_in(tag);
    let mut g = Gfx::new(1280, 720);
    let log = Arc::new(Mutex::new(Vec::new()));
    sh.show_app_for_test(Box::new(Probe { owns_right, drag, log: log.clone(), area: R { x: 0.0, y: 0.0, w: 1280.0, h: 720.0 } }), PApp::Chat);
    sh.render(&mut g);
    (sh, g, log)
}

fn control(sh: &Shell) -> (i32, i32) {
    let r = sh.hits().iter().rev().find(|h| h.label == "Step one").expect("the control is drawn").rect;
    ((r.x + r.w / 2.0) as i32, (r.y + r.h / 2.0) as i32)
}

#[test]
fn a_right_click_where_the_app_owns_the_button_reaches_the_app_and_the_shell_draws_no_menu_ki_35600() {
    let (mut sh, mut g, log) = open("appmouse-right", true, false);
    let (x, y) = (900, 400);
    sh.handle(&Event::MouseMove(x, y));
    sh.handle(&Event::MouseRight(x, y));
    sh.render(&mut g);
    assert!(sh.context_menu().is_none(), "the shell's own menu is not drawn over the app's picture");
    assert!(!sh.clipboard_picker_open());
    assert_eq!(log.lock().unwrap().clone(), vec!["MouseRight(900, 400)".to_string()], "the app was given the right button");
}

#[test]
fn a_right_click_where_the_app_does_not_own_the_button_opens_the_shells_menu_as_before_ki_35600() {
    let (mut sh, _g, log) = open("appmouse-right-outside", true, false);
    sh.handle(&Event::MouseRight(100, 400));
    assert!(sh.context_menu().is_some(), "away from the picture the shell's menu opens");
    assert!(log.lock().unwrap().is_empty(), "the app is not given it");
    // an app that owns nothing keeps the old behaviour everywhere
    let (mut sh, _g, log) = open("appmouse-right-none", false, false);
    sh.handle(&Event::MouseRight(900, 400));
    assert!(sh.context_menu().is_some());
    assert!(log.lock().unwrap().is_empty());
}

#[test]
fn a_mouse_drag_reaches_an_app_that_takes_it_as_a_fingers_down_moves_and_up_and_is_no_click_ki_41400() {
    let (mut sh, _g, log) = open("appmouse-drag", false, true);
    let (x, y) = control(&sh);
    sh.handle(&Event::MouseMove(x, y));
    sh.handle(&Event::MouseDown(x, y));
    assert!(log.lock().unwrap().is_empty(), "a press on a control that answers at the release does nothing yet");
    for i in 1..=5 {
        sh.handle(&Event::MouseMove(x + 20 * i, y + 4 * i));
    }
    sh.handle(&Event::MouseUp(x + 100, y + 20));
    let got = log.lock().unwrap().clone();
    assert_eq!(got.first().map(String::as_str), Some(format!("Touch(Down, {x}, {y})").as_str()), "the finger comes down where the button went down: {got:?}");
    assert!(got.iter().any(|l| l.starts_with("Touch(Move,")), "the travel is told: {got:?}");
    assert_eq!(got.last().map(String::as_str), Some(format!("Touch(Up, {}, {})", x + 100, y + 20).as_str()), "{got:?}");
    assert!(!got.iter().any(|l| l.starts_with("Row")), "a drag that started on a control is not a click on it: {got:?}");
}

#[test]
fn a_press_and_release_without_travel_is_a_click_and_no_drag_ki_41400() {
    let (mut sh, _g, log) = open("appmouse-tap", false, true);
    let (x, y) = control(&sh);
    sh.handle(&Event::MouseMove(x, y));
    sh.handle(&Event::MouseDown(x, y));
    sh.handle(&Event::MouseMove(x + 2, y + 1));
    sh.handle(&Event::MouseUp(x + 2, y + 1));
    assert_eq!(log.lock().unwrap().clone(), vec!["Row(7)".to_string()], "one click, no finger");
}

#[test]
fn an_app_that_does_not_take_the_mouse_drag_is_given_no_finger_for_it_ki_41400() {
    let (mut sh, _g, log) = open("appmouse-nodrag", false, false);
    sh.handle(&Event::MouseMove(300, 300));
    sh.handle(&Event::MouseDown(300, 300));
    for i in 1..=5 {
        sh.handle(&Event::MouseMove(300 + 20 * i, 300));
    }
    sh.handle(&Event::MouseUp(400, 300));
    assert!(!log.lock().unwrap().iter().any(|l| l.starts_with("Touch")), "{:?}", log.lock().unwrap());
}
