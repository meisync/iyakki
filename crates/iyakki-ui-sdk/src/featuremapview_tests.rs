// Tests of the Feature map view (F-SDK-7411, lane LC, 2026-12-03): the open rows grouped by their depends-on links as a tree. Written before
// the view. Golden frames live in tests/golden/featuremap and are written the first time a test runs without them.
use crate::app::{Flow, UiApp};
use crate::canvas::Canvas;
use crate::cx::UiCx;
use crate::desktop::{Arrangement, MemDock, MemWallpaper};
use crate::event::{UiEvent, UiKey};
use crate::features::*;
use crate::featuremapview::*;
use crate::geom::Rect;
use crate::host::Host;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::look::Look;
use crate::size::Metrics;

use std::cell::RefCell;
use std::rc::Rc;

/// A group row for the fake port.
fn g(group: usize, id: &str, status: &str, title: &str, waits: &[&str]) -> FeatureGroup {
    FeatureGroup { group, id: id.into(), status: status.into(), title: title.into(), waits_for: waits.iter().map(|s| s.to_string()).collect() }
}

/// Group 1 is a chain (F-A-03, then F-A-02, then F-A-01); group 2 is one row.
fn ledger() -> MemFeatures {
    let mut m = MemFeatures::new();
    m.set_groups(vec![
        g(1, "F-A-03", "planned", "Tile renderer", &[]),
        g(1, "F-A-02", "partial", "Tile list", &["F-A-03 (planned)"]),
        g(1, "F-A-01", "planned", "Tile page", &["F-A-02 (partial)"]),
        g(2, "F-B-01", "planned", "Clock", &[]),
    ]);
    m
}

/// The port the view owns, sharing its fake with the test so the test can change it and read its log.
struct Shared(Rc<RefCell<MemFeatures>>);

impl FeaturesPort for Shared {
    fn list(&mut self) -> Result<Vec<FeatureLine>, FeaturesError> {
        self.0.borrow_mut().list()
    }
    fn detail(&mut self, id: &str) -> Result<FeatureDetail, FeaturesError> {
        self.0.borrow_mut().detail(id)
    }
    fn groups(&mut self) -> Result<Vec<FeatureGroup>, FeaturesError> {
        self.0.borrow_mut().groups()
    }
}

const BASE: u32 = 900;

fn shared(l: MemFeatures) -> (FeatureMapView, Rc<RefCell<MemFeatures>>) {
    let h = Rc::new(RefCell::new(l));
    let mut v = FeatureMapView::new(Box::new(Shared(h.clone())), BASE);
    v.tick();
    (v, h)
}

fn draw(v: &mut FeatureMapView, w: f32, h: f32, touch: bool, scale: f32) -> DisplayList {
    let th = Look::default().theme;
    let m = Metrics::new(w, h, 1.0, scale, touch);
    let mut c = ListCanvas::new(w, h);
    v.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, w, h));
    c.finish()
}

fn texts(l: &DisplayList) -> Vec<String> {
    l.ops.iter().filter_map(|o| match o {
        Op::Text { text, .. } => Some(text.clone()),
        _ => None,
    }).collect()
}

/// A golden file next to the crate's tests: written (and the test failed, to be read) when missing; compared exactly otherwise.
fn golden(name: &str, got: &DisplayList) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/featuremap").join(format!("{name}.txt"));
    let text = got.to_text();
    match std::fs::read_to_string(&path) {
        Ok(want) => assert_eq!(want, text, "{name}: the picture changed; read the difference, then delete {} to write it again", path.display()),
        Err(_) => {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, &text).unwrap();
            panic!("{name}: no golden file; wrote {}, read it and run again", path.display());
        }
    }
}

#[test]
fn the_map_is_a_tree_of_groups_with_each_row_its_status_word_and_what_it_waits_for() {
    let (mut v, _) = shared(ledger());
    let t = texts(&draw(&mut v, 800.0, 480.0, false, 1.0)).join("\n");
    assert!(t.contains("Group 1 (3 rows)"), "{t}");
    assert!(t.contains("F-A-02") && t.contains("partial"), "{t}");
    assert!(t.contains("waits for F-A-03 (planned)"), "{t}");
    assert!(t.contains("Group 2 (1 row)"), "{t}");
}

#[test]
fn the_groups_are_drawn_in_the_order_to_do_them() {
    let (mut v, _) = shared(ledger());
    let ts = texts(&draw(&mut v, 800.0, 480.0, false, 1.0));
    let at = |id: &str| ts.iter().position(|t| t.contains(id)).unwrap_or_else(|| panic!("{id} is not drawn: {ts:?}"));
    assert!(at("F-A-03") < at("F-A-02") && at("F-A-02") < at("F-A-01"), "{ts:?}");
    assert!(at("F-A-01") < at("F-B-01"), "{ts:?}");
}

#[test]
fn enter_on_a_row_selects_it_and_writes_nothing_to_the_port() {
    let (mut v, h) = shared(ledger());
    assert!(v.cursor_to("F-A-02"));
    assert!(v.key(UiKey::Enter));
    assert_eq!(v.selected().as_deref(), Some("F-A-02"));
    assert!(h.borrow().log.is_empty(), "a read-only map asks the port for nothing to change: {:?}", h.borrow().log);
}

#[test]
fn a_port_that_is_unavailable_is_said_in_a_sentence() {
    let (mut v, _) = shared(MemFeatures::unavailable());
    let t = texts(&draw(&mut v, 800.0, 480.0, false, 1.0)).join("\n");
    assert!(t.contains("The feature map is not available on this computer."), "{t}");
}

