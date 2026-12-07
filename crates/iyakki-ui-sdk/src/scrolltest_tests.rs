//! F-SDK-870: the shared scroll harness (`scrolltest`) and the helpers it checks (`scrollroute`), tried on the SDK's own scrollable parts (a
//! `ScrollArea` page, a `ListView`, a `TreeView`, a `Table`, the chat, terminal, editor, files and audio views) and on apps that are wrong in
//! the ways the harness exists to catch (a region that ignores the wheel, `Wheel(0)` that scrolls, the wheel that goes to the wrong list).

use crate::app::{Flow, UiApp};
use crate::assistant::{ScriptedAssistant, SessionConfig, Turn};
use crate::audioview::AudioView;
use crate::canvas::{Canvas, Hit, Role, TextStyle};
use crate::chatview::ChatView;
use crate::cx::UiCx;
use crate::editorview::EditorView;
use crate::event::{Gesture, UiEvent, UiKey};
use crate::files::MemFiles;
use crate::filesview::FilesView;
use crate::geom::Rect;
use crate::listview::{Item, ListView, Select};
use crate::media::MemMedia;
use crate::scrollarea::ScrollArea;
use crate::scrollroute::{DragWheel, ScrollRoute};
use crate::scrolltest::*;
use crate::size::TypeRole;
use crate::terminal::MemTerminal;
use crate::terminalview::TerminalView;

const ROWS: usize = 80;

fn items(prefix: &str) -> Vec<Item> {
    (0..ROWS).map(|i| Item::new(&format!("{prefix}{i:02}"), &format!("{prefix} {i:02}"))).collect()
}

/// A page of rows in a `ScrollArea`, as the settings pages are.
struct Page {
    area: ScrollArea,
}

impl UiApp for Page {
    fn id(&self) -> &'static str {
        "page"
    }
    fn title(&self) -> String {
        "Page".into()
    }
    fn wants_touch(&self) -> bool {
        true
    }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        self.area.event(ev);
        Flow::Stay
    }
    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let (th, m) = (*cx.colors(), cx.metrics());
        self.area.draw(c, &th, &m, Rect::new(0.0, 0.0, w, h), &mut |c, v| {
            let rh = m.min_target();
            for i in 0..ROWS {
                let r = Rect::new(0.0, i as f32 * rh, v.w, rh);
                c.text(r.x, r.y, m.size(TypeRole::Body), th.text, &format!("Row {i}"), TextStyle::Regular);
                c.hit(r, Hit::new(10 + i as u32, format!("Row {i}"), Role::ListItem));
            }
            ROWS as f32 * rh
        });
    }
}

/// Two lists side by side: the wheel must go to the one under the pointer. `routed` false is the mistake (everything goes to the first).
struct Pair {
    left: ListView,
    right: ListView,
    route: ScrollRoute,
    routed: bool,
    hover: bool,
}

impl Pair {
    fn new(routed: bool) -> Pair {
        let (mut left, mut right) = (ListView::new(100, Select::Single), ListView::new(200, Select::Single));
        left.set_items(items("Left"));
        right.set_items(items("Right"));
        Pair { left, right, route: ScrollRoute::new(), routed, hover: true }
    }
}

const LEFT: u8 = 1;
const RIGHT: u8 = 2;

impl UiApp for Pair {
    fn id(&self) -> &'static str {
        "pair"
    }
    fn title(&self) -> String {
        "Pair".into()
    }
    fn wants_hover(&self) -> bool {
        self.hover
    }
    fn wants_touch(&self) -> bool {
        true
    }
    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        self.route.track(ev, cx.hover.at);
        match ev {
            UiEvent::Wheel(n) => match if self.routed { self.route.wheel_target() } else { Some(LEFT) } {
                Some(RIGHT) => self.right.wheel(*n),
                _ => self.left.wheel(*n),
            },
            UiEvent::Gesture(g) => match self.route.gesture_target(g) {
                Some(RIGHT) => {
                    self.right.gesture(g);
                }
                Some(LEFT) => {
                    self.left.gesture(g);
                }
                _ => {}
            },
            UiEvent::Key(k) => {
                self.left.key(*k);
            }
            _ => {}
        }
        Flow::Stay
    }
    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let (th, m) = (*cx.colors(), cx.metrics());
        self.route.begin_frame();
        let half = w / 2.0;
        let (l, r) = (Rect::new(0.0, 0.0, half, h), Rect::new(half, 0.0, w - half, h));
        self.route.region(LEFT, l);
        self.route.region(RIGHT, r);
        self.left.draw(c, &th, &m, l);
        self.right.draw(c, &th, &m, r);
    }
}

