//! D-TREE-SPACING-1 (F-SDK-TREE-SPACE): the spacing between a parent and its children in `TreeView`, measured on the drawn display list: a clear
//! indent per level, a guide line down from an open parent to its last child, a gap around an open parent, a row that is a finger tall on a touch
//! screen, an arrow that sits inside the row's hit rectangle; at three text sizes and in the classic skin and every shipped skin. Geometry only, no clock.

use crate::canvas::Hit;
use crate::geom::Rect;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::listview::*;
use crate::look::Look;
use crate::size::{Metrics, MIN_TOUCH};
use crate::skin::Skin;
use crate::tokens::{Space, Tokens};
use crate::treeview::*;

const SCALES: [f32; 3] = [0.8, 1.0, 1.5];

fn tree() -> TreeView {
    let mut t = TreeView::new(800, Select::Single);
    t.set_roots(vec![
        Node::branch("docs", "Docs", vec![Node::leaf("docs/plan", "plan.md"), Node::branch("docs/old", "Old", vec![Node::leaf("docs/old/a", "a.txt"), Node::leaf("docs/old/b", "b.txt")])]),
        Node::branch("src", "src", vec![Node::leaf("src/main", "main.rs")]),
        Node::leaf("readme", "README"),
    ]);
    t.expand_all();
    t
}

fn metrics(look: &Look, scale: f32, touch: bool) -> Metrics {
    Metrics::new(900.0, 700.0, 1.0, scale, touch).with_tokens(Tokens::of(look)).with_skin(Skin::of(look))
}

fn draw(t: &mut TreeView, look: &Look, m: &Metrics) -> DisplayList {
    let mut c = ListCanvas::new(900.0, 700.0);
    t.draw(&mut c, &look.theme, m, Rect::new(0.0, 0.0, 900.0, 700.0));
    c.finish()
}

fn hit_of(d: &DisplayList, name: &str) -> Rect {
    d.ops.iter().find_map(|o| if let Op::Hit(r, h) = o { (h.name == name).then_some(*r) } else { None }).unwrap_or_else(|| panic!("no row {name}"))
}

/// Every look to prove: the classic default and each shipped skin that is accepted.
fn looks() -> Vec<(String, Look)> {
    let mut v = vec![("default".to_string(), Look::default())];
    for (k, r) in crate::skins::shipped() {
        if let Ok(a) = r {
            v.push((k, a.look));
        }
    }
    v
}

/// The chevron's left edge in a row of this depth, as the row draws it.
fn mark_x(row: Rect, m: &Metrics, depth: usize) -> f32 {
    row.x + m.gap(Space::Md) + tree_indent(m) * depth as f32
}

#[test]
fn the_indent_per_level_is_one_value_from_tokens_and_clears_the_arrow_with_a_gap() {
    for (key, look) in looks() {
        for s in SCALES {
            let m = metrics(&look, s, false);
            let mark = m.size(crate::size::TypeRole::Label) / 2.0;
            assert!(tree_indent(&m) >= m.em(1.5) + m.gap(Space::Sm), "{key} x{s}: indent {} is under 1.5 em + Sm", tree_indent(&m));
            assert!(tree_indent(&m) >= mark + m.gap(Space::Md), "{key} x{s}: a child's arrow must start a full gap after the parent's arrow ends");
            let mut t = tree();
            let d = draw(&mut t, &look, &m);
            // the first chevron of each row is a pair of lines; the label of a child starts one indent right of its parent's label
            let parent = hit_of(&d, "Docs");
            let child = hit_of(&d, "Old");
            let grand = hit_of(&d, "a.txt");
            let label_x = |name: &str| d.ops.iter().find_map(|o| if let Op::Text { x, text, .. } = o { (text == name).then_some(*x) } else { None }).unwrap();
            let step1 = label_x("Old") - label_x("Docs");
            let step2 = label_x("a.txt") - label_x("Old");
            assert!((step1 - tree_indent(&m)).abs() < 0.01 && (step2 - tree_indent(&m)).abs() < 0.01, "{key} x{s}: steps {step1} {step2} vs {}", tree_indent(&m));
            assert!(mark_x(grand, &m, 2) > mark_x(child, &m, 1) && mark_x(child, &m, 1) > mark_x(parent, &m, 0));
        }
    }
}

