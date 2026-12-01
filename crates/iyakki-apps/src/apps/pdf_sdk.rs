//! PDF on the UI SDK, the shell's side: the PDF app's `PdfPort` over the person's file rules, their Downloads folder, the audit log and a worker thread that
//! opens its own copy of the bytes and parses and draws them (the reader library is single-threaded by design, and a big or hostile file must never stall the
//! screen). The app is the crate `iyakki-app-pdf`; the tile that carries it is `sdk_apps::PdfSdkTile`, the person's choice under the id `pdf` (the older screen
//! `pdfview.rs` over `iyakki-tile-pdf` stays the default, docs/development/SDK-MIGRATION-DISKS-PDF-NOTES.md). The worker is the older tile's own, cut down
//! to what the app asks for: render, search, the text of a page and of all pages (a scanned page is read from its picture).

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

use iyakki_pdf::{Document, FontStyle, GlyphBitmap, GlyphSource};
use iyakki_ui_sdk::pdf::{PdfChar, PdfEvent, PdfInfo, PdfPort, MAX_SEARCH_PAGES};

use super::AppCx;
use crate::gfx::{Face, Gfx};

/// Scanned pages read from their pictures in one search or one copy of all the text.
const MAX_OCR_PAGES: usize = 40;

enum Job {
    Render { gen: u64, page: usize, scale: f64 },
    Search { gen: u64, query: String },
    Text { page: usize },
    AllText,
    Chars { page: usize },
}

/// The characters of a page in the picture's own space: points from the top left at scale 1, whatever the page's rotation, so the app needs only the scale
/// it drew the picture at. `m` is the document's matrix from user space to pixels at scale 1 (`Document::page_matrix`).
pub(crate) fn chars_in_picture_space(boxes: &[iyakki_pdf::CharBox], m: [f64; 6]) -> Vec<PdfChar> {
    let at = |x: f64, y: f64| (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]);
    boxes
        .iter()
        .take(iyakki_ui_sdk::pdftext::MAX_CHARS)
        .map(|b| {
            let (ax, ay) = at(b.rect[0], b.rect[1]);
            let (bx, by) = at(b.rect[2], b.rect[3]);
            PdfChar { ch: b.ch, rect: [ax.min(bx) as f32, ay.min(by) as f32, ax.max(bx) as f32, ay.max(by) as f32], line: b.line }
        })
        .collect()
}

/// The reader library's glyphs from the shell's own fonts.
struct ShellGlyphs {
    g: RefCell<Gfx>,
}

impl GlyphSource for ShellGlyphs {
    fn glyph(&self, ch: char, style: FontStyle, px: f32) -> Option<GlyphBitmap> {
        if ch.is_whitespace() {
            return Some(GlyphBitmap { left: 0, top: 0, w: 0, h: 0, alpha: vec![] });
        }
        let face = if style.mono {
            Face::Mono
        } else if style.bold {
            Face::Bold
        } else {
            Face::Sans
        };
        let m = self.g.borrow_mut().text_mask(px, &ch.to_string(), face);
        if m.w == 0 || m.h == 0 {
            return None;
        }
        Some(GlyphBitmap { left: m.x, top: m.y, w: m.w, h: m.h, alpha: m.alpha })
    }
}

static SEARCH_GEN: AtomicU64 = AtomicU64::new(0);

type OcrCache = std::collections::HashMap<usize, Vec<iyakki_pdf::text::TextLine>>;

fn ocr_of(doc: &Document, cache: &mut OcrCache, page: usize) -> Vec<iyakki_pdf::text::TextLine> {
    if let Some(l) = cache.get(&page) {
        return l.clone();
    }
    let lines = doc.page_lines_ocr(page, 200.0).unwrap_or_default();
    if cache.len() >= 30 {
        cache.clear();
    }
    cache.insert(page, lines.clone());
    lines
}

