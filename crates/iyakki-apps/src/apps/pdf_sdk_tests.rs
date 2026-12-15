//! The PDF app on the UI SDK (`iyakki-app-pdf`) over the shell's real port `CorePdfPort`: the person's Downloads folder, the file rules, the audit line and the
//! real reader worker on a file the test writes. Nothing here leaves the test's own temporary folder.

use iyakki_pdf::{Block, Builder, PageSize};
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;

use super::pdf_sdk::CorePdfPort;
use super::tests::cx_with_admin_store;
use iyakki_app_pdf::PdfApp;

fn host(cx: &super::AppCx) -> Host<PdfApp> {
    host_sized(cx, 800, 480)
}

fn host_sized(cx: &super::AppCx, w: u32, h: u32) -> Host<PdfApp> {
    Host::new(PdfApp::new(Box::new(CorePdfPort::new(cx))), iyakki_ui_sdk::look::Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[])), Box::new(MemWallpaper::default()))
}

/// Draw and tick until `done` is true (the reader works on its own thread), at most `secs` seconds.
fn wait(h: &mut Host<PdfApp>, ms: &mut u64, secs: u64, done: impl Fn(&PdfApp) -> bool) {
    let wall = std::time::Instant::now();
    while wall.elapsed() < std::time::Duration::from_secs(secs) && !done(&h.app) {
        h.record();
        *ms += 20;
        h.tick(*ms);
        std::thread::sleep(std::time::Duration::from_millis(4));
    }
}

fn long_file(cx: &super::AppCx) -> std::path::PathBuf {
    let dl = super::browser::BrowserApp::downloads_dir(cx).unwrap();
    let mut b = Builder::new(PageSize::A4);
    b.title = "Zoo".into();
    for i in 0..300 {
        b.blocks.push(Block::Para(format!("Paragraph {i}: the elephant walks to the river and drinks for a long while before it goes home.")));
    }
    let p = dl.join("zoo.pdf");
    std::fs::write(&p, b.build().0).unwrap();
    p
}

#[test]
fn the_sdk_app_lists_downloads_opens_a_real_file_draws_a_page_finds_words_and_audits_the_open() {
    let cx = cx_with_admin_store("pdf-sdk-real");
    let path = long_file(&cx);
    let mut h = host(&cx);
    let mut ms = 0;
    assert!(h.app.shown_files().iter().any(|f| f == "zoo.pdf"), "{:?}", h.app.shown_files());
    h.app.open_path(&path.display().to_string()).unwrap();
    wait(&mut h, &mut ms, 40, |a| a.pages() >= 3);
    assert!(h.app.pages() >= 3, "the reader opened the file");
    // the page is drawn: the frame holds the named picture
    let wall = std::time::Instant::now();
    let mut names: Vec<String> = Vec::new();
    while wall.elapsed() < std::time::Duration::from_secs(40) && !names.iter().any(|n| n.starts_with("page 1")) {
        ms += 20;
        h.tick(ms);
        names = h.record().a11y().iter().map(|n| n.name.clone()).collect();
        std::thread::sleep(std::time::Duration::from_millis(4));
    }
    assert!(names.iter().any(|n| n.starts_with("page 1")), "{names:?}");
    // find: the word is on many pages
    h.event(&UiEvent::Key(UiKey::Char('/')));
    h.event(&UiEvent::Text("elephant".into()));
    h.event(&UiEvent::Key(UiKey::Enter));
    wait(&mut h, &mut ms, 40, |a| !a.is_searching());
    assert!(!h.app.matches().0.is_empty(), "the search found the word");
    let log = std::fs::read_to_string(cx.audit.path_buf()).unwrap();
    assert!(log.contains("pdf.open") && log.contains("zoo.pdf"), "{log}");
}

