//! KI-8026: a finished tool draws as one short quiet line; the whole result is one tap away and stays in the transcript, Copy and File.
use crate::assistant::*;
use crate::canvas::Hit;
use crate::chatview::*;
use crate::geom::Rect;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::look::Look;
use crate::size::Metrics;

const SIZES: [(f32, f32, bool, f32); 3] = [(800.0, 480.0, false, 1.0), (1280.0, 720.0, false, 1.0), (360.0, 640.0, true, 1.5)];

fn view() -> ChatView {
    let (port, _) = SharedAssistant::new(vec![]);
    ChatView::new(Box::new(port), SessionConfig { conversation: "main".into(), title: "T".into(), tools: vec![], ..Default::default() }, 500)
}

fn draw(v: &mut ChatView, w: f32, h: f32, touch: bool, scale: f32) -> DisplayList {
    let th = Look::default().theme;
    let m = Metrics::new(w, h, 1.0, scale, touch);
    let mut c = ListCanvas::new(w, h);
    v.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, w, h));
    c.finish()
}

fn long_json() -> String {
    let mut s = String::from("{\"results\":[");
    for i in 0..60 {
        s.push_str(&format!("{{\"title\":\"Page {i}\",\"url\":\"https://example.org/page/{i}\"}},"));
    }
    s.push_str("],\"end\":\"TAILMARK\"}");
    s
}

fn push(v: &mut ChatView, tool: &str, state: ToolState, text: &str) {
    v.entries.push(Entry::Tool { call: format!("c{}", v.entries.len()), tool: tool.into(), state, text: text.into() });
}

fn hit_of(l: &DisplayList, name: &str) -> Option<Hit> {
    l.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == name).then(|| h.clone()) } else { None })
}

fn drawn(l: &DisplayList) -> String {
    l.texts().join(" ")
}

#[test]
fn a_long_done_result_draws_as_one_short_line_at_three_sizes() {
    for (w, h, touch, s) in SIZES {
        let mut v = view();
        push(&mut v, "web_search", ToolState::Done, &long_json());
        let l = draw(&mut v, w, h, touch, s);
        let t = drawn(&l);
        assert!(t.contains("Tool web_search done: {\"results\""), "{w}x{h}: the line starts with the tool, state and first words: {t}");
        assert!(!t.contains("TAILMARK"), "{w}x{h}: the tail of the raw result is not drawn");
        assert!(t.contains('\u{2026}'), "{w}x{h}: a cut line carries the ellipsis mark");
        assert!(t.chars().count() < 260, "{w}x{h}: short: {} chars", t.chars().count());
    }
}

#[test]
fn the_first_line_is_cut_near_160_characters_and_later_lines_are_left_out() {
    let mut v = view();
    let text = format!("{}\nREMINDER: do not repeat the search\nsecond", "a".repeat(400));
    push(&mut v, "web_search", ToolState::Done, &text);
    let t = drawn(&draw(&mut v, 1280.0, 720.0, false, 1.0));
    let a = t.chars().filter(|c| *c == 'a').count();
    assert!((150..=170).contains(&a), "about 160 characters of the first line: {a}");
    assert!(!t.contains("REMINDER"), "a REMINDER line is plain collapsed text: {t}");
}

#[test]
fn a_short_one_line_result_is_unchanged_and_has_no_tap_target() {
    for (w, h, touch, s) in SIZES {
        let mut v = view();
        push(&mut v, "count_notes", ToolState::Done, "3 notes");
        let l = draw(&mut v, w, h, touch, s);
        assert!(drawn(&l).contains("Tool count_notes done: 3 notes"), "{w}x{h}");
        assert!(!drawn(&l).contains('\u{2026}'), "{w}x{h}: {}", drawn(&l));
        assert!(hit_of(&l, "count_notes result").is_none(), "nothing to expand");
    }
}

#[test]
fn a_tap_shows_the_whole_result_and_another_tap_folds_it_again() {
    for (w, h, touch, s) in SIZES {
        let mut v = view();
        push(&mut v, "web_search", ToolState::Done, &long_json());
        let l = draw(&mut v, w, h, touch, s);
        let hit = hit_of(&l, "web_search result").unwrap_or_else(|| panic!("{w}x{h}: no tap target"));
        assert_eq!(hit.state & Hit::EXPANDED, 0);
        assert!(v.action(hit.action));
        let l2 = draw(&mut v, w, h, touch, s);
        assert!(drawn(&l2).contains("page/0"), "{w}x{h}: the full text is drawn after the tap");
        let hit2 = hit_of(&l2, "web_search result").expect("still a target");
        assert_eq!(hit2.state & Hit::EXPANDED, Hit::EXPANDED);
        assert!(v.action(hit2.action));
        let l3 = draw(&mut v, w, h, touch, s);
        assert!(!drawn(&l3).contains("TAILMARK"), "{w}x{h}: folded again");
    }
}

