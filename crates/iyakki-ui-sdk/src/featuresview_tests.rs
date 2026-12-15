// Tests of the Features view (F-IDE-30, F-IDE-66, the card of F-IDE-64, the Resume buttons of F-IDE-65): written before the view (lane I, 2026-12-02).
use crate::event::UiKey;
use crate::features::*;
use crate::featuresview::*;
use crate::geom::Rect;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::look::Look;
use crate::size::Metrics;

use std::cell::RefCell;
use std::rc::Rc;

fn node(id: &str, col: usize, row: usize, colour: &str, offers: Vec<NodeDo>) -> DagNode {
    DagNode { id: id.into(), label: format!("{id} work"), col, row, colour: colour.into(), critical: col == 0, offers }
}

fn detail(id: &str, title: &str, merge: &str, orphan: bool) -> FeatureDetail {
    FeatureDetail {
        line: FeatureLine { id: id.into(), title: title.into(), branch: format!("alpha/{id}"), merge: merge.into(), agent: "copilot".into(), state: "interrupted".into(), start: Some(1000), end: None, orphan },
        summary: format!("{title} summary"),
        decisions: vec![DecisionLine { what: "use a port".into(), why: "the SDK has no I/O".into(), by: "person".into() }],
        implementation: vec!["commit abc1234 add the port".into(), "test run green 3 passed".into()],
        notes: vec!["a note".into()],
        agents: vec!["copilot (gpt)".into()],
        dag: Dag {
            nodes: vec![node("T1", 0, 0, "done", vec![]), node("T2", 1, 0, "interrupted", vec![NodeDo::Resume]), node("T3", 1, 1, "failed", vec![NodeDo::Retry])],
            edges: vec![(1, 0), (2, 0)],
            cols: 2,
            rows: 2,
            notes: vec![],
            plain: vec!["T1 work (done)".into(), "  T2 work (interrupted)".into(), "  T3 work (failed)".into()],
        },
    }
}

fn ledger() -> MemFeatures {
    let mut m = MemFeatures::new();
    m.put(detail("F-1", "First thing", "ahead 2", false));
    m.put(detail("F-2", "Second thing", "open", true));
    m.put(detail("F-3", "Third thing", "merged", false));
    m
}

fn view() -> FeaturesView {
    let mut v = FeaturesView::new(Box::new(ledger()), 800);
    v.tick();
    v
}

struct Shared(Rc<RefCell<MemFeatures>>);
impl FeaturesPort for Shared {
    fn list(&mut self) -> Result<Vec<FeatureLine>, FeaturesError> {
        self.0.borrow_mut().list()
    }
    fn detail(&mut self, id: &str) -> Result<FeatureDetail, FeaturesError> {
        self.0.borrow_mut().detail(id)
    }
    fn card(&mut self) -> Result<Vec<CardLine>, FeaturesError> {
        self.0.borrow_mut().card()
    }
    fn choose(&mut self, c: &CardChoice) -> Result<String, FeaturesError> {
        self.0.borrow_mut().choose(c)
    }
    fn node(&mut self, f: &str, n: &str, w: NodeDo) -> Result<String, FeaturesError> {
        self.0.borrow_mut().node(f, n, w)
    }
    fn park(&mut self, id: &str, why: &str) -> Result<String, FeaturesError> {
        self.0.borrow_mut().park(id, why)
    }
    fn merge(&mut self, id: &str) -> Result<String, FeaturesError> {
        self.0.borrow_mut().merge(id)
    }
    fn import(&mut self) -> Result<String, FeaturesError> {
        self.0.borrow_mut().import()
    }
}

fn shared() -> (FeaturesView, Rc<RefCell<MemFeatures>>) {
    let h = Rc::new(RefCell::new(ledger()));
    let mut v = FeaturesView::new(Box::new(Shared(h.clone())), 800);
    v.tick();
    (v, h)
}

fn draw(v: &mut FeaturesView, w: f32, h: f32, touch: bool, scale: f32) -> DisplayList {
    let th = Look::default().theme;
    let m = Metrics::new(w, h, 1.0, scale, touch);
    let mut c = ListCanvas::new(w, h);
    v.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, w, h));
    c.finish()
}

