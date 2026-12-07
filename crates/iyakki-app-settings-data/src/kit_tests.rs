//! What the page tests share: a `UiApp` that shows one `SettingsPanel` the way the Settings host will (so the panel is drawn and driven through the real
//! `Host`), finding a control by its name in the recorded frame and sending its action, filling a form, the sizes, and a check that a secret is nowhere in
//! a frame.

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

pub type H<P> = Host<PanelApp<P>>;

pub fn host<P: SettingsPanel>(p: P, size: (u32, u32)) -> H<P> {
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
        // a long sentence of a dialog or a form note is drawn as several wrapped lines: read them as one
        || l.texts().join(" ").split_whitespace().collect::<Vec<_>>().join(" ").contains(&part.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// Draw, find the control by name and tap it (the action the real tap would be told). Panics when there is no such control.
pub fn tap<P: SettingsPanel>(h: &mut H<P>, name: &str) {
    let l = h.record();
    let a = action_of(&l, name).unwrap_or_else(|| panic!("no control named {name:?}; the frame has: {:?}", names(&l)));
    h.event(&UiEvent::Action(a));
}

pub fn key<P: SettingsPanel>(h: &mut H<P>, c: char) -> Flow {
    h.record();
    h.event(&UiEvent::Key(UiKey::Char(c)))
}

pub fn press<P: SettingsPanel>(h: &mut H<P>, k: UiKey) -> Flow {
    h.record();
    h.event(&UiEvent::Key(k))
}

pub fn type_text<P: SettingsPanel>(h: &mut H<P>, t: &str) {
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

/// Fill the open form field by field: each value replaces what the field holds (None keeps it), Enter goes on; Enter on the last field saves.
pub fn fill<P: SettingsPanel>(h: &mut H<P>, values: &[Option<&str>]) {
    h.record();
    for v in values {
        if let Some(t) = v {
            for _ in 0..80 {
                h.event(&UiEvent::Key(UiKey::Backspace));
            }
            if !t.is_empty() {
                h.event(&UiEvent::Text((*t).to_string()));
            }
        }
        h.event(&UiEvent::Key(UiKey::Enter));
    }
    h.record();
}

/// Fill a form again after it was refused (the keyboard is still on its last field: Tab wraps to the first).
pub fn fill_again<P: SettingsPanel>(h: &mut H<P>, values: &[Option<&str>]) {
    h.record();
    h.event(&UiEvent::Key(UiKey::Tab));
    fill(h, values);
}

/// Everything a screen reader or a log could see of a frame: every drawn text, every hit name and the Debug text of the whole list.
pub fn everything(l: &DisplayList) -> String {
    format!("{}\n{:?}", l.texts().join("\n"), l)
}

/// Draw the panel at every size at text scale 1 and 3: something is drawn and every pressed control is big enough.
pub fn draw_at_all_sizes<P: SettingsPanel>(make: &dyn Fn() -> P) {
    for size in SIZES {
        for scale in [1.0f32, 3.0] {
            let mut h = host(make(), size);
            h.text_scale = scale;
            let l = h.record();
            assert!(l.ops.len() > 5, "nothing drawn at {size:?} text {scale}");
            assert!(big_enough(&l), "a pressed control is too small at {size:?} text {scale}");
        }
    }
}

/// A host at this size and text size factor.
pub fn scaled<P: SettingsPanel>(p: P, size: (u32, u32), scale: f32) -> H<P> {
    let mut h = host(p, size);
    h.text_scale = scale;
    h.resize(size.0 as f32, size.1 as f32);
    h
}

/// Every pressed control stays on the screen sideways, is big enough for a finger, and no two controls of different actions overlap.
pub fn assert_laid_out<P: SettingsPanel>(h: &mut H<P>, size: (u32, u32), what: &str) {
    let l = h.record();
    let hits: Vec<(iyakki_ui_sdk::geom::Rect, u32, String)> = l.ops.iter().filter_map(|o| if let Op::Hit(r, x) = o { (x.action != 0 && x.action != 100).then(|| (*r, x.action, x.name.clone())) } else { None }).collect();
    for (r, _, n) in &hits {
        assert!(r.x >= -0.5 && r.x + r.w <= size.0 as f32 + 0.5, "{what} {size:?}: {n} runs off the side: {r:?}");
        assert!(r.w >= 20.0 && r.h >= 20.0, "{what} {size:?}: {n} is too small");
    }
    for (i, a) in hits.iter().enumerate() {
        for b in hits.iter().skip(i + 1) {
            if a.1 == b.1 {
                continue;
            }
            let ox = (a.0.right().min(b.0.right()) - a.0.x.max(b.0.x)).max(0.0);
            let oy = (a.0.bottom().min(b.0.bottom()) - a.0.y.max(b.0.y)).max(0.0);
            assert!(ox * oy < 4.0, "{what} {size:?}: `{}` and `{}` overlap", a.2, b.2);
        }
    }
}

/// The action of the first control whose name starts with `prefix`.
pub fn tap_starting<P: SettingsPanel>(h: &mut H<P>, prefix: &str) {
    let l = h.record();
    let a = l.ops.iter().find_map(|o| if let Op::Hit(_, x) = o { (x.name.starts_with(prefix) && x.action != 0).then_some(x.action) } else { None }).unwrap_or_else(|| panic!("no control starting {prefix:?}; the frame has: {:?}", names(&l)));
    h.event(&UiEvent::Action(a));
}
