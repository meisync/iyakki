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

// ---- the "More (n)" row: a branch with a limit shows its first children; the rest sit behind a row that opens and closes (2026-12-03 settings pass)

/// A branch of five pages, at most three shown before the "More" row; the branch is open. The tree's actions start at 900.
fn capped() -> TreeView {
    let mut t = TreeView::new(900, Select::Single);
    let kids: Vec<Node> = (1..=5).map(|i| Node::leaf(&format!("p{i}"), &format!("Page {i}"))).collect();
    t.set_roots(vec![Node::branch("group", "Group", kids).with_limit(3)]);
    t.expand("group");
    t
}

/// The id of the More row among the rows shown now (the test fails when there is none).
fn more_id(t: &TreeView) -> String {
    t.rows().into_iter().find(|r| r.more).map(|r| r.id).expect("a More row is shown")
}

#[test]
fn a_branch_with_a_limit_shows_its_first_children_and_a_more_row_with_the_count_of_the_rest() {
    let t = capped();
    assert_eq!(t.shown(), ["Group", "  Page 1", "  Page 2", "  Page 3", "  More (2)"]);
    let more = t.rows().last().cloned().unwrap();
    assert!(more.more, "the last row is the More row");
    assert_eq!(more.parent, "group", "the More row belongs to its branch");
}

#[test]
fn a_branch_with_no_more_than_its_limit_has_no_more_row() {
    let mut t = TreeView::new(900, Select::Single);
    t.set_roots(vec![Node::branch("group", "Group", vec![Node::leaf("a", "A"), Node::leaf("b", "B"), Node::leaf("c", "C")]).with_limit(3)]);
    t.expand("group");
    assert_eq!(t.shown(), ["Group", "  A", "  B", "  C"]);
    assert!(t.rows().iter().all(|r| !r.more));
}

#[test]
fn the_more_row_opens_and_closes_by_a_tap_and_chooses_no_page() {
    let mut t = capped();
    // the More row is the fifth shown row (row 4; the group is row 0): its action is the tree's base plus the row's place
    assert!(t.action(900 + A_ROW0 + 4));
    assert_eq!(t.shown().len(), 7, "the hidden pages show now: {:?}", t.shown());
    assert!(t.take_activated().is_none(), "the More row activates no page");
    assert!(t.action(900 + A_ROW0 + 4));
    assert_eq!(t.shown().len(), 5, "and closes again: {:?}", t.shown());
    assert!(t.take_activated().is_none());
}

#[test]
fn the_more_row_opens_and_closes_with_the_keys_and_enter_does_not_choose_a_page() {
    let mut t = capped();
    assert!(t.cursor_to(&more_id(&t)));
    assert!(t.key(UiKey::Right), "Right opens the More row like a branch");
    assert_eq!(t.shown().len(), 7);
    assert!(t.key(UiKey::Left), "Left closes it");
    assert_eq!(t.shown().len(), 5);
    assert!(t.key(UiKey::Enter));
    assert_eq!(t.shown().len(), 7, "Enter opens it too");
    assert!(t.take_activated().is_none(), "Enter on More activates no page");
}

#[test]
fn a_search_match_is_shown_even_when_it_sits_behind_more_and_the_match_list_has_no_more_row() {
    let mut t = capped();
    t.set_filter("Page 5");
    assert_eq!(t.shown(), ["Group", "  Page 5"], "the match behind More is shown, with its branch");
    assert!(t.rows().iter().all(|r| !r.more));
    t.set_filter("Page");
    assert_eq!(t.shown().len(), 6, "every match is shown, none behind More: {:?}", t.shown());
    t.set_filter("");
    assert_eq!(t.shown().len(), 5, "clearing the search gives back the limit");
}

#[test]
fn the_page_in_use_is_shown_even_when_it_sits_behind_more_and_is_not_counted_in_the_more_row() {
    let mut t = capped();
    t.set_in_use(Some("p5"));
    assert_eq!(t.shown(), ["Group", "  Page 1", "  Page 2", "  Page 3", "  More (1)", "  Page 5"]);
    t.set_in_use(None);
    assert_eq!(t.shown(), ["Group", "  Page 1", "  Page 2", "  Page 3", "  More (2)"]);
}

#[test]
fn a_tree_with_no_limit_has_no_more_row_and_shows_every_child() {
    let mut t = tree(Select::Single);
    t.expand_all();
    assert!(t.rows().iter().all(|r| !r.more));
    assert_eq!(t.shown().len(), 8);
}

// Mutation-check kills (2026-12-03, dist/autotest/mutate.py): each test below makes survived mutants of treeview.rs fail.

/// By default the filter also reads the words a row keeps for search and does not draw (`with_keywords`).
#[test]
fn by_default_the_filter_reads_the_keywords_a_row_does_not_draw() {
    let mut t = TreeView::new(800, Select::Single);
    t.set_roots(vec![Node::branch("ta", "Tamil", vec![Node::leaf("s1", "Radio One")]).with_keywords("south")]);
    t.set_filter("south");
    assert_eq!(t.shown(), ["Tamil"]);
}

/// Beyond the depth guard the tree stops: the count stops at MAX_DEPTH + 1 rows and a filter does not reach a match hidden below the guard.
#[test]
fn the_count_and_the_filter_stop_at_the_depth_guard() {
    let mut n = Node::leaf("n0", "needle");
    for i in 1..100 {
        n = Node::branch(&format!("n{i}"), "level", vec![n]);
    }
    let mut t = TreeView::new(800, Select::None);
    t.set_roots(vec![n]);
    assert_eq!(t.total(), MAX_DEPTH + 1);
    t.set_filter("needle");
    assert!(t.shown().is_empty(), "{:?}", t.shown());
}

/// A row chosen twenty-four levels down is in the selection: the walk that collects it reaches that deep.
#[test]
fn a_chosen_row_two_dozen_levels_down_is_in_the_selection() {
    let mut n = Node::leaf("deep", "bottom");
    for i in 0..24 {
        n = Node::branch(&format!("b{i}"), "level", vec![n]);
    }
    let mut t = TreeView::new(800, Select::Multi);
    t.set_roots(vec![n]);
    t.expand_all();
    assert!(t.select("deep"));
    assert_eq!(t.selection(), ["deep"]);
}

// F-SDK-229t: a tap action and the row it stands for
#[test]
fn a_row_action_names_its_row_and_the_row_its_action_with_the_scroll_applied() {
    let mut t = TreeView::new(500, Select::Single);
    t.set_roots((0..30).map(|i| Node::leaf(&format!("n{i}"), &format!("Node {i}"))).collect());
    assert_eq!(t.row_action(0), Some(500 + 8));
    assert_eq!(t.row_of_action(500 + 8 + 3), Some(3));
    assert_eq!(t.row_of_action(500), None, "a control of the tree is not a row");
    assert_eq!(t.row_of_action(400), None, "another tree's action");
    assert_eq!(t.row_of_action(500 + 8 + 40), None, "no row there");
    t.pick.scroll = 5;
    assert_eq!(t.row_action(2), None, "a row above the first shown one");
    assert_eq!(t.row_action(7), Some(500 + 8 + 2));
    assert_eq!(t.row_of_action(500 + 8 + 2), Some(7));
}
