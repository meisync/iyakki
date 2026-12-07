// Tests of the Background line (F-IDE-93, slice 1 of the Fleet work design): written before the view. It says how the background work goes, draws
// nothing when there is none, asks before Keep is turned on, and holds at three size classes and text 3x.
use crate::geom::Rect;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::look::Look;
use crate::size::Metrics;
use crate::work::*;
use crate::workview::*;

fn busy() -> WorkLine {
    WorkLine { running: 2, queued: 1, waiting: 1, cost_cents: 12, ..Default::default() }
}

fn view(l: WorkLine) -> BackgroundView {
    let mut mem = MemWork::new();
    mem.set_line(l);
    let mut v = BackgroundView::new(Box::new(mem), 900, "iyakki-src");
    v.tick();
    v
}

fn draw(v: &mut BackgroundView, w: f32, h: f32, touch: bool, scale: f32) -> DisplayList {
    let th = Look::default().theme;
    let m = Metrics::new(w, h, 1.0, scale, touch);
    let mut c = ListCanvas::new(w, h);
    let hh = v.height(&m);
    v.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, w, hh));
    c.finish()
}

fn texts(l: &DisplayList) -> Vec<String> {
    l.ops.iter().filter_map(|o| if let Op::Text { text, .. } = o { Some(text.clone()) } else { None }).collect()
}

fn action_named(l: &DisplayList, name: &str) -> u32 {
    l.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == name).then_some(h.action) } else { None }).unwrap_or_else(|| panic!("no control {name}"))
}

#[test]
fn the_line_says_how_the_background_work_goes() {
    let mut v = view(busy());
    assert_eq!(v.text(), "Background: 2 running, 1 queued, 1 waiting for you, 0.12 spent");
    let l = draw(&mut v, 700.0, 300.0, false, 1.0);
    assert!(texts(&l).iter().any(|t| t.starts_with("Background: 2 running")), "{:?}", texts(&l));
}

#[test]
fn with_no_background_work_nothing_is_drawn_and_the_strip_has_no_height() {
    let mut v = view(WorkLine::default());
    let m = Metrics::new(700.0, 300.0, 1.0, 1.0, false);
    assert_eq!(v.height(&m), 0.0);
    assert!(draw(&mut v, 700.0, 300.0, false, 1.0).ops.is_empty());
    // finished work is not news
    let mut done = WorkLine::default();
    done.cost_cents = 500;
    let v = view(done);
    assert_eq!(v.text(), "");
}

#[test]
fn a_core_without_a_ledger_draws_nothing_and_says_nothing() {
    let mut v = BackgroundView::new(Box::new(MemWork::unavailable()), 900, "iyakki-src");
    v.tick();
    assert_eq!(v.text(), "");
    assert!(draw(&mut v, 700.0, 300.0, false, 1.0).ops.is_empty());
}

#[test]
fn the_core_is_read_on_the_first_tick_and_then_every_few_ticks() {
    struct Count(std::rc::Rc<std::cell::Cell<u32>>);
    impl WorkPort for Count {
        fn background(&mut self) -> Result<WorkLine, WorkError> {
            self.0.set(self.0.get() + 1);
            Ok(WorkLine::default())
        }
    }
    let n = std::rc::Rc::new(std::cell::Cell::new(0));
    let mut v = BackgroundView::new(Box::new(Count(n.clone())), 900, "ws");
    v.tick();
    assert_eq!(n.get(), 1);
    for _ in 0..REFRESH_TICKS {
        v.tick();
    }
    assert_eq!(n.get(), 1, "not again before the interval");
    v.tick();
    assert_eq!(n.get(), 2);
}

#[test]
fn keep_asks_first_nothing_is_written_before_the_yes_and_no_leaves_it_off() {
    let mut v = view(busy());
    let l = draw(&mut v, 700.0, 300.0, false, 1.0);
    let keep = action_named(&l, "Keep after sign-out");
    assert!(v.owns(keep) && v.action(keep));
    assert_eq!(v.asking(), Some(true));
    assert!(!v.keeping(), "nothing turned on yet");
    let l = draw(&mut v, 700.0, 300.0, false, 1.0);
    assert!(texts(&l).iter().any(|t| t.contains("iyakki-src") && t.contains("after you sign out")), "{:?}", texts(&l));
    let no = action_named(&l, "No");
    v.action(no);
    assert_eq!((v.asking(), v.keeping()), (None, false));
    // yes
    let l = draw(&mut v, 700.0, 300.0, false, 1.0);
    v.action(action_named(&l, "Keep after sign-out"));
    let l = draw(&mut v, 700.0, 300.0, false, 1.0);
    v.action(action_named(&l, "Yes"));
    assert!(v.keeping());
    let l = draw(&mut v, 700.0, 300.0, false, 1.0);
    assert!(texts(&l).iter().any(|t| t.contains("keeps working after you sign out")), "{:?}", texts(&l));
    action_named(&l, "Stop at sign-out");
}