fn worker(bytes: Arc<Vec<u8>>, password: String, rx: Receiver<Job>, tx: Sender<PdfEvent>) {
    let doc = match Document::open_with_password((*bytes).clone(), &password) {
        Ok(d) => d,
        Err(iyakki_pdf::PdfError::PasswordNeeded) => {
            let _ = tx.send(PdfEvent::NeedPassword { wrong: false });
            return;
        }
        Err(iyakki_pdf::PdfError::WrongPassword) => {
            let _ = tx.send(PdfEvent::NeedPassword { wrong: true });
            return;
        }
        Err(e) => {
            let _ = tx.send(PdfEvent::Failed(e.to_string()));
            return;
        }
    };
    let info = doc.info();
    let sizes: Vec<(f32, f32)> = (0..doc.page_count().min(50_000)).map(|i| doc.page_size(i).map(|(w, h)| (w as f32, h as f32)).unwrap_or((612.0, 792.0))).collect();
    let _ = tx.send(PdfEvent::Opened(PdfInfo { pages: doc.page_count(), sizes, title: info.title, author: info.author, repaired: info.repaired }));
    let glyphs = ShellGlyphs { g: RefCell::new(Gfx::new(64, 64)) };
    let mut cache: OcrCache = OcrCache::new();
    let mut queue: Vec<Job> = Vec::new();
    loop {
        if queue.is_empty() {
            match rx.recv() {
                Ok(j) => queue.push(j),
                Err(_) => return,
            }
        }
        while let Ok(j) = rx.try_recv() {
            queue.push(j);
        }
        // only the newest render matters
        let last_render = queue.iter().rposition(|j| matches!(j, Job::Render { .. }));
        let jobs: Vec<Job> = queue.drain(..).enumerate().filter(|(i, j)| !matches!(j, Job::Render { .. }) || Some(*i) == last_render).map(|(_, j)| j).collect();
        for j in jobs {
            match j {
                Job::Render { gen, page, scale } => {
                    let g: &dyn GlyphSource = &glyphs;
                    match doc.render(page, scale, g) {
                        Ok(r) => {
                            let _ = tx.send(PdfEvent::Rendered { gen, page, width: r.width, height: r.height, rgba: Arc::new(r.rgba), notes: r.unsupported });
                        }
                        Err(e) => {
                            let _ = tx.send(PdfEvent::Failed(format!("page {}: {e}", page + 1)));
                        }
                    }
                }
                Job::Search { gen, query } => {
                    let mut from_picture = 0;
                    for p in 0..doc.page_count().min(MAX_SEARCH_PAGES) {
                        if SEARCH_GEN.load(Ordering::Relaxed) != gen {
                            break;
                        }
                        if let Ok(h) = doc.search_page(p, &query, false) {
                            if !h.is_empty() {
                                let _ = tx.send(PdfEvent::Hits { gen, page: p, count: h.len() });
                            } else if from_picture < MAX_OCR_PAGES && doc.page_has_no_text(p).unwrap_or(false) {
                                from_picture += 1;
                                let h = iyakki_pdf::text::find(&ocr_of(&doc, &mut cache, p), &query, false);
                                if !h.is_empty() {
                                    let _ = tx.send(PdfEvent::Hits { gen, page: p, count: h.len() });
                                }
                            }
                        }
                    }
                    let _ = tx.send(PdfEvent::SearchDone { gen });
                }
                Job::Text { page } => {
                    let mut text = doc.page_text(page).unwrap_or_default();
                    let mut recognised = false;
                    if text.trim().is_empty() {
                        text = iyakki_pdf::text::page_text(&ocr_of(&doc, &mut cache, page));
                        recognised = !text.trim().is_empty();
                    }
                    let _ = tx.send(PdfEvent::Text { page: Some(page), text, recognised });
                }
                Job::Chars { page } => {
                    let mut boxes = doc.page_chars(page).unwrap_or_default();
                    if boxes.is_empty() {
                        boxes = iyakki_pdf::text::char_boxes(&ocr_of(&doc, &mut cache, page));
                    }
                    let m = doc.page_matrix(page, 1.0).map(|m| m.0).unwrap_or([1.0, 0.0, 0.0, -1.0, 0.0, 792.0]);
                    let _ = tx.send(PdfEvent::Chars { page, chars: Arc::new(chars_in_picture_space(&boxes, m)) });
                }
                Job::AllText => {
                    let mut text = doc.text(1_000_000);
                    let mut recognised = false;
                    if text.trim().is_empty() {
                        let parts: Vec<String> = (0..doc.page_count().min(MAX_OCR_PAGES)).map(|p| iyakki_pdf::text::page_text(&ocr_of(&doc, &mut cache, p))).collect();
                        text = parts.join("\u{c}");
                        recognised = !text.trim().is_empty();
                    }
                    let _ = tx.send(PdfEvent::Text { page: None, text, recognised });
                }
            }
        }
    }
}

/// The files of the signed-in person.
pub struct CorePdfPort {
    cx: AppCx,
    downloads: Option<PathBuf>,
    bytes: Option<Arc<Vec<u8>>>,
    tx: Option<Sender<Job>>,
    rx: Option<Receiver<PdfEvent>>,
    /// The events the port made itself (a refusal after the open), handed out with the worker's.
    own: Vec<PdfEvent>,
}

impl CorePdfPort {
    pub fn new(cx: &AppCx) -> CorePdfPort {
        CorePdfPort { cx: cx.clone(), downloads: super::browser::BrowserApp::downloads_dir(cx).ok(), bytes: None, tx: None, rx: None, own: Vec::new() }
    }

