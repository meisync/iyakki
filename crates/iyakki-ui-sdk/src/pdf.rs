//! The PDF port: what the PDF viewer app may ask the core for (F-SDK-925). An SDK app never reads a file or parses an untrusted document itself (the core
//! rule): it is handed a [`PdfPort`], and the port is the core's (the person's file rules, the audit log, and a worker that opens its own copy of the bytes,
//! parses and draws them off the screen's thread, because a big or hostile file must never stall the screen). Everything is asked and answered without
//! waiting: the app starts work (`open`, `render`, `search`, `page_text`, `all_text`) and takes what finished with [`PdfPort::poll`] on its heartbeat, so the
//! same app runs where there is no thread (a browser tab, a WASM tile).
//!
//! [`MemPdf`] is the in-memory port for tests and the preview: a few made-up documents (a page's words, a grey page picture of the size the scale asks
//! for), a password-protected one, a file rule that refuses, answers that arrive on the next poll (or are held), and a record of every ask. Clones share
//! one state.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

/// The zoom steps of the viewer (a share of 100%, where 100% is 96 dots per inch).
pub const ZOOMS: [f32; 8] = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0, 4.0];
/// Pixels per point at 100% (96 dpi).
pub const PX_PT: f32 = 96.0 / 72.0;
/// The most pages the made-up and the real port search.
pub const MAX_SEARCH_PAGES: usize = 3000;

/// The made-up pages wrap their words at this many characters.
const MEM_WRAP: usize = 24;

/// What the file says about itself once it is open.
#[derive(Clone, Debug, PartialEq)]
pub struct PdfInfo {
    pub pages: usize,
    /// The size of every page in points.
    pub sizes: Vec<(f32, f32)>,
    pub title: String,
    pub author: String,
    /// The file was damaged and the reader repaired it to show it.
    pub repaired: bool,
}

/// What finished since the last poll.
#[derive(Clone, Debug)]
pub enum PdfEvent {
    Opened(PdfInfo),
    /// The file is protected: `wrong` when a password was given and did not fit.
    NeedPassword { wrong: bool },
    /// The file could not be read: a sentence.
    Failed(String),
    /// A page drawn at the scale asked for (`gen` is the number the app gave); `notes` lists what the reader could not show.
    Rendered { gen: u64, page: usize, width: u32, height: u32, rgba: Arc<Vec<u8>>, notes: Vec<String> },
    /// The search found `count` matches on `page`.
    Hits { gen: u64, page: usize, count: usize },
    SearchDone { gen: u64 },
    /// The text of one page (or of all of them when `page` is `None`); `recognised`: it was read from the picture of a scanned page and may contain mistakes.
    Text { page: Option<usize>, text: String, recognised: bool },
    /// The characters of one page with their boxes in points from the page's top left (F-SDK-998): what selecting and the highlights of a search work on.
    Chars { page: usize, chars: Arc<Vec<PdfChar>> },
    /// The fillable fields of the open file (empty: it has no form).
    Fields(Arc<Vec<PdfField>>),
    /// A filled-in copy was written under the file rules: its file name and how many fields it holds.
    Saved { name: String, count: usize },
    /// The copy could not be written: a sentence.
    SaveFailed(String),
}

pub use crate::pdftext::PdfChar;

/// What a form field takes (F-SDK-3600).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PdfFieldKind {
    Text,
    /// A check box: the value is `true` or `false`.
    Check,
    /// One of these options.
    Choice(Vec<String>),
}

/// One fillable field of the open file: only the fields the person may change are listed (a read-only one is not).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PdfField {
    pub name: String,
    pub kind: PdfFieldKind,
    pub value: String,
}

/// What the PDF app asks of the core. The port knows who is signed in; the app never names a person. A call may be refused with a sentence.
pub trait PdfPort {
    /// The PDF files of the person's Downloads folder, as `(name, path)` (listed on the empty screen).
    fn downloads(&mut self) -> Vec<(String, String)>;
    /// Open `path` after the person's file rules agree (refused with the sentence otherwise); the answer is [`PdfEvent::Opened`], `NeedPassword` or `Failed`.
    fn open(&mut self, path: &str) -> Result<(), String>;
    /// The password the person typed for the file that asked (it lives only in this call).
    fn give_password(&mut self, password: &str);
    /// Draw `page` (zero-based) at `scale` pixels per point; only the newest ask matters.
    fn render(&mut self, gen: u64, page: usize, scale: f32);
    /// Search every page for `query`; asking again ends the older search.
    fn search(&mut self, gen: u64, query: &str);
    fn page_text(&mut self, page: usize);
    fn all_text(&mut self);
    /// The characters of `page` with their boxes (answered by [`PdfEvent::Chars`]); a port that has none answers nothing and the page cannot be selected.
    fn chars(&mut self, _page: usize) {}
    /// The fillable fields of the open file (answered by [`PdfEvent::Fields`]); a port that has none answers nothing and the file shows no form.
    fn fields(&mut self) {}
    /// Write a copy of the open file with `changes` (`(field name, new value)`) next to the original, never over it, under the person's file rules and with an
    /// audit line `pdf.save_copy`; refused with a sentence, answered by [`PdfEvent::Saved`] or [`PdfEvent::SaveFailed`].
    fn save_copy(&mut self, _changes: &[(String, String)]) -> Result<(), String> {
        Err("Saving a filled-in copy is not available here.".into())
    }
    /// Close the file: the worker stops.
    fn close(&mut self);
    /// What finished since the last call.
    fn poll(&mut self) -> Vec<PdfEvent>;
    /// Put a text in the person's copy slot.
    fn copy_text(&mut self, text: &str);
}