#[test]
fn the_transcript_and_so_copy_and_file_keep_the_full_text() {
    let mut v = view();
    push(&mut v, "web_search", ToolState::Done, &long_json());
    let _ = draw(&mut v, 800.0, 480.0, false, 1.0);
    let t = v.transcript();
    assert_eq!(t.len(), 1);
    assert!(t[0].starts_with("Tool web_search done: {\"results\""));
    assert!(t[0].contains("TAILMARK"), "the stored text is whole");
}

#[test]
fn a_failed_tool_is_short_in_the_problem_tone_and_expands_too() {
    let mut v = view();
    let text = format!("could not reach the server {}", "x".repeat(500));
    push(&mut v, "fetch_page", ToolState::Failed, &format!("{text}\nTAILMARK"));
    let l = draw(&mut v, 800.0, 480.0, false, 1.0);
    let t = drawn(&l);
    assert!(t.contains("Tool fetch_page failed: could not reach the server"));
    assert!(!t.contains("TAILMARK"));
    let hit = hit_of(&l, "fetch_page result").expect("a tap target");
    v.action(hit.action);
    assert!(drawn(&draw(&mut v, 800.0, 480.0, false, 1.0)).contains("TAILMARK"));
    assert!(v.transcript()[0].contains("TAILMARK"));
}

#[test]
fn asked_and_denied_tools_are_untouched() {
    let mut v = view();
    push(&mut v, "add_note", ToolState::Asked, "{\"text\":\"milk\"}");
    push(&mut v, "add_note", ToolState::Denied, "the person did not allow it");
    let l = draw(&mut v, 800.0, 480.0, false, 1.0);
    let t = drawn(&l);
    assert!(t.contains("Tool add_note asked") && t.contains("Tool add_note not allowed"), "{t}");
    assert!(hit_of(&l, "add_note result").is_none());
}

// ---- KI-8026 follow-up: a small triangle (the tree rows' chevron icons) says the short line opens

use crate::path::Seg;

/// The chevron paths drawn: (first, second, third) points of every three-point open path.
fn chevrons(l: &DisplayList) -> Vec<[(f32, f32); 3]> {
    // lane chaticons: the line icons of the buttons (Send, Model...) are not markers of a tool line
    let buttons: Vec<crate::geom::Rect> = l.ops.iter().filter_map(|o| if let Op::Hit(r, h) = o { (h.role == crate::canvas::Role::Button && !h.name.ends_with(" result")).then_some(*r) } else { None }).collect();
    let in_button = |p: &[(f32, f32); 3]| buttons.iter().any(|r| p.iter().all(|(x, y)| *x >= r.x - 0.5 && *x <= r.right() + 0.5 && *y >= r.y - 0.5 && *y <= r.bottom() + 0.5));
    l.ops
        .iter()
        .filter_map(|o| match o {
            Op::Path { fill: None, stroke: Some(_), segs } if segs.len() == 3 => match (segs[0], segs[1], segs[2]) {
                (Seg::Move(a, b), Seg::Line(c, d), Seg::Line(e, f)) => Some([(a, b), (c, d), (e, f)]),
                _ => None,
            },
            _ => None,
        })
        .filter(|p| !in_button(p))
        .collect()
}

/// right-pointing: the third point comes back left of the second; down-pointing: it goes on to the right.
fn points_right(p: &[(f32, f32); 3]) -> bool {
    p[2].0 < p[1].0
}

#[test]
fn a_folded_long_result_draws_a_right_pointing_marker_and_an_open_one_a_down_pointing_marker() {
    for (w, h, touch, s) in SIZES {
        let mut v = view();
        push(&mut v, "web_search", ToolState::Done, &long_json());
        let l = draw(&mut v, w, h, touch, s);
        let c = chevrons(&l);
        assert_eq!(c.len(), 1, "{w}x{h}: one marker when folded");
        assert!(points_right(&c[0]), "{w}x{h}: right-pointing when folded");
        let hit = hit_of(&l, "web_search result").expect("tap target");
        v.action(hit.action);
        let c2 = chevrons(&draw(&mut v, w, h, touch, s));
        assert_eq!(c2.len(), 1, "{w}x{h}: one marker when open");
        assert!(!points_right(&c2[0]), "{w}x{h}: down-pointing when open");
    }
}

#[test]
fn a_short_result_has_no_marker_at_three_sizes() {
    for (w, h, touch, s) in SIZES {
        let mut v = view();
        push(&mut v, "count_notes", ToolState::Done, "3 notes");
        assert!(chevrons(&draw(&mut v, w, h, touch, s)).is_empty(), "{w}x{h}");
    }
}