#[test]
fn a_path_that_is_not_a_file_is_said_in_words_and_nothing_is_audited() {
    let cx = cx_with_admin_store("pdf-sdk-none");
    let mut h = host(&cx);
    let e = h.app.open_path("/no/such/file.pdf").unwrap_err();
    assert!(!e.is_empty());
    let log = std::fs::read_to_string(cx.audit.path_buf()).unwrap_or_default();
    assert!(!log.contains("pdf.open"), "{log}");
}

#[test]
fn the_real_reader_sends_the_characters_of_a_page_and_ctrl_a_selects_the_words_of_the_page() {
    let cx = cx_with_admin_store("pdf-sdk-select");
    let path = long_file(&cx);
    let mut h = host(&cx);
    let mut ms = 0;
    h.app.open_path(&path.display().to_string()).unwrap();
    wait(&mut h, &mut ms, 40, |a| a.pages() >= 3 && a.page_origin().is_some());
    assert!(h.app.page_origin().is_some(), "the page is drawn");
    // the characters come on their own: ask for the whole page until they have
    let ctrl_a = UiEvent::KeyMod(UiKey::Char('a'), iyakki_ui_sdk::event::Mods::CTRL);
    iyakki_testkit::wait_until(iyakki_testkit::BUDGET, || {
        h.event(&ctrl_a);
        if h.app.selected_text().is_some() {
            return true;
        }
        ms += 20;
        h.tick(ms);
        h.record();
        false
    });
    let t = h.app.selected_text().expect("the whole page is selected once the characters came");
    assert!(t.contains("Paragraph 0") && t.contains("elephant"), "{t}");
    let (_, _, s) = h.app.page_origin().unwrap();
    assert!(s > 0.0);
}

/// A one-page PDF with one text field `name` = Ada, written by hand with a real cross-reference table.
/// Why here: the form tests of the app run over the in-memory port; this one runs the real worker (F-SDK-3600).
/// To remove: delete this function and the test below it.
fn form_file_bytes() -> Vec<u8> {
    let objs: [(u32, &str); 5] = [
        (1, "<< /Type /Catalog /Pages 2 0 R /AcroForm << /Fields [5 0 R] /DA (/Helv 0 Tf 0 g) >> >>"),
        (2, "<< /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 200 100] >>"),
        (3, "<< /Type /Page /Parent 2 0 R /Contents 4 0 R /Annots [5 0 R] >>"),
        (4, "<< /Length 0 >>\nstream\n\nendstream"),
        (5, "<< /Type /Annot /Subtype /Widget /FT /Tx /T (name) /V (Ada) /Rect [10 70 110 90] >>"),
    ];
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offs = Vec::new();
    for (n, body) in objs {
        offs.push(out.len());
        out.extend_from_slice(format!("{n} 0 obj\n{body}\nendobj\n").as_bytes());
    }
    let xref = out.len();
    out.extend_from_slice(b"xref\n0 6\n0000000000 65535 f \n");
    for o in &offs {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(format!("trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").as_bytes());
    out
}

#[test]
fn the_real_reader_lists_the_form_and_saves_a_filled_copy_next_to_the_file_audited_and_leaves_the_original() {
    let cx = cx_with_admin_store("pdf-sdk-form");
    let dl = super::browser::BrowserApp::downloads_dir(&cx).unwrap();
    let path = dl.join("form.pdf");
    let original = form_file_bytes();
    std::fs::write(&path, &original).unwrap();
    let mut h = host(&cx);
    let mut ms = 0;
    h.app.open_path(&path.display().to_string()).unwrap();
    // the fields come on their own once the page is shown; fill_field refuses a name it does not know until they have
    iyakki_testkit::wait_until(iyakki_testkit::BUDGET, || {
        ms += 20;
        h.tick(ms);
        h.record();
        h.app.fill_field("name", "Grace").is_ok()
    });
    assert_eq!(h.app.save_copy(), Ok(1));
    iyakki_testkit::wait_until(iyakki_testkit::BUDGET, || {
        ms += 20;
        h.tick(ms);
        h.record();
        h.app.status_text().starts_with("Saved")
    });
    let status = h.app.status_text();
    assert!(status.starts_with("Saved") && status.contains("1 field"), "{status}");
    // a copy beside the file; the original is byte for byte as it was
    let copies: Vec<_> = std::fs::read_dir(&dl).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.contains("filled")).collect();
    assert_eq!(copies.len(), 1, "{copies:?}");
    assert_eq!(std::fs::read(&path).unwrap(), original);
    assert!(std::fs::read(dl.join(&copies[0])).unwrap().windows(5).any(|w| w == b"Grace"));
    let log = std::fs::read_to_string(cx.audit.path_buf()).unwrap();
    assert!(log.contains("pdf.save_copy"), "{log}");
}