/// Vertical hairlines of the guide colour: (x, y0, y1).
fn guides(d: &DisplayList, look: &Look) -> Vec<(f32, f32, f32)> {
    d.ops.iter().filter_map(|o| if let Op::Line([x0, y0, x1, y1], _, col) = o { (x0 == x1 && *col == look.theme.border).then_some((*x0, y0.min(*y1), y0.max(*y1))) } else { None }).collect()
}

#[test]
fn a_guide_line_runs_from_an_open_parent_down_to_the_middle_of_its_last_child_row_in_every_skin_and_size() {
    for (key, look) in looks() {
        for s in SCALES {
            let m = metrics(&look, s, false);
            let mut t = tree();
            let d = draw(&mut t, &look, &m);
            let g = guides(&d, &look);
            let mark = m.size(crate::size::TypeRole::Label) / 2.0;
            // Docs (depth 0): from the bottom of its row to the middle of b.txt, the last row below it, on the arrow's middle line
            let docs = hit_of(&d, "Docs");
            let b = hit_of(&d, "b.txt");
            let x = mark_x(docs, &m, 0) + mark / 2.0;
            let mut seg: Vec<_> = g.iter().filter(|(gx, _, y1)| (gx - x).abs() < 0.01 && *y1 <= b.y + b.h).cloned().collect();
            seg.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap());
            assert!(!seg.is_empty(), "{key} x{s}: no guide at x={x}: {g:?}");
            assert!((seg[0].1 - docs.bottom()).abs() < 0.01, "{key} x{s}: guide starts at {} not the parent's bottom {}", seg[0].1, docs.bottom());
            for w in seg.windows(2) {
                assert!((w[1].1 - w[0].2).abs() < 0.01, "{key} x{s}: a break in the guide {w:?}");
            }
            let end = seg.last().unwrap().2;
            assert!((end - (b.y + b.h / 2.0)).abs() < 0.01, "{key} x{s}: guide ends at {end} not the middle of the last child {}", b.y + b.h / 2.0);
            // Old (depth 1) has its own guide one indent to the right, from Old's row to the middle of b.txt
            let old = hit_of(&d, "Old");
            let x1 = mark_x(old, &m, 1) + mark / 2.0;
            assert!((x1 - x - tree_indent(&m)).abs() < 0.01);
            assert!(g.iter().any(|(gx, y0, y1)| (gx - x1).abs() < 0.01 && (*y0 - old.bottom()).abs() < 0.01 && (*y1 - (b.y + b.h / 2.0)).abs() < 0.01 || (gx - x1).abs() < 0.01 && *y1 > *y0), "{key} x{s}: no guide for Old {g:?}");
            // a leaf and a closed branch draw no guide of their own: nothing at README's arrow column below it
            let readme = hit_of(&d, "README");
            assert!(g.iter().all(|(_, y0, _)| *y0 < readme.y), "{key} x{s}: a guide under the last top row");
        }
    }
}

#[test]
fn an_open_parent_has_a_gap_before_it_and_after_its_last_child_and_none_between_it_and_its_first_child() {
    for (key, look) in looks() {
        for s in SCALES {
            let m = metrics(&look, s, false);
            let mut t = tree();
            let d = draw(&mut t, &look, &m);
            let xs = m.gap(Space::Xs);
            let extra = m.gap(Space::Sm);
            let (docs, plan, old, a, b, src, main, readme) = (hit_of(&d, "Docs"), hit_of(&d, "plan.md"), hit_of(&d, "Old"), hit_of(&d, "a.txt"), hit_of(&d, "b.txt"), hit_of(&d, "src"), hit_of(&d, "main.rs"), hit_of(&d, "README"));
            let near = |a: f32, b: f32| (a - b).abs() < 0.01;
            assert!(near(plan.y - docs.bottom(), xs), "{key} x{s}: parent to first child is the plain row gap");
            assert!(near(old.y - plan.bottom(), xs + extra), "{key} x{s}: gap before an open child branch: {}", old.y - plan.bottom());
            assert!(near(a.y - old.bottom(), xs), "{key} x{s}");
            assert!(near(b.y - a.bottom(), xs), "{key} x{s}: siblings keep the plain gap");
            assert!(near(src.y - b.bottom(), xs + extra), "{key} x{s}: gap after the end of an open parent's children (and before the next open parent) is added once, not twice: {}", src.y - b.bottom());
            assert!(near(main.y - src.bottom(), xs));
            assert!(near(readme.y - main.bottom(), xs + extra), "{key} x{s}: gap after the children end");
        }
    }
}

