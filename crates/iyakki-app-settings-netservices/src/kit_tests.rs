//! What the page tests share: a `UiApp` that shows one `SettingsPanel` the way the Settings host will (so the panel is drawn and driven through the real
//! `Host`), finding a control by its name in the recorded frame and sending its action, the sizes, and a check that a frame stays inside its pane.

use iyakki_settings_panel::SettingsPanel;
use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;

/// The five sizes every page is drawn at: phone, tablet, laptop, small laptop and a square window.
pub const SIZES: [(u32, u32); 5] = [(360, 740), (800, 480), (1280, 720), (1024, 600), (480, 600)];
/// A pane tall enough that the whole page is on it (so every control is in the recorded frame).
pub const TALL: (u32, u32) = (1280, 3000);

pub struct PanelApp<P: SettingsPanel> {
    pub p: P,
}

impl<P: SettingsPanel> UiApp for PanelApp<P> {
    fn id(&self) -> &'static str {
        "settings"
    }
    fn title(&self) -> String {
        self.p.title()
    }
    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        self.p.event(ev, cx)
    }
    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        self.p.view(canvas, cx)
    }
}

pub fn host<P: SettingsPanel>(p: P, size: (u32, u32)) -> Host<PanelApp<P>> {
    Host::new(PanelApp { p }, Look::default(), Arrangement::single(size.0, size.1), Box::new(MemDock::knowing(&["settings"])), Box::new(MemWallpaper::default()))
}

/// The action of the first control (action not 0) whose name is exactly `name` in this frame.
pub fn action_of(l: &DisplayList, name: &str) -> Option<u32> {
    l.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == name && h.action != 0).then_some(h.action) } else { None })
}

/// The same, for a name that starts with `prefix` (the long sentences of the page).
pub fn action_starting(l: &DisplayList, prefix: &str) -> Option<u32> {
    l.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name.starts_with(prefix) && h.action != 0).then_some(h.action) } else { None })
}

pub fn has_text(l: &DisplayList, part: &str) -> bool {
    l.ops.iter().any(|o| match o {
        Op::Hit(_, h) => h.name.contains(part),
        _ => false,
    }) || l.texts().iter().any(|t| t.contains(part))
}

/// Draw, find the control by name and tap it (the action the real tap would be told). Panics when there is no such control.
pub fn tap<P: SettingsPanel>(h: &mut Host<PanelApp<P>>, name: &str) {
    let l = h.record();
    let a = action_of(&l, name).unwrap_or_else(|| panic!("no control named {name:?}; the frame has: {:?}", names(&l)));
    h.event(&UiEvent::Action(a));
}

pub fn tap_starting<P: SettingsPanel>(h: &mut Host<PanelApp<P>>, prefix: &str) {
    let l = h.record();
    let a = action_starting(&l, prefix).unwrap_or_else(|| panic!("no control starting {prefix:?}; the frame has: {:?}", names(&l)));
    h.event(&UiEvent::Action(a));
}

pub fn key<P: SettingsPanel>(h: &mut Host<PanelApp<P>>, c: char) -> Flow {
    h.record();
    h.event(&UiEvent::Key(UiKey::Char(c)))
}

pub fn press<P: SettingsPanel>(h: &mut Host<PanelApp<P>>, k: UiKey) -> Flow {
    h.record();
    h.event(&UiEvent::Key(k))
}

pub fn type_text<P: SettingsPanel>(h: &mut Host<PanelApp<P>>, t: &str) {
    h.event(&UiEvent::Text(t.to_string()));
}

pub fn names(l: &DisplayList) -> Vec<String> {
    l.ops.iter().filter_map(|o| if let Op::Hit(_, h) = o { Some(h.name.clone()) } else { None }).collect()
}

/// Every pressed control of the frame is big enough for a finger (at least 20 units each way: the skin's smallest target is larger).
pub fn big_enough(l: &DisplayList) -> bool {
    l.ops.iter().all(|o| match o {
        Op::Hit(r, h) if h.action != 0 => r.w >= 20.0 && r.h >= 20.0,
        _ => true,
    })
}

/// One step of filling a form: type text into the field, leave it as it is, or turn a choice `n` places to the right. Each step ends with Enter, which
/// moves to the next field and saves on the last one.
pub enum F {
    T(&'static str),
    S,
    C(usize),
}

pub fn fill<P: SettingsPanel>(h: &mut Host<PanelApp<P>>, steps: &[F]) {
    for s in steps {
        match s {
            F::T(t) => type_text(h, t),
            F::C(n) => {
                for _ in 0..*n {
                    press(h, UiKey::Right);
                }
            }
            F::S => {}
        }
        press(h, UiKey::Enter);
    }
}

/// A host at this size and text size factor.
pub fn scaled<P: SettingsPanel>(p: P, size: (u32, u32), scale: f32) -> Host<PanelApp<P>> {
    let mut h = host(p, size);
    h.text_scale = scale;
    h.resize(size.0 as f32, size.1 as f32);
    h
}

/// The page, and with `form_key` pressed also its form, drawn at the five sizes and at text 1x and 3x: the words are there and every control is big enough.
pub fn at_every_size<P: SettingsPanel>(make: &dyn Fn() -> P, words: &[&str], form_key: Option<char>) {
    for size in SIZES {
        for scale in [1.0, 3.0] {
            let mut h = scaled(make(), size, scale);
            let l = h.record();
            for w in words {
                assert!(has_text(&l, w), "{size:?} text {scale}x: no {w:?} in {:?}", names(&l));
            }
            assert!(big_enough(&l), "{size:?} text {scale}x");
            if let Some(k) = form_key {
                key(&mut h, k);
                let f = h.record();
                assert!(!f.ops.is_empty() && big_enough(&f), "{size:?} text {scale}x: the form");
            }
        }
    }
}

/// The touch helper of the SDK over the panel: a finger on every control of the first frame, at the five sizes and text 1x and 3x.
pub fn touchable<P: SettingsPanel>(make: &dyn Fn() -> P) {
    iyakki_ui_sdk::touchcheck::assert_touchable(&|| PanelApp { p: make() });
}
