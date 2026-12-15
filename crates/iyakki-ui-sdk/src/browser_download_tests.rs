//! F-SDK-9997a (2026-12-08, lane sdkC): the card of a file in the browser view. Written before the code (TDD-RULE). The core raises the question
//! (host, file name, size); the view shows it with words for what the buttons do (Save, Not now), and a permission question keeps Allow and Deny.
//! To remove: delete this file and its `mod` line in lib.rs; in browser.rs drop `button_words`.

use std::cell::RefCell;
use std::rc::Rc;

use crate::app::{Flow, UiApp};
use crate::browser::*;
use crate::canvas::Canvas;
use crate::cx::UiCx;
use crate::desktop::{Arrangement, MemDock, MemWallpaper};
use crate::event::UiEvent;
use crate::geom::Rect;
use crate::host::Host;
use crate::list::{DisplayList, Op};
use crate::look::Look;

#[derive(Default)]
struct Log {
    answers: Vec<(u64, bool)>,
}

struct Asking {
    kind: PromptKind,
    log: Rc<RefCell<Log>>,
}

impl BrowserPort for Asking {
    fn open(&mut self, _: &ViewSpec) -> Result<u64, String> {
        Ok(1)
    }
    fn close(&mut self, _: u64) {}
    fn navigate(&mut self, _: u64, _: &Nav) -> Result<(), String> {
        Ok(())
    }
    fn input(&mut self, _: u64, _: &PageInput) -> Result<(), String> {
        Ok(())
    }
    fn find(&mut self, _: u64, _: &str, _: bool) -> Result<FindInfo, String> {
        Ok(FindInfo::default())
    }
    fn state(&mut self, _: u64) -> Result<PageInfo, String> {
        Ok(PageInfo { url: "https://files.example/f.zip".into(), title: "f".into(), loading: false, can_back: false, can_forward: false, error: None, engine: Engine::InHouse, find: FindInfo::default(), generation: 1, scroll_permille: 0 })
    }
    fn frame(&mut self, _: u64, _: u64) -> Result<Option<(u64, String)>, String> {
        Ok(None)
    }
    fn prompts(&mut self, _: u64) -> Vec<PagePrompt> {
        if self.log.borrow().answers.is_empty() {
            vec![PagePrompt { id: 7, kind: self.kind, origin: "files.example".into(), text: "Save f.zip (8 bytes) to your downloads?".into() }]
        } else {
            Vec::new()
        }
    }
    fn answer(&mut self, _: u64, prompt: u64, allow: bool) -> Result<(), String> {
        self.log.borrow_mut().answers.push((prompt, allow));
        Ok(())
    }
}

struct Pane {
    v: BrowserView,
}

impl UiApp for Pane {
    fn id(&self) -> &'static str {
        "browser-download-test"
    }
    fn title(&self) -> String {
        "Browser".into()
    }
    fn event(&mut self, ev: &UiEvent, _: &mut UiCx) -> Flow {
        self.v.event(ev);
        Flow::Stay
    }
    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let r = Rect::new(0.0, 0.0, 480.0, 320.0);
        self.v.draw(c, cx, r);
    }
}

fn host(kind: PromptKind) -> (Host<Pane>, Rc<RefCell<Log>>) {
    let log = Rc::new(RefCell::new(Log::default()));
    let v = BrowserView::new(Box::new(Asking { kind, log: log.clone() }), 100);
    (Host::new(Pane { v }, Look::default(), Arrangement::single(480, 320), Box::new(MemDock::knowing(&[])), Box::new(MemWallpaper::default())), log)
}

fn action_named(l: &DisplayList, name: &str) -> Option<u32> {
    l.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == name).then_some(h.action) } else { None })
}

fn shown(h: &mut Host<Pane>) -> DisplayList {
    h.tick(0);
    h.record()
}

#[test]
fn the_card_of_a_file_has_a_save_and_a_not_now_and_each_answers_the_core_once() {
    let (mut h, log) = host(PromptKind::Download);
    let l = shown(&mut h);
    assert!(action_named(&l, "Allow").is_none() && action_named(&l, "Deny").is_none(), "a file is saved or not, not allowed");
    let save = action_named(&l, "Save").expect("a Save button");
    let no = action_named(&l, "Not now").expect("a Not now button");
    assert_ne!(save, no);
    h.event(&UiEvent::Action(save));
    assert_eq!(log.borrow().answers, vec![(7, true)]);
    let (mut h2, log2) = host(PromptKind::Download);
    let l2 = shown(&mut h2);
    h2.event(&UiEvent::Action(action_named(&l2, "Not now").unwrap()));
    assert_eq!(log2.borrow().answers, vec![(7, false)]);
}

#[test]
fn a_permission_question_keeps_allow_and_deny() {
    let (mut h, _) = host(PromptKind::Permission);
    let l = shown(&mut h);
    assert!(action_named(&l, "Allow").is_some() && action_named(&l, "Deny").is_some());
    assert!(action_named(&l, "Save").is_none());
}