/// F-SDK-1600 and F-SDK-998 (real part): the chat tools of the PDF app over the REAL reader worker on a REAL 300-paragraph file: the page counts, Go to page (a page outside
/// the file is refused in words), the zoom steps, the search across all pages, the page list and the selection of the shown page's words. Only the person's touch is missing.
/// Not covered: a mouse drag, a double or triple click, a long press, pinch (a screen), the copy slot.
#[test]
fn the_real_reader_answers_the_chat_tools_goto_zoom_find_the_page_list_and_the_selection() {
    use iyakki_ui_sdk::app::UiApp;
    let cx = cx_with_admin_store("pdf-sdk-tools-real");
    let path = long_file(&cx);
    let mut h = host(&cx);
    let mut ms = 0u64;
    assert!(UiApp::run_tool(&mut h.app, "pdf_view_status", "{}").unwrap().contains("No PDF is open"));
    UiApp::run_tool(&mut h.app, "pdf_view_open", &format!("{{\"path\":\"{}\"}}", path.display())).unwrap();
    let pump = |h: &mut Host<PdfApp>, ms: &mut u64, done: &dyn Fn(&PdfApp) -> bool| {
        iyakki_testkit::wait_until(iyakki_testkit::BUDGET, || {
            h.record();
            *ms += 20;
            h.tick(*ms);
            done(&h.app)
        })
    };
    pump(&mut h, &mut ms, &|a| a.pages() >= 3 && a.page_origin().is_some()); // the real reader opened the file and drew a page (a timeout fails the test)
    let pages = h.app.pages();
    assert!(UiApp::run_tool(&mut h.app, "pdf_view_status", "{}").unwrap().contains(&format!("page 1 of {pages}")));
    assert!(UiApp::run_tool(&mut h.app, "pdf_view_goto", "{\"page\":0}").is_err(), "page 0 is refused");
    assert!(UiApp::run_tool(&mut h.app, "pdf_view_goto", &format!("{{\"page\":{}}}", pages + 1)).is_err(), "a page after the last is refused");
    assert_eq!(UiApp::run_tool(&mut h.app, "pdf_view_goto", "{\"page\":3}").unwrap(), "Page 3 is shown.");
    assert!(UiApp::run_tool(&mut h.app, "pdf_view_status", "{}").unwrap().contains(&format!("page 3 of {pages}")));
    UiApp::run_tool(&mut h.app, "pdf_view_zoom", "{\"zoom\":\"150\"}").unwrap();
    assert!(UiApp::run_tool(&mut h.app, "pdf_view_status", "{}").unwrap().contains("150%"));
    assert!(UiApp::run_tool(&mut h.app, "pdf_view_zoom", "{\"zoom\":\"bogus\"}").is_err());
    UiApp::run_tool(&mut h.app, "pdf_view_zoom", "{\"zoom\":\"fit\"}").unwrap();
    // the search runs on the reader's own thread over every page
    UiApp::run_tool(&mut h.app, "pdf_view_find", "{\"words\":\"elephant\"}").unwrap();
    pump(&mut h, &mut ms, &|a| !a.is_searching() && !a.matches().0.is_empty()); // the search found the word
    let st = UiApp::run_tool(&mut h.app, "pdf_view_status", "{}").unwrap();
    assert!(st.contains("search \"elephant\"") && !st.contains(" 0 matches"), "{st}");
    // the page list holds every page of the file
    h.event(&UiEvent::Key(UiKey::Char('l')));
    h.record();
    assert!(h.app.pages_listed(), "the page list opens on the key");
    // the words of the shown page are selected once the characters came
    iyakki_testkit::wait_until(iyakki_testkit::BUDGET, || {
        h.record();
        ms += 20;
        h.tick(ms);
        UiApp::run_tool(&mut h.app, "pdf_view_select", "{\"what\":\"all\"}").is_ok() && h.app.selected_text().is_some()
    });
    assert!(h.app.selected_text().expect("selected").contains("elephant"));
    UiApp::run_tool(&mut h.app, "pdf_view_select", "{\"what\":\"none\"}").unwrap();
    assert!(h.app.selected_text().is_none(), "none clears it");
    let log = std::fs::read_to_string(cx.audit.path_buf()).unwrap();
    assert!(log.contains("pdf.open") && log.contains("zoo.pdf"), "{log}");
}