    fn start(&mut self, bytes: Arc<Vec<u8>>, password: String) {
        let (jtx, jrx) = channel();
        let (dtx, drx) = channel();
        let b2 = bytes.clone();
        match crate::tab::spawn_named("iyakki-pdf", Some(32 << 20), move || worker(b2, password, jrx, dtx)) {
            Ok(_) => {
                self.bytes = Some(bytes);
                self.tx = Some(jtx);
                self.rx = Some(drx);
            }
            Err(e) => self.own.push(PdfEvent::Failed(format!("the viewer could not start: {e}"))),
        }
    }

    fn send(&self, j: Job) {
        if let Some(t) = &self.tx {
            let _ = t.send(j);
        }
    }
}

impl PdfPort for CorePdfPort {
    fn downloads(&mut self) -> Vec<(String, String)> {
        let Some(dir) = &self.downloads else { return Vec::new() };
        // the core lists the person's own downloads folder under the person's file rules (F-SDK-1300)
        self.cx.core.port_files().list_ext(&self.cx.session.user, &dir.to_string_lossy(), "pdf", 500).unwrap_or_default()
    }

    fn open(&mut self, path: &str) -> Result<(), String> {
        let p = Path::new(path);
        crate::file_scope().check_read(&self.cx.session.policy, &self.cx.session.user, p)?;
        let files = self.cx.core.port_files();
        let len = files.stat(&self.cx.session.user, path)?.len;
        if len > iyakki_pdf::file::MAX_FILE as u64 {
            return Err("this PDF is too large to open here".into());
        }
        let bytes = files.read(&self.cx.session.user, path, iyakki_pdf::file::MAX_FILE as u64)?;
        self.close();
        self.start(Arc::new(bytes), String::new());
        self.cx.audit.record(&self.cx.session.user, "pdf.open", &p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
        Ok(())
    }

    fn give_password(&mut self, password: &str) {
        if let Some(b) = self.bytes.clone() {
            self.tx = None;
            self.rx = None;
            self.start(b, password.to_string());
        }
    }

    fn render(&mut self, gen: u64, page: usize, scale: f32) {
        self.send(Job::Render { gen, page, scale: scale as f64 });
    }

    fn search(&mut self, gen: u64, query: &str) {
        SEARCH_GEN.store(gen, Ordering::Relaxed);
        self.send(Job::Search { gen, query: query.to_string() });
    }

    fn page_text(&mut self, page: usize) {
        self.send(Job::Text { page });
    }

    fn all_text(&mut self) {
        self.send(Job::AllText);
    }

    fn chars(&mut self, page: usize) {
        self.send(Job::Chars { page });
    }

    fn close(&mut self) {
        // dropping the sender ends the worker
        self.tx = None;
        self.rx = None;
        self.bytes = None;
        self.own.clear();
    }

    fn poll(&mut self) -> Vec<PdfEvent> {
        let mut out = std::mem::take(&mut self.own);
        if let Some(rx) = &self.rx {
            while let Ok(e) = rx.try_recv() {
                out.push(e);
            }
        }
        out
    }

    fn copy_text(&mut self, text: &str) {
        crate::ui::clipboard::copy(text);
    }
}

#[cfg(test)]
mod chars_tests {
    use super::*;
    use iyakki_pdf::CharBox;

    #[test]
    fn user_space_boxes_turn_into_points_from_the_top_left_for_an_upright_page() {
        // an upright 612 x 792 page: x as is, y flipped
        let m = [1.0, 0.0, 0.0, -1.0, 0.0, 792.0];
        let c = chars_in_picture_space(&[CharBox { ch: 'a', rect: [72.0, 700.0, 80.0, 714.0], line: 0 }], m);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].rect, [72.0, 78.0, 80.0, 92.0], "the top edge is smaller than the bottom edge");
        assert_eq!(c[0].ch, 'a');
    }

    #[test]
    fn a_page_turned_by_ninety_degrees_still_gives_ordered_boxes() {
        let m = [0.0, 1.0, 1.0, 0.0, 0.0, 0.0];
        let c = chars_in_picture_space(&[CharBox { ch: 'b', rect: [10.0, 20.0, 18.0, 34.0], line: 3 }], m);
        let r = c[0].rect;
        assert!(r[0] <= r[2] && r[1] <= r[3], "{r:?}");
        assert_eq!((r[0], r[1], r[2], r[3], c[0].line), (20.0, 10.0, 34.0, 18.0, 3));
    }

    #[test]
    fn a_page_of_a_million_characters_is_cut_at_the_limit() {
        let m = [1.0, 0.0, 0.0, -1.0, 0.0, 792.0];
        let many: Vec<CharBox> = (0..iyakki_ui_sdk::pdftext::MAX_CHARS + 50).map(|_| CharBox { ch: 'x', rect: [0.0, 0.0, 1.0, 1.0], line: 0 }).collect();
        assert_eq!(chars_in_picture_space(&many, m).len(), iyakki_ui_sdk::pdftext::MAX_CHARS);
    }
}
