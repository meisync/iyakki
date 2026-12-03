use crate::canvas::Hit;
use crate::event::UiKey;
use crate::geom::Rect;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::listview::*;
use crate::look::Look;
use crate::size::Metrics;
use crate::treeview::*;

fn tree(mode: Select) -> TreeView {
    let mut t = TreeView::new(800, mode);
    t.set_roots(vec![
        Node::branch(
            "docs",
            "Docs",
            vec![Node::leaf("docs/plan", "plan.md").with_detail("2 KB"), Node::branch("docs/old", "Old", vec![Node::leaf("docs/old/a", "a.txt"), Node::leaf("docs/old/b", "budget.txt")])],
        ),
        Node::branch("src", "src", vec![Node::leaf("src/main", "main.rs")]),
        Node::leaf("readme", "README"),
    ]);
    t
}

fn draw(t: &mut TreeView, w: f32, h: f32, touch: bool, scale: f32) -> DisplayList {
    let th = Look::default().theme;
    let m = Metrics::new(w, h, 1.0, scale, touch);
    let mut c = ListCanvas::new(w, h);
    t.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, w, h));
    c.finish()
}

fn action_named(d: &DisplayList, name: &str) -> u32 {
    d.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == name).then_some(h.action) } else { None }).unwrap_or_else(|| panic!("no control {name}"))
}

#[test]
fn branches_start_closed_and_open_and_close_with_the_keys_and_the_cursor_goes_to_children_and_parents() {
    let mut t = tree(Select::Single);
    assert_eq!(t.shown(), ["Docs", "src", "README"]);
    assert!(t.key(UiKey::Right));
    assert_eq!(t.shown(), ["Docs", "  plan.md", "  Old", "src", "README"]);
    assert!(t.is_open("docs"));
    // Right on an open branch goes to its first child; Left on a leaf goes to the parent; Left on an open branch closes it
    t.key(UiKey::Right);
    assert_eq!(t.cursor_id().as_deref(), Some("docs/plan"));
    assert!(!t.key(UiKey::Right), "a leaf has nothing to open");
    t.key(UiKey::Left);
    assert_eq!(t.cursor_id().as_deref(), Some("docs"));
    t.key(UiKey::Left);
    assert_eq!(t.shown(), ["Docs", "src", "README"]);
    assert!(!t.key(UiKey::Left), "a closed top branch has no parent: the app may use Left");
    t.expand_all();
    assert_eq!(t.shown().len(), 8, "{:?}", t.shown());
    t.collapse_all();
    assert_eq!(t.shown().len(), 3);
    assert_eq!(t.total(), 8);
}

#[test]
fn the_filter_shows_matches_with_the_branches_above_them_open_and_gives_back_what_the_person_had_open() {
    let mut t = tree(Select::None);
    t.expand("src");
    t.set_filter("budget");
    assert_eq!(t.shown(), ["Docs", "  Old", "    budget.txt"]);
    t.set_filter("TXT");
    assert_eq!(t.shown(), ["Docs", "  Old", "    a.txt", "    budget.txt"]);
    t.set_filter("2 kb");
    assert_eq!(t.shown(), ["Docs", "  plan.md"], "the detail counts");
    t.set_filter("zzz");
    assert!(t.shown().is_empty());
    t.set_filter("");
    assert_eq!(t.shown(), ["Docs", "src", "  main.rs", "README"], "only src was open before the filter");
    // a branch whose own name matches is shown, and what is below it only when that matches too
    t.set_filter("src");
    assert_eq!(t.shown(), ["src"]);
}

#[test]
fn a_tap_opens_a_branch_and_chooses_or_activates_it_and_a_many_choice_tree_does_not_choose_the_children() {
    let mut t = tree(Select::Multi);
    let d = draw(&mut t, 700.0, 500.0, false, 1.0);
    t.action(action_named(&d, "Docs"));
    assert!(t.is_open("docs"));
    assert_eq!(t.selection(), ["docs"]);
    let d = draw(&mut t, 700.0, 500.0, false, 1.0);
    t.action(action_named(&d, "plan.md"));
    assert_eq!(t.selection(), ["docs", "docs/plan"], "in the order of the tree");
    // a tap on a chosen row flips it off
    let d = draw(&mut t, 700.0, 500.0, false, 1.0);
    t.action(action_named(&d, "plan.md"));
    assert_eq!(t.selection(), ["docs"]);
    let mut s = tree(Select::Single);
    let d = draw(&mut s, 700.0, 500.0, false, 1.0);
    s.action(action_named(&d, "README"));
    assert_eq!(s.selection(), ["readme"]);
    assert_eq!(s.take_activated().as_deref(), Some("readme"));
    assert!(s.take_changed());
}