/// KI-9171: on the Mac mini the page was dark and empty: the picture of the page reached the screen but showed nothing. What the real reader hands the app must be a
/// whole opaque page: white paper with the text dark on it, every pixel alpha 255.
#[test]
fn the_picture_the_real_reader_draws_is_opaque_white_paper_with_dark_text() {
    use iyakki_ui_sdk::list::Op;
    let cx = cx_with_admin_store("pdf-sdk-paper");
    let path = long_file(&cx);
    let mut h = host(&cx);
    let mut ms = 0;
    h.app.open_path(&path.display().to_string()).unwrap();
    wait(&mut h, &mut ms, 40, |a| a.pages() >= 3);
    let wall = std::time::Instant::now();
    let mut pics: Vec<iyakki_ui_sdk::canvas::Image> = Vec::new();
    while wall.elapsed() < std::time::Duration::from_secs(40) && pics.is_empty() {
        ms += 20;
        h.tick(ms);
        pics = h.record().ops.iter().filter_map(|o| if let Op::Image(_, i) = o { Some(i.clone()) } else { None }).collect();
        std::thread::sleep(std::time::Duration::from_millis(4));
    }
    assert!(!pics.is_empty(), "no picture of the page was drawn");
    let (mut opaque, mut paper, mut ink, mut total) = (0usize, 0usize, 0usize, 0usize);
    for img in &pics {
        for px in img.data.chunks_exact(4) {
            total += 1;
            if px[3] == 255 {
                opaque += 1;
            }
            if px[0] > 235 && px[1] > 235 && px[2] > 235 {
                paper += 1;
            }
            if px[0] < 100 && px[1] < 100 && px[2] < 100 {
                ink += 1;
            }
        }
    }
    assert_eq!(opaque, total, "the page has see-through pixels ({} of {total} opaque)", opaque);
    assert!(paper * 2 > total, "the page is not mostly white paper ({paper} of {total})");
    assert!(ink > 0, "no dark text on the page");
}