#[test]
fn rows_are_a_finger_tall_on_touch_and_the_arrow_is_inside_the_row_hit_rectangle_at_every_size() {
    for (key, look) in looks() {
        for s in SCALES {
            for touch in [false, true] {
                let m = metrics(&look, s, touch);
                let mut t = tree();
                let d = draw(&mut t, &look, &m);
                for name in ["Docs", "plan.md", "Old", "a.txt", "src", "README"] {
                    let r = hit_of(&d, name);
                    assert!(r.h >= m.control_h() - 0.01, "{key} x{s} touch={touch}: {name} row {} high", r.h);
                    if touch {
                        assert!(r.h >= MIN_TOUCH - 0.01, "{key} x{s}: {name} row {} is under a finger", r.h);
                    }
                }
                let docs = hit_of(&d, "Docs");
                let old = hit_of(&d, "Old");
                let mark = m.size(crate::size::TypeRole::Label) / 2.0;
                for (row, depth) in [(docs, 0usize), (old, 1)] {
                    let (ax, ay) = (mark_x(row, &m, depth) + mark / 2.0, row.y + row.h / 2.0);
                    assert!(row.contains(ax, ay), "{key} x{s}: arrow of depth {depth} at ({ax},{ay}) is outside {row:?}");
                    assert!(row.w - (ax - row.x) > mark, "{key} x{s}: room to the right of the arrow");
                }
                // the rows do not overlap and are in order, so a tap lands on one row
                let ys: Vec<f32> = ["Docs", "plan.md", "Old", "a.txt", "b.txt", "src", "main.rs", "README"].iter().map(|n| hit_of(&d, n).y).collect();
                let hs: Vec<f32> = ["Docs", "plan.md", "Old", "a.txt", "b.txt", "src", "main.rs", "README"].iter().map(|n| hit_of(&d, n).h).collect();
                for i in 1..ys.len() {
                    assert!(ys[i] >= ys[i - 1] + hs[i - 1] - 0.01, "{key} x{s}: row {i} overlaps");
                }
            }
        }
    }
}

#[test]
fn a_tap_on_the_arrow_row_of_each_level_opens_and_closes_that_branch_and_nothing_else() {
    let look = Look::default();
    let m = metrics(&look, 1.0, true);
    let mut t = tree();
    let d = draw(&mut t, &look, &m);
    let act = |d: &DisplayList, n: &str| d.ops.iter().find_map(|o| if let Op::Hit(_, Hit { action, name, .. }) = o { (name == n).then_some(*action) } else { None }).unwrap();
    let before = t.shown();
    assert!(t.action(act(&d, "Old")));
    assert!(!t.is_open("docs/old") && t.is_open("docs"), "only Old closed");
    assert_eq!(t.shown().len(), before.len() - 2);
    let d2 = draw(&mut t, &look, &m);
    assert!(t.action(act(&d2, "Docs")));
    assert!(!t.is_open("docs"));
}

#[test]
fn the_gaps_never_hide_the_cursor_row_in_a_short_pane_at_any_size() {
    for s in SCALES {
        for touch in [false, true] {
            let look = Look::default();
            let m = Metrics::new(500.0, 260.0, 1.0, s, touch).with_tokens(Tokens::of(&look)).with_skin(Skin::of(&look));
            let mut t = TreeView::new(800, Select::Single);
            t.set_roots((0..5).map(|g| Node::branch(&format!("g{g}"), &format!("Group {g}"), (0..3).map(|i| Node::leaf(&format!("g{g}-{i}"), &format!("G{g} child {i}"))).collect())).collect());
            t.expand_all();
            let mut c = ListCanvas::new(500.0, 260.0);
            t.draw(&mut c, &look.theme, &m, Rect::new(0.0, 0.0, 500.0, 260.0));
            for step in 0..20 {
                assert!(t.key(crate::event::UiKey::Down), "x{s} touch={touch} step {step}");
                let mut c = ListCanvas::new(500.0, 260.0);
                t.draw(&mut c, &look.theme, &m, Rect::new(0.0, 0.0, 500.0, 260.0));
                let d = c.finish();
                let want = t.shown()[t.pick.cursor].trim().to_string();
                let r = hit_of(&d, &want);
                assert!(r.bottom() <= 260.0 + 0.5 && r.y >= 0.0, "x{s} touch={touch} step {step}: the cursor row {want} is drawn at {r:?}");
            }
        }
    }
}
