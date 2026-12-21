use crate::cards::Tone;
use crate::event::{Gesture, UiKey};
use crate::geom::Rect;
use crate::graph::{GEdge, GNode};
use crate::graphview::*;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::look::Look;
use crate::size::Metrics;

fn view() -> GraphView {
    let mut v = GraphView::new(100);
    v.set(
        vec![GNode::new("a", "Read", "http", 0.0, 0.0), GNode::new("b", "Check", "cli", 0.0, 110.0), GNode::new("c", "Mail", "notify", 230.0, 110.0)],
        vec![GEdge::new("a", "b"), GEdge::new("a", "c")],
    )
    .unwrap();
    v
}

fn draw_in(v: &mut GraphView, w: f32, h: f32, touch: bool, scale: f32) -> DisplayList {
    let th = Look::default().theme;
    let m = Metrics::new(w, h, 1.0, scale, touch);
    let mut c = ListCanvas::new(w, h);
    v.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, w, h));
    c.finish()
}

fn draw(v: &mut GraphView, w: f32, h: f32) -> DisplayList {
    draw_in(v, w, h, false, 1.0)
}

fn hits(l: &DisplayList) -> Vec<(Rect, String, u32)> {
    l.ops.iter().filter_map(|o| if let Op::Hit(r, h) = o { Some((*r, h.name.clone(), h.action)) } else { None }).collect()
}

fn action_named(l: &DisplayList, name: &str) -> u32 {
    hits(l).into_iter().find(|h| h.1 == name).map(|h| h.2).unwrap_or_else(|| panic!("no control {name}: {:?}", hits(l).iter().map(|h| h.1.clone()).collect::<Vec<_>>()))
}

#[test]
fn every_box_and_arrow_is_a_named_control_inside_the_pane_at_three_sizes_and_text_3x() {
    for (w, h) in [(360.0, 740.0), (800.0, 480.0), (1280.0, 720.0)] {
        for (touch, scale) in [(false, 1.0), (true, 1.0), (true, 3.0)] {
            let mut v = view();
            let l = draw_in(&mut v, w, h, touch, scale);
            let hs = hits(&l);
            for n in ["Step Read", "Step Check", "Step Mail"] {
                assert!(hs.iter().any(|x| x.1 == n), "{n} at {w}x{h} text {scale}: {:?}", hs.iter().map(|x| x.1.clone()).collect::<Vec<_>>());
            }
            assert!(hs.iter().any(|x| x.1 == "Arrow Read to Check") || scale > 1.0, "the arrows are controls too");
            for (r, name, _) in &hs {
                assert!(r.x >= -0.5 && r.y >= -0.5 && r.right() <= w + 0.5 && r.bottom() <= h + 0.5, "{name} is outside the pane: {r:?}");
            }
            let min = Metrics::new(w, h, 1.0, scale, touch).min_target();
            for (r, name, _) in hs.iter().filter(|x| x.1.starts_with("Arrow")) {
                assert!(r.w >= min - 0.5 && r.h >= min - 0.5 || r.right() >= w - 0.5 || r.bottom() >= h - 0.5, "{name} is smaller than a finger: {r:?}");
            }
        }
    }
}

#[test]
fn a_tap_chooses_a_box_and_says_which_and_an_arrow_can_be_chosen_too() {
    let mut v = view();
    let l = draw(&mut v, 800.0, 480.0);
    assert_eq!(v.action(action_named(&l, "Step Check")), GraphEvent::Select("b".into()));
    assert_eq!(v.selected(), Some("b"));
    let l = draw(&mut v, 800.0, 480.0);
    assert!(l.ops.iter().any(|o| matches!(o, Op::Hit(_, h) if h.name == "Step Check" && h.state & crate::canvas::Hit::SELECTED != 0)), "the chosen box says so");
    assert_eq!(v.action(action_named(&l, "Arrow Read to Mail")), GraphEvent::SelectEdge(1));
    assert_eq!((v.selected(), v.selected_edge()), (None, Some(1)));
    assert_eq!(v.action(5), GraphEvent::None, "not ours");
    assert_eq!(v.action(100 + 150), GraphEvent::None, "a box number with no box");
}

