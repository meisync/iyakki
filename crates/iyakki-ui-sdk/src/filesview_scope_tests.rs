//! F-SDK-9904: the Files view of an app that keeps its files in its own folder: the first-use card of a built-in file app, the button of any other app, and the label of the top of
//! the tree. The port here is a made-up one that behaves like `AppFilesScope` of the agent (that one has its own tests).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::event::UiKey;
use crate::files::*;
use crate::filesview::*;
use crate::geom::Rect;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::look::Look;
use crate::size::Metrics;

fn home() -> MemFiles {
    let mut f = MemFiles::new();
    f.put("readme.txt", "hello");
    f.put("Docs/plan.md", "# Plan");
    f
}

fn draw(v: &mut FilesView, w: f32, h: f32) -> DisplayList {
    let th = Look::default().theme;
    let m = Metrics::new(w, h, 1.0, 1.0, false);
    let mut c = ListCanvas::new(w, h);
    v.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, w, h));
    c.finish()
}

fn action_named(l: &DisplayList, name: &str) -> u32 {
    l.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == name).then_some(h.action) } else { None }).unwrap_or_else(|| panic!("no control {name}: {:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>()))
}

fn texts(l: &DisplayList) -> Vec<String> {
    l.ops.iter().filter_map(|o| if let Op::Text { text, .. } = o { Some(text.clone()) } else { None }).collect()
}

/// A files port of an app with its own folder. `holds` is what the person allowed; the built-in kind asks at its first use.
struct ScopedFiles {
    inner: MemFiles,
    holds: Rc<Cell<bool>>,
    built_in: bool,
    asked: bool,
    waiting: Option<String>,
    log: Rc<RefCell<Vec<String>>>,
}

type Rig = (ScopedFiles, Rc<RefCell<Vec<String>>>, Rc<Cell<bool>>);

fn scoped(built_in: bool) -> Rig {
    let log = Rc::new(RefCell::new(Vec::new()));
    let holds = Rc::new(Cell::new(false));
    (ScopedFiles { inner: home(), holds: holds.clone(), built_in, asked: false, waiting: None, log: log.clone() }, log, holds)
}

impl FilesPort for ScopedFiles {
    fn list(&mut self, dir: &str) -> Result<DirListing, FilesError> {
        if self.holds.get() { self.inner.list(dir) } else { Ok(DirListing { dir: dir.into(), entries: vec![], truncated: false }) }
    }
    fn read_text(&mut self, path: &str, max: usize) -> Result<String, FilesError> {
        self.inner.read_text(path, max)
    }
    fn root_label(&self) -> String {
        if self.holds.get() { "Home".into() } else { "Its own folder".into() }
    }
    fn home_first_use(&mut self) -> Option<Ask> {
        if !self.built_in || self.asked || self.holds.get() {
            return None;
        }
        self.asked = true;
        self.waiting = Some("g1".into());
        Some(Ask { call: "g1".into(), summary: "files asks to see and change ALL your files. Every change still asks you first.".into() })
    }
    fn home_offer(&mut self) -> Option<String> {
        (!self.built_in && !self.holds.get()).then(|| "Documents".to_string())
    }
    fn request_home(&mut self, folder: &str) -> Result<Ask, FilesError> {
        self.log.borrow_mut().push(format!("request {folder}"));
        self.waiting = Some("g2".into());
        Ok(Ask { call: "g2".into(), summary: format!("notes asks to see and change your files in the folder {folder}.") })
    }
    fn decide(&mut self, call: &str, approve: bool) -> Result<String, FilesError> {
        if self.waiting.as_deref() != Some(call) {
            return Err(FilesError::Refused("there is no such question waiting".into()));
        }
        self.waiting = None;
        self.log.borrow_mut().push(format!("decide {call} {approve}"));
        self.holds.set(approve);
        Ok(if approve { "Allowed.".into() } else { "Nothing was allowed.".into() })
    }
}

/// F-SDK-9904 (test first): a built-in file app shows the question at its first use as the same card as any change; Allow shows the home; asked once.
#[test]
fn a_built_in_file_app_asks_once_at_first_use_on_the_same_card_and_a_yes_shows_the_home() {
    let (port, log, holds) = scoped(true);
    let mut v = FilesView::new(Box::new(port), 700);
    v.tick();
    let q = v.pending_question().expect("the first-use question is the waiting card").summary.clone();
    assert!(q.contains("ALL your files"), "{q}");
    assert!(v.names().is_empty(), "nothing of the home is shown before the yes");
    let l = draw(&mut v, 900.0, 600.0);
    assert!(texts(&l).iter().any(|t| t.contains("ALL your files")), "the card is drawn: {:?}", texts(&l));
    let allow = action_named(&l, "Allow");
    assert!(v.action(allow));
    assert!(holds.get() && v.pending_question().is_none());
    assert!(v.names().contains(&"readme.txt".to_string()), "after the yes the folder is read again: {:?}", v.names());
    v.tick();
    assert!(v.pending_question().is_none(), "asked once: no second card");
    assert_eq!(log.borrow().as_slice(), ["decide g1 true"]);
}

/// F-SDK-9904: a no leaves the app on its own folder, said in the path line, and it does not ask again while it is open.
#[test]
fn a_no_keeps_the_app_in_its_own_folder_and_the_label_says_so() {
    let (port, _log, holds) = scoped(true);
    let mut v = FilesView::new(Box::new(port), 700);
    v.tick();
    v.key(UiKey::Char('n'));
    assert!(!holds.get() && v.pending_question().is_none());
    v.tick();
    assert!(v.pending_question().is_none(), "it does not ask again while open");
    let l = draw(&mut v, 900.0, 600.0);
    assert!(texts(&l).iter().any(|t| t.contains("Its own folder")), "the path line names the root, not Home: {:?}", texts(&l));
}

/// F-SDK-9904: an app that is not a built-in file app gets a button that asks for the folder the host offers; the card follows; the button is gone once something is allowed.
#[test]
fn another_app_gets_a_button_that_asks_for_the_offered_folder_and_it_is_gone_after_a_yes() {
    let (port, log, _holds) = scoped(false);
    let mut v = FilesView::new(Box::new(port), 700);
    v.tick();
    assert!(v.pending_question().is_none(), "a plain app asks nothing by itself");
    let l = draw(&mut v, 900.0, 600.0);
    let a = action_named(&l, "Allow my Documents");
    assert!(v.action(a));
    assert_eq!(log.borrow().as_slice(), ["request Documents"]);
    assert!(v.pending_question().unwrap().summary.contains("Documents"));
    v.key(UiKey::Char('y'));
    let l = draw(&mut v, 900.0, 600.0);
    assert!(!texts(&l).iter().any(|t| t == "Allow my Documents"), "no button once something is allowed");
    // a host that offers nothing draws no such button (the default port)
    let mut plain = FilesView::new(Box::new(home()), 700);
    plain.tick();
    let l = draw(&mut plain, 900.0, 600.0);
    assert!(!texts(&l).iter().any(|t| t.starts_with("Allow my")));
}

/// F-SDK-2465 (test first): the top folder of the Files view lists the person's standard folders first in their fixed order; a folder below it keeps the plain order.
#[test]
fn the_top_folder_lists_the_standard_folders_first_and_a_subfolder_does_not() {
    let mut f = MemFiles::new();
    for p in ["Alpha/x.txt", "Videos/v.txt", "Desktop/d.txt", "Documents/Zed/z.txt", "Audio/a.txt", "Pictures/p.txt", "b.txt"] {
        f.put(p, "x");
    }
    let mut v = FilesView::new(Box::new(f), 700);
    v.tick();
    assert_eq!(v.names(), ["Documents/", "Pictures/", "Videos/", "Audio/", "Desktop/", "Alpha/", "b.txt"]);
    let mut g = MemFiles::new();
    g.put("Docs/Videos/x", "x");
    g.put("Docs/Audio/y", "y");
    let mut below = FilesView::new(Box::new(g), 700);
    below.tick();
    below.key(UiKey::Enter);
    assert_eq!(below.names(), ["Audio/", "Videos/"], "plain order below the top");
}