#[test]
fn a_refusal_of_the_core_is_a_sentence() {
    struct Refuse;
    impl WorkPort for Refuse {
        fn background(&mut self) -> Result<WorkLine, WorkError> {
            Ok(WorkLine { running: 1, ..Default::default() })
        }
        fn set_keep(&mut self, _s: &str, _on: bool) -> Result<String, WorkError> {
            Err(WorkError::Refused("only an administrator may do that".into()))
        }
    }
    let mut v = BackgroundView::new(Box::new(Refuse), 900, "ws");
    v.tick();
    let l = draw(&mut v, 700.0, 300.0, false, 1.0);
    v.action(action_named(&l, "Keep after sign-out"));
    let l = draw(&mut v, 700.0, 300.0, false, 1.0);
    v.action(action_named(&l, "Yes"));
    let l = draw(&mut v, 700.0, 300.0, false, 1.0);
    assert!(texts(&l).iter().any(|t| t.contains("only an administrator")), "{:?}", texts(&l));
}

#[test]
fn it_draws_inside_its_strip_with_big_enough_targets_at_three_sizes_and_triple_text() {
    for (w, h, touch, scale) in [(360.0, 640.0, true, 1.0), (800.0, 600.0, false, 1.0), (1600.0, 900.0, false, 1.0), (360.0, 640.0, true, 3.0), (1600.0, 900.0, false, 3.0)] {
        let mut v = view(busy());
        let m = Metrics::new(w, h, 1.0, scale, touch);
        let th = Look::default().theme;
        let hh = v.height(&m);
        let mut c = ListCanvas::new(w, h);
        v.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, w, hh));
        let l = c.finish();
        for o in &l.ops {
            if let Op::Hit(r, hit) = o {
                if hit.action != u32::MAX {
                    assert!(r.w >= m.min_target() - 0.5 && r.h >= m.min_target() - 0.5, "{} is {}x{} at {w}x{h} scale {scale}", hit.name, r.w, r.h);
                }
                assert!(r.x >= -0.5 && r.right() <= w + 0.5, "{} leaves the width at {w}", hit.name);
                assert!(r.y >= -0.5 && r.bottom() <= hh + 0.5, "{} leaves the strip at {w}x{h}", hit.name);
            }
        }
    }
}

#[test]
fn the_actions_are_keep_yes_no_all_and_one_per_workspace_and_the_view_owns_only_its_own() {
    let v = view(busy());
    assert_eq!(ACTIONS, 5 + MAX_SPACES as u32, "keep, yes, no, all, a chip per workspace, and the open button");
    assert!(v.owns(900) && v.owns(902) && v.owns(900 + ACTIONS - 1) && !v.owns(900 + ACTIONS) && !v.owns(899));
}

// F-IDE-94: the core owns the runs of every workspace; the Features tab shows the others too and lets the person pick one.
fn space(session: &str, running: u32, waiting: u32, open: bool) -> (WorkspaceRun, WorkLine) {
    (WorkspaceRun { session: session.into(), running, waiting, open, ..Default::default() }, WorkLine { running, waiting, ..Default::default() })
}

fn picker_view() -> BackgroundView {
    let mut mem = MemWork::new();
    mem.set_line(WorkLine { running: 3, waiting: 1, ..Default::default() });
    mem.set_workspaces(vec![space("iyakki-src", 1, 0, true), space("site", 2, 1, false)]);
    let mut v = BackgroundView::new(Box::new(mem), 900, "iyakki-src");
    v.tick();
    v
}

#[test]
fn with_work_in_another_workspace_a_picker_shows_each_workspace_with_its_count_of_running() {
    let mut v = picker_view();
    let l = draw(&mut v, 1200.0, 300.0, false, 1.0);
    let names: Vec<String> = l.ops.iter().filter_map(|o| if let Op::Hit(_, h) = o { Some(h.name.clone()) } else { None }).collect();
    assert!(names.contains(&"All workspaces".to_string()), "{names:?}");
    assert!(names.contains(&"iyakki-src · 1 running".to_string()), "{names:?}");
    assert!(names.contains(&"site · 2 running, 1 waiting for you · in the background".to_string()), "{names:?}");
    assert!(texts(&l).iter().any(|t| t.starts_with("Background: 3 running, 1 waiting for you")), "all workspaces by default: {:?}", texts(&l));
    // one workspace only, and it is the open one: no picker, the strip is one row as before
    let mut one = view(busy());
    let m = Metrics::new(1200.0, 300.0, 1.0, 1.0, false);
    assert_eq!(picker_view().height(&m), one.height(&m) * 2.0);
    let l = draw(&mut one, 1200.0, 300.0, false, 1.0);
    assert!(!l.ops.iter().any(|o| matches!(o, Op::Hit(_, h) if h.name == "All workspaces")));
}

