//! PDF as an SDK app (owner decision 2026-11-26: every app on the UI SDK; moved in part from the native tile `iyakki-tile-pdf`, F-PDF-*): open a PDF from the
//! person's Downloads folder or by a typed path, read it page by page with zoom and fit width, find text in all the pages with a count of the matches, give the
//! password of a protected file, and copy the text of the page or of the whole file. A file the reader cannot show is said in words, never hidden.
//!
//! The app never reads a file or parses a document: the file rules, the audit line, the worker that opens its own copy of the bytes and draws the pages off the
//! screen's thread are behind a [`PdfPort`] (the core's). What is moved so far is the reader; what the older tile also does (text selection by mouse, search
//! highlights, form fields and saving a filled-in copy) is the rows named in docs/development/SDK-MIGRATION-DISKS-PDF-NOTES.md. Screens:
//!
//! * the start: the PDF files of Downloads as cards, and Open file (a Material form for a path).
//! * the viewer: the name and the page line, a tool bar (Previous, Next, Go to page, Page list, Zoom out, Zoom in, Fit width, Find, Next match, Copy page, Copy all text), the page
//!   picture in a scrolling area (the wheel, a trackpad, a finger, the arrow and page keys), and Close.
//! * forms (Material): the password of a protected file, a path to open, the words to find; More holds the buttons a narrow pane has no room for.
//!
//! Every colour comes from the Look and every size from the skin's tokens.

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Image, ImageFormat, Role as HitRole, TextStyle};
use iyakki_ui_sdk::cards::empty_state_icon;
use iyakki_ui_sdk::chatview::wrap;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{Dir, Gesture, Phase, UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::listview::{Item, ListStyle, ListView, Select};
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_ui_sdk::modalform::{FormEvent, ModalForm};
use iyakki_ui_sdk::pdf::{MemPdf, PdfChar, PdfEvent, PdfField, PdfFieldKind, PdfInfo, PdfPort, PX_PT, ZOOMS};
use iyakki_ui_sdk::pdftext::{find_rects, PageSelect};
use std::sync::Arc;
use iyakki_ui_sdk::scrollarea::ScrollArea;
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::toolbar::button_flow_more;
use iyakki_ui_sdk::toolargs::Args;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::widgets::{self, ButtonSpec};

/// The app id the launcher, the dock and the policy know it by.
pub const ID: &str = "pdf";
/// One line of key help for the header.
pub const HINT: &str = "n/p page · j go to page · l page list · + - zoom · w fit width · / find · g next match · c copy page · Esc back";
/// The lines of the help popup.
pub const HELP: [&str; 10] = [
    "n or Right · next page    p or Left · previous page    Home / End · first and last page",
    "j · go to a page by its number    l · the page list (every page, with how many matches it holds); Enter or a tap on a page shows it",
    "Up / Down / Page Up / Page Down / the wheel · scroll the page",
    "+ and - · zoom (50% to 400%)    w · fit the page to the width",
    "/ · find words in all the pages (the number of matches is shown)    g and G · the next and the previous match",
    "c · copy the text of this page    C · copy the text of all pages (a scanned page is read from its picture and may contain mistakes)",
    "o · open a file by its path    Esc · close the file, then leave",
    "A protected file asks for its password in a box; it is never kept.",
    "Drag with the mouse to select text on the page, double click a word, triple click a line, a long press on a touch screen picks a word; Ctrl+A selects the page, c or Ctrl+C copies the selection, Esc clears it. The matches of a search are lit on the page.",
    "What the reader cannot show is listed under the page.",
];

// ---- action numbers
const A_BACK: u32 = 10;
const A_OPEN_FILE: u32 = 11;
const A_PREV: u32 = 20;
const A_NEXT: u32 = 21;
const A_ZOUT: u32 = 22;
const A_ZIN: u32 = 23;
const A_FIT: u32 = 24;
const A_FIND: u32 = 25;
const A_HIT: u32 = 26;
const A_COPY: u32 = 27;
const A_COPY_ALL: u32 = 28;
const A_GOTO: u32 = 29;
const A_PAGES: u32 = 30;
const A_FORMS: u32 = 31;
/// A pinch that ends beyond this ratio (or its inverse) steps the zoom once.
const PINCH_STEP: f32 = 1.15;
const A_MORE: u32 = 40;
const A_PAGE: u32 = 50;
const A_LIST: u32 = 3000;
const A_PLIST: u32 = 3100;
const A_SCROLL: u32 = 3300;
const A_FORM: u32 = 600;
const A_DLG: u32 = 300;
/// A button is this many label heights high (at least the smallest target for the pointer in use).
const BUTTON_EM: f32 = 2.1;
/// The tool bar takes at most this share of the room above the page.
const TOOLBAR_SHARE: f32 = 0.5;
/// The page area is left at least this many targets of height.
const MIN_ROWS: f32 = 3.0;
/// A share as a percent, and the factor that turns a scale into a whole number for comparing.
const PERCENT: f32 = 100.0;
const KEY_SCALE: f32 = 1000.0;
/// How wide the margin around a page is, in label sizes divided by this.
/// The most parts the picture is named in.
const MAX_PARTS: usize = 64;
const MARGIN_DIV: f32 = 2.0;
/// The strength of the light over selected text and over the matches of a search (out of 255).
const HILITE_ALPHA: u8 = 110;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Step {
    Start,
    Viewer,
}

enum Modal {
    None,
    Password(Box<ModalForm>),
    Path(Box<ModalForm>),
    Find(Box<ModalForm>),
    Goto(Box<ModalForm>),
    Fill(Box<ModalForm>),
    More(Dialog, Vec<u32>),
}

pub struct PdfApp {
    port: Box<dyn PdfPort>,
    step: Step,
    files: Vec<(String, String)>,
    list: ListView,
    name: String,
    info: Option<PdfInfo>,
    page: usize,
    want_page: Option<usize>,
    zoom: usize,
    fit: bool,
    scroll: ScrollArea,
    shown: Option<(usize, i64, Image)>,
    asked: Option<(usize, i64)>,
    gen: u64,
    room_w: f32,
    notes: Vec<String>,
    error: Option<String>,
    status: Option<(String, bool)>,
    modal: Modal,
    query: String,
    hits: Vec<(usize, usize)>,
    hit: usize,
    searching: bool,
    search_gen: u64,
    hidden: Vec<(String, u32)>,
    /// Where the page was drawn in the last frame.
    page_area: Rect,
    /// The page list is shown instead of the page (every page of the file is a row; none is left out).
    pages_open: bool,
    plist: ListView,
    /// What the page list was built from (pages, matches counted), so it is built again only when that changes.
    plist_key: (usize, usize),
    /// The characters of the shown page with their boxes, once the port has sent them, and the page they were asked for.
    chars: Option<(usize, Arc<Vec<PdfChar>>)>,
    chars_asked: Option<usize>,
    /// What the pointer selected on the shown page.
    psel: PageSelect,
    /// Where a mouse drag of a selection began (pane pixels).
    drag_from: Option<(f32, f32)>,
    /// Where the shown picture's top left corner was in the last frame (pane pixels) and the scale it was drawn at.
    page_org: Option<(f32, f32, f32)>,
    /// The last frame was for a touch screen.
    touch: bool,
    /// The mouse button is down (a `Pointer` press of id 0 came, its lift did not yet): only then does a drag select text. A finger gives gestures and no `Pointer`, so its
    /// drag scrolls the page, also on a laptop with a touch screen where the frame is not drawn for touch (F-SDK-3601).
    mouse_held: bool,
    /// The fillable fields of the open file, once the port has sent them, and whether they were asked for.
    form: Arc<Vec<PdfField>>,
    form_asked: bool,
    /// The changes waiting to be saved as a copy: `(field name, new value)`, only what differs from the file.
    pending: Vec<(String, String)>,
}

impl PdfApp {
    /// An app with no files: shows a sentence (a host that serves no PDF files). The shell builds the real one with [`PdfApp::new`].
    pub fn empty() -> PdfApp {
        PdfApp::new(Box::new(MemPdf::none()))
    }

    pub fn new(mut port: Box<dyn PdfPort>) -> PdfApp {
        let files = port.downloads();
        let mut list = ListView::new(A_LIST, Select::Single);
        list.pick.searchable = false;
        list.style = ListStyle::Cards;
        let mut plist = ListView::new(A_PLIST, Select::Single);
        plist.pick.searchable = false;
        let mut a = PdfApp {
            plist,
            pages_open: false,
            plist_key: (0, 0),
            port,
            step: Step::Start,
            files,
            list,
            name: String::new(),
            info: None,
            page: 0,
            want_page: None,
            zoom: 2,
            fit: true,
            scroll: ScrollArea::new(A_SCROLL),
            shown: None,
            asked: None,
            gen: 0,
            room_w: 0.0,
            notes: Vec::new(),
            error: None,
            status: None,
            modal: Modal::None,
            query: String::new(),
            hits: Vec::new(),
            hit: 0,
            searching: false,
            search_gen: 0,
            hidden: Vec::new(),
            page_area: Rect::default(),
            chars: None,
            chars_asked: None,
            psel: PageSelect::new(),
            drag_from: None,
            page_org: None,
            touch: false,
            mouse_held: false,
            form: Arc::new(Vec::new()),
            form_asked: false,
            pending: Vec::new(),
        };
        a.refill();
        a
    }

    fn refill(&mut self) {
        let items: Vec<Item> = self.files.iter().enumerate().map(|(i, (n, p))| Item::new(&format!("f:{i}"), n).with_sub(p)).collect();
        self.list.set_items(items);
    }

    // ------------------------------------------------------------------ what is shown (for tests and screen readers)

    pub fn in_viewer(&self) -> bool {
        self.step == Step::Viewer
    }

    pub fn is_open(&self) -> bool {
        self.info.is_some()
    }

    /// The page shown, one-based; 0 before a file is open.
    pub fn page_number(&self) -> usize {
        if self.info.is_some() { self.page + 1 } else { 0 }
    }

    pub fn pages(&self) -> usize {
        self.info.as_ref().map_or(0, |i| i.pages)
    }

    pub fn zoom_percent(&self) -> Option<u32> {
        (!self.fit).then(|| (ZOOMS[self.zoom] * PERCENT).round() as u32)
    }

    pub fn fits_width(&self) -> bool {
        self.fit
    }

    pub fn status_text(&self) -> String {
        self.status.as_ref().map(|(t, _)| t.clone()).unwrap_or_default()
    }

    pub fn error_text(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// The matches found so far: `(page, count)` in page order, and the one chosen.
    pub fn matches(&self) -> (&[(usize, usize)], usize) {
        (&self.hits, self.hit)
    }

    pub fn is_searching(&self) -> bool {
        self.searching
    }

    pub fn wants_password(&self) -> bool {
        matches!(self.modal, Modal::Password(_))
    }

    pub fn in_form(&self) -> bool {
        matches!(self.modal, Modal::Password(_) | Modal::Path(_) | Modal::Find(_) | Modal::Goto(_) | Modal::Fill(_))
    }

    /// The names of the files of the start screen.
    pub fn shown_files(&self) -> Vec<String> {
        self.list.shown()
    }

    /// Where the page is drawn (for the scroll harness).
    pub fn list_area(&self) -> Rect {
        if self.step == Step::Viewer { self.page_area } else { self.list.rows_area() }
    }

    // ------------------------------------------------------------------ opening and closing

    fn say(&mut self, t: impl Into<String>, ok: bool) {
        self.status = Some((t.into(), ok));
    }

    /// Open `path` (the person's file rules decide); the answers come on the heartbeat.
    pub fn open_path(&mut self, path: &str) -> Result<(), String> {
        self.close_file();
        self.port.open(path)?;
        self.name = path.rsplit('/').next().unwrap_or(path).to_string();
        self.step = Step::Viewer;
        Ok(())
    }

    fn close_file(&mut self) {
        if self.step == Step::Viewer || self.info.is_some() {
            self.port.close();
        }
        self.info = None;
        self.shown = None;
        self.asked = None;
        self.page = 0;
        self.want_page = None;
        self.notes.clear();
        self.error = None;
        self.query.clear();
        self.hits.clear();
        self.hit = 0;
        self.searching = false;
        self.status = None;
        self.modal = Modal::None;
        self.pages_open = false;
        self.plist_key = (0, 0);
        self.chars = None;
        self.chars_asked = None;
        self.form = Arc::new(Vec::new());
        self.form_asked = false;
        self.pending.clear();
        self.psel.clear();
        self.drag_from = None;
        self.page_org = None;
        self.scroll.to_top();
        self.step = Step::Start;
    }

    fn open_and_say(&mut self, path: &str) {
        if let Err(e) = self.open_path(path) {
            self.error = Some(e);
        }
    }

    // ------------------------------------------------------------------ pages and zoom

    fn goto(&mut self, p: usize) {
        let Some(info) = &self.info else { return };
        let p = p.min(info.pages.saturating_sub(1));
        if p != self.page {
            self.page = p;
            self.psel.clear();
            self.scroll.to_top();
        }
    }

    /// Show the page whose number (one-based) the person typed or a tool gave; a number outside the file is refused in words.
    pub fn goto_page(&mut self, n: usize) -> Result<(), String> {
        let pages = self.pages();
        if pages == 0 {
            return Err("No file is open.".into());
        }
        if n == 0 || n > pages {
            return Err(format!("This file has pages 1 to {pages}."));
        }
        self.goto(n - 1);
        self.pages_open = false;
        self.say(format!("Page {n} of {pages}."), true);
        Ok(())
    }

    fn open_goto(&mut self) {
        let pages = self.pages();
        if pages == 0 {
            return;
        }
        let f = ModalForm::new(A_FORM, "Go to page").with_submit("Go").number("Page", &(self.page + 1).to_string(), Some(1.0), Some(pages as f64), &format!("1 to {pages}")).required();
        self.modal = Modal::Goto(Box::new(f));
    }

    /// Show or hide the list of pages (every page of the file, with the matches it holds).
    pub fn toggle_pages(&mut self) {
        if self.info.is_none() {
            return;
        }
        self.pages_open = !self.pages_open;
        if self.pages_open {
            self.refill_pages();
            self.plist.select(&format!("p:{}", self.page));
        }
    }

    pub fn pages_listed(&self) -> bool {
        self.pages_open
    }

    /// The rows of the page list: `Page n`, and how many matches of the search it holds.
    pub fn page_rows(&self) -> Vec<String> {
        self.plist.items().iter().map(|i| if i.detail.is_empty() { i.label.clone() } else { format!("{} · {}", i.label, i.detail) }).collect()
    }

    fn refill_pages(&mut self) {
        let key = (self.pages(), self.hits.iter().map(|h| h.1 + 1).sum::<usize>() + self.hits.len());
        if key == self.plist_key && !self.plist.items().is_empty() {
            return;
        }
        self.plist_key = key;
        let items: Vec<Item> = (0..self.pages())
            .map(|p| {
                let n = self.hits.iter().find(|h| h.0 == p).map_or(0, |h| h.1);
                let it = Item::new(&format!("p:{p}"), &format!("Page {}", p + 1));
                if n > 0 { it.with_detail(&format!("{n} match{}", if n == 1 { "" } else { "es" })) } else { it }
            })
            .collect();
        self.plist.set_items(items);
    }

    fn zoom_step(&mut self, up: bool) {
        if self.fit {
            // from fit width, a step goes to the nearest fixed zoom
            let scale = self.fit_scale().unwrap_or(PX_PT);
            let pct = scale / PX_PT;
            self.zoom = ZOOMS.iter().position(|z| *z >= pct).unwrap_or(ZOOMS.len() - 1);
            self.fit = false;
        }
        if up {
            self.zoom = (self.zoom + 1).min(ZOOMS.len() - 1);
        } else {
            self.zoom = self.zoom.saturating_sub(1);
        }
        self.scroll.to_top();
    }

    fn fit_scale(&self) -> Option<f32> {
        let (w, _) = self.info.as_ref()?.sizes.get(self.page).copied()?;
        (self.room_w > 0.0 && w > 0.0).then(|| self.room_w / w)
    }

    /// The pixels per point the page is drawn at now.
    fn scale(&self) -> Option<f32> {
        let want = if self.fit { self.fit_scale() } else { Some(ZOOMS[self.zoom] * PX_PT) }?;
        // a picture is at most this many pixels on a side (the canvas's rule), so a big page at a big zoom is drawn a little smaller
        let (w, h) = self.info.as_ref()?.sizes.get(self.page).copied()?;
        let longest = w.max(h).max(1.0);
        Some(want.min(iyakki_ui_sdk::canvas::MAX_IMAGE_SIDE as f32 / longest))
    }

    /// Ask the port for the page at the scale it is now shown at, once.
    fn ensure_render(&mut self) {
        if self.info.is_none() || self.error.is_some() {
            return;
        }
        let Some(scale) = self.scale() else { return };
        let key = (scale * KEY_SCALE).round() as i64;
        let have = self.shown.as_ref().is_some_and(|(p, k, _)| *p == self.page && *k == key);
        if have || self.asked == Some((self.page, key)) {
            return;
        }
        self.gen += 1;
        self.asked = Some((self.page, key));
        self.port.render(self.gen, self.page, scale);
    }

    /// Ask the port for the characters of the shown page, once.
    fn ensure_chars(&mut self) {
        if self.info.is_none() || self.error.is_some() || self.chars_asked == Some(self.page) || self.chars.as_ref().is_some_and(|(p, _)| *p == self.page) {
            return;
        }
        self.chars_asked = Some(self.page);
        self.port.chars(self.page);
    }

    /// The characters of the shown page, when they have arrived.
    fn page_chars(&self) -> Option<Arc<Vec<PdfChar>>> {
        self.chars.as_ref().filter(|(p, _)| *p == self.page).map(|(_, c)| c.clone())
    }

    /// A pane position as a point of the page in points from its top left corner, when it is over the shown picture.
    fn to_page(&self, x: f32, y: f32) -> Option<(f32, f32)> {
        let (ox, oy, s) = self.page_org?;
        let (w, h) = self.shown.as_ref().filter(|s| s.0 == self.page).map(|s| (s.2.width as f32, s.2.height as f32))?;
        let (px, py) = (x - ox, y - oy);
        (s > 0.0 && px >= 0.0 && py >= 0.0 && px <= w && py <= h && self.page_area.contains(x, y)).then_some((px / s, py / s))
    }

    /// Where the shown picture's top left corner was in the last frame (pane pixels) and the pixels per point it was drawn at.
    pub fn page_origin(&self) -> Option<(f32, f32, f32)> {
        self.page_org
    }

    /// The selected text of the shown page, when something is.
    pub fn selected_text(&self) -> Option<String> {
        self.psel.text(&self.page_chars()?)
    }

    /// Select the characters of the whole page.
    pub fn select_all_text(&mut self) -> Result<(), String> {
        let chars = self.page_chars().ok_or("The text of this page has not come yet.")?;
        if self.psel.select_all(&chars) {
            Ok(())
        } else {
            Err("This page has no text to select (a picture with no letters that could be read).".into())
        }
    }

    /// Select the match number `n` (0-based) of `words` on the shown page: the number chosen.
    pub fn select_words(&mut self, words: &str, n: usize) -> Result<usize, String> {
        let chars = self.page_chars().ok_or("The text of this page has not come yet.")?;
        self.psel.select_match(&chars, words, n).ok_or_else(|| format!("\"{}\" is not on this page.", words.trim()))
    }

    /// Put the selected text in the copy slot.
    pub fn copy_selection(&mut self) -> Result<usize, String> {
        let t = self.selected_text().ok_or("Nothing is selected on this page.")?;
        let n = t.chars().count();
        self.port.copy_text(&t);
        self.say(format!("Copied the selected text ({n} characters)."), true);
        Ok(n)
    }

    /// The pointer's and the keyboard's part of selecting text on the shown page; `true` when the event was used.
    fn select_event(&mut self, ev: &UiEvent) -> bool {
        if let UiEvent::Pointer(p) = ev {
            if p.id == 0 {
                match p.phase {
                    Phase::Down => self.mouse_held = true,
                    Phase::Up | Phase::Cancel => self.mouse_held = false,
                    _ => {}
                }
            }
        }
        match ev {
            UiEvent::Pointer(p) if p.id == 0 && p.phase == Phase::Down && !self.touch => {
                let Some(at) = self.to_page(p.x, p.y) else { return false };
                let clicks = self.psel.count_click(p.t_ms, p.x, p.y);
                if let Some(chars) = self.page_chars() {
                    self.psel.press(&chars, at, clicks);
                }
                false
            }
            UiEvent::Gesture(Gesture::DragStart { x, y }) if !self.touch && self.mouse_held => {
                let Some(at) = self.to_page(*x, *y) else { return false };
                let Some(chars) = self.page_chars() else { return false };
                self.psel.press(&chars, at, 1);
                self.drag_from = Some((*x, *y));
                true
            }
            UiEvent::Gesture(Gesture::Drag { dx, dy } | Gesture::DragEnd { dx, dy }) if self.drag_from.is_some() => {
                let (x0, y0) = self.drag_from.unwrap_or_default();
                if let (Some(chars), Some((ox, oy, s))) = (self.page_chars(), self.page_org) {
                    if s > 0.0 {
                        self.psel.drag(&chars, ((x0 + dx - ox) / s, (y0 + dy - oy) / s));
                    }
                }
                if matches!(ev, UiEvent::Gesture(Gesture::DragEnd { .. })) {
                    self.drag_from = None;
                }
                true
            }
            UiEvent::Gesture(Gesture::LongPress { x, y }) if self.touch => {
                let (Some(at), Some(chars)) = (self.to_page(*x, *y), self.page_chars()) else { return false };
                self.psel.word_at(&chars, at)
            }
            UiEvent::Gesture(Gesture::Tap { .. }) if self.touch && !self.psel.is_empty() => {
                self.psel.clear();
                false
            }
            UiEvent::KeyMod(UiKey::Char(c), m) if m.ctrl && !m.alt && c.eq_ignore_ascii_case(&'c') && !self.psel.is_empty() => {
                if let Err(e) = self.copy_selection() {
                    self.say(e, false);
                }
                true
            }
            UiEvent::KeyMod(UiKey::Char(c), m) if m.ctrl && !m.alt && c.eq_ignore_ascii_case(&'a') && self.page_chars().is_some() => {
                if let Err(e) = self.select_all_text() {
                    self.say(e, false);
                }
                true
            }
            UiEvent::Key(UiKey::Esc) if !self.psel.is_empty() => {
                self.psel.clear();
                true
            }
            _ => false,
        }
    }

    // ------------------------------------------------------------------ search and text

    fn open_find(&mut self) {
        if self.info.is_none() {
            return;
        }
        let f = ModalForm::new(A_FORM, "Find in this PDF").with_submit("Find").text("Find", &self.query, "words to look for in every page").required();
        self.modal = Modal::Find(Box::new(f));
    }

    fn start_search(&mut self, q: &str) {
        self.query = q.to_string();
        self.hits.clear();
        self.hit = 0;
        self.searching = true;
        self.gen += 1;
        self.search_gen = self.gen;
        self.port.search(self.gen, q);
    }

    /// The next (or previous) match: the page jumps there.
    fn step_hit(&mut self, back: bool) {
        if self.hits.is_empty() {
            self.say(if self.query.is_empty() { "Press / to find words first." } else { "No matches." }, false);
            return;
        }
        let n = self.hits.len();
        self.hit = if back { (self.hit + n - 1) % n } else { (self.hit + 1) % n };
        let p = self.hits[self.hit].0;
        self.goto(p);
        let total: usize = self.hits.iter().map(|h| h.1).sum();
        self.say(format!("{total} match{} on {} page{}; page {} chosen.", if total == 1 { "" } else { "es" }, n, if n == 1 { "" } else { "s" }, p + 1), true);
    }

    fn copy_page(&mut self) {
        if self.info.is_some() {
            self.port.page_text(self.page);
            self.say("Reading the text of this page…", true);
        }
    }

    fn copy_all(&mut self) {
        if self.info.is_some() {
            self.port.all_text();
            self.say("Reading the text of all pages…", true);
        }
    }

    // ------------------------------------------------------------------ the heartbeat

    /// One heartbeat: what the port finished, and the page at the right scale.
    pub fn beat(&mut self) {
        for ev in self.port.poll() {
            match ev {
                PdfEvent::Opened(info) => {
                    self.modal = Modal::None;
                    self.notes.clear();
                    if let Some(w) = self.want_page.take() {
                        self.page = w.min(info.pages.saturating_sub(1));
                    }
                    let note = if info.repaired { Some("This file was damaged; it was repaired to be shown.") } else { None };
                    self.info = Some(info);
                    if !self.form_asked {
                        self.form_asked = true;
                        self.port.fields();
                    }
                    if let Some(n) = note {
                        self.say(n, false);
                    }
                }
                PdfEvent::NeedPassword { wrong } => {
                    let mut f = ModalForm::new(A_FORM, "This PDF is protected").with_note("The password is typed here only. It is used to open this file and never kept.").with_submit("Open").secret("Password", "").required();
                    if wrong {
                        f.set_error(Some("That password did not fit. Try again."));
                    }
                    self.modal = Modal::Password(Box::new(f));
                }
                PdfEvent::Failed(e) => {
                    self.error = Some(e);
                    self.info = None;
                }
                PdfEvent::Rendered { gen, page, width, height, rgba, notes } => {
                    if gen == self.gen && page == self.page {
                        let key = self.asked.map_or(0, |a| a.1);
                        self.shown = Some((page, key, Image { format: ImageFormat::Rgba, width, height, seq: gen, data: rgba }));
                        self.notes = notes;
                    }
                }
                PdfEvent::Hits { gen, page, count } => {
                    if gen == self.search_gen {
                        let first = self.hits.is_empty();
                        self.hits.push((page, count));
                        if first {
                            self.hit = 0;
                            self.goto(page);
                        }
                    }
                }
                PdfEvent::SearchDone { gen } => {
                    if gen == self.search_gen {
                        self.searching = false;
                        let total: usize = self.hits.iter().map(|h| h.1).sum();
                        let q = self.query.clone();
                        if total == 0 {
                            self.say(format!("No matches for \"{q}\"."), false);
                        } else {
                            let pages = self.hits.len();
                            self.say(format!("{total} match{} on {pages} page{} for \"{q}\".", if total == 1 { "" } else { "es" }, if pages == 1 { "" } else { "s" }), true);
                        }
                    }
                }
                PdfEvent::Chars { page, chars } => {
                    self.chars = Some((page, chars));
                }
                PdfEvent::Fields(f) => self.form = f,
                PdfEvent::Saved { name, count } => {
                    self.pending.clear();
                    self.say(format!("Saved {name} with {count} field{} filled in. The original is unchanged.", if count == 1 { "" } else { "s" }), true);
                }
                PdfEvent::SaveFailed(e) => self.say(format!("Not saved: {e}"), false),
                PdfEvent::Text { page, text, recognised } => {
                    let n = text.chars().count();
                    self.port.copy_text(&text);
                    let what = match page {
                        Some(p) => format!("Copied page {} ({n} characters).", p + 1),
                        None => format!("Copied the text of all pages ({n} characters)."),
                    };
                    self.say(if recognised { format!("{what} It was read from the picture of a scanned page and may contain mistakes.") } else { what }, true);
                }
            }
        }
        self.ensure_render();
        self.ensure_chars();
        if self.pages_open {
            self.refill_pages();
        }
    }

    // ------------------------------------------------------------------ events

    fn perform(&mut self, a: u32) {
        match a {
            A_OPEN_FILE => self.open_form(),
            A_PREV => self.goto(self.page.saturating_sub(1)),
            A_NEXT => self.goto(self.page + 1),
            A_ZOUT => self.zoom_step(false),
            A_ZIN => self.zoom_step(true),
            A_FIT => {
                self.fit = true;
                self.scroll.to_top();
            }
            A_FIND => self.open_find(),
            A_HIT => self.step_hit(false),
            A_COPY => self.copy_page(),
            A_COPY_ALL => self.copy_all(),
            A_GOTO => self.open_goto(),
            A_PAGES => self.toggle_pages(),
            A_FORMS => self.open_fill(),
            _ => {}
        }
    }

    // ------------------------------------------------------------------ form fields and Save copy (F-SDK-3600)

    /// The value a field holds now: what waits to be saved, else what the file has.
    fn field_now(&self, f: &PdfField) -> String {
        self.pending.iter().find(|(n, _)| *n == f.name).map_or_else(|| f.value.clone(), |(_, v)| v.clone())
    }

    fn open_fill(&mut self) {
        if self.form.is_empty() {
            self.say("This file has no form fields to fill in.", false);
            return;
        }
        let mut f = ModalForm::new(A_FORM, "Fill in the form").with_note("A filled-in copy is saved next to the file. The original is never changed.").with_submit("Save copy");
        for fl in self.form.iter() {
            let now = self.field_now(fl);
            f = match &fl.kind {
                PdfFieldKind::Text => f.text(&fl.name, &now, ""),
                PdfFieldKind::Check => f.choice(&fl.name, &["No", "Yes"], usize::from(now == "true"), ""),
                PdfFieldKind::Choice(o) => {
                    let opts: Vec<&str> = o.iter().map(String::as_str).collect();
                    f.choice(&fl.name, &opts, o.iter().position(|x| *x == now).unwrap_or(0), "")
                }
            };
        }
        self.modal = Modal::Fill(Box::new(f));
    }

    /// Set one field to `value` (a tool or the form screen): a check box takes yes or no, a choice one of its options. A value equal to the file's own is no change.
    pub fn fill_field(&mut self, name: &str, value: &str) -> Result<(), String> {
        let f = self.form.iter().find(|f| f.name == name).cloned().ok_or_else(|| format!("there is no field `{name}` in this file"))?;
        let v = match &f.kind {
            PdfFieldKind::Text => value.to_string(),
            PdfFieldKind::Check => match value.trim().to_lowercase().as_str() {
                "yes" | "true" | "on" | "1" | "checked" => "true".to_string(),
                "no" | "false" | "off" | "0" | "unchecked" => "false".to_string(),
                _ => return Err(format!("`{name}` is a check box: say yes or no")),
            },
            PdfFieldKind::Choice(o) => o.iter().find(|x| x.eq_ignore_ascii_case(value.trim())).cloned().ok_or_else(|| format!("`{value}` is not one of {}", o.join(", ")))?,
        };
        self.pending.retain(|(n, _)| n != name);
        if v != f.value {
            self.pending.push((name.to_string(), v));
        }
        Ok(())
    }

    /// Ask the port to write the copy with what waits; the answer arrives with the heartbeat. A refusal is the sentence and the changes stay.
    pub fn save_copy(&mut self) -> Result<usize, String> {
        if self.pending.is_empty() {
            return Err("Nothing to save: no field was changed.".into());
        }
        self.port.save_copy(&self.pending)?;
        Ok(self.pending.len())
    }

    fn open_form(&mut self) {
        let f = ModalForm::new(A_FORM, "Open a PDF").with_submit("Open").text("File path", "", "/home/you/Downloads/file.pdf").required();
        self.modal = Modal::Path(Box::new(f));
    }

    fn form_event(&mut self, ev: &UiEvent) {
        let form = match &mut self.modal {
            Modal::Password(f) | Modal::Path(f) | Modal::Find(f) | Modal::Goto(f) | Modal::Fill(f) => f,
            _ => return,
        };
        let r = match ev {
            UiEvent::Action(a) if form.owns(*a) => form.action(*a),
            UiEvent::Key(k) => form.key(*k),
            UiEvent::KeyMod(k, m) => form.key_mod(*k, m.shift),
            UiEvent::Text(t) => form.text_in(t),
            UiEvent::Wheel(n) => {
                form.wheel(*n);
                FormEvent::None
            }
            _ => FormEvent::None,
        };
        match r {
            FormEvent::Submit => self.submit_form(),
            FormEvent::Cancel => {
                let was_password = matches!(self.modal, Modal::Password(_));
                if let Modal::Password(f) = &mut self.modal {
                    f.clear_secrets();
                }
                self.modal = Modal::None;
                if was_password {
                    self.close_file();
                }
            }
            _ => {}
        }
    }

    fn submit_form(&mut self) {
        match std::mem::replace(&mut self.modal, Modal::None) {
            Modal::Password(mut f) => {
                let pw = f.raw(0);
                f.clear_secrets();
                self.port.give_password(&pw);
            }
            Modal::Path(mut f) => {
                let path = f.value(0);
                if let Err(e) = self.open_path(&path) {
                    f.set_error(Some(&e));
                    self.modal = Modal::Path(f);
                }
            }
            Modal::Find(f) => {
                let q = f.value(0);
                self.start_search(&q);
            }
            Modal::Goto(mut f) => {
                let n = f.number_of(0).map_or(0, |v| v.max(0.0) as usize);
                if let Err(e) = self.goto_page(n) {
                    f.set_error(Some(&e));
                    self.modal = Modal::Goto(f);
                }
            }
            Modal::Fill(mut f) => {
                let fields = self.form.clone();
                for (i, fl) in fields.iter().enumerate() {
                    let v = match &fl.kind {
                        PdfFieldKind::Text => f.value(i),
                        PdfFieldKind::Check => if f.choice_of(i) == 1 { "true" } else { "false" }.to_string(),
                        PdfFieldKind::Choice(o) => o.get(f.choice_of(i)).cloned().unwrap_or_default(),
                    };
                    let _ = self.fill_field(&fl.name, &v);
                }
                if let Err(e) = self.save_copy() {
                    f.set_error(Some(&e));
                    self.modal = Modal::Fill(f);
                }
            }
            other => self.modal = other,
        }
    }

    /// Touch: two fingers step the zoom when they lift, a horizontal swipe turns the page; `true` when the event was used (F-SDK-3601).
    fn touch_event(&mut self, ev: &UiEvent) -> bool {
        match ev {
            UiEvent::Gesture(Gesture::Pinch { .. }) => true,
            UiEvent::Gesture(Gesture::PinchEnd { scale }) => {
                if *scale > PINCH_STEP {
                    self.zoom_step(true);
                } else if *scale < 1.0 / PINCH_STEP {
                    self.zoom_step(false);
                }
                true
            }
            UiEvent::Gesture(Gesture::Swipe(Dir::Left)) => {
                self.goto(self.page + 1);
                true
            }
            UiEvent::Gesture(Gesture::Swipe(Dir::Right)) => {
                self.goto(self.page.saturating_sub(1));
                true
            }
            _ => false,
        }
    }

    /// A row of the start list was pressed (a tap, or Enter): open its file.
    fn open_activated(&mut self) {
        if let Some(id) = self.list.take_activated() {
            if let Some(path) = id.strip_prefix("f:").and_then(|i| i.parse::<usize>().ok()).and_then(|i| self.files.get(i)).map(|f| f.1.clone()) {
                self.open_and_say(&path);
            }
        }
    }

    fn back(&mut self) -> Flow {
        if self.step == Step::Viewer {
            self.close_file();
            Flow::Stay
        } else {
            Flow::Back
        }
    }

    /// A row of the page list was pressed (a tap, or Enter): that page is shown and the list closes.
    fn show_chosen_page(&mut self) {
        if let Some(id) = self.plist.take_activated() {
            if let Some(p) = id.strip_prefix("p:").and_then(|n| n.parse::<usize>().ok()) {
                self.goto(p);
                self.pages_open = false;
            }
        }
    }

    fn keys(&mut self, k: UiKey) -> Flow {
        if self.step == Step::Start {
            match k {
                UiKey::Esc => return Flow::Back,
                UiKey::Char('o') => self.open_form(),
                UiKey::Up | UiKey::Down | UiKey::Home | UiKey::End | UiKey::PageUp | UiKey::PageDown => {
                    self.list.key(k);
                }
                UiKey::Enter => {
                    self.list.key(k);
                }
                _ => {}
            }
            return Flow::Stay;
        }
        if self.pages_open {
            match k {
                UiKey::Esc | UiKey::Char('l') => self.pages_open = false,
                UiKey::Char('j') => self.open_goto(),
                UiKey::Up | UiKey::Down | UiKey::Home | UiKey::End | UiKey::PageUp | UiKey::PageDown | UiKey::Enter => {
                    self.plist.key(k);
                    self.show_chosen_page();
                }
                _ => {}
            }
            return Flow::Stay;
        }
        match k {
            UiKey::Esc => return self.back(),
            UiKey::Char('n') | UiKey::Right => self.goto(self.page + 1),
            UiKey::Char('p') | UiKey::Left => self.goto(self.page.saturating_sub(1)),
            UiKey::Home => self.goto(0),
            UiKey::End => self.goto(self.pages().saturating_sub(1)),
            UiKey::Char('+') | UiKey::Char('=') => self.zoom_step(true),
            UiKey::Char('-') => self.zoom_step(false),
            UiKey::Char('w') => self.perform(A_FIT),
            UiKey::Char('/') => self.open_find(),
            UiKey::Char('g') => self.step_hit(false),
            UiKey::Char('G') => self.step_hit(true),
            UiKey::Char('c') => {
                if self.psel.is_empty() {
                    self.copy_page();
                } else if let Err(e) = self.copy_selection() {
                    self.say(e, false);
                }
            }
            UiKey::Char('C') => self.copy_all(),
            UiKey::Char('o') => self.open_form(),
            UiKey::Char('j') => self.open_goto(),
            UiKey::Char('l') => self.toggle_pages(),
            UiKey::Char(' ') => {
                self.scroll.key(UiKey::PageDown);
            }
            UiKey::Up | UiKey::Down | UiKey::PageUp | UiKey::PageDown => {
                self.scroll.key(k);
            }
            _ => {}
        }
        Flow::Stay
    }
}

/// The tools the app offers to the person's assistant: reads are free; what only moves around in the open file (a page, a zoom, a search) changes nothing of
/// the person's and does not ask; opening a file and putting text in the copy slot ask. Each one calls the function the button calls.
pub fn tool_specs() -> Vec<ToolSpec> {
    let none = "{\"type\":\"object\",\"properties\":{}}";
    vec![
        ToolSpec::new("pdf_view_status", "Say which PDF is open in the reader, the page, the zoom, the search and how many matches it found", none, false),
        ToolSpec::new("pdf_view_downloads", "List the PDF files of the person's Downloads folder shown on the reader's start screen", none, false),
        ToolSpec::new("pdf_view_goto", "Show page N (one-based) of the open PDF", "{\"type\":\"object\",\"properties\":{\"page\":{\"type\":\"integer\"}},\"required\":[\"page\"]}", false),
        ToolSpec::new("pdf_view_zoom", "Set the reader's zoom: fit, in, out, or a percent from 50 to 400", "{\"type\":\"object\",\"properties\":{\"zoom\":{\"type\":\"string\",\"description\":\"fit, in, out or a percent\"}},\"required\":[\"zoom\"]}", false),
        ToolSpec::new("pdf_view_find", "Find words in all pages of the open PDF and say the matches per page", "{\"type\":\"object\",\"properties\":{\"words\":{\"type\":\"string\"}},\"required\":[\"words\"]}", false),
        ToolSpec::new("pdf_view_open", "Open a PDF in the reader by its path (the person's file rules decide)", "{\"type\":\"object\",\"properties\":{\"path\":{\"type\":\"string\"}},\"required\":[\"path\"]}", true),
        ToolSpec::new("pdf_view_copy", "Put the selected text of the shown page (selection true), or the text of the shown page, or of all pages (all true), in the person's copy slot", "{\"type\":\"object\",\"properties\":{\"all\":{\"type\":\"boolean\"},\"selection\":{\"type\":\"boolean\"}}}", true),
        ToolSpec::new("pdf_view_select", "Select text on the shown page: what is all, none or words (then the words to look for and which match, 1 is the first); says the selected text", "{\"type\":\"object\",\"properties\":{\"what\":{\"type\":\"string\",\"description\":\"all, none or words\"},\"words\":{\"type\":\"string\"},\"match\":{\"type\":\"integer\"}},\"required\":[\"what\"]}", false),
        ToolSpec::new("pdf_view_form", "List the fillable fields of the open PDF with their kind, their options and what each holds now (and what waits to be saved)", none, false),
        ToolSpec::new("pdf_view_fill", "Set one form field of the open PDF (a text, yes or no for a check box, or one of the choice's options); nothing is written to a file until the copy is saved", "{\"type\":\"object\",\"properties\":{\"field\":{\"type\":\"string\"},\"value\":{\"type\":\"string\"}},\"required\":[\"field\",\"value\"]}", true),
        ToolSpec::new("pdf_view_save_copy", "Write the filled-in fields into a new copy of the open PDF next to it (name (filled).pdf) under the person's file rules; the original is never changed", none, true),
    ]
}

impl PdfApp {
    /// Run one of the app's tools (what the person's assistant asked); the answer is a sentence.
    pub fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let args = Args::parse(args_json)?;
        match tool {
            "pdf_view_status" => {
                let Some(info) = &self.info else { return Ok("No PDF is open in the reader.".into()) };
                let zoom = self.zoom_percent().map_or("fit width".to_string(), |p| format!("{p}%"));
                let total: usize = self.hits.iter().map(|h| h.1).sum();
                let found = if self.query.is_empty() { "no search".to_string() } else { format!("search \"{}\": {total} matches on {} pages", self.query, self.hits.len()) };
                Ok(format!("{}: page {} of {}, {zoom}, {found}.", self.name, self.page + 1, info.pages))
            }
            "pdf_view_downloads" => {
                if self.files.is_empty() {
                    return Ok("No PDF files in Downloads.".into());
                }
                Ok(self.files.iter().map(|(n, p)| format!("{n}: {p}")).collect::<Vec<_>>().join("\n"))
            }
            "pdf_view_goto" => {
                let n = args.uint("page").ok_or("a page number is needed")?;
                self.goto_page(usize::try_from(n).unwrap_or(0))?;
                Ok(format!("Page {n} is shown."))
            }
            "pdf_view_zoom" => {
                if self.info.is_none() {
                    return Err("No file is open.".into());
                }
                let z = args.str("zoom").ok_or("a zoom is needed: fit, in, out or a percent")?.trim().to_lowercase();
                match z.as_str() {
                    "fit" => self.perform(A_FIT),
                    "in" => self.zoom_step(true),
                    "out" => self.zoom_step(false),
                    other => {
                        let pct: f32 = other.trim_end_matches('%').parse().map_err(|_| "the zoom is fit, in, out or a percent from 50 to 400".to_string())?;
                        let at = ZOOMS.iter().position(|v| (v * PERCENT - pct).abs() < 1.0).ok_or("the zoom steps are 50, 75, 100, 125, 150, 200, 300 and 400 percent")?;
                        self.zoom = at;
                        self.fit = false;
                        self.scroll.to_top();
                    }
                }
                Ok(format!("Zoom is {}.", self.zoom_percent().map_or("fit width".to_string(), |p| format!("{p}%"))))
            }
            "pdf_view_find" => {
                if self.info.is_none() {
                    return Err("No file is open.".into());
                }
                let w = args.str("words").map(str::trim).filter(|w| !w.is_empty()).ok_or("the words to find are needed")?.to_string();
                self.start_search(&w);
                Ok(format!("Searching every page for \"{w}\"; the matches are on the page list."))
            }
            "pdf_view_open" => {
                let p = args.str("path").ok_or("a path is needed")?.to_string();
                self.open_path(&p)?;
                Ok(format!("Opening {}.", self.name))
            }
            "pdf_view_copy" => {
                if self.info.is_none() {
                    return Err("No file is open.".into());
                }
                if args.bool("selection").unwrap_or(false) {
                    let n = self.copy_selection()?;
                    Ok(format!("The selected text ({n} characters) goes to the copy slot."))
                } else if args.bool("all").unwrap_or(false) {
                    self.copy_all();
                    Ok("The text of all pages goes to the copy slot.".into())
                } else {
                    self.copy_page();
                    Ok("The text of this page goes to the copy slot.".into())
                }
            }
            "pdf_view_select" => {
                if self.info.is_none() {
                    return Err("No file is open.".into());
                }
                match args.str("what").map(|w| w.trim().to_lowercase()).as_deref() {
                    Some("all") => {
                        self.select_all_text()?;
                        Ok(format!("The whole page is selected ({} characters).", self.psel.len()))
                    }
                    Some("none") => {
                        self.psel.clear();
                        Ok("Nothing is selected.".into())
                    }
                    Some("words") => {
                        let w = args.str("words").map(str::trim).filter(|w| !w.is_empty()).ok_or("the words to select are needed")?.to_string();
                        let n = args.uint("match").map_or(0, |m| usize::try_from(m).unwrap_or(1).saturating_sub(1));
                        let at = self.select_words(&w, n)?;
                        Ok(format!("Match {} of \"{w}\" is selected: {}", at + 1, self.selected_text().unwrap_or_default()))
                    }
                    _ => Err("what is all, none or words".into()),
                }
            }
            "pdf_view_form" => {
                if self.info.is_none() {
                    return Err("No file is open.".into());
                }
                if self.form.is_empty() {
                    return Ok("This file has no form fields to fill in.".into());
                }
                Ok(self
                    .form
                    .iter()
                    .map(|f| {
                        let kind = match &f.kind {
                            PdfFieldKind::Text => "text".to_string(),
                            PdfFieldKind::Check => "check box (yes or no)".to_string(),
                            PdfFieldKind::Choice(o) => format!("choice of {}", o.join(", ")),
                        };
                        let waits = if self.pending.iter().any(|(n, _)| *n == f.name) { " (changed, not saved)" } else { "" };
                        format!("{}: {kind}, now \"{}\"{waits}", f.name, self.field_now(f))
                    })
                    .collect::<Vec<_>>()
                    .join("\n"))
            }
            "pdf_view_fill" => {
                if self.info.is_none() {
                    return Err("No file is open.".into());
                }
                let name = args.str("field").ok_or("the field's name is needed")?.to_string();
                let value = args.str("value").ok_or("a value is needed")?.to_string();
                self.fill_field(&name, &value)?;
                Ok(format!("`{name}` is set; {} field{} wait to be saved as a copy.", self.pending.len(), if self.pending.len() == 1 { "" } else { "s" }))
            }
            "pdf_view_save_copy" => {
                if self.info.is_none() {
                    return Err("No file is open.".into());
                }
                let n = self.save_copy()?;
                Ok(format!("Writing a copy with {n} field{} filled in.", if n == 1 { "" } else { "s" }))
            }
            other => Err(format!("this app has no tool `{other}`")),
        }
    }
}

impl UiApp for PdfApp {
    fn tool_specs(&self) -> Vec<iyakki_ui_sdk::assistant::ToolSpec> {
        tool_specs()
    }
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        PdfApp::run_tool(self, tool, args_json)
    }
    fn id(&self) -> &'static str {
        ID
    }

    fn title(&self) -> String {
        "PDF".into()
    }

    fn hint(&self) -> String {
        HINT.into()
    }

    fn help(&self) -> Vec<String> {
        HELP.iter().map(|s| s.to_string()).collect()
    }

    fn wants_keyboard(&self) -> bool {
        self.in_form()
    }

    /// F-SDK-3601: a finger of the touch screen goes to the app (its drags scroll the page, a fast sideways one turns it, a long press picks a word); without this the shell
    /// gave the page no finger at all and a swipe could not turn it (seen on the HP Pavilion 16).
    fn wants_touch(&self) -> bool {
        true
    }

    /// A fast lift of a finger's up or down drag over the page goes on for a while, as for the other scrolling apps.
    fn wants_fling(&self) -> bool {
        true
    }

    fn wants_all_keys(&self) -> bool {
        true
    }

    /// The shell's "open this item": `file:PATH`, optionally followed by a line `page:N` (1 is the first page).
    fn open_item(&mut self, item: &str) {
        let mut lines = item.lines();
        if let Some(p) = lines.next().and_then(|l| l.strip_prefix("file:")) {
            let want = lines.find_map(|l| l.strip_prefix("page:")).and_then(|n| n.trim().parse::<usize>().ok());
            self.open_and_say(p);
            self.want_page = want.map(|n| n.saturating_sub(1));
        }
    }

    /// The keyboard walk (F-SDK-284, F-SDK-7495): Tab and Shift+Tab move a focus ring over the buttons and tabs of PDF, Enter or Space press the focused one.
    /// The screen uses no Tab key of its own, and the host does not offer the walk while a text field is in focus ([`UiApp::wants_keyboard`]), so its letter and
    /// Enter keys still work as before. Remove this method (and the test `the_keyboard_walk_reaches_every_button_and_tab`) to turn the walk off.
    fn wants_walk(&self) -> bool {
        true
    }

    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        self.touch = cx.metrics().touch;
        if matches!(ev, UiEvent::Tick) {
            self.beat();
            return Flow::Stay;
        }
        if self.in_form() {
            self.form_event(ev);
            return Flow::Stay;
        }
        if let Modal::More(d, acts) = &mut self.modal {
            let r = match ev {
                UiEvent::Action(a) if d.owns(*a) => d.action(*a),
                UiEvent::Key(k) => d.key(*k),
                UiEvent::KeyMod(k, m) => d.key_mod(*k, m.shift),
                UiEvent::Wheel(n) => {
                    d.wheel(*n);
                    DialogEvent::None
                }
                _ => DialogEvent::None,
            };
            let acts = acts.clone();
            match r {
                DialogEvent::Answer(id) => {
                    self.modal = Modal::None;
                    if let Some(a) = Dialog::choice_of(&id).and_then(|i| acts.get(i).copied()) {
                        self.perform(a);
                    }
                }
                DialogEvent::Cancel => self.modal = Modal::None,
                _ => {}
            }
            return Flow::Stay;
        }
        if let UiEvent::Action(a) = ev {
            match *a {
                A_MORE => {
                    if !self.hidden.is_empty() {
                        let labels: Vec<&str> = self.hidden.iter().map(|(l, _)| l.as_str()).collect();
                        self.modal = Modal::More(Dialog::choose(A_DLG, "More", &labels), self.hidden.iter().map(|(_, a)| *a).collect());
                    }
                    return Flow::Stay;
                }
                A_BACK => return self.back(),
                a if self.list.owns(a) => {
                    self.list.action(a);
                }
                a if self.plist.owns(a) => {
                    self.plist.action(a);
                    self.show_chosen_page();
                    return Flow::Stay;
                }
                a if self.scroll.owns(a) => {}
                a => {
                    self.perform(a);
                    return Flow::Stay;
                }
            }
        }
        if self.step == Step::Viewer && self.pages_open {
            match ev {
                UiEvent::Key(k) => return self.keys(*k),
                UiEvent::KeyMod(k, m) if !m.ctrl && !m.alt => return self.keys(*k),
                UiEvent::Wheel(n) => self.plist.wheel(*n),
                UiEvent::Gesture(g) => {
                    self.plist.gesture(g);
                }
                _ => {}
            }
            self.show_chosen_page();
            return Flow::Stay;
        }
        if self.step == Step::Viewer {
            if self.select_event(ev) || self.touch_event(ev) {
                return Flow::Stay;
            }
            match ev {
                UiEvent::Key(k) => return self.keys(*k),
                UiEvent::KeyMod(k, m) if !m.ctrl && !m.alt => return self.keys(*k),
                UiEvent::Wheel(_) | UiEvent::Gesture(_) | UiEvent::Pointer(_) | UiEvent::Action(_) => {
                    self.scroll.event(ev);
                }
                _ => {}
            }
        } else {
            match ev {
                UiEvent::Key(k) => {
                    let f = self.keys(*k);
                    self.open_activated();
                    return f;
                }
                UiEvent::Wheel(n) => self.list.wheel(*n),
                UiEvent::Gesture(g) => {
                    self.list.gesture(g);
                }
                _ => {}
            }
            self.open_activated();
        }
        Flow::Stay
    }

    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let th = cx.colors();
        let m = cx.metrics();
        self.touch = m.touch;
        c.gradient(Rect::new(0.0, 0.0, w, h), th.bg_top, th.bg_bottom);
        let g = m.gutter();
        let gap = m.gap(Space::Md);
        let width = (w - 2.0 * g).max(0.0);
        let area = Rect::new(0.0, 0.0, w, h);
        match &self.modal {
            Modal::Password(f) | Modal::Path(f) | Modal::Find(f) | Modal::Goto(f) | Modal::Fill(f) => {
                f.run(cx.now_ms);
                f.draw(c, th, &m, area);
                return;
            }
            _ => {}
        }
        let covered = !matches!(self.modal, Modal::None);
        let lab = m.size(TypeRole::Label);
        let bh = m.min_target().max(lab * BUTTON_EM);
        let back_y = h - bh - gap;
        let limit = (back_y - gap - m.min_target() * MIN_ROWS).max(gap);
        let (body, small) = (m.size(TypeRole::Body), m.size(TypeRole::Small));
        let ts = m.size(TypeRole::Title);
        let mut top = gap;
        self.hidden.clear();
        if !covered && top + m.leading(ts) <= limit {
            let name = if self.step == Step::Viewer && !self.name.is_empty() { format!("PDF · {}", self.name) } else { "PDF".to_string() };
            let t = fit(c, ts, &name, TextStyle::Bold, width);
            c.text(g, top, ts, th.text, &t, TextStyle::Bold);
            top += m.leading(ts) + gap;
        }
        let status = |c: &mut dyn Canvas, top: f32, s: &Option<(String, bool)>| -> f32 {
            let Some((t, ok)) = s else { return top };
            let mut top = top;
            for line in wrap(c, body, TextStyle::Regular, t, width).iter().take(3) {
                if top + m.leading(body) > limit {
                    break;
                }
                c.text(g, top, body, if *ok { th.ok } else { th.err }, line, TextStyle::Regular);
                top += m.leading(body);
            }
            top + gap
        };
        match self.step {
            Step::Start => {
                let max_h = ((limit - top).max(0.0) * TOOLBAR_SHARE).max(m.control_h());
                let buttons = [ButtonSpec::new("Open file…", A_OPEN_FILE, true)];
                let (end, _) = button_flow_more(c, th, &m, Rect::new(g, top, width, 0.0), &buttons, max_h, "More", A_MORE);
                top = end.bottom + gap;
                if let Some(e) = self.error.clone() {
                    top = status(c, top, &Some((e, false)));
                }
                let room = Rect::new(g, top, width, (back_y - gap - top).max(0.0));
                if room.h >= m.min_target() {
                    if self.files.is_empty() {
                        empty_state_icon(c, th, &m, room, "data", "No PDF files in Downloads yet", "Open a file by its path, or from the browser (press O on a PDF page), or ask the assistant to open one.", None);
                    } else {
                        self.list.draw(c, th, &m, room);
                    }
                }
            }
            Step::Viewer => {
                // the page line
                if let Some(info) = &self.info {
                    let zoom = if self.fit { "fit width".to_string() } else { format!("{}%", (ZOOMS[self.zoom] * PERCENT).round() as u32) };
                    let mut line = format!("Page {} of {} · {zoom}", self.page + 1, info.pages);
                    if !info.title.is_empty() {
                        line.push_str(&format!(" · {}", info.title));
                    }
                    if !info.author.is_empty() {
                        line.push_str(&format!(" · {}", info.author));
                    }
                    if top + m.leading(small) <= limit {
                        let t = fit(c, small, &line, TextStyle::Regular, width);
                        c.text(g, top, small, th.muted, &t, TextStyle::Regular);
                        top += m.leading(small) + gap;
                    }
                    let form_label = format!("Form ({})", self.form.len());
                    let mut buttons: Vec<ButtonSpec> = Vec::new();
                    let mut add = |label, a: u32, on: bool, primary: bool| {
                        let mut b = ButtonSpec::new(label, a, primary);
                        b.enabled = on;
                        buttons.push(b);
                    };
                    add("Previous page", A_PREV, self.page > 0, false);
                    add("Next page", A_NEXT, self.page + 1 < info.pages, true);
                    add("Go to page", A_GOTO, info.pages > 1, false);
                    add("Page list", A_PAGES, true, false);
                    add("Zoom out", A_ZOUT, self.fit || self.zoom > 0, false);
                    add("Zoom in", A_ZIN, self.fit || self.zoom + 1 < ZOOMS.len(), false);
                    add("Fit width", A_FIT, !self.fit, false);
                    add("Find", A_FIND, true, false);
                    add("Next match", A_HIT, !self.hits.is_empty(), false);
                    if !self.form.is_empty() {
                        add(&form_label, A_FORMS, true, false);
                    }
                    add("Copy page", A_COPY, true, false);
                    add("Copy all text", A_COPY_ALL, true, false);
                    let max_h = ((limit - top).max(0.0) * TOOLBAR_SHARE).max(m.control_h());
                    let (end, shown) = button_flow_more(c, th, &m, Rect::new(g, top, width, 0.0), &buttons, max_h, "More", A_MORE);
                    self.hidden = buttons.iter().skip(shown).map(|b| (b.label.to_string(), b.action)).collect();
                    top = end.bottom + gap;
                }
                if self.searching && self.status.is_none() {
                    top = status(c, top, &Some((format!("Searching for \"{}\"…", self.query), true)));
                } else {
                    let s = self.status.clone();
                    top = status(c, top, &s);
                }
                if let Some(e) = self.error.clone() {
                    top = status(c, top, &Some((e, false)));
                }
                let room = Rect::new(g, top, width, (back_y - gap - top).max(0.0));
                self.page_area = room;
                if room.h >= m.min_target() {
                    if self.error.is_some() {
                        empty_state_icon(c, th, &m, room, "data", "This PDF cannot be shown", "Close it and open another file.", None);
                    } else if self.info.is_none() {
                        empty_state_icon(c, th, &m, room, "data", "Opening the file", "This takes a moment.", None);
                    } else if self.pages_open {
                        self.plist.draw(c, th, &m, room);
                    } else {
                        self.room_w = (room.w - m.min_target() - 2.0 * (lab / MARGIN_DIV)).max(1.0);
                        let shown = self.shown.as_ref().filter(|s| s.0 == self.page).map(|s| s.2.clone());
                        let margin = lab / MARGIN_DIV;
                        let page = self.page;
                        let notes = self.notes.clone();
                        // the boxes to light, in points from the page's corner: the selection and the matches of the search on this page
                        let chars = self.page_chars();
                        let lit: Vec<[f32; 4]> = chars.as_ref().map(|ch| self.psel.rects(ch)).unwrap_or_default();
                        let found: Vec<[f32; 4]> = match (&chars, self.query.is_empty()) {
                            (Some(ch), false) => find_rects(ch, &self.query),
                            _ => Vec::new(),
                        };
                        let page_w = self.info.as_ref().and_then(|i| i.sizes.get(page)).map_or(0.0, |s| s.0);
                        let org = std::cell::Cell::new(None);
                        self.scroll.draw(c, th, &m, room, &mut |cv, view| {
                            let Some(img) = &shown else {
                                let t = "Drawing the page…";
                                cv.text(margin, margin, body, th.muted, t, TextStyle::Regular);
                                return m.leading(body) + 2.0 * margin;
                            };
                            let (iw, ih) = (img.width as f32, img.height as f32);
                            let x = ((view.w - iw) / 2.0).max(margin);
                            let r = Rect::new(x, margin, iw, ih);
                            draw_in_pieces(cv, r, img);
                            org.set(Some((x, margin)));
                            if page_w > 0.0 {
                                let k = iw / page_w;
                                let tint = |col: [u8; 4]| [col[0], col[1], col[2], HILITE_ALPHA];
                                for b in &found {
                                    cv.rect(Rect::new(r.x + b[0] * k, r.y + b[1] * k, (b[2] - b[0]) * k, (b[3] - b[1]) * k), tint(th.amber));
                                }
                                for b in &lit {
                                    cv.rect(Rect::new(r.x + b[0] * k, r.y + b[1] * k, (b[2] - b[0]) * k, (b[3] - b[1]) * k), tint(th.accent));
                                }
                            }
                            // the picture is named in parts the height of the window, each cut to what is in view, so a screen reader hears where the
                            // person is and no region reaches outside the pane
                            let step = view.h.max(1.0);
                            let parts = ((ih / step).ceil() as usize).max(1);
                            let window = Rect::new(0.0, view.top, view.w, view.h);
                            for i in 0..parts.min(MAX_PARTS) {
                                let y0 = margin + i as f32 * step;
                                let part = Rect::new(r.x, y0, r.w, step.min(margin + ih - y0));
                                let (x1, y1) = (part.x.max(window.x), part.y.max(window.y));
                                let (x2, y2) = (part.right().min(window.right()), part.bottom().min(window.bottom()));
                                if x2 > x1 && y2 > y1 {
                                    let name = if parts == 1 { format!("page {}", page + 1) } else { format!("page {} part {} of {parts}", page + 1, i + 1) };
                                    cv.hit(Rect::new(x1, y1, x2 - x1, y2 - y1), Hit::new(A_PAGE, name, HitRole::Image));
                                }
                            }
                            let mut y = margin + ih + margin;
                            for n in &notes {
                                let t = fit(cv, small, n, TextStyle::Regular, view.w - 2.0 * margin);
                                cv.text(margin, y, small, th.amber, &t, TextStyle::Regular);
                                y += m.leading(small);
                            }
                            y + margin
                        });
                        let offset = self.scroll.offset();
                        self.page_org = match (org.get(), &shown) {
                            (Some((ox, oy)), Some(img)) if page_w > 0.0 => Some((room.x + ox, room.y + oy - offset, img.width as f32 / page_w)),
                            _ => None,
                        };
                    }
                }
            }
        }
        if !covered {
            let back = "Close";
            let bw = (c.measure(lab, back, TextStyle::Bold) + 2.0 * m.gap(Space::Xl)).min(width);
            widgets::button(c, th, &m, Rect::new(g, back_y, bw, bh), back, A_BACK, false);
        }
        if let Modal::More(d, _) = &self.modal {
            d.run(cx.now_ms);
            d.draw(c, th, &m, area);
        }
    }
}

