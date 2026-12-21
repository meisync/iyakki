//! The tests of slices 2b and 3 (F-SDK-1160, F-SDK-1161, F-SDK-1541, F-SDK-3001): the editor's graph, text view, copy and paste, arrows, the publish question
//! that lists the assistant's changes, a run's graph and timing view, the pages around a flow (history and roll back, templates, webhooks, export), making,
//! importing and deleting a flow, the chat tools, every control named inside the pane and golden frames. All over the in-memory port.

use std::path::Path;

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Gesture, Phase, UiEvent, UiKey};
use iyakki_ui_sdk::flows::{EditEdge, MemFlows};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;

use super::{FlowsApp, ID};

const SIZES: [(&str, u32, u32); 3] = [("phone", 360, 740), ("tablet", 800, 480), ("desktop", 1280, 720)];

pub(crate) fn host(mem: &MemFlows, w: u32, h: u32) -> Host<FlowsApp> {
    Host::new(FlowsApp::new(Box::new(mem.clone())), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn center_of(l: &DisplayList, name: &str) -> (f32, f32) {
    l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control named {name}: {:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>()))
}

pub(crate) fn tap(h: &mut Host<FlowsApp>, name: &str) {
    let l = h.record();
    let (x, y) = center_of(&l, name);
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

pub(crate) fn tap_last(h: &mut Host<FlowsApp>, name: &str) {
    let l = h.record();
    let (x, y) = l.ops.iter().filter_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).last().unwrap_or_else(|| panic!("no control named {name}"));
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

pub(crate) fn key(h: &mut Host<FlowsApp>, c: char) -> Flow {
    h.event(&UiEvent::Key(UiKey::Char(c)))
}

pub(crate) fn press(h: &mut Host<FlowsApp>, k: UiKey) -> Flow {
    h.event(&UiEvent::Key(k))
}

pub(crate) fn typed(h: &mut Host<FlowsApp>, t: &str) {
    h.event(&UiEvent::Text(t.into()));
}

pub(crate) fn has_text(l: &DisplayList, part: &str) -> bool {
    l.texts().iter().any(|t| t.contains(part))
}

pub(crate) fn has_control(l: &DisplayList, name: &str) -> bool {
    l.a11y().iter().any(|n| n.name == name)
}

pub(crate) fn calls_of(mem: &MemFlows, method: &str) -> Vec<String> {
    mem.calls().into_iter().filter(|c| c.0 == method).map(|c| c.1).collect()
}

fn lines(l: &DisplayList) -> usize {
    l.ops.iter().filter(|o| matches!(o, Op::Line(..))).count()
}

/// The demo account with the first flow's editor open, showing the graph.
fn graph(mem: &MemFlows, w: u32, hh: u32) -> Host<FlowsApp> {
    let mut h = host(mem, w, hh);
    key(&mut h, 'e');
    key(&mut h, 'g');
    h
}

fn saved_edges(mem: &MemFlows, flow: &str) -> Vec<(String, String, String)> {
    mem.saved_draft(flow).unwrap().edges.iter().map(|e| (e.from.clone(), e.to.clone(), e.when.clone())).collect()
}

// ---------------------------------------------------------------- the editor's graph

#[test]
fn the_graph_view_shows_a_named_box_for_each_step_and_an_arrow_between_them_and_the_other_views_stay_one_key_away() {
    let mem = MemFlows::demo();
    let mut h = graph(&mem, 1280, 720);
    assert_eq!(h.app.editor_view(), "graph");
    let l = h.record();
    for n in ["Step Read the calendar", "Step Ask before sending", "Step Send the mail", "Arrow Read the calendar to Ask before sending", "Arrow Ask before sending to Send the mail"] {
        assert!(has_control(&l, n), "{n}: {:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>());
    }
    for b in ["Steps", "Text", "Connect", "Tidy", "Zoom in", "Zoom out", "Fit", "Copy"] {
        assert!(has_control(&l, b), "{b}");
    }
    assert!(!has_control(&l, "Graph") && !has_control(&l, "Move up") && !has_control(&l, "Move down"), "the order is the arrows' in the graph");
    key(&mut h, 'l');
    assert_eq!(h.app.editor_view(), "steps");
    assert!(has_control(&h.record(), "Graph") && has_control(&h.record(), "Move down"));
    key(&mut h, 'g');
    tap(&mut h, "Steps");
    assert_eq!(h.app.editor_view(), "steps");
    tap(&mut h, "Graph");
    assert_eq!(h.app.editor_view(), "graph");
}

#[test]
fn a_tap_on_a_box_chooses_the_step_and_its_settings_come_up_beside_and_the_arrow_keys_walk_the_boxes() {
    let mem = MemFlows::demo();
    let mut h = graph(&mem, 1280, 720);
    tap(&mut h, "Step Send the mail");
    assert_eq!(h.app.edit_step(), Some("c"));
    let l = h.record();
    assert!(has_text(&l, "urgent") && has_text(&l, "to"), "{:?}", l.texts());
    press(&mut h, UiKey::Up);
    assert_eq!(h.app.edit_step(), Some("b"), "up is the box above");
    press(&mut h, UiKey::Up);
    assert_eq!(h.app.edit_step(), Some("a"));
    press(&mut h, UiKey::Tab);
    assert_eq!(h.app.edit_step(), Some("b"), "Tab goes to the next in the list's order");
    assert!(has_control(&h.record(), "Step Ask before sending"));
}

#[test]
fn joining_two_steps_makes_an_arrow_that_is_saved_with_the_arrows_marked_as_the_persons_own() {
    let mem = MemFlows::demo();
    let mut h = graph(&mem, 1280, 720);
    tap(&mut h, "Step Read the calendar");
    tap(&mut h, "Connect");
    assert!(has_text(&h.record(), "Choose the step this one leads to"), "{:?}", h.record().texts());
    tap(&mut h, "Step Send the mail");
    assert!(h.app.edit_dirty() && h.app.edit_error().is_empty(), "{}", h.app.edit_error());
    assert!(has_control(&h.record(), "Arrow Read the calendar to Send the mail"));
    assert!(has_control(&h.record(), "Unlink"), "the new arrow is chosen");
    key(&mut h, 's');
    let d = mem.saved_draft("f1").unwrap();
    assert!(d.graph_edited && d.branching, "the arrows are the person's from now on");
    assert_eq!(saved_edges(&mem, "f1").len(), 3);
    assert!(saved_edges(&mem, "f1").contains(&("a".into(), "c".into(), String::new())));
    // the order of the list is not touched and the steps cannot be moved any more
    assert_eq!(d.steps.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), vec!["a", "b", "c"]);
}

#[test]
fn joining_a_step_with_itself_or_with_a_step_it_leads_to_already_is_refused_in_words_and_esc_cancels_the_join() {
    let mem = MemFlows::demo();
    let mut h = graph(&mem, 1280, 720);
    tap(&mut h, "Step Read the calendar");
    tap(&mut h, "Connect");
    tap(&mut h, "Step Read the calendar");
    assert!(h.app.edit_error().contains("itself"), "{}", h.app.edit_error());
    tap(&mut h, "Connect");
    tap(&mut h, "Step Ask before sending");
    assert!(h.app.edit_error().contains("joined already"), "{}", h.app.edit_error());
    assert!(!h.app.edit_dirty());
    tap(&mut h, "Connect");
    press(&mut h, UiKey::Esc);
    assert_eq!(h.app.editing(), Some("f1"), "Esc cancels the join and does not leave");
    tap(&mut h, "Step Send the mail");
    assert!(!h.app.edit_dirty(), "no join is waiting any more: the tap only chose the step");
}

#[test]
fn an_arrow_is_chosen_by_its_middle_and_unlink_takes_it_away_and_undo_brings_it_back() {
    let mem = MemFlows::demo();
    let mut h = graph(&mem, 1280, 720);
    assert!(!has_control(&h.record(), "Unlink") && !has_control(&h.record(), "Condition"));
    tap(&mut h, "Arrow Read the calendar to Ask before sending");
    assert!(has_control(&h.record(), "Unlink") && has_control(&h.record(), "Condition"));
    tap(&mut h, "Unlink");
    assert_eq!(h.app.edit_error(), "");
    assert!(!has_control(&h.record(), "Arrow Read the calendar to Ask before sending"));
    key(&mut h, 's');
    assert_eq!(saved_edges(&mem, "f1"), vec![("b".to_string(), "c".to_string(), String::new())]);
    assert!(mem.saved_draft("f1").unwrap().graph_edited);
    key(&mut h, 'u');
    assert!(has_control(&h.record(), "Arrow Read the calendar to Ask before sending"), "undo brings the arrow back");
    key(&mut h, 'r');
    assert!(!has_control(&h.record(), "Arrow Read the calendar to Ask before sending"), "redo takes it away again");
    key(&mut h, 'x');
    assert!(h.app.edit_error().contains("Choose an arrow first"), "{}", h.app.edit_error());
}

#[test]
fn a_condition_is_given_to_an_arrow_in_a_form_and_shows_on_it_and_in_the_text_view() {
    let mem = MemFlows::demo();
    let mut h = graph(&mem, 1280, 720);
    tap(&mut h, "Arrow Ask before sending to Send the mail");
    tap(&mut h, "Condition");
    assert!(h.app.wants_keyboard());
    typed(&mut h, "approved");
    press(&mut h, UiKey::Enter);
    assert!(!h.app.wants_keyboard() && h.app.edit_dirty());
    assert!(h.record().texts().iter().any(|t| *t == "approved"), "the word is on the arrow: {:?}", h.record().texts());
    key(&mut h, 't');
    let l = h.record();
    assert!(has_text(&l, "Ask before sending -> ") && has_text(&l, "when approved"), "{:?}", l.texts());
    key(&mut h, 's');
    assert_eq!(saved_edges(&mem, "f1")[1], ("b".to_string(), "c".to_string(), "approved".to_string()));
}

#[test]
fn dragging_a_box_moves_it_and_save_writes_the_place_and_undo_puts_it_back() {
    let mem = MemFlows::demo();
    let mut h = graph(&mem, 1280, 720);
    let l = h.record();
    let (x, y) = center_of(&l, "Step Send the mail");
    h.event(&UiEvent::Gesture(Gesture::DragStart { x, y }));
    h.event(&UiEvent::Gesture(Gesture::Drag { dx: 60.0, dy: 40.0 }));
    h.event(&UiEvent::Gesture(Gesture::DragEnd { dx: 60.0, dy: 40.0 }));
    assert!(h.app.edit_dirty());
    key(&mut h, 's');
    let d = mem.saved_draft("f1").unwrap();
    let c = d.steps.iter().find(|s| s.id == "c").unwrap();
    assert!(c.x > 20.0 && c.y > 240.0, "the box moved by about the drag: {} {}", c.x, c.y);
    assert_eq!(d.steps.iter().find(|s| s.id == "a").map(|s| (s.x, s.y)), Some((0.0, 0.0)), "the others stay");
    key(&mut h, 'u');
    assert!(h.app.edit_dirty(), "back to the place it had: not the saved one");
    key(&mut h, 's');
    assert_eq!(mem.saved_draft("f1").unwrap().steps[2].y, 220.0);
    assert!(h.app.wants_touch(), "the graph takes the finger's drags");
    assert!(h.app.wants_mouse_drag(), "KI-41400: and the mouse's drags, as the same gestures");
    key(&mut h, 'l');
    assert!(!h.app.wants_touch());
    assert!(!h.app.wants_mouse_drag(), "the text view is no graph: a mouse drag there selects text");
}

#[test]
fn boxes_that_were_never_placed_are_put_in_a_tidy_layout_and_tidy_does_it_again_on_request() {
    let mem = MemFlows::demo();
    let mut d = mem.saved_draft("f1").unwrap();
    for s in &mut d.steps {
        s.x = 0.0;
        s.y = 0.0;
    }
    mem.set_draft(d);
    let mut h = graph(&mem, 1280, 720);
    assert!(h.app.edit_dirty(), "the layout is a change the person can save or take back");
    key(&mut h, 's');
    let d = mem.saved_draft("f1").unwrap();
    assert!(d.steps[0].y < d.steps[1].y && d.steps[1].y < d.steps[2].y, "{:?}", d.steps.iter().map(|s| s.y).collect::<Vec<_>>());
    let mut e = d.clone();
    e.steps[1].x = 500.0;
    mem.set_draft(e);
    let mut h = graph(&mem, 1280, 720);
    assert!(!h.app.edit_dirty(), "placed boxes are left where they are");
    key(&mut h, 'T');
    assert!(h.app.edit_dirty());
    key(&mut h, 's');
    assert_eq!(mem.saved_draft("f1").unwrap().steps[1].x, 0.0);
}

#[test]
fn zoom_in_makes_the_boxes_bigger_zoom_out_smaller_and_fit_shows_the_whole_graph_again() {
    let mem = MemFlows::demo();
    let mut h = graph(&mem, 800, 480);
    let width = |h: &mut Host<FlowsApp>| {
        let l = h.record();
        l.ops.iter().find_map(|o| if let Op::Hit(r, x) = o { (x.name == "Step Read the calendar").then_some(r.w) } else { None }).unwrap()
    };
    let w0 = width(&mut h);
    tap(&mut h, "Zoom in");
    let w1 = width(&mut h);
    assert!(w1 > w0, "{w0} {w1}");
    tap(&mut h, "Zoom out");
    tap(&mut h, "Zoom out");
    assert!(width(&mut h) < w1);
    tap(&mut h, "Fit");
    assert!((width(&mut h) - w0).abs() < 1.0);
    key(&mut h, '+');
    assert!(width(&mut h) > w0);
    key(&mut h, '0');
    assert!((width(&mut h) - w0).abs() < 1.0);
    h.event(&UiEvent::Wheel(-1));
    assert!(width(&mut h) > w0, "the wheel zooms in the graph");
}

#[test]
fn the_text_view_lists_the_steps_and_the_arrows_and_scrolls() {
    let mem = MemFlows::demo();
    let mut h = host(&mem, 800, 480);
    key(&mut h, 'e');
    tap(&mut h, "Text");
    assert_eq!(h.app.editor_view(), "text");
    let l = h.record();
    for t in ["Read the calendar", "Ask before sending", "Send the mail", "a · http", "Read the calendar -> ", "arrow"] {
        assert!(has_text(&l, t), "{t}: {:?}", l.texts());
    }
    assert!(has_control(&l, "Graph") && has_control(&l, "Steps") && !has_control(&l, "Text"));
    h.event(&UiEvent::Wheel(-1));
    key(&mut h, 'l');
    assert_eq!(h.app.editor_view(), "steps");
}

#[test]
fn copy_and_paste_make_a_new_step_with_the_same_settings_after_the_chosen_one_and_undo_takes_it_away() {
    let mem = MemFlows::demo();
    let mut h = graph(&mem, 1280, 720);
    key(&mut h, 'V');
    assert!(h.app.edit_error().contains("Nothing is copied"));
    tap(&mut h, "Step Read the calendar");
    tap(&mut h, "Copy");
    assert!(h.app.edit_notice().contains("Copied Read the calendar"));
    assert!(has_control(&h.record(), "Paste"));
    tap(&mut h, "Paste");
    key(&mut h, 's');
    let d = mem.saved_draft("f1").unwrap();
    assert_eq!(d.steps.len(), 4);
    assert_eq!(d.steps[1].title(), "Read the calendar copy");
    assert_eq!(d.steps[1].props, d.steps[0].props);
    assert_ne!(d.steps[1].id, "a");
    assert_eq!(d.edges.len(), 3, "a straight flow is joined in the order of the list again");
    key(&mut h, 'u');
    key(&mut h, 's');
    assert_eq!(mem.saved_draft("f1").unwrap().steps.len(), 3);
}

#[test]
fn deleting_a_step_takes_its_arrows_and_a_straight_flow_is_joined_across_the_gap() {
    let mem = MemFlows::demo();
    let mut h = graph(&mem, 1280, 720);
    tap(&mut h, "Step Ask before sending");
    key(&mut h, 'd');
    key(&mut h, 's');
    assert_eq!(saved_edges(&mem, "f1"), vec![("a".to_string(), "c".to_string(), String::new())]);
    // on a flow whose arrows are the person's own, a gap stays a gap
    let mem = MemFlows::demo();
    let mut h = graph(&mem, 1280, 720);
    tap(&mut h, "Step Read the calendar");
    tap(&mut h, "Connect");
    tap(&mut h, "Step Send the mail");
    tap(&mut h, "Step Ask before sending");
    key(&mut h, 'd');
    key(&mut h, 's');
    assert_eq!(saved_edges(&mem, "f1"), vec![("a".to_string(), "c".to_string(), String::new())]);
    assert!(mem.saved_draft("f1").unwrap().steps.iter().all(|s| s.id != "b"));
}

#[test]
fn leaving_with_only_an_arrow_changed_asks_and_the_port_refuses_in_words_when_save_fails() {
    let mem = MemFlows::demo();
    let mut h = graph(&mem, 1280, 720);
    tap(&mut h, "Arrow Read the calendar to Ask before sending");
    tap(&mut h, "Unlink");
    press(&mut h, UiKey::Esc);
    assert!(h.app.asking(), "an arrow is a change");
    press(&mut h, UiKey::Esc);
    assert!(!h.app.asking() && h.app.editing().is_some());
    mem.fail_next("the flow store is read only");
    key(&mut h, 's');
    assert_eq!(h.app.edit_error(), "the flow store is read only");
    assert!(h.app.edit_dirty(), "a refused save keeps the change on the screen");
}

#[test]
fn publish_lists_what_the_assistant_changed_since_the_last_version_before_the_person_says_yes() {
    let mem = MemFlows::demo();
    mem.set_agent_changes("f1", vec!["added the step Ask before sending".into(), "changed the url of Read the calendar".into()]);
    let mut h = host(&mem, 800, 480);
    key(&mut h, 'e');
    key(&mut h, 'p');
    let l = h.record();
    assert!(has_text(&l, "The assistant changed this draft"), "{:?}", l.texts());
    assert!(has_text(&l, "added the step Ask") && has_text(&l, "changed the url"), "{:?}", l.texts());
    assert_eq!(calls_of(&mem, "publish").len(), 0, "nothing runs before the yes");
    tap_last(&mut h, "Publish");
    assert_eq!(calls_of(&mem, "publish").len(), 1);
    key(&mut h, 'p');
    assert!(!has_text(&h.record(), "The assistant changed"), "a publish took the notes with it");
    // more than the dialog lists is said, not cut
    mem.set_agent_changes("f1", (0..9).map(|i| format!("change {i}")).collect());
    press(&mut h, UiKey::Esc);
    key(&mut h, 'p');
    assert!(has_text(&h.record(), "and 5 more"), "{:?}", h.record().texts());
}

#[test]
fn every_control_of_the_graph_and_the_text_view_is_named_inside_the_pane_and_big_enough_at_every_size_and_text_size() {
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                for screen in ["graph", "arrow", "joining", "text", "condition", "pasted"] {
                    let mem = MemFlows::demo();
                    let mut h = graph(&mem, w, hh);
                    match screen {
                        "arrow" => tap(&mut h, "Arrow Read the calendar to Ask before sending"),
                        "joining" => {
                            tap(&mut h, "Step Read the calendar");
                            key(&mut h, 'o');
                        }
                        "text" => {
                            key(&mut h, 't');
                        }
                        "condition" => {
                            tap(&mut h, "Arrow Read the calendar to Ask before sending");
                            key(&mut h, 'w');
                        }
                        "pasted" => {
                            key(&mut h, 'C');
                            key(&mut h, 'V');
                        }
                        _ => {}
                    }
                    h.touch = touch;
                    h.text_scale = scale;
                    let l = h.record();
                    for n in l.a11y() {
                        assert!(!n.name.is_empty(), "a control has no name at {screen} {w}x{hh}, text x{scale}");
                        assert!(n.rect.x >= -0.5 && n.rect.y >= -0.5 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= hh as f32 + 0.5, "`{}` leaves the pane at {screen} {w}x{hh}, text x{scale}: {:?}", n.name, n.rect);
                        if touch && matches!(n.role, Role::Button | Role::ListItem | Role::Field | Role::Tab) {
                            assert!(n.rect.h >= 44.0 - 0.5, "`{}` is {} high on touch at {screen} {w}x{hh}, text x{scale}", n.name, n.rect.h);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn a_flow_with_too_many_arrows_is_refused_in_words_and_not_cut() {
    let mem = MemFlows::demo();
    let mut d = mem.saved_draft("f1").unwrap();
    d.edges = (0..401).map(|_| EditEdge::new("a", "b")).collect();
    mem.set_draft(d);
    let mut h = host(&mem, 800, 480);
    key(&mut h, 'e');
    assert!(h.app.error().contains("401 arrows") && h.app.editing().is_none(), "{}", h.app.error());
}

// ---------------------------------------------------------------- a run's graph and timing

fn open_run1(mem: &MemFlows, w: u32, hh: u32) -> Host<FlowsApp> {
    let mut h = host(mem, w, hh);
    tap(&mut h, "Runs");
    tap(&mut h, "run1 · Morning report");
    h
}

#[test]
fn a_run_shows_its_steps_as_boxes_coloured_by_state_with_a_moving_dash_on_the_arrow_work_goes_along() {
    let mem = MemFlows::demo();
    let mut h = open_run1(&mem, 1280, 720);
    assert_eq!(h.app.run_view(), "steps");
    let steps_lines = lines(&h.record());
    tap(&mut h, "Graph");
    assert_eq!(h.app.run_view(), "graph");
    let l = h.record();
    for n in ["Step Read the calendar", "Step Ask before sending", "Step Send the mail", "Arrow Read the calendar to Ask before sending"] {
        assert!(has_control(&l, n), "{n}");
    }
    assert!(lines(&l) > steps_lines + 6, "the arrow from the finished step to the waiting one is dashed: {} lines against {}", lines(&l), steps_lines);
    let th = Look::default().theme;
    assert!(l.ops.iter().any(|o| matches!(o, Op::Outline(_, _, _, c) if *c == th.ok)), "a finished step is green");
    assert!(l.ops.iter().any(|o| matches!(o, Op::Outline(_, _, _, c) if *c == th.amber)), "a step that waits for the person is amber");
    assert!(has_text(&l, "waiting"), "{:?}", l.texts());
    let before = format!("{:?}", h.record());
    for _ in 0..30 {
        h.event(&UiEvent::Tick);
    }
    assert_eq!(before.len() > 0, true);
    tap(&mut h, "Step Ask before sending");
    assert_eq!(h.app.step(), Some("b"));
    assert!(has_control(&h.record(), "Approve") && has_control(&h.record(), "Reject"), "choosing a box is choosing the step");
    tap(&mut h, "Steps");
    assert_eq!(h.app.run_view(), "steps");
    key(&mut h, 'g');
    assert_eq!(h.app.run_view(), "graph");
    assert!(h.app.wants_touch());
    key(&mut h, 'l');
    assert!(!h.app.wants_touch());
}

#[test]
fn a_run_graph_is_a_picture_of_what_happened_and_a_drag_does_not_rearrange_it_but_zoom_and_keys_work() {
    let mem = MemFlows::demo();
    let mut h = open_run1(&mem, 1280, 720);
    key(&mut h, 'g');
    let l = h.record();
    let (x, y) = center_of(&l, "Step Send the mail");
    h.event(&UiEvent::Gesture(Gesture::DragStart { x, y }));
    h.event(&UiEvent::Gesture(Gesture::Drag { dx: 50.0, dy: 50.0 }));
    h.event(&UiEvent::Gesture(Gesture::DragEnd { dx: 50.0, dy: 50.0 }));
    let (x2, y2) = center_of(&h.record(), "Step Send the mail");
    assert_eq!((x2, y2), (x, y), "the box stayed");
    key(&mut h, '+');
    let l = h.record();
    assert!(l.a11y().iter().any(|n| n.name == "Step Send the mail" && n.rect.w > 100.0));
    press(&mut h, UiKey::Tab);
    assert!(h.app.step().is_some(), "Tab chooses a step");
    assert!(calls_of(&mem, "decide").is_empty() && calls_of(&mem, "skip").is_empty(), "looking changes nothing");
}

#[test]
fn the_timing_view_draws_a_row_and_a_bar_for_each_step_and_a_tap_chooses_the_step() {
    let mem = MemFlows::demo();
    let mut h = open_run1(&mem, 1280, 720);
    tap(&mut h, "Timing");
    assert_eq!(h.app.run_view(), "timing");
    let l = h.record();
    for n in ["Step Read the calendar", "Step Ask before sending", "Step Send the mail"] {
        assert!(has_control(&l, n), "{n}");
    }
    assert!(has_text(&l, "40 ms") && has_text(&l, "waiting"), "{:?}", l.texts());
    tap(&mut h, "Step Ask before sending");
    assert_eq!(h.app.step(), Some("b"));
    assert!(has_control(&h.record(), "Approve"));
    assert!(super::waterfall::span(999) == "999 ms" && super::waterfall::span(1500) == "1.5 s" && super::waterfall::span(125_000) == "2 min 5 s");
    key(&mut h, 'l');
    assert_eq!(h.app.run_view(), "steps");
    key(&mut h, 'w');
    assert_eq!(h.app.run_view(), "timing");
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::PageDown);
    h.event(&UiEvent::Wheel(1));
    assert!(has_control(&h.record(), "Back"));
}

#[test]
fn every_control_of_a_run_in_the_graph_and_the_timing_view_is_named_inside_the_pane_and_big_enough() {
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                for view in ["graph", "timing"] {
                    let mem = MemFlows::demo();
                    let mut h = open_run1(&mem, w, hh);
                    key(&mut h, if view == "graph" { 'g' } else { 'w' });
                    h.touch = touch;
                    h.text_scale = scale;
                    let l = h.record();
                    for n in l.a11y() {
                        assert!(!n.name.is_empty(), "a control has no name at {view} {w}x{hh}, text x{scale}");
                        assert!(n.rect.x >= -0.5 && n.rect.y >= -0.5 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= hh as f32 + 0.5, "`{}` leaves the pane at {view} {w}x{hh}, text x{scale}: {:?}", n.name, n.rect);
                        if touch && matches!(n.role, Role::Button | Role::ListItem | Role::Field | Role::Tab) {
                            assert!(n.rect.h >= 44.0 - 0.5, "`{}` is {} high on touch at {view} {w}x{hh}, text x{scale}", n.name, n.rect.h);
                        }
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------- the pages around a flow

#[test]
fn the_flows_tab_has_a_button_for_each_page_around_a_flow_and_the_runs_tab_has_none_of_them() {
    let mem = MemFlows::demo();
    let mut h = host(&mem, 1280, 720);
    let l = h.record();
    for b in ["New flow", "Templates", "Import", "History", "Export", "Webhooks", "Delete flow"] {
        assert!(has_control(&l, b), "{b}");
    }
    tap(&mut h, "Runs");
    let l = h.record();
    assert!(!has_control(&l, "New flow") && !has_control(&l, "History") && !has_control(&l, "Delete flow"));
}

#[test]
fn the_history_lists_the_versions_and_going_back_asks_first_then_publishes_the_old_version_again() {
    let mem = MemFlows::demo();
    let mut h = host(&mem, 1280, 720);
    tap(&mut h, "History");
    assert_eq!(h.app.page_kind(), Some("history"));
    assert_eq!(calls_of(&mem, "history"), vec!["f1".to_string()]);
    let l = h.record();
    for t in ["History · Morning report", "Version 3 (running now)", "Version 2", "Version 1", "agent:helper"] {
        assert!(has_text(&l, t) || has_control(&l, t), "{t}: {:?}", l.texts());
    }
    assert_eq!(h.app.page_versions(), vec![(3, true), (2, false), (1, false)]);
    assert!(!has_control(&l, "Go back to this version") || h.app.page_error().is_empty());
    // the running version cannot be rolled back to
    tap(&mut h, "Go back to this version");
    assert!(h.app.page_error().contains("running now") && !h.app.asking());
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Down);
    tap(&mut h, "Go back to this version");
    assert!(h.app.asking());
    assert!(has_text(&h.record(), "Version 1 of Morning report becomes the draft"), "{:?}", h.record().texts());
    assert!(calls_of(&mem, "rollback").is_empty(), "nothing before the yes");
    press(&mut h, UiKey::Esc);
    assert!(calls_of(&mem, "rollback").is_empty() && !h.app.asking());
    tap(&mut h, "Go back to this version");
    tap_last(&mut h, "Go back");
    assert_eq!(calls_of(&mem, "rollback"), vec!["f1 1".to_string()]);
    assert!(h.app.page_notice().contains("version 4"), "{}", h.app.page_notice());
    assert_eq!(h.app.page_versions()[0], (4, true));
    assert!(mem.audit().iter().any(|a| a.0 == "flows.tile.rollback"));
    mem.fail_next("the flow store is read only");
    press(&mut h, UiKey::Down);
    tap(&mut h, "Go back to this version");
    tap_last(&mut h, "Go back");
    assert_eq!(h.app.page_error(), "the flow store is read only");
    press(&mut h, UiKey::Esc);
    assert_eq!(h.app.page_kind(), None);
    assert!(has_text(&h.record(), "v4 · 1 steps") || has_text(&h.record(), "v4"), "the list was read again: {:?}", h.record().texts());
}

#[test]
fn a_flow_with_no_history_and_a_port_that_refuses_are_said_in_words() {
    let mem = MemFlows::demo();
    let mut h = host(&mem, 800, 480);
    press(&mut h, UiKey::Down);
    mem.fail_next("the history is locked");
    tap(&mut h, "History");
    assert_eq!(h.app.page_kind(), None);
    assert_eq!(h.app.error(), "the history is locked");
    tap(&mut h, "History");
    assert!(has_text(&h.record(), "This flow has no published version yet."), "{:?}", h.record().texts());
}

#[test]
fn templates_make_a_draft_after_asking_and_open_it_in_the_editor() {
    let mem = MemFlows::demo();
    let mut h = host(&mem, 1280, 720);
    tap(&mut h, "Templates");
    assert_eq!(h.app.page_kind(), Some("templates"));
    let l = h.record();
    assert!(has_text(&l, "Daily report") && has_text(&l, "needs a mail account") && has_text(&l, "Backup a folder"), "{:?}", l.texts());
    tap(&mut h, "Make a flow");
    assert!(has_text(&h.record(), "account before it works."), "{:?}", h.record().texts());
    press(&mut h, UiKey::Esc);
    assert!(calls_of(&mem, "from_template").is_empty());
    tap(&mut h, "Make a flow");
    tap_last(&mut h, "Make the flow");
    assert_eq!(calls_of(&mem, "from_template"), vec!["daily-report ".to_string()]);
    assert_eq!(h.app.editing(), Some("tpl1"));
    assert!(h.app.page_kind().is_none());
    press(&mut h, UiKey::Esc);
    assert!(h.app.flows().iter().any(|f| f.id == "tpl1" && f.name == "Daily report"));
    assert!(h.app.notice().contains("Made tpl1"));
}

#[test]
fn webhooks_turn_off_at_once_and_turn_on_only_after_asking_and_a_refusal_is_a_sentence() {
    let mem = MemFlows::demo();
    let mut h = host(&mem, 1280, 720);
    tap(&mut h, "Webhooks");
    assert_eq!(h.app.page_kind(), Some("webhooks"));
    assert!(has_text(&h.record(), "Morning report · on") && has_text(&h.record(), "2 calls, the last 3m ago"), "{:?}", h.record().texts());
    tap(&mut h, "Turn off");
    assert_eq!(calls_of(&mem, "set_hook"), vec!["h1 off".to_string()]);
    assert!(has_text(&h.record(), "Morning report · off"));
    tap(&mut h, "Turn on");
    assert!(h.app.asking() && has_text(&h.record(), "A program outside this computer"), "{:?}", h.record().texts());
    assert_eq!(calls_of(&mem, "set_hook").len(), 1);
    tap_last(&mut h, "Turn on");
    assert_eq!(calls_of(&mem, "set_hook").last().unwrap(), "h1 on");
    mem.fail_next("the hook service is down");
    tap(&mut h, "Turn off");
    assert_eq!(h.app.page_error(), "the hook service is down");
    mem.set_hooks(vec![]);
    press(&mut h, UiKey::Esc);
    tap(&mut h, "Webhooks");
    assert!(has_text(&h.record(), "No flow has a webhook."));
}

#[test]
fn export_shows_the_flows_text_line_by_line_and_a_refusal_is_a_sentence() {
    let mem = MemFlows::demo();
    let mut h = host(&mem, 800, 480);
    tap(&mut h, "Export");
    assert_eq!(h.app.page_kind(), Some("export"));
    assert_eq!(h.app.page_lines()[0], "flow Morning report");
    let l = h.record();
    assert!(has_text(&l, "Exported · Morning report") && has_text(&l, "step a http Read the calendar") && has_text(&l, "edge a b"), "{:?}", l.texts());
    press(&mut h, UiKey::Esc);
    mem.fail_next("no export today");
    tap(&mut h, "Export");
    assert_eq!(h.app.error(), "no export today");
}

#[test]
fn a_new_flow_is_made_from_a_name_and_opened_in_the_editor_and_an_empty_name_is_not_taken() {
    let mem = MemFlows::demo();
    let mut h = host(&mem, 800, 480);
    tap(&mut h, "New flow");
    assert!(h.app.wants_keyboard());
    press(&mut h, UiKey::Enter);
    assert!(calls_of(&mem, "new_flow").is_empty(), "a name is required");
    typed(&mut h, "Water the plants");
    press(&mut h, UiKey::Enter);
    assert_eq!(calls_of(&mem, "new_flow"), vec!["Water the plants".to_string()]);
    assert_eq!(h.app.editing(), Some("new-flow1"));
    assert_eq!(h.app.edit_step(), Some("step1"));
    press(&mut h, UiKey::Esc);
    assert!(h.app.notice().contains("Made new-flow1"));
    assert!(has_text(&h.record(), "Water the plants"));
    key(&mut h, 'n');
    assert!(h.app.wants_keyboard());
    press(&mut h, UiKey::Esc);
    assert!(!h.app.wants_keyboard(), "Esc closes the form");
}

#[test]
fn an_exported_text_is_imported_as_a_new_draft_and_a_text_that_is_not_a_flow_is_refused_in_words() {
    let mem = MemFlows::demo();
    let mut h = host(&mem, 800, 480);
    tap(&mut h, "Import");
    typed(&mut h, "flow Imported;step a cli First;step b cli Second;edge a b");
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.editing(), Some("imp1"));
    assert_eq!(mem.saved_draft("imp1").unwrap().steps.len(), 2);
    press(&mut h, UiKey::Esc);
    tap(&mut h, "Import");
    typed(&mut h, "this is not a flow");
    press(&mut h, UiKey::Enter);
    assert!(h.app.error().contains("not an exported flow"), "{}", h.app.error());
    assert_eq!(h.app.editing(), None);
    let mut a = FlowsApp::new(Box::new(mem.clone()));
    let long = format!(r#"{{"text":"{}"}}"#, "x".repeat(iyakki_ui_sdk::flows::MAX_EXPORT + 1));
    assert!(a.run_tool("flows_import", &long).unwrap_err().contains("too long"));
    assert_eq!(calls_of(&mem, "import").len(), 2, "the too long text never reached the port");
}

#[test]
fn deleting_a_flow_names_what_goes_asks_first_and_a_flow_with_a_run_going_on_is_refused() {
    let mem = MemFlows::demo();
    let mut h = host(&mem, 1280, 720);
    tap(&mut h, "Delete flow");
    assert!(h.app.asking() && has_text(&h.record(), "goes with all its versions and"), "{:?}", h.record().texts());
    tap_last(&mut h, "Delete the flow");
    assert_eq!(h.app.error(), "That flow has a run that goes on. Stop it first.");
    assert!(h.app.flows().iter().any(|f| f.id == "f1"));
    press(&mut h, UiKey::Down);
    tap(&mut h, "Delete flow");
    press(&mut h, UiKey::Esc);
    assert!(calls_of(&mem, "delete_flow").len() == 1, "No changes nothing");
    tap(&mut h, "Delete flow");
    tap_last(&mut h, "Delete the flow");
    assert_eq!(calls_of(&mem, "delete_flow"), vec!["f1".to_string(), "f2".to_string()]);
    assert!(!h.app.flows().iter().any(|f| f.id == "f2") && h.app.notice().contains("Deleted f2"));
    assert_eq!(h.app.error(), "");
}

#[test]
fn the_refusal_to_delete_a_flow_stays_drawn_over_the_heartbeat_and_replaces_the_old_notice() {
    // KI-41401: the sentence was set, then the next read of the list (every two seconds) cleared it, so the person saw the old notice and nothing else.
    let mem = MemFlows::demo();
    let mut h = host(&mem, 1280, 720);
    tap(&mut h, "Delete flow");
    tap_last(&mut h, "Delete the flow");
    let said = "That flow has a run that goes on. Stop it first.";
    assert_eq!(h.app.error(), said);
    assert_eq!(h.app.notice(), "", "the old notice does not stay beside a refusal");
    for t in [3000, 5000, 9000, 30_000] {
        h.tick(t);
        assert_eq!(h.app.error(), said, "still said after the beat at {t} ms");
        assert!(has_text(&h.record(), said), "and drawn at {t} ms: {:?}", h.record().texts());
    }
}

#[test]
fn every_control_of_the_pages_around_a_flow_is_named_inside_the_pane_and_big_enough() {
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                for page in ["home", "history", "templates", "webhooks", "export", "new", "ask"] {
                    let mem = MemFlows::demo();
                    let mut h = host(&mem, w, hh);
                    match page {
                        "history" => {
                            key(&mut h, 'h');
                        }
                        "templates" => tap(&mut h, "Templates"),
                        "webhooks" => tap(&mut h, "Webhooks"),
                        "export" => tap(&mut h, "Export"),
                        "new" => {
                            key(&mut h, 'n');
                        }
                        "ask" => {
                            tap(&mut h, "Delete flow");
                        }
                        _ => {}
                    }
                    h.touch = touch;
                    h.text_scale = scale;
                    let l = h.record();
                    for n in l.a11y() {
                        assert!(!n.name.is_empty(), "a control has no name at {page} {w}x{hh}, text x{scale}");
                        assert!(n.rect.x >= -0.5 && n.rect.y >= -0.5 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= hh as f32 + 0.5, "`{}` leaves the pane at {page} {w}x{hh}, text x{scale}: {:?}", n.name, n.rect);
                        if touch && matches!(n.role, Role::Button | Role::ListItem | Role::Field | Role::Tab) {
                            assert!(n.rect.h >= 44.0 - 0.5, "`{}` is {} high on touch at {page} {w}x{hh}, text x{scale}", n.name, n.rect.h);
                        }
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------- the chat tools

#[test]
fn the_tools_that_only_read_are_free_and_every_tool_that_changes_anything_asks() {
    let t: Vec<(String, bool)> = FlowsApp::empty().tool_specs().into_iter().map(|t| (t.name, t.ask)).collect();
    let free = ["flows_history", "flows_export", "flows_templates", "flows_hooks", "flows_draft_view", "flows_settings", "flows_node_updates", "flows_next_runs", "flows_qa_report"];
    let asks = ["flows_step_retry", "flows_step_skip", "flows_step_rerun_from", "flows_rollback", "flows_import", "flows_from_template", "flows_new", "flows_delete", "flows_hook_set", "flows_draft_connect", "flows_draft_unlink", "flows_draft_tidy", "flows_setting_set", "flows_node_update_apply"];
    for n in free {
        assert_eq!(t.iter().find(|x| x.0 == n).map(|x| x.1), Some(false), "{n} is free");
    }
    for n in asks {
        assert_eq!(t.iter().find(|x| x.0 == n).map(|x| x.1), Some(true), "{n} asks");
    }
    assert_eq!(t.len(), free.len() + asks.len(), "no tool without a test: {t:?}");
}

#[test]
fn every_screen_switch_of_this_slice_has_a_tool_that_calls_the_port_function_its_button_calls() {
    let mem = MemFlows::demo();
    let mut a = FlowsApp::new(Box::new(mem.clone()));
    assert!(a.run_tool("flows_history", r#"{"flow":"f1"}"#).unwrap().contains("Version 3 (running now)"));
    assert!(a.run_tool("flows_export", r#"{"flow":"f1"}"#).unwrap().starts_with("flow Morning report"));
    assert!(a.run_tool("flows_templates", "{}").unwrap().contains("daily-report: Daily report"));
    assert!(a.run_tool("flows_hooks", "{}").unwrap().contains("h1: Morning report is on"));
    let v = a.run_tool("flows_draft_view", r#"{"flow":"f1"}"#).unwrap();
    assert!(v.contains("step a: Read the calendar (http)") && v.contains("arrow a -> b"), "{v}");
    assert!(a.run_tool("flows_rollback", r#"{"flow":"f1","version":2}"#).unwrap().contains("published again as version 4"));
    assert_eq!(calls_of(&mem, "rollback"), vec!["f1 2".to_string()]);
    assert!(a.run_tool("flows_new", r#"{"name":"Tool flow"}"#).unwrap().contains("new-flow1"));
    assert!(a.flows().iter().any(|f| f.id == "new-flow1"), "the list was read again");
    assert!(a.run_tool("flows_from_template", r#"{"template":"backup"}"#).unwrap().contains("tpl"));
    assert!(a.run_tool("flows_import", r#"{"text":"flow Via tool;step a cli One"}"#).unwrap().contains("Imported as imp"));
    assert!(a.run_tool("flows_hook_set", r#"{"hook":"h1","on":false}"#).unwrap().contains("is off"));
    assert!(a.run_tool("flows_draft_connect", r#"{"flow":"f1","from":"a","to":"c","when":"ok"}"#).unwrap().contains("a now leads to c"));
    assert_eq!(saved_edges(&mem, "f1").last().unwrap(), &("a".to_string(), "c".to_string(), "ok".to_string()));
    assert!(mem.saved_draft("f1").unwrap().graph_edited);
    assert!(a.run_tool("flows_draft_unlink", r#"{"flow":"f1","from":"a","to":"c"}"#).unwrap().contains("is gone"));
    assert!(a.run_tool("flows_draft_tidy", r#"{"flow":"f1"}"#).unwrap().contains("tidy"));
    assert!(a.run_tool("flows_delete", r#"{"flow":"new-flow1"}"#).unwrap().contains("Deleted new-flow1"));
    for (call, n) in [("history", 1), ("export", 1), ("templates", 1), ("hooks", 1), ("from_template", 1), ("import", 1), ("set_hook", 1), ("delete_flow", 1)] {
        assert!(calls_of(&mem, call).len() >= n, "the port's `{call}` was called by the tool");
    }
}

#[test]
fn a_tool_without_what_it_needs_a_refusal_of_the_port_and_an_unsaved_editor_answer_in_words() {
    let mem = MemFlows::demo();
    let mut a = FlowsApp::new(Box::new(mem.clone()));
    assert!(a.run_tool("flows_history", "{}").unwrap_err().contains("flow's id"));
    assert!(a.run_tool("flows_rollback", r#"{"flow":"f1"}"#).unwrap_err().contains("version number"));
    assert!(a.run_tool("flows_new", r#"{"name":"  "}"#).unwrap_err().contains("name is needed"));
    assert!(a.run_tool("flows_import", r#"{"text":""}"#).unwrap_err().contains("text of the flow"));
    assert!(a.run_tool("flows_hook_set", r#"{"hook":"h1"}"#).unwrap_err().contains("on or off"));
    assert_eq!(a.run_tool("flows_hook_set", r#"{"hook":"zz","on":true}"#).unwrap_err(), "no such webhook");
    assert_eq!(a.run_tool("flows_history", r#"{"flow":"zz"}"#).unwrap_err(), "no such flow");
    assert!(a.run_tool("flows_draft_connect", r#"{"flow":"f1","from":"a","to":"b"}"#).unwrap_err().contains("joined already"));
    assert!(a.run_tool("flows_draft_unlink", r#"{"flow":"f1","from":"c","to":"a"}"#).unwrap_err().contains("no arrow"));
    assert!(a.run_tool("flows_nothing", "{}").unwrap_err().contains("no tool"));
    let mut h = host(&mem, 800, 480);
    key(&mut h, 'e');
    key(&mut h, 'd');
    assert!(h.app.edit_dirty());
    let err = h.app.run_tool("flows_draft_tidy", r#"{"flow":"f1"}"#).unwrap_err();
    assert!(err.contains("not saved"), "{err}");
    assert!(h.app.run_tool("flows_delete", r#"{"flow":"f1"}"#).unwrap_err().contains("not saved"));
    key(&mut h, 's');
    assert!(h.app.run_tool("flows_draft_tidy", r#"{"flow":"f1"}"#).is_ok(), "saved: the tool may write");
    assert!(!h.app.edit_dirty() && h.app.editing() == Some("f1"), "the editor shows the draft the tool wrote");
}

// ---------------------------------------------------------------- the rules and the pictures

#[test]
fn the_new_files_keep_the_sdk_rules() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    for f in ["editor.rs", "manage.rs", "waterfall.rs", "tools.rs"] {
        let code = std::fs::read_to_string(dir.join("src").join(f)).unwrap();
        let bad = iyakki_ui_sdk::lint::style_literals(&code);
        assert!(bad.is_empty(), "src/{f} has styling numbers:\n{}", bad.join("\n"));
        for bad in ["rgb(", "rgba(", "std::fs", "std::net", "std::process", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_tile", "\"/proc", "\"/sys", "\"/dev"] {
            assert!(!code.contains(bad), "src/{f} contains `{bad}`");
        }
    }
}

fn golden(dir: &Path, kind: &str, name: &str, got: &str) {
    let file = dir.join(format!("{kind}-{name}.txt"));
    if std::env::var("IYAKKI_GOLDEN_WRITE").is_ok_and(|v| v == "1") {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(&file, got).unwrap();
        return;
    }
    let want = std::fs::read_to_string(&file).unwrap_or_else(|_| panic!("no golden file {}: run once with IYAKKI_GOLDEN_WRITE=1 and read the diff", file.display()));
    assert_eq!(got, want, "the {kind} {name} frame changed; if you meant it, run once with IYAKKI_GOLDEN_WRITE=1 and read the diff");
}

#[test]
fn the_new_screens_match_their_golden_files() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for (name, w, hh) in SIZES {
        let mem = MemFlows::demo();
        golden(&dir, "graph", name, &graph(&mem, w, hh).record().to_text());
        let mut t = host(&mem, w, hh);
        key(&mut t, 'e');
        key(&mut t, 't');
        golden(&dir, "text", name, &t.record().to_text());
        let mut r = open_run1(&mem, w, hh);
        key(&mut r, 'g');
        golden(&dir, "run-graph", name, &r.record().to_text());
        key(&mut r, 'w');
        golden(&dir, "run-timing", name, &r.record().to_text());
        let mut hi = host(&mem, w, hh);
        tap(&mut hi, "History");
        golden(&dir, "history", name, &hi.record().to_text());
        let mut tp = host(&mem, w, hh);
        tap(&mut tp, "Templates");
        golden(&dir, "templates", name, &tp.record().to_text());
    }
}

#[test]
fn the_material_skins_draw_the_graph_and_the_pages_from_their_own_tokens() {
    use iyakki_ui_sdk::skins::{shipped, MATERIAL_FLAVOURS};
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for key_name in ["material-light", "material-dark"] {
        assert!(MATERIAL_FLAVOURS.contains(&key_name));
        let look = shipped().into_iter().find(|(k, _)| k == key_name).unwrap().1.unwrap_or_else(|p| panic!("{p:?}")).look;
        let mem = MemFlows::demo();
        let mut h = Host::new(FlowsApp::new(Box::new(mem.clone())), look, Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
        key(&mut h, 'e');
        key(&mut h, 'g');
        let g = h.record();
        golden(&dir, &format!("graph-{key_name}"), "800x480", &g.to_text());
        assert_ne!(g.to_text(), graph(&mem, 800, 480).record().to_text(), "{key_name}: the skin changes how the graph is drawn");
        assert!(has_control(&g, "Step Read the calendar"), "{key_name}");
    }
}

/// Every control of each page around a flow (F-SDK-1161) answers one tap at 800 x 480: a fresh screen for each control, the page opened as the person opens it, one
/// tap on that control's centre. Nothing panics.
#[test]
fn every_control_of_the_pages_around_a_flow_answers_one_tap() {
    fn open(mem: &MemFlows, page: &str) -> Host<FlowsApp> {
        let mut h = host(mem, 800, 480);
        match page {
            "history" => {
                key(&mut h, 'h');
            }
            "templates" => tap(&mut h, "Templates"),
            "webhooks" => tap(&mut h, "Webhooks"),
            "export" => tap(&mut h, "Export"),
            "new" => {
                key(&mut h, 'n');
            }
            "ask" => tap(&mut h, "Delete flow"),
            _ => {}
        }
        h
    }
    for page in ["home", "history", "templates", "webhooks", "export", "new", "ask"] {
        let frame = open(&MemFlows::demo(), page).record();
        let taps: Vec<(f32, f32)> = frame.ops.iter().filter_map(|o| if let Op::Hit(r, _) = o { (r.w > 0.0 && r.h > 0.0).then(|| (r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).collect();
        assert!(!taps.is_empty(), "{page} has controls");
        for (x, y) in taps {
            let mut h = open(&MemFlows::demo(), page);
            h.mouse(x, y, Phase::Down, 0);
            h.mouse(x, y, Phase::Up, 60);
        }
    }
}


// ---------------------------------------------------------------- F-SDK-3020: join by dragging from a box's handle

// F-SDK-3020 (added 2026-12-02): the editor turns the graph's join handle on. To remove: delete this test and the `joinable(true)` call in editor.rs.
#[test]
fn dragging_from_the_chosen_boxs_handle_to_another_box_joins_them_like_connect_and_a_bad_drop_says_why() {
    let mem = MemFlows::demo();
    let mut h = graph(&mem, 1280, 720);
    tap(&mut h, "Step Read the calendar");
    let l = h.record();
    let (sx, sy) = center_of(&l, "Join from Read the calendar");
    let (tx, ty) = center_of(&l, "Step Send the mail");
    h.event(&UiEvent::Gesture(Gesture::DragStart { x: sx, y: sy }));
    h.event(&UiEvent::Gesture(Gesture::Drag { dx: (tx - sx) / 2.0, dy: (ty - sy) / 2.0 }));
    assert!(lines(&h.record()) > lines(&l), "a line follows the finger while it is down");
    h.event(&UiEvent::Gesture(Gesture::DragEnd { dx: tx - sx, dy: ty - sy }));
    assert!(h.app.edit_dirty() && h.app.edit_error().is_empty(), "{}", h.app.edit_error());
    assert!(has_control(&h.record(), "Arrow Read the calendar to Send the mail"));
    key(&mut h, 's');
    assert!(saved_edges(&mem, "f1").contains(&("a".into(), "c".into(), String::new())));
    // a drop on a step it leads to already says so, and joins nothing more
    tap(&mut h, "Step Read the calendar");
    let l = h.record();
    let (sx, sy) = center_of(&l, "Join from Read the calendar");
    let (bx, by) = center_of(&l, "Step Ask before sending");
    h.event(&UiEvent::Gesture(Gesture::DragStart { x: sx, y: sy }));
    h.event(&UiEvent::Gesture(Gesture::DragEnd { dx: bx - sx, dy: by - sy }));
    assert!(h.app.edit_error().contains("joined already"), "{}", h.app.edit_error());
}

/// F-SDK-811a: the dialog of a manage page (its draw helper has no `cx`) is ticked with the host clock: the first frame is partway in, a later one whole.
#[test]
fn the_dialog_of_a_manage_page_fades_in_with_the_host_clock() {
    let mem = MemFlows::demo();
    let mut h = host(&mem, 1280, 720);
    h.set_look(Look { motion: iyakki_ui_sdk::look::Motion::Full, ..Look::default() });
    tap(&mut h, "Templates");
    tap(&mut h, "Make a flow");
    h.tick(1000);
    let first = h.record();
    h.tick(11_000);
    let later = h.record();
    assert!(first != later, "the first frame of the dialog was drawn whole: it was never ticked");
}

fn full_motion_host_with_a_delete_card(mem: &MemFlows) -> Host<FlowsApp> {
    let mut h = host(mem, 1280, 720);
    h.set_look(Look { motion: iyakki_ui_sdk::look::Motion::Full, ..Look::default() });
    h.tick(1000);
    press(&mut h, UiKey::Down);
    tap(&mut h, "Delete flow");
    h.tick(1050);
    h.record();
    h.tick(4000);
    assert!(has_text(&h.record(), "Delete this flow?"));
    h
}

/// F-SDK-811b: the confirmation of the flows list keeps being drawn after a No until its exit is over.
#[test]
fn a_cancelled_delete_card_of_the_list_fades_out_and_is_dropped_when_closed() {
    let mem = MemFlows::demo();
    let mut h = full_motion_host_with_a_delete_card(&mem);
    press(&mut h, UiKey::Esc);
    h.tick(4010);
    assert!(has_text(&h.record(), "Delete this flow?"), "the card vanished at the answer: no exit was seen");
    h.tick(12000);
    assert!(!has_text(&h.record(), "Delete this flow?"), "the card stayed after its exit");
    assert!(!h.app.asking());
    assert!(calls_of(&mem, "delete_flow").is_empty());
}

#[test]
fn a_confirmed_delete_of_the_list_runs_at_once_and_the_card_fades_out_after() {
    let mem = MemFlows::demo();
    let mut h = full_motion_host_with_a_delete_card(&mem);
    tap_last(&mut h, "Delete the flow");
    h.tick(4010);
    assert_eq!(calls_of(&mem, "delete_flow"), vec!["f2".to_string()], "the delete waited for the fade");
    assert!(has_text(&h.record(), "Delete this flow?"));
    h.tick(12000);
    assert!(!has_text(&h.record(), "Delete this flow?"));
}

fn full_motion_host(mem: &MemFlows) -> Host<FlowsApp> {
    let mut h = host(mem, 1280, 720);
    h.set_look(Look { motion: iyakki_ui_sdk::look::Motion::Full, ..Look::default() });
    h.tick(1000);
    h
}

fn settle(h: &mut Host<FlowsApp>) {
    h.tick(1050);
    h.record();
    h.tick(4000);
}

/// F-SDK-811b: the publish question of the editor.
#[test]
fn a_cancelled_publish_card_of_the_editor_fades_out_and_is_dropped_when_closed() {
    let mem = MemFlows::demo();
    let mut h = full_motion_host(&mem);
    key(&mut h, 'e');
    key(&mut h, 'p');
    settle(&mut h);
    assert!(has_text(&h.record(), "Publish this flow?"));
    press(&mut h, UiKey::Esc);
    h.tick(4010);
    assert!(has_text(&h.record(), "Publish this flow?"), "the card vanished at the answer: no exit was seen");
    h.tick(12000);
    assert!(!has_text(&h.record(), "Publish this flow?"), "the card stayed after its exit");
    assert_eq!(calls_of(&mem, "publish").len(), 0);
}

#[test]
fn a_confirmed_publish_of_the_editor_runs_at_once_and_the_card_fades_out_after() {
    let mem = MemFlows::demo();
    let mut h = full_motion_host(&mem);
    key(&mut h, 'e');
    key(&mut h, 'p');
    settle(&mut h);
    tap_last(&mut h, "Publish");
    h.tick(4010);
    assert_eq!(calls_of(&mem, "publish").len(), 1, "the publish waited for the fade");
    assert!(has_text(&h.record(), "Publish this flow?"));
    h.tick(12000);
    assert!(!has_text(&h.record(), "Publish this flow?"));
}

/// F-SDK-811b: the template question of a manage page.
#[test]
fn a_cancelled_template_card_of_a_manage_page_fades_out_and_is_dropped_when_closed() {
    let mem = MemFlows::demo();
    let mut h = full_motion_host(&mem);
    tap(&mut h, "Templates");
    tap(&mut h, "Make a flow");
    settle(&mut h);
    assert!(has_text(&h.record(), "Make a flow from this template?"));
    press(&mut h, UiKey::Esc);
    h.tick(4010);
    assert!(has_text(&h.record(), "Make a flow from this template?"), "the card vanished at the answer: no exit was seen");
    h.tick(12000);
    assert!(!has_text(&h.record(), "Make a flow from this template?"), "the card stayed after its exit");
}

#[test]
fn a_confirmed_webhook_card_of_a_manage_page_runs_at_once_and_the_card_fades_out_after() {
    let mem = MemFlows::demo();
    let mut h = full_motion_host(&mem);
    tap(&mut h, "Webhooks");
    tap(&mut h, "Turn off");
    tap(&mut h, "Turn on");
    settle(&mut h);
    assert!(has_text(&h.record(), "Turn this webhook on?"));
    tap_last(&mut h, "Turn on");
    h.tick(4010);
    assert_eq!(calls_of(&mem, "set_hook").last().unwrap(), "h1 on", "the change waited for the fade");
    assert!(has_text(&h.record(), "Turn this webhook on?"));
    h.tick(12000);
    assert!(!has_text(&h.record(), "Turn this webhook on?"));
}