#[test]
fn picking_a_workspace_makes_the_line_and_the_keep_switch_about_it_and_all_goes_back() {
    let mut v = picker_view();
    let l = draw(&mut v, 1200.0, 300.0, false, 1.0);
    assert!(v.action(action_named(&l, "site · 2 running, 1 waiting for you · in the background")));
    assert_eq!(v.picked(), Some("site"));
    assert_eq!(v.text(), "Background: 2 running, 1 waiting for you", "the line is the picked workspace's");
    // Keep is asked for the picked workspace, by name, and set for it (not for the open one)
    let l = draw(&mut v, 1200.0, 300.0, false, 1.0);
    v.action(action_named(&l, "Keep after sign-out"));
    let l = draw(&mut v, 1200.0, 300.0, false, 1.0);
    assert!(texts(&l).iter().any(|t| t.contains("Keep working on site")), "{:?}", texts(&l));
    v.action(action_named(&l, "Yes"));
    assert!(v.keeping());
    let l = draw(&mut v, 1200.0, 300.0, false, 1.0);
    v.action(action_named(&l, "All workspaces"));
    assert_eq!(v.picked(), None);
    assert_eq!(v.target(), "iyakki-src");
    assert!(!v.keeping(), "the open session itself was not marked");
    assert_eq!(v.text(), "Background: 3 running, 1 waiting for you");
}

#[test]
fn a_workspace_with_nothing_going_on_says_so_and_a_picked_one_that_is_gone_is_not_picked_any_more() {
    let mut mem = MemWork::new();
    mem.set_workspaces(vec![space("iyakki-src", 0, 0, true), space("site", 0, 0, false)]);
    let mut v = BackgroundView::new(Box::new(mem), 900, "iyakki-src");
    v.tick();
    let l = draw(&mut v, 1200.0, 300.0, false, 1.0);
    assert!(texts(&l).iter().any(|t| t == "Background: nothing running in any workspace"), "{:?}", texts(&l));
    assert!(l.ops.iter().any(|o| matches!(o, Op::Hit(_, h) if h.name == "site · idle · in the background")));
    // a pick of an action number with no workspace behind it changes nothing
    assert!(!v.action(900 + 4 + 5));
    assert_eq!(v.picked(), None);
}

#[test]
fn the_picker_stays_inside_the_strip_at_three_sizes_and_triple_text() {
    for (w, h, touch, scale) in [(360.0, 640.0, true, 1.0), (800.0, 600.0, false, 1.0), (1600.0, 900.0, false, 1.0), (360.0, 640.0, true, 3.0), (1600.0, 900.0, false, 3.0)] {
        let mut v = picker_view();
        let m = Metrics::new(w, h, 1.0, scale, touch);
        let hh = v.height(&m);
        let l = draw(&mut v, w, h, touch, scale);
        for o in &l.ops {
            if let Op::Hit(r, hit) = o {
                assert!(r.x >= -0.5 && r.right() <= w + 0.5, "{} leaves the width at {w} scale {scale}", hit.name);
                assert!(r.y >= -0.5 && r.bottom() <= hh + 0.5, "{} leaves the strip at {w}x{h} scale {scale}", hit.name);
                if hit.action != u32::MAX {
                    assert!(r.h >= m.min_target() - 0.5, "{} is {} tall at {w}x{h} scale {scale}", hit.name, r.h);
                }
            }
        }
    }
}

#[test]
fn mem_work_follows_the_cores_rules() {
    let mut m = MemWork::new();
    assert_eq!(m.keep("ws"), Ok(false));
    assert!(m.set_keep("", true).is_err());
    assert!(m.set_keep("ws", true).unwrap().contains("keeps working"));
    assert_eq!(m.background().unwrap().kept, vec!["ws".to_string()]);
    assert_eq!(MemWork::unavailable().background(), Err(WorkError::Unavailable));
    // workspaces: each with its own line; Keep shows on its chip; a port with no ledger has none to list
    m.set_workspaces(vec![(WorkspaceRun { session: "ws".into(), running: 1, ..Default::default() }, WorkLine { running: 1, ..Default::default() })]);
    let w = m.workspaces().unwrap();
    assert_eq!((w.len(), w[0].keep, w[0].chip().as_str()), (1, true, "ws · 1 running"));
    assert_eq!(m.background_of("ws").unwrap().running, 1);
    assert_eq!(m.background_of("other").unwrap().running, 0);
    assert_eq!(MemWork::unavailable().workspaces(), Err(WorkError::Unavailable));
    assert_eq!(WorkspaceRun { session: "q".into(), queued: 2, ..Default::default() }.chip(), "q · 2 queued");
}

