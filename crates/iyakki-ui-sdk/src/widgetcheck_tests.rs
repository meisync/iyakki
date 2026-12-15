//! Helpers shared by the tests of the shared widgets (form rows, dialogs, tabs, stat cards, icons): draw at the five sizes and at text
//! 1x and 3x, and check what every drawing must keep: each control has a name, stays inside the area and is big enough to press.

use crate::canvas::{Canvas, Role};
use crate::geom::Rect;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::look::Look;
use crate::size::Metrics;
use crate::theme::Theme;

/// Width, height, touch: a phone, a tall phone, a small window, a desktop pane, a large screen.
pub(crate) const SIZES: [(f32, f32, bool); 5] = [(320.0, 480.0, true), (360.0, 740.0, true), (800.0, 480.0, false), (1280.0, 720.0, false), (1600.0, 900.0, false)];
/// Text size factors every widget is checked at.
pub(crate) const SCALES: [f32; 2] = [1.0, 3.0];

pub(crate) fn metrics(w: f32, h: f32, touch: bool, scale: f32) -> Metrics {
    Metrics::new(w, h, 1.0, scale, touch)
}

/// Draw with `f` on a recording canvas of the given size.
pub(crate) fn record(w: f32, h: f32, touch: bool, scale: f32, f: &mut dyn FnMut(&mut dyn Canvas, &Theme, &Metrics, Rect)) -> DisplayList {
    let th = Look::default().theme;
    let m = metrics(w, h, touch, scale);
    let mut c = ListCanvas::new(w, h);
    f(&mut c, &th, &m, Rect::new(0.0, 0.0, w, h));
    c.finish()
}

pub(crate) fn hits(d: &DisplayList) -> Vec<(Rect, crate::canvas::Hit)> {
    d.ops.iter().filter_map(|o| if let Op::Hit(r, h) = o { Some((*r, h.clone())) } else { None }).collect()
}

pub(crate) fn hit_named(d: &DisplayList, name: &str) -> (Rect, crate::canvas::Hit) {
    hits(d).into_iter().find(|(_, h)| h.name == name).unwrap_or_else(|| panic!("no control named {name:?} in {:?}", d.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>()))
}

pub(crate) fn action_named(d: &DisplayList, name: &str) -> u32 {
    hit_named(d, name).1.action
}

/// The list without the regions that are not wholly inside `area` (a field scrolled out of the window of a dialog body).
pub(crate) fn visible_only(d: &DisplayList, area: Rect) -> DisplayList {
    let mut v = d.clone();
    v.ops.retain(|o| match o {
        Op::Hit(r, _) => r.x >= area.x - 0.5 && r.y >= area.y - 0.5 && r.right() <= area.right() + 0.5 && r.bottom() <= area.bottom() + 0.5,
        _ => true,
    });
    v
}

/// The list without what a clip hides: a region or a shape that is not wholly inside the clip it was drawn in (a field scrolled out of the window of a
/// dialog body) is neither seen nor reachable, so the containment checks leave it out. Names are still checked for the ones that stay.
pub(crate) fn unscrolled(d: &DisplayList) -> DisplayList {
    let mut stack: Vec<Rect> = Vec::new();
    let mut v = d.clone();
    v.ops.retain(|o| {
        match o {
            Op::PushClip(r) => stack.push(*r),
            Op::PopClip => {
                stack.pop();
            }
            Op::Hit(r, _) | Op::Rect(r, _) | Op::RoundRect(r, _, _) | Op::Outline(r, _, _, _) => {
                // inside every clip that holds it (a caret in a box that is itself scrolled out of the window is hidden too)
                return stack.iter().all(|c| r.x >= c.x - 0.5 && r.y >= c.y - 0.5 && r.right() <= c.right() + 0.5 && r.bottom() <= c.bottom() + 0.5);
            }
            _ => {}
        }
        true
    });
    v
}

/// Every region has a name and lies inside the area; every region a person presses is at least the smallest target high. Returns how many.
pub(crate) fn check_hits(d: &DisplayList, area: Rect, m: &Metrics, who: &str) -> usize {
    let d = &unscrolled(d);
    let mut n = 0;
    for (r, h) in hits(d) {
        n += 1;
        assert!(!h.name.trim().is_empty(), "{who}: a control has no name at {}x{}", area.w, area.h);
        assert!(
            r.x >= area.x - 0.5 && r.y >= area.y - 0.5 && r.right() <= area.right() + 0.5 && r.bottom() <= area.bottom() + 0.5,
            "{who}: {:?} outside at {}x{} text {}: {r:?}",
            h.name,
            area.w,
            area.h,
            m.text_scale
        );
        if matches!(h.role, Role::Button | Role::Tab | Role::Field | Role::ListItem | Role::Link) {
            assert!(r.h >= m.min_target() - 0.5, "{who}: {:?} only {} high at {}x{} text {}", h.name, r.h, area.w, area.h, m.text_scale);
        }
    }
    n
}

/// Every drawn shape lies inside the area.
pub(crate) fn check_ink_inside(d: &DisplayList, area: Rect, who: &str) {
    for o in &unscrolled(d).ops {
        let r = match o {
            Op::Rect(r, _) | Op::RoundRect(r, _, _) | Op::Outline(r, _, _, _) => *r,
            _ => continue,
        };
        assert!(r.x >= area.x - 0.5 && r.y >= area.y - 0.5 && r.right() <= area.right() + 0.5 && r.bottom() <= area.bottom() + 0.5, "{who}: ink outside at {}x{}: {r:?}", area.w, area.h);
    }
}