#[test]
fn joining_two_boxes_waits_for_the_second_and_refuses_a_box_with_itself_and_a_joined_pair() {
    let mut v = view();
    let l = draw(&mut v, 800.0, 480.0);
    v.start_connect("b");
    assert_eq!(v.connecting(), Some("b"));
    assert_eq!(v.action(action_named(&l, "Step Mail")), GraphEvent::Connect { from: "b".into(), to: "c".into() });
    assert_eq!(v.connecting(), None, "one arrow at a time");
    v.start_connect("b");
    assert!(matches!(v.action(action_named(&l, "Step Check")), GraphEvent::Refused(s) if s.contains("itself")));
    v.start_connect("a");
    assert!(matches!(v.action(action_named(&l, "Step Check")), GraphEvent::Refused(s) if s.contains("joined already")));
    v.start_connect("a");
    v.key(UiKey::Esc);
    assert_eq!(v.connecting(), None, "Esc cancels");
    v.start_connect("zz");
    assert_eq!(v.connecting(), None, "no such box");
}

#[test]
fn the_keys_walk_zoom_and_fit_and_the_wheel_zooms() {
    let mut v = view();
    draw(&mut v, 800.0, 480.0);
    assert_eq!(v.key(UiKey::Tab), GraphEvent::Select("a".into()));
    assert_eq!(v.key(UiKey::Down), GraphEvent::Select("b".into()), "down from Read is Check");
    assert_eq!(v.key(UiKey::Right), GraphEvent::Select("c".into()));
    assert_eq!(v.key(UiKey::Tab), GraphEvent::Select("a".into()), "Tab goes round");
    let z = v.camera().zoom;
    v.key(UiKey::Char('+'));
    assert!(v.camera().zoom > z);
    v.key(UiKey::Char('-'));
    v.key(UiKey::Char('-'));
    assert!(v.camera().zoom < z);
    v.wheel(-1);
    v.wheel(-1);
    assert!(v.camera().zoom > z * 0.9);
    for _ in 0..40 {
        v.zoom_in();
    }
    assert_eq!(v.camera().zoom, crate::graph::ZOOM_MAX);
    for _ in 0..80 {
        v.zoom_out();
    }
    assert_eq!(v.camera().zoom, crate::graph::ZOOM_MIN);
    v.key(UiKey::Char('0'));
    draw(&mut v, 800.0, 480.0);
    assert!(v.camera().zoom > crate::graph::ZOOM_MIN && v.camera().zoom <= 1.0, "fit brings the whole graph back");
}

#[test]
fn a_drag_on_empty_ground_pans_and_a_drag_on_a_box_moves_it_and_is_told_once_on_drop() {
    let mut v = view();
    let l = draw(&mut v, 800.0, 480.0);
    let before = v.camera();
    let (r, _, _) = hits(&l).into_iter().find(|h| h.1 == "Step Mail").unwrap();
    assert_eq!(v.gesture(Gesture::DragStart { x: r.x + 5.0, y: r.y + 5.0 }), GraphEvent::None);
    v.gesture(Gesture::Drag { dx: 40.0, dy: 20.0 });
    let n = v.graph.node("c").unwrap().clone();
    assert!(n.x > 230.0 && n.y > 110.0, "the box follows the finger");
    assert_eq!(v.camera(), before, "the camera stays");
    let ev = v.gesture(Gesture::DragEnd { dx: 40.0, dy: 20.0 });
    assert!(matches!(ev, GraphEvent::Moved { ref id, .. } if id == "c"), "{ev:?}");
    assert_eq!(v.gesture(Gesture::DragEnd { dx: 0.0, dy: 0.0 }), GraphEvent::None);
    draw(&mut v, 800.0, 480.0);
    v.gesture(Gesture::DragStart { x: 2.0, y: 2.0 });
    v.gesture(Gesture::Drag { dx: 30.0, dy: 0.0 });
    assert!(v.camera().cx < before.cx, "the picture moved with the finger");
    assert_eq!(v.gesture(Gesture::DragEnd { dx: 30.0, dy: 0.0 }), GraphEvent::None);
    v.movable(false);
    draw(&mut v, 800.0, 480.0);
    let before = v.graph.node("c").unwrap().clone();
    let (r, _, _) = hits(&draw(&mut v, 800.0, 480.0)).into_iter().find(|h| h.1 == "Step Mail").unwrap();
    v.gesture(Gesture::DragStart { x: r.x + 5.0, y: r.y + 5.0 });
    v.gesture(Gesture::Drag { dx: 90.0, dy: 90.0 });
    assert_eq!(v.graph.node("c").unwrap(), &before, "a run's picture is not rearranged");
}