/// Draw a page picture in horizontal pieces. A canvas takes one picture of at most `MAX_IMAGE_BYTES` (1 MB) and a recording leaves a bigger one out, but a page at the width of
/// a real screen is several MB, so it is cut into bands of whole rows, each inside the limit, laid one under the other with no gap (KI-9171). A picture already inside the
/// limit is one piece.
fn draw_in_pieces(cv: &mut dyn Canvas, r: Rect, img: &Image) {
    let row_bytes = img.width as usize * 4;
    if img.format != ImageFormat::Rgba || row_bytes == 0 || img.data.len() <= iyakki_ui_sdk::canvas::MAX_IMAGE_BYTES {
        cv.image(r, img);
        return;
    }
    // each band also carries the first row of the next one, so the smoothing at the edge of a band (the page sits at a fraction of a screen row) shows the page's own
    // next row, never the dark behind it: no faint line across the page (seen on the Mac mini 2012)
    let band = (iyakki_ui_sdk::canvas::MAX_IMAGE_BYTES / row_bytes).saturating_sub(1).max(1) as u32;
    let k = r.h / img.height.max(1) as f32;
    let mut top = 0u32;
    let mut n = 0u64;
    while top < img.height {
        let rows = band.min(img.height - top);
        let carried = if top + rows < img.height { rows + 1 } else { rows };
        let part = Image { format: ImageFormat::Rgba, width: img.width, height: carried, seq: img.seq.wrapping_mul(4096).wrapping_add(n), data: Arc::new(img.data[top as usize * row_bytes..(top + carried) as usize * row_bytes].to_vec()) };
        cv.image(Rect::new(r.x, r.y + top as f32 * k, r.w, carried as f32 * k), &part);
        top += rows;
        n += 1;
    }
}

#[cfg(test)]
mod tests;
