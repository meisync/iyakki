//! The file chooser a Settings form opens from the Browse button of a path field (F-SDK-486, 501, 503, 582). The panels hold no file access: the host
//! registers one source of the person's files ([`set_files_source`]) when it builds the Settings app, and a panel's form opens a [`Pick`] over a
//! `PathField` (the SDK's own chooser) on that port. With no source the panel keeps saying "type the path", as before.
//!
//! The chooser lists the person's home folder through the `FilesPort` (the core's, bound to the person and the app); what it hands back is the full
//! path (`home` + the path in the home), which the form's field then holds.

use std::cell::RefCell;
use std::rc::Rc;

use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::event::UiEvent;
use iyakki_ui_sdk::files::{join, FilesPort};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::pathfield::{PathEvent, PathField, PickMode};
use iyakki_ui_sdk::size::Metrics;
use iyakki_ui_sdk::theme::Theme;

/// The action numbers the chooser uses (above every page's own: the pages count up from 3000 by the buttons of one frame).
pub const PICK_BASE: u32 = 60_000;

/// The person's files for a chooser: the port and the full path of the home folder it lists (`/home/x`), without a trailing `/`.
pub struct FilesSource {
    pub port: Box<dyn FilesPort>,
    pub home: String,
}

/// Makes a fresh [`FilesSource`] for each chooser (or `None` when this host has no files for the person).
pub type SourceFn = Rc<dyn Fn() -> Option<FilesSource>>;

thread_local! {
    static SOURCE: RefCell<Option<SourceFn>> = const { RefCell::new(None) };
}

/// The host hands the Settings panels (on this thread, the one that draws them) the person's files, or takes them away with `None`.
pub fn set_files_source(f: Option<SourceFn>) {
    SOURCE.with(|s| *s.borrow_mut() = f);
}

fn source() -> Option<FilesSource> {
    SOURCE.with(|s| s.borrow().as_ref().and_then(|f| f()))
}

/// Whether a field of this label wants a folder (a label that names a folder or a directory) rather than a file.
pub fn mode_of(label: &str) -> PickMode {
    let l = label.to_lowercase();
    if l.contains("folder") || l.contains("directory") || makes_a_new_file(label) {
        PickMode::Folder
    } else {
        PickMode::File
    }
}

/// Whether the field names a file that does not exist yet ("Path for the new key file"): the chooser then picks the folder and the file keeps the
/// name the field had, so nothing that exists is picked to be overwritten.
pub fn makes_a_new_file(label: &str) -> bool {
    let l = label.to_lowercase();
    l.contains("the new") && l.contains("file")
}

struct Active {
    field: PathField,
    src: FilesSource,
    target: usize,
    home: String,
    /// The name a new file keeps in the folder that is chosen.
    keep_name: Option<String>,
}

/// What the chooser answered to an event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickOut {
    /// No chooser is open: the event is for the page.
    Idle,
    /// The chooser took the event and stays open.
    Busy,
    /// The chooser closed without a choice.
    Closed,
    /// The person chose: the index of the form field it was opened for and the full path.
    Chosen(usize, String),
}

/// One chooser slot of a page (at most one open).
#[derive(Default)]
pub struct Pick {
    cur: RefCell<Option<Active>>,
}

impl Pick {
    pub fn active(&self) -> bool {
        self.cur.borrow().is_some()
    }

    /// Open the chooser for field `target` named `label` that holds `current` now. False when the host gave no files (the page says to type the path).
    pub fn begin(&self, label: &str, current: &str, target: usize) -> bool {
        let Some(mut src) = source() else { return false };
        let home = src.home.trim_end_matches('/').to_string();
        let mode = mode_of(label);
        let mut field = PathField::new(PICK_BASE, label, mode);
        let rel = current.trim().strip_prefix(&format!("{home}/")).unwrap_or("");
        field.set_value(rel);
        field.open(src.port.as_mut());
        let keep_name = makes_a_new_file(label).then(|| current.trim().rsplit('/').next().unwrap_or("").to_string()).filter(|n| !n.is_empty());
        *self.cur.borrow_mut() = Some(Active { field, src, target, home, keep_name });
        true
    }

    /// Give an event to the open chooser.
    pub fn feed(&self, ev: &UiEvent) -> PickOut {
        let mut cur = self.cur.borrow_mut();
        let Some(a) = cur.as_mut() else { return PickOut::Idle };
        let r = match ev {
            UiEvent::Key(k) => a.field.key(*k, a.src.port.as_mut()),
            UiEvent::Text(t) => {
                a.field.text(t);
                PathEvent::None
            }
            UiEvent::Action(x) if a.field.owns(*x) => a.field.action(*x, a.src.port.as_mut()),
            UiEvent::Wheel(n) => {
                a.field.wheel(*n);
                PathEvent::None
            }
            UiEvent::Gesture(g) => {
                a.field.gesture(g);
                PathEvent::None
            }
            _ => PathEvent::None,
        };
        if let PathEvent::Changed(rel) = r {
            let folder = if rel.is_empty() { a.home.clone() } else { join(&a.home, &rel) };
            let full = match &a.keep_name {
                Some(n) => join(&folder, n),
                None => folder,
            };
            let target = a.target;
            *cur = None;
            return PickOut::Chosen(target, full);
        }
        if !a.field.is_open() {
            *cur = None;
            return PickOut::Closed;
        }
        PickOut::Busy
    }

    /// Draw the chooser over `area` (nothing when closed). Call it after the form.
    pub fn draw(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics) {
        if let Some(a) = self.cur.borrow_mut().as_mut() {
            let (w, h) = c.size();
            a.field.draw_overlay(c, th, m, Rect::new(0.0, 0.0, w, h));
        }
    }

    /// Close without a choice (the page was left).
    pub fn close(&self) {
        *self.cur.borrow_mut() = None;
    }
}
