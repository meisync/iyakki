//! Alpha.14 lane set-nav (tests first): a `TreeView` with `side_nav` looks like the Ubuntu Settings list. Icons before the names, a thin line between the
//! groups and no group rows, the chosen page on a rounded highlight, only icons when the panel is narrow, Up and Down that skip the group rows, and no
//! overlap at text 1x and 3x on a phone and a laptop pane.

use crate::canvas::{Hit, Role};
use crate::event::UiKey;
use crate::geom::Rect;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::listview::Select;
use crate::look::Look;
use crate::path::Seg;
use crate::size::Metrics;
use crate::treeview::*;

fn nav() -> TreeView {
    let mut t = TreeView::new(900, Select::Single);
    t.side_nav = true;
    t.set_roots(vec![
        Node::branch("g1", "Connectivity", vec![Node::leaf("wifi", "Wi-Fi").with_icon("wifi"), Node::leaf("net", "Network").with_icon("network")]),
        Node::branch("g2", "Hardware", vec![Node::leaf("disp", "Displays").with_icon("display"), Node::leaf("snd", "Sound").with_icon("speaker")]),
        Node::branch("g3", "Input", vec![Node::leaf("mouse", "Mouse and Touchpad").with_icon("mouse")]),
    ]);
    t.expand_all();
    t
}

fn draw(t: &mut TreeView, w: f32, h: f32, scale: f32) -> DisplayList {
    let th = Look::default().theme;
    let m = Metrics::new(w, h, 1.0, scale, w < 500.0);
    let mut c = ListCanvas::new(w, h);
    t.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, w, h));
    c.finish()
}

fn items(d: &DisplayList) -> Vec<(Rect, Hit)> {
    d.ops.iter().filter_map(|o| if let Op::Hit(r, h) = o { (h.role == Role::ListItem).then(|| (*r, h.clone())) } else { None }).collect()
}

fn path_x(segs: &[Seg]) -> (f32, f32) {
    let xs: Vec<f32> = segs
        .iter()
        .flat_map(|s| match *s {
            Seg::Move(x, _) | Seg::Line(x, _) => vec![x],
            Seg::Quad(a, _, x, _) => vec![a, x],
            Seg::Cubic(a, _, b, _, x, _) => vec![a, b, x],
            Seg::Close => vec![],
        })
        .collect();
    (xs.iter().cloned().fold(f32::MAX, f32::min), xs.iter().cloned().fold(f32::MIN, f32::max))
}

#[test]
fn a_side_nav_lists_only_pages_and_a_thin_line_divides_the_groups() {
    let mut t = nav();
    let d = draw(&mut t, 300.0, 600.0, 1.0);
    let names: Vec<String> = items(&d).into_iter().map(|(_, h)| h.name).collect();
    assert_eq!(names, ["Wi-Fi", "Network", "Displays", "Sound", "Mouse and Touchpad"], "no group row is listed");
    let lines = d.ops.iter().filter(|o| matches!(o, Op::Rect(r, _) if r.h <= 3.0 && r.w > 100.0)).count();
    assert_eq!(lines, 2, "one thin line between each two groups and none above the first");
}

#[test]
fn each_page_has_its_icon_before_its_name_and_it_never_touches_the_name() {
    for (w, scale) in [(300.0, 1.0), (360.0, 3.0), (1280.0, 1.0)] {
        let mut t = nav();
        let d = draw(&mut t, w, 2400.0, scale);
        for (r, h) in items(&d) {
            let icon = d.ops.iter().find_map(|o| if let Op::Path { segs, .. } = o { let (x0, x1) = path_x(segs); (x0 >= r.x && x1 <= r.right()).then_some((x0, x1)) } else { None });
            let (x0, x1) = icon.unwrap_or_else(|| panic!("{:?} has an icon at {w} text {scale}", h.name));
            let label = d.ops.iter().find_map(|o| if let Op::Text { x, y, text, .. } = o { (r.contains(*x + 0.5, *y + 1.0) && h.name.starts_with(text.trim_end_matches('\u{2026}'))).then_some(*x) } else { None });
            if w == 360.0 && scale == 3.0 {
                // at text 3x the panel is under ten text sizes wide: icons only, the name stays as the accessible name
                assert!(label.is_none(), "{:?}: no word is drawn when the panel is too narrow for words", h.name);
                continue;
            }
            let lx = label.unwrap_or_else(|| panic!("{:?} has its name at {w} text {scale}", h.name));
            assert!(x1 + 1.0 <= lx, "{:?}: the icon (to {x1}) ends before the name (from {lx}) at {w} text {scale}", h.name);
            assert!(x0 >= r.x, "{:?}: the icon is inside its row", h.name);
        }
    }
}