/// A region that draws rows and never scrolls.
struct Dead;

impl UiApp for Dead {
    fn id(&self) -> &'static str {
        "dead"
    }
    fn title(&self) -> String {
        "Dead".into()
    }
    fn event(&mut self, _ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        Flow::Stay
    }
    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let m = cx.metrics();
        for i in 0..ROWS {
            c.text(0.0, i as f32 * m.min_target(), m.size(TypeRole::Body), cx.colors().text, &format!("Row {i}"), TextStyle::Regular);
        }
    }
}

/// Scrolls on `Wheel(0)` as a "positive means one step" implementation does.
struct SignOnly {
    top: usize,
}

impl UiApp for SignOnly {
    fn id(&self) -> &'static str {
        "sign"
    }
    fn title(&self) -> String {
        "Sign".into()
    }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        if let UiEvent::Wheel(d) = ev {
            self.top = if *d > 0 { self.top.saturating_sub(1) } else { (self.top + 1).min(ROWS) };
        }
        Flow::Stay
    }
    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let m = cx.metrics();
        for i in self.top..ROWS {
            c.text(0.0, (i - self.top) as f32 * m.min_target(), m.size(TypeRole::Body), cx.colors().text, &format!("Row {i}"), TextStyle::Regular);
        }
    }
}

#[test]
fn a_scroll_area_page_scrolls_by_wheel_trackpad_finger_and_keys() {
    for (w, h) in [(360, 400), (800, 300), (1280, 500)] {
        let mut host = host_for(Page { area: ScrollArea::new(900) }, w, h);
        host.record();
        let l = host.record();
        let p = page_probe(&l, "page").unwrap_or_else(|| panic!("eighty rows overflow {w}x{h}"));
        let s = check(&mut host, &p).unwrap_or_else(|e| panic!("{w}x{h}: {e}"));
        assert!(s.steps_to_end > 1 && s.keys == Keys::Arrows, "{s:?}");
        assert_eq!(s.touch, Touch::Dragged, "the page asked for fingers");
    }
}