// ---------------------------------------------------------------------------------------------------------------------
// the in-memory port
// ---------------------------------------------------------------------------------------------------------------------

struct Doc {
    name: String,
    path: String,
    pages: Vec<String>,
    size: (f32, f32),
    password: Option<String>,
    fields: Vec<PdfField>,
}

struct Mem {
    saves: Vec<Vec<(String, String)>>,
    save_refusal: String,
    docs: Vec<Doc>,
    refuse: Vec<(String, String)>,
    current: Option<usize>,
    pending_password: bool,
    queue: Vec<PdfEvent>,
    hold: bool,
    asked: Vec<String>,
    copied: Vec<String>,
    opened_log: Vec<String>,
}

/// The in-memory port. The made-up Downloads folder holds `notes.pdf` (three pages of words, letter size) and `secret.pdf` (one page, the password is `open sesame`).
#[derive(Clone)]
pub struct MemPdf(Rc<RefCell<Mem>>);

impl Default for MemPdf {
    fn default() -> Self {
        MemPdf::new()
    }
}

impl MemPdf {
    pub fn new() -> MemPdf {
        let docs = vec![
            Doc { name: "notes.pdf".into(), path: "/downloads/notes.pdf".into(), pages: vec!["Chapter one. The quick brown fox.".into(), "Chapter two. A lazy dog and the fox again.".into(), "Chapter three. The end.".into()], size: (612.0, 792.0), password: None, fields: Vec::new() },
            Doc { name: "secret.pdf".into(), path: "/downloads/secret.pdf".into(), pages: vec!["Only for you.".into()], size: (612.0, 792.0), password: Some("open sesame".into()), fields: Vec::new() },
        ];
        MemPdf(Rc::new(RefCell::new(Mem { saves: Vec::new(), save_refusal: String::new(), docs, refuse: Vec::new(), current: None, pending_password: false, queue: Vec::new(), hold: false, asked: Vec::new(), copied: Vec::new(), opened_log: Vec::new() })))
    }

    /// A machine with no PDF files.
    pub fn none() -> MemPdf {
        let m = MemPdf::new();
        m.0.borrow_mut().docs.clear();
        m
    }

    /// Add a document of these pages (their words) at `/downloads/<name>`.
    pub fn add(&self, name: &str, pages: &[&str]) {
        self.0.borrow_mut().docs.push(Doc { name: name.into(), path: format!("/downloads/{name}"), pages: pages.iter().map(|p| p.to_string()).collect(), size: (612.0, 792.0), password: None, fields: Vec::new() });
    }

    /// Add a document with a form: these fields at `/downloads/<name>`.
    pub fn add_form(&self, name: &str, pages: &[&str], fields: Vec<PdfField>) {
        self.add(name, pages);
        if let Some(d) = self.0.borrow_mut().docs.last_mut() {
            d.fields = fields;
        }
    }

    /// Every set of changes a copy was saved with, in order.
    pub fn saved(&self) -> Vec<Vec<(String, String)>> {
        self.0.borrow().saves.clone()
    }

    /// The file rules refuse every save with this sentence (empty: they agree again).
    pub fn refuse_save(&self, why: &str) {
        self.0.borrow_mut().save_refusal = why.into();
    }

    /// The file rules refuse `path` with this sentence.
    pub fn refuse(&self, path: &str, why: &str) {
        self.0.borrow_mut().refuse.push((path.into(), why.into()));
    }

    /// While held, a started job does not answer.
    pub fn hold(&self, on: bool) {
        self.0.borrow_mut().hold = on;
    }

    /// Everything the app asked, in order (`open /downloads/notes.pdf`, `render 0 1.333`, `search fox` ...).
    pub fn asked(&self) -> Vec<String> {
        self.0.borrow().asked.clone()
    }

    pub fn copied(&self) -> Vec<String> {
        self.0.borrow().copied.clone()
    }

    /// The file names the port wrote an `pdf.open` audit line for.
    pub fn opened(&self) -> Vec<String> {
        self.0.borrow().opened_log.clone()
    }

    fn open_doc(m: &mut Mem, i: usize) {
        let d = &m.docs[i];
        m.queue.push(PdfEvent::Opened(PdfInfo { pages: d.pages.len(), sizes: vec![d.size; d.pages.len()], title: d.name.trim_end_matches(".pdf").to_string(), author: "A. Writer".into(), repaired: false }));
        m.opened_log.push(d.name.clone());
    }
}

