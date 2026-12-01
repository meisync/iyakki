//! Shared by the `touch_*_tests.rs` files (F-SDK-440): a small app around one widget, and a rig that drives it with raw finger pointers through
//! `Host::pointer` (the real path: pointer -> recogniser -> gesture and action -> app), then redraws so the next touch resolves on the new frame.

use crate::app::{Flow, UiApp};
use crate::canvas::Canvas;
use crate::cx::UiCx;
use crate::desktop::{Arrangement, MemDock, MemWallpaper};
use crate::event::{Gesture, Phase, Pointer, UiEvent};
use crate::host::Host;
use crate::list::{DisplayList, Op};
use crate::look::Look;
use crate::widgetcheck_tests::SIZES;

/// Every size of the widget tests with touch metrics, at text 1x and 3x: (width, height, text scale).
pub(crate) fn configs() -> Vec<(f32, f32, f32)> {
    SIZES.iter().flat_map(|&(w, h, _)| [1.0f32, 3.0].map(move |s| (w, h, s))).collect()
}

pub(crate) struct Probe<S> {
    pub s: S,
    pub on: fn(&mut S, &UiEvent),
    pub paint: fn(&mut S, &mut dyn Canvas, &UiCx),
    pub keyboard: fn(&S) -> bool,
    /// The actions the app was told, the gestures, and the raw pointers, in order.
    pub actions: Vec<u32>,
    pub gestures: Vec<Gesture>,
    pub pointers: usize,
}

impl<S> UiApp for Probe<S> {
    fn id(&self) -> &'static str {
        "touch-probe"
    }
    fn title(&self) -> String {
        "Touch probe".into()
    }
    fn wants_keyboard(&self) -> bool {
        (self.keyboard)(&self.s)
    }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match ev {
            UiEvent::Action(a) => self.actions.push(*a),
            UiEvent::Gesture(g) => self.gestures.push(*g),
            UiEvent::Pointer(_) => self.pointers += 1,
            _ => {}
        }
        (self.on)(&mut self.s, ev);
        Flow::Stay
    }
    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        (self.paint)(&mut self.s, c, cx)
    }
}

pub(crate) struct Rig<S> {
    pub h: Host<Probe<S>>,
    pub t: u64,
    pub frame: DisplayList,
    pub w: f32,
    pub hgt: f32,
}

impl<S> Rig<S> {
    pub fn new(s: S, on: fn(&mut S, &UiEvent), paint: fn(&mut S, &mut dyn Canvas, &UiCx), keyboard: fn(&S) -> bool, (w, h, scale): (f32, f32, f32)) -> Rig<S> {
        let app = Probe { s, on, paint, keyboard, actions: Vec::new(), gestures: Vec::new(), pointers: 0 };
        let mut host = Host::new(app, Look::default(), Arrangement::single(w as u32, h as u32), Box::new(MemDock::default()), Box::new(MemWallpaper::default()));
        host.touch = true;
        host.text_scale = scale;
        host.resize(w, h);
        let frame = host.record();
        Rig { h: host, t: 1000, frame, w, hgt: h }
    }

    pub fn s(&self) -> &S {
        &self.h.app.s
    }

    pub fn actions(&self) -> &[u32] {
        &self.h.app.actions
    }

    pub fn gestures(&self) -> &[Gesture] {
        &self.h.app.gestures
    }

    /// Forget what was logged (not the widget's state).
    pub fn clear_log(&mut self) {
        self.h.app.actions.clear();
        self.h.app.gestures.clear();
        self.h.app.pointers = 0;
    }

    pub fn redraw(&mut self) {
        self.frame = self.h.record();
    }

    /// Whether a control with this name is in the last frame and wholly inside the pane (one scrolled out of a window cannot be tapped).
    pub fn has(&self, name: &str) -> bool {
        self.frame.ops.iter().any(|o| matches!(o, Op::Hit(r, h) if h.name == name && r.x >= -0.5 && r.y >= -0.5 && r.right() <= self.w + 0.5 && r.bottom() <= self.hgt + 0.5))
    }

    /// The centre of the control with this name in the last frame.
    pub fn at(&self, name: &str) -> (f32, f32) {
        self.frame
            .ops
            .iter()
            .find_map(|o| if let Op::Hit(r, h) = o { (h.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None })
            .unwrap_or_else(|| panic!("no control named {name:?} at {}x{}: {:?}", self.w, self.hgt, self.frame.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>()))
    }

    pub fn action_of(&self, name: &str) -> u32 {
        self.frame.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == name).then_some(h.action) } else { None }).unwrap_or_else(|| panic!("no control named {name:?}"))
    }

    fn ptr(&mut self, id: u32, phase: Phase, x: f32, y: f32, dt: u64) -> Flow {
        self.t += dt;
        self.h.pointer(Pointer { id, x, y, phase, t_ms: self.t })
    }

    pub fn down(&mut self, x: f32, y: f32) {
        self.t += 1000;
        self.ptr(1, Phase::Down, x, y, 0);
    }

    pub fn mv(&mut self, x: f32, y: f32) {
        self.ptr(1, Phase::Move, x, y, 10);
    }

    pub fn up(&mut self, x: f32, y: f32) {
        self.ptr(1, Phase::Up, x, y, 10);
        self.redraw();
    }

    pub fn cancel(&mut self, x: f32, y: f32) {
        self.ptr(1, Phase::Cancel, x, y, 10);
        self.redraw();
    }

    /// A quick touch of one finger that stays put.
    pub fn tap(&mut self, x: f32, y: f32) {
        self.down(x, y);
        self.up(x, y);
    }

    pub fn tap_named(&mut self, name: &str) {
        let (x, y) = self.at(name);
        self.tap(x, y);
    }

    /// A touch that slides `slop` units sideways before it lifts (the finger wobbles).
    pub fn tap_with_slop(&mut self, x: f32, y: f32, slop: f32) {
        self.down(x, y);
        self.mv(x + slop, y);
        self.up(x + slop, y);
    }

    /// A drag in ten steps, slow enough for no swipe.
    pub fn drag(&mut self, from: (f32, f32), to: (f32, f32)) {
        self.down(from.0, from.1);
        for i in 1..=10 {
            let f = i as f32 / 10.0;
            self.t += 60;
            self.h.pointer(Pointer { id: 1, x: from.0 + (to.0 - from.0) * f, y: from.1 + (to.1 - from.1) * f, phase: Phase::Move, t_ms: self.t });
        }
        self.t += 60;
        self.h.pointer(Pointer { id: 1, x: to.0, y: to.1, phase: Phase::Up, t_ms: self.t });
        self.redraw();
    }

    /// Hold still for the long-press time, then lift.
    pub fn long_press(&mut self, x: f32, y: f32) {
        self.down(x, y);
        self.t += 600;
        self.h.tick(self.t);
        self.ptr(1, Phase::Up, x, y, 10);
        self.redraw();
    }

    /// Two fingers: both down, move apart, both up.
    pub fn pinch(&mut self, at: (f32, f32)) {
        self.t += 1000;
        self.ptr(1, Phase::Down, at.0 - 20.0, at.1, 0);
        self.ptr(2, Phase::Down, at.0 + 20.0, at.1, 5);
        for i in 1..=5 {
            let d = 20.0 + 10.0 * i as f32;
            self.ptr(1, Phase::Move, at.0 - d, at.1, 10);
            self.ptr(2, Phase::Move, at.0 + d, at.1, 10);
        }
        self.ptr(2, Phase::Up, at.0 + 70.0, at.1, 10);
        self.ptr(1, Phase::Up, at.0 - 70.0, at.1, 10);
        self.redraw();
    }
}
