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
    Host::new(PdfApp::new(Box::new(CorePdfPort::new(cx))), iyakki_ui_sdk::look::Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[])), Box::new(MemWallpaper::default()))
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