// F-IDE-101: a picked workspace can be opened in the AI IDE (or switched to), written first.
fn folder_space(session: &str, folder: &str, open: bool) -> (WorkspaceRun, WorkLine) {
    (WorkspaceRun { session: session.into(), running: 1, open, folder: folder.into(), ..Default::default() }, WorkLine { running: 1, ..Default::default() })
}

fn open_view() -> BackgroundView {
    let mut mem = MemWork::new();
    mem.set_workspaces(vec![folder_space("iyakki-src", "/w/iyakki-src", true), folder_space("site", "/w/site", false), folder_space("lost", "", false)]);
    let mut v = BackgroundView::new(Box::new(mem), 900, "iyakki-src");
    v.tick();
    v
}

#[test]
fn a_picked_workspace_has_an_open_button_that_asks_the_host_for_that_folder_once() {
    let mut v = open_view();
    let l = draw(&mut v, 1200.0, 300.0, false, 1.0);
    assert!(!l.ops.iter().any(|o| matches!(o, Op::Hit(_, h) if h.name.starts_with("Open "))), "nothing is picked: no open button");
    assert!(v.action(action_named(&l, "site · 1 running · in the background")));
    let l = draw(&mut v, 1200.0, 300.0, false, 1.0);
    let open = action_named(&l, "Open site in the AI IDE");
    assert!(v.take_open().is_none(), "picking asks nothing of the host");
    assert!(v.action(open));
    assert_eq!(v.take_open().as_deref(), Some("/w/site"));
    assert!(v.take_open().is_none(), "taken once");
    // the open workspace says so in words instead of opening a second window of it
    let l = draw(&mut v, 1200.0, 300.0, false, 1.0);
    assert!(v.action(action_named(&l, "iyakki-src · 1 running")));
    let l = draw(&mut v, 1200.0, 300.0, false, 1.0);
    assert!(l.ops.iter().any(|o| matches!(o, Op::Hit(_, h) if h.name == "Switch to iyakki-src")), "an open workspace is switched to");
}

#[test]
fn a_workspace_the_core_gave_no_folder_for_and_the_all_choice_have_no_open_button() {
    let mut v = open_view();
    let l = draw(&mut v, 1200.0, 300.0, false, 1.0);
    assert!(v.action(action_named(&l, "lost · 1 running · in the background")));
    let l = draw(&mut v, 1200.0, 300.0, false, 1.0);
    assert!(!l.ops.iter().any(|o| matches!(o, Op::Hit(_, h) if h.name.starts_with("Open ") || h.name.starts_with("Switch to"))));
    assert!(!v.action(900 + 4 + MAX_SPACES as u32), "the open action with nothing to open changes nothing");
    assert!(v.take_open().is_none());
}

#[test]
fn the_open_button_stays_inside_the_strip_at_three_sizes_and_triple_text() {
    for (w, h, touch, scale) in [(1200.0, 300.0, false, 1.0), (720.0, 300.0, true, 1.0), (360.0, 400.0, true, 3.0)] {
        let mut v = open_view();
        assert!(v.action(900 + 4 + 1), "the second chip is site");
        let m = Metrics::new(w, h, 1.0, scale, touch);
        let th = Look::default().theme;
        let mut c = ListCanvas::new(w, h);
        let hh = v.height(&m);
        v.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, w, hh));
        let l = c.finish();
        for o in &l.ops {
            if let Op::Hit(r, hit) = o {
                assert!(r.right() <= w + 0.5 && r.bottom() <= hh + 0.5, "{} sticks out at {w}x{h} scale {scale}: {r:?}", hit.name);
            }
        }
    }
}

// F-IDE-104: the runs of the person's workspaces as a read-only list (the Board tab's other workspaces).
#[test]
fn the_runs_of_other_workspaces_are_listed_read_only_from_the_port_and_one_workspace_can_be_asked_for() {
    let run = |id: &str, ws: &str, state: &str| WorkRun { id: id.into(), workspace: ws.into(), title: format!("t {id}"), state: state.into(), ..Default::default() };
    let mut mem = MemWork::new();
    mem.set_runs(vec![run("task-1", "site", "running"), run("task-2", "docs", "needs approval"), run("job-j1", "docs", "running")]);
    assert_eq!(mem.runs("").unwrap().len(), 3);
    assert_eq!(mem.runs("docs").unwrap().iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["task-2", "job-j1"]);
    assert!(mem.runs("nowhere").unwrap().is_empty());
    assert!(mem.log.is_empty(), "a read changes nothing and asks nothing");
    assert_eq!(MemWork::unavailable().runs(""), Err(WorkError::Unavailable));
    // a port that cannot say has none
    struct Plain;
    impl WorkPort for Plain {
        fn background(&mut self) -> Result<WorkLine, WorkError> {
            Ok(WorkLine::default())
        }
    }
    assert_eq!(Plain.runs(""), Ok(vec![]));
}