/// A two page PDF written by hand with one Helvetica line per page, the font NOT embedded (KI-8245): the page picture must show the white page and the dark text.
pub(crate) fn plain_helvetica_bytes() -> Vec<u8> {
    let objs: [(u32, &str); 7] = [
        (1, "<< /Type /Catalog /Pages 2 0 R >>"),
        (2, "<< /Type /Pages /Kids [3 0 R 5 0 R] /Count 2 >>"),
        (3, "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /Font << /F1 7 0 R >> >> >>"),
        (4, "<< /Length 62 >>\nstream\nBT /F1 60 Tf 100 600 Td (Page 1 of 2) Tj ET\nendstream"),
        (5, "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 6 0 R /Resources << /Font << /F1 7 0 R >> >> >>"),
        (6, "<< /Length 62 >>\nstream\nBT /F1 60 Tf 100 600 Td (Page 2 of 2) Tj ET\nendstream"),
        (7, "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>"),
    ];
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offs = Vec::new();
    for (n, body) in objs {
        offs.push(out.len());
        out.extend_from_slice(format!("{n} 0 obj\n{body}\nendobj\n").as_bytes());
    }
    let xref = out.len();
    out.extend_from_slice(b"xref\n0 8\n0000000000 65535 f \n");
    for o in &offs {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(format!("trailer\n<< /Size 8 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").as_bytes());
    out
}

/// KI-8245: the page of a file whose standard font is not embedded was drawn dark and empty on the HP. The picture the real reader sends must hold a white page and
/// dark text pixels (the glyphs of Helvetica come from the shell's own fonts).
#[test]
fn the_real_reader_draws_the_text_of_a_standard_font_that_is_not_embedded_on_a_white_page() {
    let cx = cx_with_admin_store("pdf-sdk-helv");
    let dl = super::browser::BrowserApp::downloads_dir(&cx).unwrap();
    let path = dl.join("helv.pdf");
    std::fs::write(&path, plain_helvetica_bytes()).unwrap();
    let mut h = host(&cx);
    let mut ms = 0;
    h.app.open_path(&path.display().to_string()).unwrap();
    wait(&mut h, &mut ms, 40, |a| a.pages() >= 2 && a.page_origin().is_some());
    assert!(h.app.page_origin().is_some(), "the page is drawn");
    let l = h.record();
    let (mut white, mut dark) = (0usize, 0usize);
    for o in &l.ops {
        if let iyakki_ui_sdk::list::Op::Image(_, img) = o {
            for p in img.data.chunks_exact(4) {
                if p[0] > 240 && p[1] > 240 && p[2] > 240 {
                    white += 1;
                } else if p[0] < 100 && p[1] < 100 && p[2] < 100 {
                    dark += 1;
                }
            }
        }
    }
    assert!(white > 100_000, "the white page reached the frame ({white} white pixels)");
    assert!(dark > 200, "the text of the page reached the frame ({dark} dark pixels)");
}

/// The same file on a screen of the HP's size (1920 x 1200), the frame drawn on pixels the way the shell does: the white page must be on the screen.
#[test]
fn the_page_of_a_standard_font_file_is_white_with_dark_text_on_the_pixels_of_a_1920_by_1200_screen() {
    let cx = cx_with_admin_store("pdf-sdk-helv-hp");
    let dl = super::browser::BrowserApp::downloads_dir(&cx).unwrap();
    let path = dl.join("helv.pdf");
    std::fs::write(&path, plain_helvetica_bytes()).unwrap();
    let mut h = host_sized(&cx, 1920, 1200);
    let mut ms = 0;
    h.app.open_path(&path.display().to_string()).unwrap();
    wait(&mut h, &mut ms, 40, |a| a.pages() >= 2 && a.page_origin().is_some());
    assert!(h.app.page_origin().is_some(), "the page is drawn");
    let l = h.record();
    let mut g = iyakki_uikit::gfx::Gfx::new(1920, 1200);
    g.clear([10, 12, 18, 255]);
    // the shell draws a frame in recorded bands on several threads (`backend.rs`)
    g.record_begin();
    {
        let mut c = iyakki_ui_sdk::raster::RasterCanvas::new(&mut g, iyakki_uikit::ui::R { x: 0.0, y: 0.0, w: 1920.0, h: 1200.0 }, 1.0);
        l.replay(&mut c);
    }
    g.record_finish(&mut iyakki_uikit::gfx::BandPool::new(), 8);
    let (mut white, mut black) = (0usize, 0usize);
    for p in g.rgba().chunks_exact(4) {
        if p[0] > 240 && p[1] > 240 && p[2] > 240 {
            white += 1;
        } else if p[0] < 60 && p[1] < 60 && p[2] < 60 && p[0] != 10 {
            black += 1;
        }
    }
    assert!(white > 500_000, "the white page is on the screen ({white} white pixels)");
    assert!(black > 200, "the text is on the screen ({black} black pixels)");
}