#[test]
fn two_fingers_zoom_and_the_zoom_is_counted_from_where_the_pinch_began() {
    let mut v = view();
    draw(&mut v, 800.0, 480.0);
    let z = v.camera().zoom;
    v.gesture(Gesture::Pinch { scale: 1.5, x: 0.0, y: 0.0 });
    v.gesture(Gesture::Pinch { scale: 1.5, x: 0.0, y: 0.0 });
    assert!((v.camera().zoom - z * 1.5).abs() < 1e-3, "a repeated report does not compound");
    v.gesture(Gesture::PinchEnd { scale: 1.5 });
    v.gesture(Gesture::Pinch { scale: f32::NAN, x: 0.0, y: 0.0 });
    assert!(v.camera().zoom.is_finite());
}

#[test]
fn the_minimap_shows_only_when_the_graph_does_not_fit_and_a_tap_on_it_moves_the_camera() {
    let mut v = view();
    let l = draw(&mut v, 800.0, 480.0);
    assert!(!hits(&l).iter().any(|h| h.1 == "Map of the graph"), "the whole graph is in view: no map");
    for _ in 0..6 {
        v.zoom_in();
    }
    let l = draw(&mut v, 800.0, 480.0);
    let (r, _, a) = hits(&l).into_iter().find(|h| h.1 == "Map of the graph").expect("zoomed in far: the map shows");
    assert!(r.right() <= 800.0 && r.bottom() <= 480.0);
    let at = v.camera();
    v.gesture(Gesture::Tap { x: r.x + 2.0, y: r.y + 2.0 });
    assert!(v.camera().cx != at.cx || v.camera().cy != at.cy, "the camera went where the tap was on the map");
    v.action(a);
    let l = draw(&mut v, 800.0, 480.0);
    assert!(!hits(&l).iter().any(|h| h.1 == "Map of the graph"), "the map's action shows the whole graph");
}

#[test]
fn live_arrows_are_dashed_and_the_dashes_move_with_the_clock_and_stop_for_reduced_motion() {
    let mut v = GraphView::new(0);
    let mut e = GEdge::new("a", "b");
    e.live = true;
    v.set(vec![GNode::new("a", "A", "", 0.0, 0.0), GNode::new("b", "B", "", 0.0, 120.0)], vec![e]).unwrap();
    let lines = |l: &DisplayList| l.ops.iter().filter(|o| matches!(o, Op::Line(..))).count();
    let a = draw(&mut v, 400.0, 300.0);
    v.tick(1000);
    let b = draw(&mut v, 400.0, 300.0);
    assert!(lines(&a) > 4, "dashes, not one line");
    assert_ne!(format!("{a:?}"), format!("{b:?}"), "the dashes moved");
    let mut calm = Look::default();
    calm.motion = crate::look::Motion::Reduced;
    let m = Metrics::new(400.0, 300.0, 1.0, 1.0, false).with_tokens(crate::tokens::Tokens::of(&calm));
    let draw_calm = |v: &mut GraphView| {
        let mut c = ListCanvas::new(400.0, 300.0);
        v.draw(&mut c, &calm.theme, &m, Rect::new(0.0, 0.0, 400.0, 300.0));
        format!("{:?}", c.finish())
    };
    v.tick(0);
    let first = draw_calm(&mut v);
    v.tick(5000);
    assert_eq!(first, draw_calm(&mut v), "no motion when the Look asks for none");
}

