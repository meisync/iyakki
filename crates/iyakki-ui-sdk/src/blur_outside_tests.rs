//! KI-50904 (Pi 5, 2026-12-20): a text box that has the keys kept them whatever was pressed outside it (the list of chats' "Filter chats" box stayed stuck).
//! The shared rule lives in `Host`: a press (mouse, or a finger that comes down) that lands outside every text box of the last frame tells an app that has
//! a text box in focus (`wants_keyboard`) to let go of it (`UiApp::blur_text`); a press on a text box leaves the choice to the app, and an app with no box
//! in focus is never told. To remove: this file, its `mod` line, `UiApp::blur_text` and `Host::blur_outside`.

use std::cell::Cell;
use std::rc::Rc;

use crate::app::{Flow, UiApp};
use crate::canvas::{Canvas, Hit, Role};
use crate::cx::UiCx;
use crate::desktop::{Arrangement, MemDock, MemWallpaper};
use crate::event::{Phase, UiEvent};
use crate::host::Host;
use crate::look::Look;
use crate::geom::Rect;

/// One text box at the top left and one button; the box has the keys while `focus` is set.
struct Box1 {
    focus: Rc<Cell<bool>>,
    blurs: Rc<Cell<u32>>,
}

impl UiApp for Box1 {
    fn id(&self) -> &'static str {
        "box1"
    }
    fn title(&self) -> String {
        "Box".into()
    }
    fn wants_keyboard(&self) -> bool {
        self.focus.get()
    }
    fn blur_text(&mut self) {
        self.blurs.set(self.blurs.get() + 1);
        self.focus.set(false);
    }
    fn event(&mut self, ev: &UiEvent, _: &mut UiCx) -> Flow {
        if let UiEvent::Action(1) = ev {
            self.focus.set(true);
        }
        Flow::Stay
    }
    fn view(&mut self, c: &mut dyn Canvas, _: &UiCx) {
        c.hit(Rect::new(10.0, 10.0, 100.0, 30.0), Hit { action: 1, name: "Box".into(), role: Role::Field, state: 0, value: String::new() }.focused(self.focus.get()));
        c.hit(Rect::new(10.0, 60.0, 100.0, 30.0), Hit { action: 2, name: "Go".into(), role: Role::Button, state: 0, value: String::new() });
    }
}

fn host() -> (Host<Box1>, Rc<Cell<bool>>, Rc<Cell<u32>>) {
    let (focus, blurs) = (Rc::new(Cell::new(false)), Rc::new(Cell::new(0)));
    let mut h = Host::new(Box1 { focus: focus.clone(), blurs: blurs.clone() }, Look::default(), Arrangement::single(300, 300), Box::new(MemDock::knowing(&[])), Box::new(MemWallpaper::default()));
    h.record();
    (h, focus, blurs)
}

#[test]
fn a_mouse_press_outside_every_text_box_lets_go_of_the_box_that_has_the_keys() {
    for (x, y, what) in [(20.0, 70.0, "on a button"), (200.0, 200.0, "on the empty area")] {
        let (mut h, focus, blurs) = host();
        h.mouse(20.0, 20.0, Phase::Down, 0);
        h.mouse(20.0, 20.0, Phase::Up, 50);
        assert!(focus.get(), "a tap on the box gives it the keys");
        assert_eq!(blurs.get(), 0, "a press on the box itself never blurs it");
        h.mouse(x, y, Phase::Down, 100);
        assert!(!focus.get() && blurs.get() == 1, "{what}: the box let go ({} blurs)", blurs.get());
    }
}

#[test]
fn a_finger_that_comes_down_outside_the_box_does_the_same_and_an_app_with_no_box_in_focus_is_never_told() {
    let (mut h, focus, blurs) = host();
    h.mouse(20.0, 70.0, Phase::Down, 0);
    assert_eq!(blurs.get(), 0, "no box has the keys: nothing to let go of");
    focus.set(true);
    h.finger(200.0, 200.0, Phase::Down, 100);
    assert!(!focus.get() && blurs.get() == 1, "a finger on the empty area");
    focus.set(true);
    h.finger(20.0, 20.0, Phase::Down, 200);
    assert!(focus.get() && blurs.get() == 1, "a finger on the box keeps it");
}