#[test]
fn a_list_scrolls_by_wheel_trackpad_finger_and_keys_under_the_pointer() {
    let mut host = host_for(Pair::new(true), 800, 300);
    host.record();
    let left = Probe::new("left list", Rect::new(0.0, 0.0, 400.0, 300.0)).at(100.0, 150.0).with_keys();
    let right = Probe::new("right list", Rect::new(400.0, 0.0, 400.0, 300.0)).at(600.0, 150.0);
    let all = check_all(&mut host, &[left.clone(), right.clone()]).unwrap_or_else(|e| panic!("{e}"));
    assert!(all.iter().all(|s| s.touch == Touch::Dragged && s.steps_to_end > 1), "{all:?}");
    check_isolated(&mut host, &left, &right).unwrap_or_else(|e| panic!("{e}"));
    check_isolated(&mut host, &right, &left).unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn the_wheel_that_goes_to_the_first_list_is_caught() {
    let mut host = host_for(Pair::new(false), 800, 300);
    host.record();
    let left = Probe::new("left list", Rect::new(0.0, 0.0, 400.0, 300.0)).at(100.0, 150.0);
    let right = Probe::new("right list", Rect::new(400.0, 0.0, 400.0, 300.0)).at(600.0, 150.0);
    let e = check_isolated(&mut host, &right, &left).unwrap_err();
    assert!(e.contains("right list: the wheel over it did not scroll it"), "{e}");
    let e = check(&mut host, &right).unwrap_err();
    assert!(e.contains("the wheel does not scroll it"), "{e}");
}

#[test]
fn a_region_that_ignores_the_wheel_or_scrolls_on_an_empty_step_is_caught() {
    let mut dead = host_for(Dead, 400, 300);
    dead.record();
    let e = check(&mut dead, &Probe::new("rows", Rect::new(0.0, 0.0, 400.0, 300.0))).unwrap_err();
    assert!(e.contains("rows: the wheel does not scroll it"), "{e}");
    let mut s = host_for(SignOnly { top: 5 }, 400, 300);
    s.record();
    let e = check(&mut s, &Probe::new("rows", Rect::new(0.0, 0.0, 400.0, 300.0))).unwrap_err();
    assert!(e.contains("Wheel(0) moved the region"), "{e}");
}

#[test]
fn the_route_sends_the_wheel_to_the_region_under_the_pointer_and_a_drag_to_where_it_began() {
    let mut r = ScrollRoute::new();
    r.region(LEFT, Rect::new(0.0, 0.0, 100.0, 100.0));
    r.region(RIGHT, Rect::new(100.0, 0.0, 100.0, 100.0));
    assert_eq!(r.wheel_target(), Some(LEFT), "no pointer yet: the first region");
    r.track(&UiEvent::Tick, Some((150.0, 50.0)));
    assert_eq!(r.wheel_target(), Some(RIGHT));
    r.track(&UiEvent::Tick, Some((500.0, 500.0)));
    assert_eq!(r.wheel_target(), Some(RIGHT), "off every region: the one used last");
    assert_eq!(r.gesture_target(&Gesture::DragStart { x: 10.0, y: 10.0 }), Some(LEFT));
    assert_eq!(r.gesture_target(&Gesture::Drag { dx: 0.0, dy: -50.0 }), Some(LEFT));
    assert_eq!(r.gesture_target(&Gesture::DragEnd { dx: 0.0, dy: -500.0 }), Some(LEFT), "a fling out of the region stays in it");
    assert_eq!(r.gesture_target(&Gesture::Drag { dx: 0.0, dy: -1.0 }), None, "the drag is over");
    assert_eq!(r.gesture_target(&Gesture::Pinch { scale: 1.0, x: 10.0, y: 10.0 }), None);
    r.begin_frame();
    assert_eq!(r.at(10.0, 10.0), None, "regions are drawn again every frame");
}

#[test]
fn a_drag_is_the_wheel_steps_of_the_finger_and_a_drag_that_began_elsewhere_is_not_ours() {
    let mut d = DragWheel::new();
    d.frame(Rect::new(0.0, 0.0, 100.0, 100.0), 10.0);
    assert_eq!(d.feed(&Gesture::DragStart { x: 500.0, y: 5.0 }), None);
    assert_eq!(d.feed(&Gesture::Drag { dx: 0.0, dy: -30.0 }), None);
    assert_eq!(d.feed(&Gesture::DragStart { x: 50.0, y: 50.0 }), Some(0));
    assert_eq!(d.feed(&Gesture::Drag { dx: 0.0, dy: -34.0 }), Some(-3), "finger up: on into the content");
    assert_eq!(d.feed(&Gesture::Drag { dx: 0.0, dy: -33.0 }), Some(0), "the part of a step left over waits");
    assert_eq!(d.feed(&Gesture::Drag { dx: 0.0, dy: -46.0 }), Some(-2));
    assert_eq!(d.feed(&Gesture::DragEnd { dx: 0.0, dy: 24.0 }), Some(7), "back down past the start");
    assert!(!d.active());
    assert_eq!(d.feed(&Gesture::Drag { dx: 0.0, dy: 24.0 }), None);
    assert_eq!(d.feed(&Gesture::Tap { x: 1.0, y: 1.0 }), None);
}

// ---- the SDK's own text and list views, through the harness

struct One<V> {
    v: V,
    id: &'static str,
    draw: fn(&mut V, &mut dyn Canvas, &UiCx),
    on: fn(&mut V, &UiEvent),
}

impl<V> UiApp for One<V> {
    fn id(&self) -> &'static str {
        self.id
    }
    fn title(&self) -> String {
        self.id.into()
    }
    fn wants_touch(&self) -> bool {
        true
    }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        (self.on)(&mut self.v, ev);
        Flow::Stay
    }
    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        (self.draw)(&mut self.v, c, cx)
    }
}