#[test]
fn a_boxes_tone_a_long_title_and_a_label_on_an_arrow_are_drawn_in_the_themes_words() {
    let mut v = GraphView::new(0);
    let mut bad = GNode::new("a", "A step with a very long name that cannot fit in the box at all", "failed", 0.0, 0.0);
    bad.tone = Tone::Err;
    let mut e = GEdge::new("a", "b");
    e.label = "when ok".into();
    v.set(vec![bad, GNode::new("b", "B", "", 0.0, 120.0)], vec![e]).unwrap();
    let l = draw(&mut v, 400.0, 300.0);
    let th = Look::default().theme;
    assert!(l.ops.iter().any(|o| matches!(o, Op::Outline(_, _, _, c) if *c == th.err)), "the failed box has the error edge");
    assert!(l.texts().iter().any(|t| *t == "when ok"), "{:?}", l.texts());
    assert!(!l.texts().iter().any(|t| t.contains("cannot fit in the box")), "a long title is cut to the box");
    let (r, _, _) = hits(&l).into_iter().find(|h| h.1.starts_with("Step A step")).unwrap();
    assert!(r.w > 0.0);
}

#[test]
fn a_new_picture_keeps_the_choice_that_is_still_there_and_drops_the_one_that_is_gone() {
    let mut v = view();
    draw(&mut v, 800.0, 480.0);
    v.select(Some("b"));
    v.set(vec![GNode::new("a", "Read", "", 0.0, 0.0), GNode::new("b", "Check", "", 0.0, 110.0)], vec![GEdge::new("a", "b")]).unwrap();
    assert_eq!(v.selected(), Some("b"));
    v.select_edge(Some(0));
    assert_eq!(v.selected(), None);
    v.set(vec![GNode::new("a", "Read", "", 0.0, 0.0)], vec![]).unwrap();
    assert_eq!(v.selected_edge(), None);
    assert!(v.set(vec![GNode::new("a", "x", "", 0.0, 0.0)], vec![GEdge::new("a", "q")]).is_err());
    assert_eq!(v.graph.nodes.len(), 1, "a refused picture changes nothing");
    let l = draw(&mut GraphView::new(0), 300.0, 200.0);
    assert!(hits(&l).is_empty(), "an empty graph draws no controls");
    assert!(ACTIONS > 600);
}