#[test]
fn all_and_none_act_on_the_rows_shown_and_a_filter_does_not_unchoose() {
    let mut t = tree(Select::Multi);
    t.set_filter("txt");
    let d = draw(&mut t, 700.0, 500.0, false, 1.0);
    t.action(action_named(&d, "All"));
    assert_eq!(t.selection(), ["docs", "docs/old", "docs/old/a", "docs/old/b"], "the branches on the way are rows too");
    t.set_filter("");
    assert_eq!(t.selection().len(), 4);
    let d = draw(&mut t, 700.0, 500.0, false, 1.0);
    t.action(action_named(&d, "None"));
    assert!(t.selection().is_empty());
}

#[test]
fn space_flips_the_choice_enter_activates_and_other_keys_type_into_the_filter() {
    let mut t = tree(Select::Multi);
    t.key(UiKey::Char(' '));
    assert_eq!(t.selection(), ["docs"]);
    t.key(UiKey::Enter);
    assert_eq!(t.take_activated().as_deref(), Some("docs"));
    for c in "mai".chars() {
        assert!(t.key(UiKey::Char(c)));
    }
    assert_eq!(t.shown(), ["src", "  main.rs"]);
    assert!(t.key(UiKey::Esc));
    assert_eq!(t.shown().len(), 3);
}

#[test]
fn new_roots_drop_choices_and_open_branches_that_are_gone_and_two_nodes_with_one_id_show_once() {
    let mut t = tree(Select::Multi);
    t.expand("docs");
    t.select("docs/plan");
    t.select("readme");
    t.set_roots(vec![Node::branch("docs", "Docs", vec![Node::leaf("docs/plan", "plan.md")]), Node::leaf("dup", "first"), Node::leaf("dup", "second")]);
    assert_eq!(t.selection(), ["docs/plan"]);
    assert!(t.is_open("docs"));
    assert_eq!(t.shown(), ["Docs", "  plan.md", "first"], "the first node with an id is the one shown");
    assert!(!t.select("readme"), "an id that is not in the tree cannot be chosen");
}

#[test]
fn a_tree_that_goes_deeper_than_the_guard_stops_there() {
    let mut n = Node::leaf("n0", "deep");
    for i in 1..100 {
        n = Node::branch(&format!("n{i}"), "deep", vec![n]);
    }
    let mut t = TreeView::new(800, Select::None);
    t.set_roots(vec![n]);
    t.expand_all();
    let rows = t.rows();
    assert!(rows.len() <= MAX_DEPTH + 1 && rows.last().is_some_and(|r| r.depth <= MAX_DEPTH), "{}", rows.len());
    let mut c = ListCanvas::new(400.0, 300.0);
    t.draw(&mut c, &Look::default().theme, &Metrics::new(400.0, 300.0, 1.0, 1.0, false), Rect::new(0.0, 0.0, 400.0, 300.0));
}

#[test]
fn rows_say_open_closed_and_chosen_to_a_screen_reader_and_the_footer_counts() {
    let mut t = tree(Select::Single);
    t.expand("docs");
    t.select("docs/plan");
    let d = draw(&mut t, 700.0, 500.0, false, 1.0);
    let state = |name: &str| d.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == name).then_some(h.state) } else { None }).unwrap();
    assert!(state("Docs") & Hit::EXPANDED != 0);
    assert!(state("src") & Hit::EXPANDED == 0);
    assert!(state("plan.md") & Hit::SELECTED != 0);
    assert!(d.texts().iter().any(|t| *t == "5 of 8 · 1 chosen"), "{:?}", d.texts());
}

#[test]
fn every_control_has_a_name_stays_inside_the_area_and_is_big_enough_at_every_size() {
    for (w, h, touch, scale) in [(320.0f32, 480.0f32, true, 1.0f32), (400.0, 300.0, false, 1.0), (900.0, 600.0, false, 1.5), (1600.0, 900.0, false, 1.0), (320.0, 480.0, true, 2.0)] {
        for mode in [Select::None, Select::Single, Select::Multi] {
            let mut t = tree(mode);
            t.expand_all();
            t.select("docs/plan");
            let m = Metrics::new(w, h, 1.0, scale, touch);
            let d = draw(&mut t, w, h, touch, scale);
            let mut seen = 0;
            for o in &d.ops {
                if let Op::Hit(r, hit) = o {
                    seen += 1;
                    assert!(!hit.name.is_empty());
                    assert!(r.x >= -0.5 && r.y >= -0.5 && r.right() <= w + 0.5 && r.bottom() <= h + 0.5, "{} outside at {w}x{h} {mode:?}: {r:?}", hit.name);
                    assert!(r.h >= m.min_target() - 0.5, "{} too low at {w}x{h}: {}", hit.name, r.h);
                    assert!(t.owns(hit.action), "{}", hit.name);
                }
            }
            assert!(seen >= 3, "{w}x{h} {mode:?}: {seen}");
        }
    }
}