fn whole(c: &dyn Canvas) -> Rect {
    let (w, h) = c.size();
    Rect::new(0.0, 0.0, w, h)
}

#[test]
fn the_chat_transcript_scrolls_by_wheel_trackpad_and_finger_and_an_empty_step_does_nothing() {
    let turns: Vec<Turn> = (0..60).map(|i| Turn::say(&format!("Answer number {i}"))).collect();
    let mut chat = ChatView::new(Box::new(ScriptedAssistant::new(turns)), SessionConfig { conversation: "t".into(), title: "T".into(), ..Default::default() }, 500);
    chat.tick();
    for i in 0..40 {
        chat.input = format!("question {i}");
        chat.action(chat.send_action());
        for _ in 0..12 {
            chat.tick();
        }
    }
    let app = One {
        v: chat,
        id: "chat",
        draw: |v, c, cx| {
            let r = whole(c);
            v.draw(c, cx.colors(), &cx.metrics(), r)
        },
        on: |v, ev| match ev {
            UiEvent::Wheel(n) => v.wheel(*n),
            UiEvent::Gesture(g) => {
                v.gesture(g);
            }
            UiEvent::Key(k) => {
                v.key(*k);
            }
            _ => {}
        },
    };
    let mut host = host_for(app, 500, 300);
    let l = host.record();
    // the transcript is the area above the field: the lines of the answers
    let probe = Probe::new("transcript", Rect::new(0.0, 0.0, l.width, l.height * 0.6)).at(250.0, 60.0).from_end();
    let s = check(&mut host, &probe).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1 && s.touch == Touch::Dragged, "{s:?}");
}

#[test]
fn the_terminal_scrolls_by_wheel_trackpad_and_finger() {
    let mut t = TerminalView::new(Box::new(MemTerminal::new()), 800);
    t.tick();
    for i in 0..80 {
        for c in format!("echo line {i}").chars() {
            t.key(UiKey::Char(c));
        }
        t.key(UiKey::Enter);
    }
    let app = One {
        v: t,
        id: "term",
        draw: |v, c, cx| {
            let r = whole(c);
            v.draw(c, cx.colors(), &cx.metrics(), r)
        },
        on: |v, ev| match ev {
            UiEvent::Wheel(n) => v.wheel(*n),
            UiEvent::Gesture(g) => {
                v.gesture(g);
            }
            _ => {}
        },
    };
    let mut host = host_for(app, 500, 300);
    host.record();
    let probe = Probe::new("terminal", Rect::new(0.0, 0.0, 500.0, 240.0)).at(250.0, 100.0).from_end();
    let s = check(&mut host, &probe).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1 && s.touch == Touch::Dragged, "{s:?}");
}

#[test]
fn the_editor_scrolls_by_wheel_trackpad_and_finger() {
    let mut e = EditorView::new(900);
    let src: String = (0..200).map(|i| format!("let v{i} = {i};\n")).collect();
    e.load("src/main.rs", &src).unwrap();
    let app = One {
        v: e,
        id: "editor",
        draw: |v, c, cx| {
            let r = whole(c);
            v.draw(c, cx.colors(), &cx.metrics(), r)
        },
        on: |v, ev| match ev {
            UiEvent::Wheel(n) => v.wheel(*n),
            UiEvent::Gesture(g) => {
                v.gesture(g);
            }
            _ => {}
        },
    };
    let mut host = host_for(app, 600, 400);
    host.record();
    let probe = Probe::new("editor", Rect::new(0.0, 100.0, 600.0, 280.0)).at(300.0, 250.0);
    let s = check(&mut host, &probe).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1 && s.touch == Touch::Dragged, "{s:?}");
}

#[test]
fn the_files_list_scrolls_by_wheel_trackpad_and_finger() {
    let mut f = MemFiles::new();
    for i in 0..120 {
        f.put(&format!("file{i:03}.txt"), "x");
    }
    let mut v = FilesView::new(Box::new(f), 700);
    v.tick();
    let app = One {
        v,
        id: "files",
        draw: |v, c, cx| {
            let r = whole(c);
            v.draw(c, cx.colors(), &cx.metrics(), r)
        },
        on: |v, ev| match ev {
            UiEvent::Wheel(n) => v.wheel(*n),
            UiEvent::Gesture(g) => {
                v.gesture(g);
            }
            _ => {}
        },
    };
    let mut host = host_for(app, 500, 400);
    host.record();
    let probe = Probe::new("files", Rect::new(0.0, 0.0, 500.0, 400.0)).at(250.0, 200.0);
    let s = check(&mut host, &probe).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1 && s.touch == Touch::Dragged, "{s:?}");
}