struct Refusing;

impl BrowserPort for Refusing {
    fn open(&mut self, _: &ViewSpec) -> Result<u64, String> {
        Err("this app has too many browser views open".into())
    }
    fn close(&mut self, _: u64) {}
    fn navigate(&mut self, _: u64, _: &Nav) -> Result<(), String> {
        Ok(())
    }
    fn input(&mut self, _: u64, _: &PageInput) -> Result<(), String> {
        Ok(())
    }
    fn find(&mut self, _: u64, _: &str, _: bool) -> Result<FindInfo, String> {
        Ok(FindInfo::default())
    }
    fn state(&mut self, _: u64) -> Result<PageInfo, String> {
        Err("none".into())
    }
    fn frame(&mut self, _: u64, _: u64) -> Result<Option<(u64, String)>, String> {
        Ok(None)
    }
    fn prompts(&mut self, _: u64) -> Vec<PagePrompt> {
        Vec::new()
    }
    fn answer(&mut self, _: u64, _: u64, _: bool) -> Result<(), String> {
        Ok(())
    }
}

/// KI-18302 (found on a Mac mini 2012 with Letter spacing Wider): the Try again button of a browser that would not open was a fixed 7 em
/// wide and drew as "Try ag...". It takes the width its words need. (Guard: the default look always fitted; the cut shows on the device.)
#[test]
fn the_try_again_button_of_a_browser_that_would_not_open_is_as_wide_as_its_words() {
    let v = BrowserView::new(Box::new(Refusing), 100);
    let mut h = Host::new(Pane { v }, Look::default(), Arrangement::single(480, 320), Box::new(MemDock::knowing(&[])), Box::new(MemWallpaper::default()));
    let l = shown(&mut h);
    let rect = l.ops.iter().find_map(|o| if let Op::Hit(r, hh) = o { (hh.name == "Try again").then_some(*r) } else { None }).expect("a Try again button");
    let mut c = crate::list::ListCanvas::new(480.0, 320.0);
    let m = crate::size::Metrics::new(480.0, 320.0, 1.0, 1.0, false);
    assert!(rect.w + 0.5 >= crate::widgets::button_width(&mut c, &m, "Try again"), "{rect:?}");
    for o in &l.ops {
        if let Op::Text { text, .. } = o {
            assert!(!text.starts_with("Try ag") || text == "Try again", "{text:?}");
        }
    }
}

struct Counting {
    open: Rc<RefCell<Vec<u64>>>,
}

impl BrowserPort for Counting {
    fn open(&mut self, _: &ViewSpec) -> Result<u64, String> {
        let id = self.open.borrow().len() as u64 + 100;
        self.open.borrow_mut().push(id);
        Ok(id)
    }
    fn close(&mut self, id: u64) {
        self.open.borrow_mut().retain(|i| *i != id);
    }
    fn navigate(&mut self, _: u64, _: &Nav) -> Result<(), String> {
        Ok(())
    }
    fn input(&mut self, _: u64, _: &PageInput) -> Result<(), String> {
        Ok(())
    }
    fn find(&mut self, _: u64, _: &str, _: bool) -> Result<FindInfo, String> {
        Ok(FindInfo::default())
    }
    fn state(&mut self, _: u64) -> Result<PageInfo, String> {
        Ok(PageInfo { url: String::new(), title: String::new(), loading: false, can_back: false, can_forward: false, error: None, engine: Engine::InHouse, find: FindInfo::default(), generation: 1, scroll_permille: 0 })
    }
    fn frame(&mut self, _: u64, _: u64) -> Result<Option<(u64, String)>, String> {
        Ok(None)
    }
    fn prompts(&mut self, _: u64) -> Vec<PagePrompt> {
        Vec::new()
    }
    fn answer(&mut self, _: u64, _: u64, _: bool) -> Result<(), String> {
        Ok(())
    }
}

/// KI-18304 (found on a Mac mini 2012: after a few visits to SAMPLE > Browser the pane said "this app has too many browser views open"): a
/// view that goes away gives its core session back; the core allows only 8 per app and nothing else ever closed them.
#[test]
fn a_browser_view_that_is_dropped_gives_its_core_session_back() {
    let open = Rc::new(RefCell::new(Vec::new()));
    let v = BrowserView::new(Box::new(Counting { open: open.clone() }), 100);
    let mut h = Host::new(Pane { v }, Look::default(), Arrangement::single(480, 320), Box::new(MemDock::knowing(&[])), Box::new(MemWallpaper::default()));
    let _ = shown(&mut h);
    assert_eq!(open.borrow().len(), 1, "the first draw opened a session");
    drop(h);
    assert!(open.borrow().is_empty(), "the dropped view left its session open: {:?}", open.borrow());
}