/// F-SDK-5702: a tree whose filter reads only the names (a count in the detail and the hidden keywords are not searched), as `ListView::name_only` does,
/// so a person who types `12` is not shown the language that has twelve stations.
#[test]
fn a_name_only_tree_filter_ignores_the_detail_and_the_keywords() {
    let mut t = TreeView::new(800, Select::Single);
    t.set_roots(vec![Node::branch("ta", "Tamil", vec![Node::leaf("s1", "Radio One")]).with_detail("12").with_keywords("south")]);
    t.set_filter("12");
    assert_eq!(t.shown(), ["Tamil"], "by default the detail is searched");
    t.name_only = true;
    assert!(t.shown().is_empty(), "name only: the count is not searched");
    t.set_filter("south");
    assert!(t.shown().is_empty(), "nor the hidden keywords");
    t.set_filter("radio");
    assert_eq!(t.shown(), ["Tamil", "  Radio One"], "a station's name finds it and the branch above it");
    t.set_filter("tam");
    assert_eq!(t.shown(), ["Tamil"], "a branch's own name finds the branch");
}

/// F-SDK-8701: a pinned root stays in the tree whatever the filter says (Radio's My stations and Search results), closed when nothing below it matches.
#[test]
fn a_pinned_root_stays_under_a_filter_and_is_closed_when_nothing_below_it_matches() {
    let mut t = TreeView::new(800, Select::Single);
    t.name_only = true;
    t.set_roots(vec![
        Node::branch("my", "My stations", vec![Node::leaf("my/0", "Jazz FM")]).pinned(),
        Node::branch("ta", "Tamil", vec![Node::leaf("ta/0", "Radio One")]),
        Node::branch("fr", "French", vec![Node::leaf("fr/0", "Radio Two")]),
    ]);
    t.set_filter("tam");
    assert_eq!(t.shown(), ["My stations", "Tamil"], "the pinned root stays, closed, and the language that matches is shown");
    t.set_filter("jazz");
    assert_eq!(t.shown(), ["My stations", "  Jazz FM"], "a match below a pinned root opens it");
    t.set_filter("zzz");
    assert_eq!(t.shown(), ["My stations"], "nothing matches: only the pinned root is left");
    t.set_filter("");
    assert_eq!(t.shown(), ["My stations", "Tamil", "French"]);
}

/// F-SDK-8701: a heading over the rows, a button at the foot of the panel (it sends its own action, which the app handles) and a foot text of the app's own.
#[test]
fn a_heading_a_foot_button_and_a_foot_text_are_drawn_and_the_button_sends_the_apps_action() {
    let mut t = tree(Select::Single);
    t.heading = "LANGUAGES".into();
    t.foot_button = Some(("+ Add station (n)".into(), 4242));
    t.foot_text = Some("3 of 8".into());
    let d = draw(&mut t, 700.0, 500.0, false, 1.0);
    let texts = d.texts();
    assert!(texts.iter().any(|x| *x == "LANGUAGES"), "{texts:?}");
    assert!(texts.iter().any(|x| *x == "3 of 8"), "the app's foot text replaces the count: {texts:?}");
    assert_eq!(action_named(&d, "+ Add station (n)"), 4242);
    let btn = d.ops.iter().find_map(|o| if let Op::Hit(r, h) = o { (h.action == 4242).then_some(*r) } else { None }).unwrap();
    assert!(btn.y >= t.rows_area().bottom() - 0.5, "the button is below the rows: {btn:?} against {:?}", t.rows_area());
    assert!(!t.owns(4242), "the button's action is the app's, not the tree's");
}

// F-SDK-8701: the app puts the cursor on a row by its id or its place.
#[test]
fn the_cursor_goes_to_a_shown_row_by_id_or_place_and_a_hidden_id_moves_nothing() {
    let mut t = tree(Select::Single);
    t.expand("docs");
    assert!(t.cursor_to("docs/plan"));
    assert_eq!(t.cursor_id().as_deref(), Some("docs/plan"));
    assert!(!t.cursor_to("src/main"), "src is closed: its child is not a shown row");
    assert_eq!(t.cursor_id().as_deref(), Some("docs/plan"), "nothing moved");
    t.cursor_to_row(99);
    assert_eq!(t.cursor_id().as_deref(), Some("readme"), "past the end is the last row");
    t.cursor_to_row(0);
    assert_eq!(t.cursor_id().as_deref(), Some("docs"));
}