impl PdfPort for MemPdf {
    fn downloads(&mut self) -> Vec<(String, String)> {
        self.0.borrow().docs.iter().map(|d| (d.name.clone(), d.path.clone())).collect()
    }

    fn open(&mut self, path: &str) -> Result<(), String> {
        let mut m = self.0.borrow_mut();
        m.asked.push(format!("open {path}"));
        if let Some((_, why)) = m.refuse.iter().find(|(p, _)| p == path) {
            return Err(why.clone());
        }
        let Some(i) = m.docs.iter().position(|d| d.path == path) else { return Err(format!("{path}: there is no such file.")) };
        m.current = Some(i);
        if m.docs[i].password.is_some() {
            m.pending_password = true;
            m.queue.push(PdfEvent::NeedPassword { wrong: false });
        } else {
            MemPdf::open_doc(&mut m, i);
        }
        Ok(())
    }

    fn give_password(&mut self, password: &str) {
        let mut m = self.0.borrow_mut();
        m.asked.push("password".into());
        let Some(i) = m.current else { return };
        if m.docs[i].password.as_deref() == Some(password) {
            m.pending_password = false;
            MemPdf::open_doc(&mut m, i);
        } else {
            m.queue.push(PdfEvent::NeedPassword { wrong: true });
        }
    }

    fn render(&mut self, gen: u64, page: usize, scale: f32) {
        let mut m = self.0.borrow_mut();
        m.asked.push(format!("render {page} {scale:.3}"));
        let Some(i) = m.current else { return };
        let (w, h) = ((m.docs[i].size.0 * scale).round().max(1.0) as u32, (m.docs[i].size.1 * scale).round().max(1.0) as u32);
        // only the newest render matters
        m.queue.retain(|e| !matches!(e, PdfEvent::Rendered { .. }));
        m.queue.push(PdfEvent::Rendered { gen, page, width: w, height: h, rgba: Arc::new(vec![230; (w * h * 4) as usize]), notes: Vec::new() });
    }

    fn search(&mut self, gen: u64, query: &str) {
        let mut m = self.0.borrow_mut();
        m.asked.push(format!("search {query}"));
        let Some(i) = m.current else { return };
        let q = query.to_lowercase();
        let found: Vec<(usize, usize)> = m.docs[i].pages.iter().enumerate().map(|(p, t)| (p, t.to_lowercase().matches(&q).count())).filter(|(_, n)| *n > 0 && !q.is_empty()).collect();
        for (page, count) in found {
            m.queue.push(PdfEvent::Hits { gen, page, count });
        }
        m.queue.push(PdfEvent::SearchDone { gen });
    }

    fn page_text(&mut self, page: usize) {
        let mut m = self.0.borrow_mut();
        m.asked.push(format!("text {page}"));
        let Some(i) = m.current else { return };
        let text = m.docs[i].pages.get(page).cloned().unwrap_or_default();
        m.queue.push(PdfEvent::Text { page: Some(page), text, recognised: false });
    }

    fn all_text(&mut self) {
        let mut m = self.0.borrow_mut();
        m.asked.push("all text".into());
        let Some(i) = m.current else { return };
        let text = m.docs[i].pages.join("\u{c}");
        m.queue.push(PdfEvent::Text { page: None, text, recognised: false });
    }

    fn chars(&mut self, page: usize) {
        let mut m = self.0.borrow_mut();
        m.asked.push(format!("chars {page}"));
        let Some(i) = m.current else { return };
        let chars = crate::pdftext::lay_out(m.docs[i].pages.get(page).map_or("", String::as_str), MEM_WRAP);
        m.queue.push(PdfEvent::Chars { page, chars: Arc::new(chars) });
    }

    fn fields(&mut self) {
        let mut m = self.0.borrow_mut();
        m.asked.push("fields".into());
        let Some(i) = m.current else { return };
        let f = m.docs[i].fields.clone();
        m.queue.push(PdfEvent::Fields(Arc::new(f)));
    }

    fn save_copy(&mut self, changes: &[(String, String)]) -> Result<(), String> {
        let mut m = self.0.borrow_mut();
        m.asked.push("save copy".into());
        if !m.save_refusal.is_empty() {
            return Err(m.save_refusal.clone());
        }
        let Some(i) = m.current else { return Err("No file is open.".into()) };
        m.saves.push(changes.to_vec());
        let name = format!("{} (filled).pdf", m.docs[i].name.trim_end_matches(".pdf"));
        m.queue.push(PdfEvent::Saved { name, count: changes.len() });
        Ok(())
    }

    fn close(&mut self) {
        let mut m = self.0.borrow_mut();
        m.asked.push("close".into());
        m.current = None;
        m.queue.clear();
    }

    fn poll(&mut self) -> Vec<PdfEvent> {
        let mut m = self.0.borrow_mut();
        if m.hold {
            return Vec::new();
        }
        std::mem::take(&mut m.queue)
    }

    fn copy_text(&mut self, text: &str) {
        self.0.borrow_mut().copied.push(text.to_string());
    }
}