#[test]
fn rows_do_not_overlap_at_the_sizes_and_the_text_scales() {
    for (w, h, scale) in [(1280.0, 720.0, 1.0), (1280.0, 720.0, 3.0), (360.0, 740.0, 1.0), (360.0, 740.0, 3.0)] {
        let mut t = nav();
        let d = draw(&mut t, w, h, scale);
        let rows = items(&d);
        assert!(!rows.is_empty(), "rows at {w}x{h} text {scale}");
        for (i, (a, ha)) in rows.iter().enumerate() {
            assert!(a.right() <= w + 0.5 && a.bottom() <= h + 0.5, "{:?} is inside the pane at {w}x{h} text {scale}", ha.name);
            for (b, hb) in rows.iter().skip(i + 1) {
                let (ox, oy) = (a.right().min(b.right()) - a.x.max(b.x), a.bottom().min(b.bottom()) - a.y.max(b.y));
                assert!(!(ox > 1.0 && oy > 1.0), "{:?} covers {:?} at {w}x{h} text {scale}", ha.name, hb.name);
            }
        }
    }
}

#[test]
fn the_chosen_page_sits_on_a_rounded_highlight() {
    let mut t = nav();
    t.set_in_use(Some("disp"));
    assert!(t.select("disp"));
    let d = draw(&mut t, 300.0, 600.0, 1.0);
    let th = Look::default().theme;
    let (r, _) = items(&d).into_iter().find(|(_, h)| h.name == "Displays").unwrap();
    let round = d.ops.iter().any(|o| matches!(o, Op::RoundRect(rr, rad, c) if *rad >= 4.0 && *c == th.card_sel && rr.x >= r.x - 0.5 && rr.right() <= r.right() + 0.5 && (rr.y - r.y).abs() < 2.0));
    assert!(round, "a rounded highlight in the chosen colour sits on the row: {:?}", d.ops.iter().filter(|o| matches!(o, Op::RoundRect(..))).collect::<Vec<_>>());
}

#[test]
fn up_and_down_walk_the_pages_and_skip_the_group_rows() {
    let mut t = nav();
    t.cursor_to_first_leaf();
    let mut seen = vec![t.cursor_id().unwrap()];
    for _ in 0..4 {
        t.key(UiKey::Down);
        seen.push(t.cursor_id().unwrap());
    }
    assert_eq!(seen, ["wifi", "net", "disp", "snd", "mouse"], "Down goes page to page across the groups");
    for _ in 0..4 {
        t.key(UiKey::Up);
    }
    assert_eq!(t.cursor_id().as_deref(), Some("wifi"), "Up comes back the same way and stops at the first page");
    t.key(UiKey::Up);
    assert_eq!(t.cursor_id().as_deref(), Some("wifi"), "Up at the top stays on the first page, not on a group row");
    t.key(UiKey::Down);
    t.key(UiKey::Enter);
    assert_eq!(t.take_activated().as_deref(), Some("net"), "Enter opens the page under the cursor");
}

#[test]
fn a_narrow_panel_shows_only_the_icons_and_keeps_the_names_for_a_screen_reader() {
    let mut t = nav();
    let d = draw(&mut t, 64.0, 600.0, 1.0);
    let rows = items(&d);
    assert_eq!(rows.len(), 5, "every page is still a row");
    assert!(rows.iter().any(|(_, h)| h.name == "Wi-Fi"), "the name is the row's accessible name");
    assert!(!d.ops.iter().any(|o| matches!(o, Op::Text { text, .. } if text.contains("Wi-Fi"))), "no word is drawn");
    let icons = d.ops.iter().filter(|o| matches!(o, Op::Path { .. })).count();
    assert!(icons >= 5, "an icon per page: {icons}");
}

#[test]
fn a_tree_that_is_not_a_side_nav_still_draws_its_group_rows() {
    let mut t = nav();
    t.side_nav = false;
    let d = draw(&mut t, 300.0, 600.0, 1.0);
    assert!(items(&d).iter().any(|(_, h)| h.name == "Connectivity"), "the default tree is unchanged");
}