fn action_named(l: &DisplayList, name: &str) -> u32 {
    l.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == name).then_some(h.action) } else { None }).unwrap_or_else(|| panic!("no control {name}: {:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>()))
}

fn has_control(l: &DisplayList, name: &str) -> bool {
    l.ops.iter().any(|o| matches!(o, Op::Hit(_, h) if h.name == name))
}

fn texts(l: &DisplayList) -> Vec<String> {
    l.ops.iter().filter_map(|o| if let Op::Text { text, .. } = o { Some(text.clone()) } else { None }).collect()
}

fn card() -> Vec<CardLine> {
    vec![
        CardLine { feature: "F-1".into(), title: "First thing".into(), agent: "copilot".into(), cause: "reboot".into(), how: "continues its own session".into() },
        CardLine { feature: "F-2".into(), title: "Second thing".into(), agent: "other".into(), cause: "reboot".into(), how: "starts again from the saved plan step".into() },
    ]
}

#[test]
fn the_list_opens_on_the_first_tick_with_the_orphans_first_and_says_branch_merge_agent_and_state() {
    let mut v = view();
    assert_eq!(v.ids(), ["F-2", "F-1", "F-3"], "the orphan first, then by id");
    let l = draw(&mut v, 700.0, 500.0, false, 1.0);
    let t = texts(&l);
    assert!(t.iter().any(|x| x.contains("F-1") && x.contains("First thing")), "{t:?}");
    assert!(t.iter().any(|x| x.contains("alpha/F-1") && x.contains("ahead 2") && x.contains("copilot") && x.contains("interrupted")), "{t:?}");
    v.tick();
    assert_eq!(v.ids().len(), 3, "a second tick does not read again");
}

#[test]
fn a_tap_opens_the_whole_story_and_back_returns_to_the_list() {
    let mut v = view();
    let l = draw(&mut v, 700.0, 700.0, false, 1.0);
    v.action(action_named(&l, "F-1 First thing"));
    assert_eq!(v.open_id(), Some("F-1"));
    let l = draw(&mut v, 700.0, 700.0, false, 1.0);
    let t = texts(&l);
    assert!(t.iter().any(|x| x.contains("First thing summary")), "{t:?}");
    assert!(t.iter().any(|x| x.contains("use a port") && x.contains("the SDK has no I/O")), "every decision with its reason: {t:?}");
    assert!(t.iter().any(|x| x.contains("commit abc1234")) && t.iter().any(|x| x.contains("test run green")), "{t:?}");
    assert!(t.iter().any(|x| x.contains("copilot (gpt)")), "{t:?}");
    v.action(action_named(&l, "Back"));
    assert_eq!(v.open_id(), None);
}

#[test]
fn expand_draws_the_graph_left_to_right_with_a_box_for_each_task_and_a_line_for_each_edge() {
    let mut v = view();
    v.open("F-1");
    let flat = draw(&mut v, 900.0, 700.0, false, 1.0);
    assert!(!has_control(&flat, "T1 work"), "the graph is closed until Expand");
    v.action(action_named(&flat, "Expand"));
    assert!(v.expanded());
    let l = draw(&mut v, 900.0, 700.0, false, 1.0);
    let rect = |name: &str| l.ops.iter().find_map(|o| if let Op::Hit(r, h) = o { (h.name == name).then_some(*r) } else { None }).unwrap_or_else(|| panic!("no node {name}"));
    let (t1, t2, t3) = (rect("T1 work"), rect("T2 work"), rect("T3 work"));
    assert!(t1.x < t2.x && (t2.x - t3.x).abs() < 1.0 && t3.y > t2.y, "columns left to right, rows downwards: {t1:?} {t2:?} {t3:?}");
    let lines = l.ops.iter().filter(|o| matches!(o, Op::Line(..))).count();
    assert!(lines >= 2, "one line (at least) for each of the two edges: {lines}");
    v.action(action_named(&l, "Collapse"));
    assert!(!v.expanded());
}

#[test]
fn a_small_window_shows_the_plain_list_instead_of_the_graph() {
    let mut v = view();
    v.open("F-1");
    v.key(UiKey::Char('e'));
    let l = draw(&mut v, 400.0, 700.0, false, 1.0);
    let t = texts(&l);
    assert!(t.iter().any(|x| x.contains("T2 work (interrupted)")), "{t:?}");
    assert!(!has_control(&l, "T1 work"), "no boxes at a small size");
}

#[test]
fn a_node_opens_its_page_and_resume_and_retry_go_through_the_port_only_when_the_node_offers_them() {
    let (mut v, h) = shared();
    v.open("F-1");
    v.key(UiKey::Char('e'));
    let l = draw(&mut v, 900.0, 700.0, false, 1.0);
    v.action(action_named(&l, "T2 work"));
    assert_eq!(v.open_node(), Some("T2"));
    let l = draw(&mut v, 900.0, 700.0, false, 1.0);
    assert!(has_control(&l, "Resume") && !has_control(&l, "Retry"), "an interrupted task offers Resume only");
    v.action(action_named(&l, "Resume"));
    assert_eq!(h.borrow().log, vec!["resume F-1 T2"]);
    assert!(v.note().is_some_and(|n| n.contains("T2 queued")), "{:?}", v.note());
    let l = draw(&mut v, 900.0, 700.0, false, 1.0);
    v.action(action_named(&l, "T3 work"));
    let l = draw(&mut v, 900.0, 700.0, false, 1.0);
    assert!(has_control(&l, "Retry") && !has_control(&l, "Resume"));
    v.key(UiKey::Esc);
    assert_eq!(v.open_node(), None, "Esc closes the task page first");
    assert_eq!(v.open_id(), Some("F-1"));
}

#[test]
fn park_needs_the_persons_reason_and_merge_asks_first() {
    let (mut v, h) = shared();
    v.open("F-1");
    let l = draw(&mut v, 700.0, 700.0, false, 1.0);
    v.action(action_named(&l, "Park"));
    assert!(v.wants_keyboard());
    // an empty reason is refused in words and nothing reaches the port
    v.key(UiKey::Enter);
    assert!(h.borrow().log.is_empty());
    v.text("not needed now");
    v.key(UiKey::Enter);
    assert_eq!(h.borrow().log, vec!["park F-1: not needed now"]);
    assert!(!v.wants_keyboard());
    let l = draw(&mut v, 700.0, 700.0, false, 1.0);
    assert!(texts(&l).iter().any(|t| t.contains("parked")), "the page reads the new merge word");
    // Merge asks before it asks the port
    v.action(action_named(&l, "Merge"));
    assert!(v.pending_merge());
    assert_eq!(h.borrow().log.len(), 1, "nothing merged yet");
    let l = draw(&mut v, 700.0, 700.0, false, 1.0);
    v.action(action_named(&l, "Merge now"));
    assert_eq!(h.borrow().log.last().map(String::as_str), Some("merge F-1"));
    // Cancel drops the question
    press(&mut v, 700.0, 700.0, false, 1.0, "Merge");
}

#[test]
fn the_resume_card_shows_each_task_how_it_would_go_and_the_four_choices() {
    let (_, h) = shared();
    h.borrow_mut().set_card(card());
    let mut v = {
        let mut n = FeaturesView::new(Box::new(Shared(h.clone())), 800);
        n.tick();
        n
    };
    let l = draw(&mut v, 700.0, 700.0, false, 1.0);
    let t = texts(&l);
    assert!(t.iter().any(|x| x.contains("2 tasks were running when this computer restarted")), "{t:?}");
    assert!(t.iter().any(|x| x.contains("continues its own session")) && t.iter().any(|x| x.contains("starts again from the saved plan step")), "{t:?}");
    for b in ["Resume all", "Resume the ticked ones", "Leave stopped", "Not now"] {
        assert!(has_control(&l, b), "{b}");
    }
    // tick one, resume the ticked
    v.action(action_named(&l, "Tick F-2"));
    press(&mut v, 700.0, 700.0, false, 1.0, "Resume the ticked ones");
    assert_eq!(h.borrow().log, vec!["choice Ticked F-2"]);
    let l = draw(&mut v, 700.0, 700.0, false, 1.0);
    assert!(texts(&l).iter().any(|x| x.contains("1 task was running when this computer restarted")), "the other one is still on the card");
    v.action(action_named(&l, "Not now"));
    assert!(!v.card_shown(), "Not now hides it for this opening");
    let l = draw(&mut v, 700.0, 700.0, false, 1.0);
    assert!(!has_control(&l, "Resume all"));
}

#[test]
fn the_card_keys_work_without_a_pointer() {
    let (_, h) = shared();
    h.borrow_mut().set_card(card());
    let mut v2 = FeaturesView::new(Box::new(Shared(h.clone())), 800);
    v2.tick();
    let mut v = v2;
    assert!(v.key(UiKey::Char('a')), "a resumes all");
    assert_eq!(h.borrow().log, vec!["choice All"]);
    assert!(!v.card_shown());
}

#[test]
fn import_runs_from_its_button_and_says_what_it_found() {
    let (mut v, h) = shared();
    let l = draw(&mut v, 700.0, 500.0, false, 1.0);
    v.action(action_named(&l, "Import"));
    assert_eq!(h.borrow().log, vec!["import"]);
    assert!(v.note().is_some_and(|n| n.contains("imported")), "{:?}", v.note());
}

#[test]
fn the_keys_move_open_and_go_back() {
    let mut v = view();
    assert!(v.key(UiKey::Down) && v.key(UiKey::Down));
    assert_eq!(v.selected(), 2);
    v.key(UiKey::Down);
    assert_eq!(v.selected(), 2, "stays on the last");
    v.key(UiKey::Up);
    assert!(v.key(UiKey::Enter));
    assert_eq!(v.open_id(), Some("F-1"));
    assert!(v.key(UiKey::Esc));
    assert_eq!(v.open_id(), None);
    assert!(!v.key(UiKey::Esc), "nothing to close: the app may use Esc");
    assert!(!v.key(UiKey::Char('x')));
}

#[test]
fn a_missing_ledger_is_said_once_and_a_refusal_is_a_sentence() {
    let mut v = FeaturesView::new(Box::new(MemFeatures::unavailable()), 0);
    v.tick();
    v.tick();
    assert_eq!(v.error(), Some("The feature ledger is not available here."));
    let l = draw(&mut v, 400.0, 300.0, false, 1.0);
    assert!(texts(&l).iter().any(|t| t.contains("not available")));
    let (mut v, _h) = shared();
    v.open("F-9");
    assert_eq!(v.error(), Some("F-9 is not in the ledger"));
    assert_eq!(v.open_id(), None);
}

#[test]
fn every_control_has_a_name_stays_inside_the_area_and_is_big_enough_at_every_size() {
    for (w, h, touch, scale) in [(320.0f32, 480.0f32, true, 1.0f32), (400.0, 300.0, false, 1.0), (900.0, 700.0, false, 1.5), (1280.0, 800.0, false, 1.0), (320.0, 480.0, true, 2.0), (800.0, 600.0, false, 3.0)] {
        for stage in 0..4 {
            let mut m = ledger();
            m.set_card(card());
            let mut v = FeaturesView::new(Box::new(m), 800);
            v.tick();
            match stage {
                0 => {}
                1 => v.open("F-1"),
                2 => {
                    v.open("F-1");
                    v.key(UiKey::Char('e'));
                }
                _ => {
                    v.open("F-1");
                    v.key(UiKey::Char('e'));
                    v.open_node_named("T2");
                }
            }
            let mt = Metrics::new(w, h, 1.0, scale, touch);
            let l = draw(&mut v, w, h, touch, scale);
            let mut seen = 0;
            for o in &l.ops {
                if let Op::Hit(r, hit) = o {
                    seen += 1;
                    assert!(!hit.name.is_empty());
                    assert!(r.x >= -0.5 && r.y >= -0.5 && r.right() <= w + 0.5 && r.bottom() <= h + 0.5, "{} outside at {w}x{h} stage {stage}: {r:?}", hit.name);
                    assert!(r.h >= mt.min_target() - 0.5, "{} too low at {w}x{h}: {}", hit.name, r.h);
                    assert!(v.owns(hit.action), "{}", hit.name);
                }
            }
            assert!(seen >= 2, "stage {stage} at {w}x{h}");
        }
    }
}

/// Draws, finds the control by its name and presses it (one borrow at a time).
fn press(v: &mut FeaturesView, w: f32, h: f32, touch: bool, scale: f32, name: &str) {
    let l = draw(v, w, h, touch, scale);
    let a = action_named(&l, name);
    v.action(a);
}

/// A ledger whose task resume is refused by the core (the refusal path of F-IDE-66).
struct RefusesResume(MemFeatures);
impl FeaturesPort for RefusesResume {
    fn list(&mut self) -> Result<Vec<FeatureLine>, FeaturesError> {
        self.0.list()
    }
    fn detail(&mut self, id: &str) -> Result<FeatureDetail, FeaturesError> {
        self.0.detail(id)
    }
    fn card(&mut self) -> Result<Vec<CardLine>, FeaturesError> {
        self.0.card()
    }
    fn choose(&mut self, c: &CardChoice) -> Result<String, FeaturesError> {
        self.0.choose(c)
    }
    fn node(&mut self, _f: &str, _n: &str, _w: NodeDo) -> Result<String, FeaturesError> {
        Err(FeaturesError::Refused("the task is still running in another session".into()))
    }
    fn park(&mut self, id: &str, why: &str) -> Result<String, FeaturesError> {
        self.0.park(id, why)
    }
    fn merge(&mut self, id: &str) -> Result<String, FeaturesError> {
        self.0.merge(id)
    }
    fn import(&mut self) -> Result<String, FeaturesError> {
        self.0.import()
    }
}

#[test]
fn at_360_px_the_graph_is_the_plain_list_at_text_one_and_three_times_and_no_control_leaves_the_area() {
    for scale in [1.0f32, 3.0] {
        let mut v = view();
        v.open("F-1");
        v.key(UiKey::Char('e'));
        let l = draw(&mut v, 360.0, 640.0, true, scale);
        let t = texts(&l);
        // the first task line is always on screen; at text 3x the rest of the list scrolls
        assert!(t.iter().any(|x| x.contains("T1 work (done)")), "scale {scale}: {t:?}");
        assert!(!has_control(&l, "T1 work"), "no boxes at 360 px, scale {scale}");
        for o in &l.ops {
            if let Op::Hit(r, hit) = o {
                assert!(r.x >= -0.5 && r.right() <= 360.5, "{} outside 360 px at scale {scale}: {r:?}", hit.name);
            }
        }
    }
}

#[test]
fn at_800_px_expand_draws_the_boxes_and_the_graph_stays_inside_the_window() {
    let mut v = view();
    v.open("F-1");
    let flat = draw(&mut v, 800.0, 600.0, false, 1.0);
    v.action(action_named(&flat, "Expand"));
    let l = draw(&mut v, 800.0, 600.0, false, 1.0);
    assert!(has_control(&l, "T1 work") && has_control(&l, "T3 work"), "the boxes are drawn at 800 px");
    for o in &l.ops {
        if let Op::Hit(r, hit) = o {
            assert!(r.right() <= 800.5 && r.bottom() <= 600.5, "{} outside at 800 px: {r:?}", hit.name);
        }
    }
}

#[test]
fn a_resume_the_core_refuses_is_said_in_words_and_the_task_page_stays_open() {
    let mut v = FeaturesView::new(Box::new(RefusesResume(ledger())), 800);
    v.tick();
    v.open("F-1");
    v.key(UiKey::Char('e'));
    let l = draw(&mut v, 900.0, 700.0, false, 1.0);
    v.action(action_named(&l, "T2 work"));
    let l = draw(&mut v, 900.0, 700.0, false, 1.0);
    v.action(action_named(&l, "Resume"));
    assert!(v.error().is_some_and(|e| e.contains("still running in another session")), "{:?}", v.error());
    assert_eq!(v.open_node(), Some("T2"), "the refusal leaves the page open");
}