#[test]
fn the_audio_list_scrolls_by_wheel_trackpad_and_finger() {
    let m = MemMedia::new();
    for i in 0..120 {
        m.put_file(&format!("music/track{i:03}.mp3"), 60_000, false);
    }
    let mut v = AudioView::new(Box::new(m), 900);
    v.tick();
    let app = One {
        v,
        id: "audio",
        draw: |v, c, cx| {
            let r = whole(c);
            v.draw(c, cx.colors(), &cx.metrics(), r)
        },
        on: |v, ev| match ev {
            UiEvent::Wheel(n) => v.wheel(*n),
            UiEvent::Gesture(g) => {
                v.gesture(g);
            }
            _ => {}
        },
    };
    let mut host = host_for(app, 900, 500);
    let l = host.record();
    let rows = l.a11y().into_iter().find(|n| n.name.starts_with("music/track")).map(|n| n.rect).unwrap_or_else(|| panic!("no row: {:?}", l.a11y()));
    let probe = Probe::new("audio list", Rect::new(rows.x, rows.y, rows.w, 200.0)).at(rows.x + rows.w / 2.0, rows.y + 40.0);
    let s = check(&mut host, &probe).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1 && s.touch == Touch::Dragged, "{s:?}");
}

/// F-SDK-870 (lane W6-1, test first): the camera view's list of cameras (the Camera and Cameras panes show it before a camera is picked) scrolls by wheel,
/// trackpad steps and a finger's drag (`CameraView::gesture`, new with this test). The browser view has no list of its own: its wheel and keys go
/// to the page through the port (`scroll_permille`), so there is nothing for the display list to compare. To remove: this test.
#[test]
fn the_list_of_cameras_in_the_camera_view_scrolls_by_wheel_trackpad_and_finger() {
    use crate::cameras::{CamInfo, MemCameras};
    use crate::cameraview::{CameraView, ViewConfig};
    let mem = MemCameras::new("panel");
    for i in 0..40 {
        mem.add(CamInfo::new(&format!("cam{i:02}"), &format!("Camera number {i:02}")));
    }
    let mut v = CameraView::new(Box::new(mem), ViewConfig::default(), 300);
    v.tick(0);
    let app = One {
        v,
        id: "cameras",
        draw: |v, c, cx| {
            let r = whole(c);
            v.draw(c, cx.colors(), &cx.metrics(), r)
        },
        on: |v, ev| match ev {
            UiEvent::Wheel(n) => {
                v.wheel(*n);
            }
            UiEvent::Gesture(g) => {
                v.gesture(g);
            }
            _ => {}
        },
    };
    let mut host = host_for(app, 400, 360);
    host.record();
    let probe = Probe::new("the list of cameras", Rect::new(0.0, 0.0, 400.0, 360.0)).at(200.0, 180.0);
    let s = check(&mut host, &probe).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1 && s.touch == Touch::Dragged, "{s:?}");
}

#[test]
fn a_wheel_event_of_n_steps_moves_a_text_view_n_times_as_far_and_zero_moves_nothing() {
    let mut chat = ChatView::new(Box::new(ScriptedAssistant::new(Vec::new())), SessionConfig::default(), 500);
    chat.wheel(0);
    assert_eq!(chat.scroll_back_lines(), 0);
    chat.wheel(1);
    let one = chat.scroll_back_lines();
    chat.wheel(-1);
    chat.wheel(4);
    assert_eq!(chat.scroll_back_lines(), 4 * one, "four steps are four times one");
    chat.wheel(0);
    assert_eq!(chat.scroll_back_lines(), 4 * one);
    chat.wheel(i32::MIN);
    assert_eq!(chat.scroll_back_lines(), 0, "a huge step back stops at the newest line");
    chat.wheel(i32::MAX);
}