// F-SDK-3020 (added 2026-12-02): join two boxes by dragging from a handle of one to the other. To remove: delete these tests and the code marked F-SDK-3020 in graphview.rs.
fn centre_of(l: &DisplayList, name: &str) -> (f32, f32) {
    let (r, _, _) = hits(l).into_iter().find(|h| h.1 == name).unwrap_or_else(|| panic!("no control {name}: {:?}", hits(l).iter().map(|h| h.1.clone()).collect::<Vec<_>>()));
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

fn lines(l: &DisplayList) -> Vec<[f32; 4]> {
    l.ops.iter().filter_map(|o| if let Op::Line(p, _, _) = o { Some(*p) } else { None }).collect()
}

#[test]
fn the_chosen_box_has_a_handle_that_is_only_there_when_joining_by_drag_is_wanted() {
    let mut v = view();
    let l = draw(&mut v, 800.0, 480.0);
    assert!(!hits(&l).iter().any(|h| h.1.starts_with("Join from")), "off by default: other users of the graph keep their pictures");
    v.joinable(true);
    v.action(action_named(&l, "Step Check"));
    let l = draw(&mut v, 800.0, 480.0);
    let names: Vec<String> = hits(&l).into_iter().map(|h| h.1).filter(|n| n.starts_with("Join from")).collect();
    assert_eq!(names, vec!["Join from Check".to_string()], "one handle, on the chosen box");
    let m = Metrics::new(800.0, 480.0, 1.0, 1.0, false);
    let (r, _, _) = hits(&l).into_iter().find(|h| h.1 == "Join from Check").unwrap();
    assert!(r.w >= m.min_target() - 0.5 && r.h >= m.min_target() - 0.5, "{r:?}");
    // a plain tap on the handle arms Connect, as the Connect button does
    assert_eq!(v.action(action_named(&l, "Join from Check")), GraphEvent::None);
    assert_eq!(v.connecting(), Some("b"));
}

#[test]
fn a_drag_from_the_handle_draws_a_line_that_follows_the_finger_and_joins_the_box_it_ends_on() {
    let mut v = view();
    v.joinable(true);
    let l = draw(&mut v, 800.0, 480.0);
    v.action(action_named(&l, "Step Check"));
    let l = draw(&mut v, 800.0, 480.0);
    let (sx, sy) = centre_of(&l, "Join from Check");
    let (tx, ty) = centre_of(&l, "Step Mail");
    let before = (v.graph.node("b").unwrap().clone(), v.camera());
    assert_eq!(v.gesture(Gesture::DragStart { x: sx, y: sy }), GraphEvent::None);
    v.gesture(Gesture::Drag { dx: 40.0, dy: 10.0 });
    let l = draw(&mut v, 800.0, 480.0);
    assert!(lines(&l).iter().any(|p| (p[2] - (sx + 40.0)).abs() < 1.0 && (p[3] - (sy + 10.0)).abs() < 1.0 && (p[0] - sx).abs() < 1.0), "a line from the handle to the finger: {:?}", lines(&l));
    assert_eq!((v.graph.node("b").unwrap().clone(), v.camera()), before, "the box stays and the picture does not pan");
    v.gesture(Gesture::Drag { dx: tx - sx, dy: ty - sy });
    let ev = v.gesture(Gesture::DragEnd { dx: tx - sx, dy: ty - sy });
    assert_eq!(ev, GraphEvent::Connect { from: "b".into(), to: "c".into() });
    let l = draw(&mut v, 800.0, 480.0);
    assert!(!lines(&l).iter().any(|p| (p[0] - sx).abs() < 1.0 && (p[1] - sy).abs() < 1.0 && (p[2] - tx).abs() < 1.0), "the line is gone after the drop");
}

#[test]
fn a_drag_from_the_handle_that_ends_on_nothing_on_itself_or_on_a_joined_box_joins_nothing_and_says_why() {
    let mut v = view();
    v.joinable(true);
    let l = draw(&mut v, 800.0, 480.0);
    v.action(action_named(&l, "Step Read"));
    let l = draw(&mut v, 800.0, 480.0);
    let (sx, sy) = centre_of(&l, "Join from Read");
    // on empty ground
    v.gesture(Gesture::DragStart { x: sx, y: sy });
    v.gesture(Gesture::Drag { dx: 3.0, dy: 300.0 });
    assert_eq!(v.gesture(Gesture::DragEnd { dx: 3.0, dy: 300.0 }), GraphEvent::None);
    // on a box it is joined to already (Read -> Check exists)
    let (cx, cy) = centre_of(&l, "Step Check");
    v.gesture(Gesture::DragStart { x: sx, y: sy });
    let ev = v.gesture(Gesture::DragEnd { dx: cx - sx, dy: cy - sy });
    assert!(matches!(ev, GraphEvent::Refused(ref s) if s.contains("joined already")), "{ev:?}");
    // on itself
    let (rx, ry) = centre_of(&l, "Step Read");
    v.gesture(Gesture::DragStart { x: sx, y: sy });
    let ev = v.gesture(Gesture::DragEnd { dx: rx - sx, dy: ry - sy });
    assert!(matches!(ev, GraphEvent::Refused(ref s) if s.contains("itself")), "{ev:?}");
}

// KI-41400 (written first, seen red): a box, an arrow and the join handle answer at the release of a short press, so a press that turns into a drag with a
// mouse (the shell then tells the graph the finger's drag) is not also a tap on the box it started on.
#[test]
fn the_boxes_the_arrows_and_the_handle_answer_at_the_release_of_a_short_press_ki_41400() {
    use crate::canvas::Hit;
    let mut v = view();
    v.joinable(true);
    let l = draw(&mut v, 800.0, 480.0);
    v.action(action_named(&l, "Step Check"));
    let l = draw(&mut v, 800.0, 480.0);
    let states: Vec<(String, u8)> = l.ops.iter().filter_map(|o| if let Op::Hit(_, h) = o { Some((h.name.clone(), h.state)) } else { None }).collect();
    for name in ["Step Read", "Step Check", "Step Mail", "Join from Check"] {
        let st = states.iter().find(|s| s.0 == name).unwrap_or_else(|| panic!("no {name}: {states:?}")).1;
        assert!(st & Hit::RELEASE != 0, "{name} answers at the release: state {st}");
    }
    assert!(states.iter().filter(|s| s.0.starts_with("Arrow")).all(|s| s.1 & Hit::RELEASE != 0), "{states:?}");
    assert!(states.iter().any(|s| s.0.starts_with("Arrow")), "the arrows are drawn");
}