#[test]
fn an_empty_map_says_there_is_nothing_open_to_group() {
    let (mut v, _) = shared(MemFeatures::new());
    let t = texts(&draw(&mut v, 800.0, 480.0, false, 1.0)).join("\n");
    assert!(t.contains("No open rows to group."), "{t}");
}

#[test]
fn reload_asks_the_port_again_and_shows_what_changed() {
    let (mut v, h) = shared(ledger());
    h.borrow_mut().set_groups(vec![g(1, "F-Z-01", "planned", "New row", &[])]);
    assert!(v.action(BASE + RELOAD));
    let t = texts(&draw(&mut v, 800.0, 480.0, false, 1.0)).join("\n");
    assert!(t.contains("F-Z-01") && !t.contains("F-A-03"), "{t}");
}

#[test]
fn the_view_owns_only_its_own_action_numbers() {
    let (v, _) = shared(ledger());
    assert!(v.owns(BASE) && v.owns(BASE + ACTIONS - 1));
    assert!(!v.owns(BASE - 1) && !v.owns(BASE + ACTIONS));
}

#[test]
fn golden_frames_at_the_three_sizes() {
    for (name, w, h, touch) in [("360x740", 360.0f32, 740.0f32, true), ("800x480", 800.0, 480.0, false), ("1280x720", 1280.0, 720.0, false)] {
        let (mut v, _) = shared(ledger());
        golden(name, &draw(&mut v, w, h, touch, 1.0));
    }
}

/// A host app holding the map: it records what the host told it (actions), as the walk test needs.
struct MapApp {
    view: FeatureMapView,
    told: Vec<u32>,
}

impl UiApp for MapApp {
    fn id(&self) -> &'static str {
        "featuremap"
    }
    fn title(&self) -> String {
        "Feature map".into()
    }
    fn wants_walk(&self) -> bool {
        true
    }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match ev {
            UiEvent::Action(a) => {
                self.told.push(*a);
                if self.view.owns(*a) {
                    self.view.action(*a);
                }
            }
            UiEvent::Key(k) => {
                self.view.key(*k);
            }
            _ => {}
        }
        Flow::Stay
    }
    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let m = cx.metrics();
        self.view.draw(c, &cx.look.theme, &m, Rect::new(0.0, 0.0, w, h));
    }
}

#[test]
fn tab_reaches_the_reload_button_first_and_enter_uses_it_as_a_tap_does() {
    let (v, _) = shared(ledger());
    let mut host = Host::new(MapApp { view: v, told: Vec::new() }, Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&["featuremap"])), Box::new(MemWallpaper::default()));
    host.record();
    host.event(&UiEvent::Key(UiKey::Tab));
    host.event(&UiEvent::Key(UiKey::Enter));
    assert_eq!(host.app.told, vec![BASE + RELOAD], "the first control in the walk is Reload");
}

// ---- F-SDK-9945: loops drawn in the pane (lane plan-b, 2026-12-06), written before the drawing ----

/// A loop of two (F-L-01 and F-L-02 wait for each other), a row that waits on the loop without being in it, a row that waits on itself, and a plain row.
fn looping() -> MemFeatures {
    let mut m = MemFeatures::new();
    m.set_groups(vec![
        g(1, "F-L-01", "planned", "Loop head", &["F-L-02 (planned)"]),
        g(1, "F-L-02", "partial", "Loop tail", &["F-L-01 (planned)"]),
        g(1, "F-L-03", "planned", "Waits on the loop", &["F-L-02 (partial)"]),
        g(2, "F-S-01", "planned", "Waits on itself", &["F-S-01 (planned)"]),
        g(3, "F-P-01", "planned", "Plain", &[]),
    ]);
    m
}

#[test]
fn a_loop_of_rows_that_wait_for_each_other_is_drawn_as_a_loop_with_its_members_named() {
    let (mut v, _) = shared(looping());
    let t = texts(&draw(&mut v, 800.0, 600.0, false, 1.0)).join("\n");
    assert!(t.contains("Loops (2)"), "two loops: the pair and the row that waits on itself: {t}");
    assert!(t.contains("F-L-01, F-L-02 wait for each other"), "{t}");
    assert!(t.contains("F-S-01 waits for itself"), "{t}");
}

#[test]
fn only_the_members_of_a_loop_carry_the_loop_mark_and_a_row_that_merely_waits_on_one_does_not() {
    let (mut v, _) = shared(looping());
    let ts = texts(&draw(&mut v, 800.0, 600.0, false, 1.0));
    let row = |id: &str| ts.iter().find(|t| t.starts_with(id)).unwrap_or_else(|| panic!("{id} is not drawn: {ts:?}")).clone();
    assert!(row("F-L-01  planned").contains("in a loop"), "{ts:?}");
    assert!(row("F-L-02  partial").contains("in a loop"), "{ts:?}");
    assert!(row("F-S-01  planned").contains("in a loop"), "{ts:?}");
    assert!(!row("F-L-03  planned").contains("in a loop") && !row("F-P-01  planned").contains("in a loop"), "{ts:?}");
}

#[test]
fn a_map_with_no_loop_draws_no_loop_branch() {
    let (mut v, _) = shared(ledger());
    let t = texts(&draw(&mut v, 800.0, 480.0, false, 1.0)).join("\n");
    assert!(!t.contains("Loops") && !t.contains("in a loop"), "{t}");
}

#[test]
fn a_loop_line_is_never_picked_as_a_row_and_the_loop_rows_still_are() {
    let (mut v, _) = shared(looping());
    assert!(v.cursor_to("loop-1"));
    v.key(UiKey::Enter);
    assert_eq!(v.selected(), None, "a loop line is not a row");
    assert!(v.cursor_to("F-L-02"));
    v.key(UiKey::Enter);
    assert_eq!(v.selected().as_deref(), Some("F-L-02"));
}
