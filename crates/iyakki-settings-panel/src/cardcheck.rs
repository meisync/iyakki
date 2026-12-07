//! Checks the card and row pages share (used by the area crates' tests): nothing overlaps, nothing leaves the screen, every control is big enough, and
//! the keyboard walk (Tab or F6) visits the controls in the order they are drawn.

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::UiEvent;
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;

use crate::SettingsPanel;

/// Every pressed control of the frame is on the screen sideways, at least 20 units each way and overlaps no other control (same action: one control).
pub fn assert_laid_out(l: &DisplayList, size: (u32, u32), what: &str, scroll_action: u32) {
    let hits: Vec<(Rect, u32, String)> = l.ops.iter().filter_map(|o| if let Op::Hit(r, x) = o { (x.action != 0 && x.action != scroll_action).then(|| (*r, x.action, x.name.clone())) } else { None }).collect();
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
            // a whole-row control holds the number buttons of its own row: only a real overlap of two small controls counts
            assert!(ox * oy < 4.0 || a.0.w * a.0.h > 4.0 * b.0.w * b.0.h || b.0.w * b.0.h > 4.0 * a.0.w * a.0.h, "{what} {size:?}: `{}` and `{}` overlap", a.2, b.2);
        }
    }
}

/// An app that shows one panel and asks for the keyboard walk.
pub struct WalkApp<P: SettingsPanel>(pub P);

impl<P: SettingsPanel> UiApp for WalkApp<P> {
    fn id(&self) -> &'static str {
        "settings"
    }
    fn title(&self) -> String {
        "Settings".into()
    }
    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        self.0.event(ev, cx)
    }
    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        self.0.view(canvas, cx)
    }
    fn wants_walk(&self) -> bool {
        true
    }
    fn wants_walk_keys(&self) -> bool {
        true
    }
}

/// The names the Tab walk visits on a tall pane, in order.
pub fn walk_order<P: SettingsPanel>(p: P) -> Vec<String> {
    let mut h = Host::new(WalkApp(p), Look::default(), Arrangement::single(1280, 3000), Box::new(MemDock::knowing(&["settings"])), Box::new(MemWallpaper::default()));
    h.record();
    h.walk_names()
}

/// A tall host for the walk and the Esc checks of one panel.
pub fn walk_host<P: SettingsPanel>(p: P) -> Host<WalkApp<P>> {
    let mut h = Host::new(WalkApp(p), Look::default(), Arrangement::single(1280, 3000), Box::new(MemDock::knowing(&["settings"])), Box::new(MemWallpaper::default()));
    h.record();
    h
}

/// The names of the pressed controls of the frame, in the order they were drawn (the scroll bar is left out).
pub fn control_names(l: &DisplayList) -> Vec<String> {
    l.ops.iter().filter_map(|o| if let Op::Hit(_, x) = o { (x.action != 0 && x.name != "Scroll bar").then(|| x.name.clone()) } else { None }).collect()
}

/// Press the control with this exact name (the first one with an action); false when the frame has none.
pub fn tap_control<P: SettingsPanel>(h: &mut Host<WalkApp<P>>, name: &str) -> bool {
    let l = h.record();
    let found = l.ops.iter().find_map(|o| if let Op::Hit(_, x) = o { (x.name == name && x.action != 0).then_some(x.action) } else { None });
    match found {
        Some(a) => {
            h.event(&UiEvent::Action(a));
            h.record();
            true
        }
        None => false,
    }
}

/// Tab and F6 visit every pressed control of the page, and in the order the page is drawn from the top (a walk that jumps back up is a page whose
/// controls were registered in another order than they were drawn).
pub fn assert_walk_in_draw_order<P: SettingsPanel>(p: P, what: &str) {
    let mut h = walk_host(p);
    let l = h.record();
    let order = h.walk_names();
    assert!(!order.is_empty(), "{what}: the walk visits nothing");
    // the walk may also stop on a card's name or a heading (a hit with no action of its own), so every named hit is a place
    // (a page may name two places alike, a fact row and a switch row: the one with an action is the stop)
    let mut at: Vec<(f32, f32, String)> = l.ops.iter().filter_map(|o| if let Op::Hit(r, x) = o { (x.action != 0).then(|| (r.y, r.x, x.name.clone())) } else { None }).collect();
    at.extend(l.ops.iter().filter_map(|o| if let Op::Hit(r, x) = o { (x.action == 0).then(|| (r.y, r.x, x.name.clone())) } else { None }));
    // two hits of one card (its name and its state line) share one action and are one stop of the walk
    let covered: Vec<u32> = l.ops.iter().filter_map(|o| if let Op::Hit(_, x) = o { order.contains(&x.name).then_some(x.action) } else { None }).collect();
    for o in &l.ops {
        if let Op::Hit(_, x) = o {
            if x.action != 0 && x.name != "Scroll bar" {
                assert!(covered.contains(&x.action), "{what}: the walk skips \"{}\": {order:?}", x.name);
            }
        }
    }
    let mut last = f32::MIN;
    for n in &order {
        let y = at.iter().find(|(_, _, x)| x == n).map(|(y, _, _)| *y).unwrap_or_else(|| panic!("{what}: the walk names \"{n}\" which is not drawn"));
        assert!(y + 1.0 >= last, "{what}: the walk goes back up at \"{n}\" ({y} after {last}): {order:?}");
        last = y;
    }
}

/// Esc closes an open card menu first (the page stays), and only the next Esc leaves the page.
pub fn assert_esc_closes_menu_first<P: SettingsPanel>(p: P, menu: &str, what: &str) {
    let mut h = walk_host(p);
    let before = control_names(&h.record());
    assert!(tap_control(&mut h, menu), "{what}: no control \"{menu}\" in {before:?}");
    let open = control_names(&h.record());
    let added: Vec<String> = open.iter().filter(|n| !before.contains(n)).cloned().collect();
    assert!(!added.is_empty(), "{what}: opening \"{menu}\" shows no menu items");
    assert_eq!(h.event(&UiEvent::Key(iyakki_ui_sdk::event::UiKey::Esc)), Flow::Stay, "{what}: Esc with a menu open must only close the menu");
    let after = control_names(&h.record());
    assert!(!after.iter().any(|n| added.contains(n)), "{what}: the menu is still open after Esc: {added:?}");
    assert_eq!(h.event(&UiEvent::Key(iyakki_ui_sdk::event::UiKey::Esc)), Flow::Back, "{what}: the second Esc leaves the page");
}
