//! Tests of the PDF app: the reader's behaviour of the older tile (`iyakki-tile-pdf`) that is moved so far, ported onto `Host` and the made-up Downloads
//! folder (`MemPdf`): the start list, opening, pages, zoom and fit width, find with a count, copy, the password, a refused file, the shell's open item; the
//! rules every SDK app follows (names, bounds, targets, no machine access, no styling numbers), golden frames at three sizes and skin variants, and the
//! shared scroll harness over a page taller than its area.

use std::path::Path;

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Phase, UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::pdf::MemPdf;

use super::{PdfApp, HELP, HINT, ID};

const SIZES: [(&str, u32, u32); 3] = [("phone", 360, 740), ("tablet", 800, 480), ("desktop", 1280, 720)];

struct T {
    h: Host<PdfApp>,
    ms: u64,
}

impl std::ops::Deref for T {
    type Target = PdfApp;
    fn deref(&self) -> &PdfApp {
        &self.h.app
    }
}

impl std::ops::DerefMut for T {
    fn deref_mut(&mut self) -> &mut PdfApp {
        &mut self.h.app
    }
}

impl T {
    fn of(app: PdfApp) -> T {
        T { h: Host::new(app, Look { motion: iyakki_ui_sdk::look::Motion::Reduced, ..Look::default() }, Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default())), ms: 0 }
    }
    fn record(&mut self) -> DisplayList {
        self.h.record()
    }
    /// Draw (so the app knows its room), then let the port answer and the page be asked for and drawn.
    fn settle(&mut self) {
        for _ in 0..3 {
            self.record();
            self.ms += 10;
            self.h.tick(self.ms);
        }
        self.record();
    }
}

fn host_of(mut a: T, w: u32, h: u32) -> T {
    a.h.resize(w as f32, h as f32);
    a
}

fn app(mem: &MemPdf) -> T {
    let mut t = T::of(PdfApp::new(Box::new(mem.clone())));
    t.settle();
    t
}

/// The app with `notes.pdf` open on its first page.
fn open_notes(mem: &MemPdf) -> T {
    let mut a = app(mem);
    key(&mut a, UiKey::Enter);
    a.settle();
    a
}

fn key(a: &mut T, k: UiKey) -> Flow {
    a.h.event(&UiEvent::Key(k))
}

fn ch(a: &mut T, c: char) -> Flow {
    key(a, UiKey::Char(c))
}

fn text(a: &mut T, t: &str) {
    a.h.event(&UiEvent::Text(t.into()));
}

fn names_of(l: &DisplayList) -> Vec<String> {
    l.a11y().iter().map(|n| n.name.clone()).collect()
}

fn center_of(l: &DisplayList, name: &str) -> (f32, f32) {
    l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control named {name}: {:?}", names_of(l)))
}

fn tap(h: &mut T, name: &str) {
    let l = h.record();
    let (x, y) = center_of(&l, name);
    h.h.mouse(x, y, Phase::Down, 0);
    h.h.mouse(x, y, Phase::Up, 60);
}

fn said(a: &mut T) -> String {
    a.record().texts().join(" ")
}

// ---- the start screen and opening

#[test]
fn the_start_screen_lists_the_files_of_downloads_and_says_so_when_there_are_none() {
    let mem = MemPdf::new();
    let a = app(&mem);
    assert_eq!(a.shown_files(), vec!["notes.pdf".to_string(), "secret.pdf".to_string()]);
    assert!(!a.in_viewer());
    let mut e = app(&MemPdf::none());
    assert!(said(&mut e).contains("No PDF files in Downloads yet"));
}

#[test]
fn a_file_of_the_list_opens_with_its_pages_and_the_page_is_asked_for_at_the_fit_width_scale() {
    let mem = MemPdf::new();
    let mut a = open_notes(&mem);
    assert!(a.in_viewer() && a.is_open());
    assert_eq!((a.page_number(), a.pages()), (1, 3));
    assert!(a.fits_width());
    assert_eq!(mem.opened(), vec!["notes.pdf".to_string()]);
    let asked = mem.asked();
    assert!(asked.iter().any(|s| s.starts_with("render 0 ")), "{asked:?}");
    let t = said(&mut a);
    assert!(t.contains("Page 1 of 3") && t.contains("fit width") && t.contains("notes"), "{t}");
    assert!(names_of(&a.record()).iter().any(|n| n.starts_with("page 1")), "the page picture is a named region");
}

#[test]
fn pages_turn_by_key_and_button_and_stay_inside_the_file() {
    let mem = MemPdf::new();
    let mut a = open_notes(&mem);
    ch(&mut a, 'n');
    assert_eq!(a.page_number(), 2);
    key(&mut a, UiKey::Right);
    ch(&mut a, 'n');
    assert_eq!(a.page_number(), 3, "stops at the last page");
    ch(&mut a, 'p');
    key(&mut a, UiKey::Left);
    key(&mut a, UiKey::Left);
    assert_eq!(a.page_number(), 1, "stops at the first page");
    key(&mut a, UiKey::End);
    assert_eq!(a.page_number(), 3);
    key(&mut a, UiKey::Home);
    assert_eq!(a.page_number(), 1);
    a.settle();
    tap(&mut a, "Next page");
    assert_eq!(a.page_number(), 2);
    a.settle();
    tap(&mut a, "Previous page");
    assert_eq!(a.page_number(), 1);
    a.settle();
    assert!(mem.asked().iter().filter(|s| s.starts_with("render 1 ")).count() >= 1, "the second page was asked for");
}

#[test]
fn zoom_steps_through_the_fixed_sizes_and_fit_width_comes_back() {
    let mem = MemPdf::new();
    let mut a = open_notes(&mem);
    ch(&mut a, '+');
    assert!(a.zoom_percent().is_some() && !a.fits_width());
    let z = a.zoom_percent().unwrap();
    ch(&mut a, '+');
    assert!(a.zoom_percent().unwrap() > z);
    for _ in 0..12 {
        ch(&mut a, '+');
    }
    assert_eq!(a.zoom_percent(), Some(400), "the largest zoom is 400%");
    for _ in 0..12 {
        ch(&mut a, '-');
    }
    assert_eq!(a.zoom_percent(), Some(50));
    a.settle();
    // the scale asked for follows the zoom: 50% of 96 dpi is 0.667 pixels per point
    assert!(mem.asked().iter().any(|s| s == "render 0 0.667"), "{:?}", mem.asked());
    ch(&mut a, 'w');
    assert!(a.fits_width() && a.zoom_percent().is_none());
    a.settle();
    tap(&mut a, "Zoom in");
    assert!(!a.fits_width());
}

#[test]
fn a_huge_zoom_is_drawn_inside_the_largest_picture_the_canvas_takes() {
    let mem = MemPdf::new();
    let mut a = open_notes(&mem);
    for _ in 0..12 {
        ch(&mut a, '+');
    }
    a.settle();
    let last = mem.asked().into_iter().rev().find(|s| s.starts_with("render ")).unwrap();
    let scale: f32 = last.split(' ').nth(2).unwrap().parse().unwrap();
    assert!(792.0 * scale <= 4096.5, "{last}");
}

/// KI-9171: a page drawn at the width of a real screen is far over the 1 MB a canvas takes for ONE picture, and the recording leaves such a picture out, so the page
/// was dark and empty on the Mac mini. The page must reach the frame in pieces the canvas takes, together as big as the page was drawn.
#[test]
fn a_page_bigger_than_one_picture_may_be_reaches_the_frame_in_pieces_that_fill_it() {
    let mem = MemPdf::new();
    let mut a = host_of(app(&mem), 1920, 1080);
    key(&mut a, UiKey::Enter);
    a.settle();
    a.settle();
    let l = a.record();
    let pics: Vec<&iyakki_ui_sdk::canvas::Image> = l.ops.iter().filter_map(|o| if let Op::Image(_, i) = o { Some(i) } else { None }).collect();
    assert!(!pics.is_empty(), "no picture of the page reached the frame");
    let last = mem.asked().into_iter().rev().find(|s| s.starts_with("render ")).unwrap();
    let scale: f32 = last.split(' ').nth(2).unwrap().parse().unwrap();
    let width = pics[0].width;
    assert!(pics.iter().all(|i| i.width == width), "the pieces are as wide as the page");
    let rows: u32 = pics.iter().map(|i| i.height).sum::<u32>() - (pics.len() as u32 - 1);
    assert_eq!(rows, (792.0 * scale).round() as u32, "the pieces together are the whole page ({} pieces)", pics.len());
    let rects: Vec<(f32, f32)> = l.ops.iter().filter_map(|o| if let Op::Image(r, _) = o { Some((r.y, r.h)) } else { None }).collect();
    // a band that ends between two screen rows is smoothed against the dark behind it and leaves a faint line across the page (seen on the Mac mini 2012): each band
    // carries one row of the next, so the next band starts one row before this one ends, never after it
    assert!(rects.windows(2).all(|w| {
        let end = w[0].0 + w[0].1;
        w[1].0 < end && end - w[1].0 < 1.5
    }), "each piece overlaps the next by one row and leaves no gap: {rects:?}");
}

// ---- find and copy

#[test]
fn find_counts_the_matches_jumps_to_the_first_and_g_walks_them_in_a_circle() {
    let mem = MemPdf::new();
    let mut a = open_notes(&mem);
    ch(&mut a, '/');
    assert!(a.in_form());
    text(&mut a, "fox");
    key(&mut a, UiKey::Enter);
    assert!(a.is_searching());
    a.settle();
    assert!(!a.is_searching());
    let (hits, cur) = a.matches();
    assert_eq!(hits.to_vec(), vec![(0, 1), (1, 1)]);
    assert_eq!(cur, 0);
    assert_eq!(a.page_number(), 1);
    assert!(a.status_text().contains("2 matches on 2 pages"), "{}", a.status_text());
    ch(&mut a, 'g');
    assert_eq!(a.page_number(), 2);
    ch(&mut a, 'g');
    assert_eq!(a.page_number(), 1, "after the last match comes the first");
    ch(&mut a, 'G');
    assert_eq!(a.page_number(), 2);
    assert!(mem.asked().iter().any(|s| s == "search fox"));
}

#[test]
fn a_find_with_no_match_says_so_and_g_without_a_search_says_what_to_do() {
    let mem = MemPdf::new();
    let mut a = open_notes(&mem);
    ch(&mut a, 'g');
    assert!(a.status_text().contains("Press / to find"), "{}", a.status_text());
    ch(&mut a, '/');
    text(&mut a, "zebra");
    key(&mut a, UiKey::Enter);
    a.settle();
    assert!(a.status_text().contains("No matches for \"zebra\""), "{}", a.status_text());
    // an empty box does not close
    ch(&mut a, '/');
    for _ in 0..10 {
        key(&mut a, UiKey::Backspace);
    }
    key(&mut a, UiKey::Enter);
    assert!(a.in_form());
    key(&mut a, UiKey::Esc);
    assert!(!a.in_form());
}

#[test]
fn copy_puts_the_text_of_the_page_or_of_all_pages_in_the_copy_slot() {
    let mem = MemPdf::new();
    let mut a = open_notes(&mem);
    ch(&mut a, 'n');
    ch(&mut a, 'c');
    a.settle();
    assert_eq!(mem.copied(), vec!["Chapter two. A lazy dog and the fox again.".to_string()]);
    assert!(a.status_text().contains("Copied page 2"), "{}", a.status_text());
    ch(&mut a, 'C');
    a.settle();
    assert!(mem.copied()[1].contains("Chapter one") && mem.copied()[1].contains("Chapter three"));
    assert!(a.status_text().contains("all pages"), "{}", a.status_text());
    tap(&mut a, "Copy page");
    a.settle();
    assert_eq!(mem.copied().len(), 3);
}

// ---- a protected file, a refused file, the shell's open item

#[test]
fn a_protected_file_asks_for_its_password_in_a_masked_box_and_a_wrong_one_asks_again() {
    let mem = MemPdf::new();
    let mut a = app(&mem);
    key(&mut a, UiKey::Down);
    key(&mut a, UiKey::Enter);
    a.settle();
    assert!(a.wants_password() && !a.is_open());
    text(&mut a, "open sesam");
    assert!(!said(&mut a).contains("open sesam"), "the password is never drawn");
    key(&mut a, UiKey::Enter);
    a.settle();
    assert!(a.wants_password(), "a wrong password asks again");
    assert!(said(&mut a).contains("did not fit"));
    text(&mut a, "open sesame");
    key(&mut a, UiKey::Enter);
    a.settle();
    assert!(!a.wants_password() && a.is_open());
    assert!(!said(&mut a).contains("open sesame"));
    assert_eq!(a.pages(), 1);
}

#[test]
fn leaving_the_password_box_closes_the_file_and_goes_back_to_the_list() {
    let mem = MemPdf::new();
    let mut a = app(&mem);
    key(&mut a, UiKey::Down);
    key(&mut a, UiKey::Enter);
    a.settle();
    key(&mut a, UiKey::Esc);
    assert!(!a.wants_password() && !a.in_viewer());
    assert!(mem.asked().iter().any(|s| s == "close"));
}

#[test]
fn a_file_the_rules_refuse_keeps_the_path_box_open_with_the_reason() {
    let mem = MemPdf::new();
    mem.refuse("/etc/shadow", "Your account may not read that file.");
    let mut a = app(&mem);
    ch(&mut a, 'o');
    assert!(a.in_form());
    text(&mut a, "/etc/shadow");
    key(&mut a, UiKey::Enter);
    assert!(a.in_form(), "the box stays");
    assert!(said(&mut a).contains("may not read that file"), "{}", said(&mut a));
    assert!(mem.opened().is_empty(), "nothing was opened or audited");
    // a path that is not there is said too
    for _ in 0..12 {
        key(&mut a, UiKey::Backspace);
    }
    text(&mut a, "/downloads/none.pdf");
    key(&mut a, UiKey::Enter);
    assert!(said(&mut a).contains("no such file"), "{}", said(&mut a));
    // a good path opens
    for _ in 0..30 {
        key(&mut a, UiKey::Backspace);
    }
    text(&mut a, "/downloads/notes.pdf");
    key(&mut a, UiKey::Enter);
    a.settle();
    assert!(!a.in_form() && a.is_open());
}

#[test]
fn the_shells_open_item_opens_the_file_at_the_page_asked_for() {
    let mem = MemPdf::new();
    let mut a = app(&mem);
    a.open_item("file:/downloads/notes.pdf\npage:3");
    a.settle();
    assert_eq!(a.page_number(), 3);
    // a refused item is said on the start screen
    mem.refuse("/x.pdf", "No.");
    a.open_item("file:/x.pdf");
    assert_eq!(a.error_text(), Some("No."));
    assert!(!a.is_open());
}

#[test]
fn escape_closes_the_file_first_and_then_leaves_the_app() {
    let mem = MemPdf::new();
    let mut a = open_notes(&mem);
    assert_eq!(key(&mut a, UiKey::Esc), Flow::Stay);
    assert!(!a.in_viewer() && !a.is_open());
    assert!(mem.asked().iter().any(|s| s == "close"));
    assert_eq!(key(&mut a, UiKey::Esc), Flow::Back);
    // the Close button does the same
    let mut b = open_notes(&mem);
    tap(&mut b, "Close");
    assert!(!b.in_viewer());
}

#[test]
fn id_title_hint_and_help_are_the_apps_own_words() {
    let a = PdfApp::empty();
    assert_eq!(a.id(), "pdf");
    assert_eq!(a.title(), "PDF");
    assert_eq!(a.hint(), HINT);
    assert_eq!(a.help().len(), HELP.len());
    assert!(a.dock_status().is_none());
}

// ---- the rules every SDK app follows

#[test]
fn every_control_is_named_inside_the_pane_and_big_enough_at_every_size_and_text_size() {
    for (_, w, h) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                for stage in 0..2 {
                    let mem = MemPdf::new();
                    let a = if stage == 0 { app(&mem) } else { open_notes(&mem) };
                    let mut hst = host_of(a, w, h);
                    hst.h.touch = touch;
                    hst.h.text_scale = scale;
                    let l = hst.record();
                    let nodes = l.a11y();
                    assert!(nodes.iter().any(|n| n.name == "Close"), "{w}x{h} x{scale} stage {stage}: {:?}", names_of(&l));
                    for n in nodes {
                        assert!(!n.name.is_empty(), "a control has no name at {w}x{h}, text x{scale}");
                        assert!(n.rect.x >= 0.0 && n.rect.y >= 0.0 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= h as f32 + 0.5, "`{}` leaves the pane at {w}x{h}, text x{scale}: {:?}", n.name, n.rect);
                        if touch && matches!(n.name.as_str(), "Close" | "Next page" | "Open file…") {
                            assert!(n.rect.h >= 44.0 - 0.5, "`{}` is {} high on touch at {w}x{h}", n.name, n.rect.h);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn nothing_panics_on_a_collapsed_pane_or_a_file_that_failed() {
    let mut a = host_of(open_notes(&MemPdf::new()), 40, 40);
    let _ = a.record();
    let mut e = T::of(PdfApp::empty());
    e.open_item("file:/nowhere.pdf");
    e.settle();
    let _ = e.record();
}

#[test]
fn no_styling_numbers_in_the_drawing_code() {
    let code = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lib.rs")).unwrap();
    let bad = iyakki_ui_sdk::lint::style_literals(&code);
    assert!(bad.is_empty(), "src/lib.rs has styling numbers:\n{}", bad.join("\n"));
}

#[test]
fn the_source_keeps_the_sdk_rules_and_the_manifest_names_no_other_iyakki_crate() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let code = std::fs::read_to_string(dir.join("src/lib.rs")).unwrap();
    let code = code.split("#[cfg(test)]").next().unwrap_or("");
    for bad in ["rgb(", "rgba(", "std::fs", "std::process", "Command::new", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_tile", "iyakki_pdf", "\"/proc", "\"/sys", "\"/dev"] {
        assert!(!code.contains(bad), "src/lib.rs contains `{bad}`: colours come from cx.colors(), files and documents only through the port");
    }
    let m = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
    let mut in_deps = false;
    for l in m.lines() {
        if l.starts_with('[') {
            in_deps = l.trim() == "[dependencies]";
        } else if in_deps && l.starts_with("iyakki-") {
            assert!(l.starts_with("iyakki-ui-sdk"), "Cargo.toml [dependencies] has `{l}`");
        }
    }
    let manifest = std::fs::read_to_string(dir.join("app.toml")).unwrap();
    assert!(manifest.contains(&format!("id = \"{ID}\"")) && manifest.contains("ports = [\"pdf\"]"));
}

/// A picture line keeps where it is and how big it is; its pixels (megabytes of base64 of a made-up grey page) are left out of the golden file.
fn without_pixels(text: &str) -> String {
    text.lines().map(|l| if l.starts_with("image ") { l.rsplit_once(' ').map_or(l.to_string(), |(head, data)| format!("{head} <{} chars of pixels>", data.len())) } else { l.to_string() }).collect::<Vec<_>>().join("\n") + "\n"
}

fn golden(name: &str, got: &str) {
    let got = &without_pixels(got);
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    let file = dir.join(format!("{name}.txt"));
    if std::env::var("IYAKKI_GOLDEN_WRITE").is_ok_and(|v| v == "1") {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&file, got).unwrap();
        return;
    }
    let Ok(want) = std::fs::read_to_string(&file) else {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&file, got).unwrap();
        eprintln!("wrote {}: read it and commit it", file.display());
        return;
    };
    assert_eq!(got.as_str(), want, "the {name} frame changed; if you meant it, delete tests/golden and run the tests once, then read the diff");
}

#[test]
fn the_frames_match_their_golden_files_at_three_sizes() {
    for (name, w, h) in SIZES {
        golden(&format!("start-{name}"), &host_of(app(&MemPdf::new()), w, h).record().to_text());
        let v = open_notes(&MemPdf::new());
        let mut x = host_of(v, w, h);
        x.settle();
        golden(&format!("viewer-{name}"), &x.record().to_text());
        let mut f = open_notes(&MemPdf::new());
        ch(&mut f, '/');
        golden(&format!("find-{name}"), &host_of(f, w, h).record().to_text());
        let mut p = app(&MemPdf::new());
        key(&mut p, UiKey::Down);
        key(&mut p, UiKey::Enter);
        p.settle();
        golden(&format!("password-{name}"), &host_of(p, w, h).record().to_text());
        let mut o = app(&MemPdf::new());
        ch(&mut o, 'o');
        golden(&format!("openform-{name}"), &host_of(o, w, h).record().to_text());
    }
}

#[test]
fn the_skins_change_the_drawing_not_the_controls_and_every_skin_fits_the_pane() {
    use iyakki_ui_sdk::look::Chrome;
    use iyakki_ui_sdk::skin;
    let base = Look::default();
    let mut frames = Vec::new();
    for chrome in [Chrome::Classic, Chrome::Futuristic, Chrome::Material] {
        let mut a = open_notes(&MemPdf::new());
        let look = skin::compose(&base, &base.theme, chrome);
        let mut h = Host::new(std::mem::replace(&mut *a, PdfApp::empty()), Look { motion: iyakki_ui_sdk::look::Motion::Reduced, ..look }, Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
        h.resize(800.0, 480.0);
        h.record();
        let l = h.record();
        for n in l.a11y() {
            assert!(n.rect.x >= 0.0 && n.rect.x + n.rect.w <= 800.5 && n.rect.y + n.rect.h <= 480.5, "{chrome:?}: `{}` leaves the pane", n.name);
        }
        golden(&format!("viewer-skin-{chrome:?}"), &l.to_text());
        frames.push((names_of(&l), l.to_text()));
    }
    assert_eq!(frames[0].0, frames[1].0, "the same controls under every skin");
    assert_eq!(frames[0].0, frames[2].0);
    assert_ne!(frames[0].1, frames[2].1, "Material draws differently");
}

// ---- the shared scroll harness over a page taller than its area

#[test]
fn a_zoomed_page_scrolls_by_wheel_trackpad_finger_and_keys() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mut a = open_notes(&MemPdf::new());
    for _ in 0..3 {
        ch(&mut a, '+');
    }
    a.settle();
    let mut h = host_of(a, 360, 740);
    h.settle();
    let area = h.list_area();
    let s = check(&mut h.h, &Probe::new("the page", area).with_keys()).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end >= 1, "{s:?}");
}

#[test]
fn a_long_list_of_files_scrolls_on_the_start_screen() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mem = MemPdf::new();
    for i in 0..60 {
        mem.add(&format!("report-{i:02}.pdf"), &["x"]);
    }
    let a = app(&mem);
    let mut h = host_of(a, 360, 740);
    h.record();
    let area = h.list_area();
    let s = check(&mut h.h, &Probe::new("the file list", area).with_keys()).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end >= 1, "{s:?}");
}

// ---- go to a page, the page list and the tools (F-SDK-1600)

#[test]
fn go_to_page_asks_for_a_number_refuses_one_outside_the_file_and_shows_the_page() {
    let mem = MemPdf::new();
    let mut a = open_notes(&mem);
    ch(&mut a, 'j');
    assert!(a.in_form());
    assert!(said(&mut a).contains("Go to page"));
    key(&mut a, UiKey::Backspace);
    text(&mut a, "3");
    key(&mut a, UiKey::Enter);
    assert!(!a.in_form());
    assert_eq!(a.page_number(), 3);
    assert!(a.status_text().contains("Page 3 of 3"));
    // a number outside the file is refused in words and the page stays
    assert!(a.goto_page(9).unwrap_err().contains("pages 1 to 3"));
    assert!(a.goto_page(0).is_err());
    assert_eq!(a.page_number(), 3);
    // the box itself refuses a number that is too big
    ch(&mut a, 'j');
    key(&mut a, UiKey::Backspace);
    text(&mut a, "9");
    key(&mut a, UiKey::Enter);
    assert!(a.in_form(), "the box stays open");
    assert_eq!(a.page_number(), 3);
    key(&mut a, UiKey::Esc);
    assert!(!a.in_form());
    // by the button
    a.settle();
    tap(&mut a, "Go to page");
    assert!(a.in_form());
}

#[test]
fn the_page_list_has_every_page_shows_the_matches_and_a_tap_or_enter_shows_the_page() {
    let mem = MemPdf::new();
    let mut a = open_notes(&mem);
    ch(&mut a, '/');
    text(&mut a, "fox");
    key(&mut a, UiKey::Enter);
    a.settle();
    ch(&mut a, 'l');
    a.settle();
    assert!(a.pages_listed());
    assert_eq!(a.page_rows(), vec!["Page 1 · 1 match".to_string(), "Page 2 · 1 match".to_string(), "Page 3".to_string()]);
    // Down and Enter choose the next page and close the list
    key(&mut a, UiKey::Down);
    key(&mut a, UiKey::Enter);
    assert!(!a.pages_listed());
    assert_eq!(a.page_number(), 2);
    // by the button and a tap on a row
    a.settle();
    tap(&mut a, "Page list");
    a.settle();
    assert!(a.pages_listed());
    let names = names_of(&a.record());
    assert!(names.iter().any(|n| n.starts_with("Page 3")), "{names:?}");
    let name = names.into_iter().find(|n| n.starts_with("Page 3")).unwrap();
    tap(&mut a, &name);
    assert!(!a.pages_listed());
    assert_eq!(a.page_number(), 3);
    // Esc closes the list before the file
    ch(&mut a, 'l');
    key(&mut a, UiKey::Esc);
    assert!(!a.pages_listed() && a.in_viewer());
}

#[test]
fn a_file_of_many_pages_lists_all_of_them_and_the_list_scrolls() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mem = MemPdf::new();
    let pages: Vec<String> = (0..300).map(|i| format!("page {i}")).collect();
    let refs: Vec<&str> = pages.iter().map(|s| s.as_str()).collect();
    mem.add("big.pdf", &refs);
    let mut a = app(&mem);
    a.open_path("/downloads/big.pdf").unwrap();
    a.settle();
    assert_eq!(a.pages(), 300);
    ch(&mut a, 'l');
    a.settle();
    assert_eq!(a.page_rows().len(), 300, "no page is left out of the list");
    let mut h = host_of(a, 360, 740);
    h.settle();
    let area = h.list_area();
    let s = check(&mut h.h, &Probe::new("the page list", area).with_keys()).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end >= 1, "{s:?}");
}

#[test]
fn the_tools_do_what_the_buttons_do_and_the_asking_ones_are_marked() {
    let specs = super::tool_specs();
    let ask: Vec<(&str, bool)> = specs.iter().map(|t| (t.name.as_str(), t.ask)).collect();
    assert_eq!(
        ask,
        [("pdf_view_status", false), ("pdf_view_downloads", false), ("pdf_view_goto", false), ("pdf_view_zoom", false), ("pdf_view_find", false), ("pdf_view_open", true), ("pdf_view_copy", true), ("pdf_view_select", false), ("pdf_view_form", false), ("pdf_view_fill", true), ("pdf_view_save_copy", true)]
    );
    let mem = MemPdf::new();
    let mut a = app(&mem);
    assert_eq!(a.run_tool("pdf_view_status", "{}").unwrap(), "No PDF is open in the reader.");
    assert!(a.run_tool("pdf_view_downloads", "{}").unwrap().contains("notes.pdf"));
    assert!(a.run_tool("pdf_view_goto", "{\"page\":2}").is_err(), "nothing is open yet");
    a.run_tool("pdf_view_open", "{\"path\":\"/downloads/notes.pdf\"}").unwrap();
    a.settle();
    assert!(a.run_tool("pdf_view_status", "{}").unwrap().contains("page 1 of 3, fit width, no search"));
    assert_eq!(a.run_tool("pdf_view_goto", "{\"page\":3}").unwrap(), "Page 3 is shown.");
    assert_eq!(a.page_number(), 3);
    assert_eq!(a.run_tool("pdf_view_goto", "{\"page\":7}").unwrap_err(), "This file has pages 1 to 3.");
    assert_eq!(a.run_tool("pdf_view_zoom", "{\"zoom\":\"200%\"}").unwrap(), "Zoom is 200%.");
    assert_eq!(a.zoom_percent(), Some(200));
    assert_eq!(a.run_tool("pdf_view_zoom", "{\"zoom\":\"in\"}").unwrap(), "Zoom is 300%.");
    assert!(a.run_tool("pdf_view_zoom", "{\"zoom\":\"33%\"}").is_err());
    assert_eq!(a.run_tool("pdf_view_zoom", "{\"zoom\":\"fit\"}").unwrap(), "Zoom is fit width.");
    a.run_tool("pdf_view_find", "{\"words\":\"fox\"}").unwrap();
    a.settle();
    assert!(a.run_tool("pdf_view_status", "{}").unwrap().contains("\"fox\": 2 matches on 2 pages"));
    assert!(a.run_tool("pdf_view_find", "{\"words\":\"  \"}").is_err());
    a.run_tool("pdf_view_copy", "{\"all\":true}").unwrap();
    a.settle();
    assert_eq!(mem.copied().len(), 1);
    assert!(a.run_tool("nothing", "{}").is_err());
    assert!(a.run_tool("pdf_view_status", "not json").is_err());
    // a refused file is the port's sentence
    mem.refuse("/blocked.pdf", "The file rules do not allow that folder.");
    assert_eq!(a.run_tool("pdf_view_open", "{\"path\":\"/blocked.pdf\"}").unwrap_err(), "The file rules do not allow that folder.");
}

#[test]
fn every_screen_switch_of_the_reader_has_a_tool() {
    // button -> tool; Previous and Next page are the same as goto; More only holds the other buttons
    let pairs = [("Go to page", "pdf_view_goto"), ("Page list", "pdf_view_status"), ("Zoom in", "pdf_view_zoom"), ("Fit width", "pdf_view_zoom"), ("Find", "pdf_view_find"), ("Copy page", "pdf_view_copy"), ("Open file…", "pdf_view_open")];
    let tools: Vec<String> = super::tool_specs().into_iter().map(|t| t.name).collect();
    for (_, t) in pairs {
        assert!(tools.iter().any(|x| x == t), "{t}");
    }
}

#[test]
fn the_app_contract_serves_the_same_tools_the_app_declares_so_the_shell_can_hand_them_to_the_core() {
    let mem = MemPdf::new();
    let mut a = app(&mem);
    let served: Vec<String> = UiApp::tool_specs(&a.h.app).into_iter().map(|t| t.name).collect();
    let own: Vec<String> = super::tool_specs().into_iter().map(|t| t.name).collect();
    assert!(!own.is_empty() && served == own, "{served:?} / {own:?}");
    assert!(UiApp::run_tool(&mut a.h.app, "no_such_tool", "{}").is_err(), "a name the app did not list is refused in words");
    assert_eq!(UiApp::run_tool(&mut a.h.app, "pdf_view_status", "{}").unwrap(), "No PDF is open in the reader.", "the contract calls the app's own run_tool");
}

// ---- selecting text, copying the selection and the lit matches (F-SDK-998)

/// The pane place of a point of the page (points from its top left corner).
fn at(a: &T, x: f32, y: f32) -> (f32, f32) {
    let (ox, oy, s) = a.page_origin().expect("the page is drawn");
    (ox + x * s, oy + y * s)
}

/// The middle of character `k` of the first line of the made-up page (6 points wide from 72, 14 high from 72).
fn first_line_char(a: &T, k: usize) -> (f32, f32) {
    at(a, 72.0 + 6.0 * k as f32 + 3.0, 72.0 + 7.0)
}

fn mouse_click(a: &mut T, p: (f32, f32), t: u64) {
    a.h.mouse(p.0, p.1, Phase::Down, t);
    a.h.mouse(p.0, p.1, Phase::Up, t + 40);
}

fn selectable() -> (MemPdf, T) {
    let mem = MemPdf::new();
    let mut a = open_notes(&mem);
    a.settle();
    assert!(mem.asked().iter().any(|s| s == "chars 0"), "{:?}", mem.asked());
    (mem, a)
}

#[test]
fn the_characters_of_the_shown_page_are_asked_for_once_and_again_for_the_next_page() {
    let (mem, mut a) = selectable();
    a.settle();
    assert_eq!(mem.asked().iter().filter(|s| *s == "chars 0").count(), 1, "asked once, not every beat");
    ch(&mut a, 'n');
    a.settle();
    assert!(mem.asked().iter().any(|s| s == "chars 1"));
}

#[test]
fn a_mouse_drag_over_the_page_selects_the_text_and_c_copies_the_selection_not_the_page() {
    let (mem, mut a) = selectable();
    let (x0, y0) = first_line_char(&a, 0);
    let (x1, y1) = first_line_char(&a, 6);
    a.h.mouse(x0, y0, Phase::Down, 0);
    a.h.mouse((x0 + x1) / 2.0, y0, Phase::Move, 20);
    a.h.mouse(x1, y1, Phase::Move, 40);
    a.h.mouse(x1, y1, Phase::Up, 60);
    assert_eq!(a.selected_text().as_deref(), Some("Chapter"));
    a.settle();
    ch(&mut a, 'c');
    assert_eq!(mem.copied(), vec!["Chapter".to_string()]);
    assert!(a.status_text().contains("selected text (7 characters)"), "{}", a.status_text());
    assert!(!mem.asked().iter().any(|s| s == "text 0"), "the page's whole text was not asked for");
}

#[test]
fn a_finger_drag_over_the_page_does_not_select_text_and_the_app_asks_for_fingers() {
    use iyakki_ui_sdk::app::UiApp;
    let (_mem, mut a) = selectable();
    assert!(a.h.app.wants_touch(), "without this the shell never gives the page a finger (F-SDK-3601)");
    let (x0, y0) = first_line_char(&a, 0);
    let (x1, y1) = first_line_char(&a, 6);
    a.h.finger(x0, y0, Phase::Down, 0);
    a.h.finger((x0 + x1) / 2.0, y0, Phase::Move, 200);
    a.h.finger(x1, y1, Phase::Move, 400);
    a.h.finger(x1, y1, Phase::Up, 600);
    assert_eq!(a.selected_text(), None, "a finger's drag scrolls the page; selecting is the mouse's drag");
}

#[test]
fn a_double_click_selects_a_word_a_triple_click_the_line_and_ctrl_c_copies_it() {
    let (mem, mut a) = selectable();
    let p = first_line_char(&a, 9); // "one"
    mouse_click(&mut a, p, 0);
    mouse_click(&mut a, p, 150);
    assert_eq!(a.selected_text().as_deref(), Some("one"));
    mouse_click(&mut a, p, 300);
    assert_eq!(a.selected_text().as_deref(), Some("Chapter one. The quick"));
    a.h.key(UiKey::Char('c'), iyakki_ui_sdk::event::Mods::CTRL);
    assert_eq!(mem.copied(), vec!["Chapter one. The quick".to_string()]);
    // a single click later starts over
    mouse_click(&mut a, p, 5000);
    assert!(a.selected_text().is_none());
}

#[test]
fn ctrl_a_selects_the_page_and_escape_clears_the_selection_before_it_closes_the_file() {
    let (_mem, mut a) = selectable();
    a.h.key(UiKey::Char('a'), iyakki_ui_sdk::event::Mods::CTRL);
    let all = a.selected_text().expect("everything is selected");
    assert!(all.starts_with("Chapter one.") && all.contains("brown fox."), "{all}");
    assert!(all.contains('\n'), "the second line is on a new line");
    assert_eq!(key(&mut a, UiKey::Esc), Flow::Stay);
    assert!(a.selected_text().is_none() && a.is_open(), "the first Esc only clears");
    assert_eq!(key(&mut a, UiKey::Esc), Flow::Stay);
    assert!(!a.is_open(), "the second closes the file");
}

#[test]
fn a_selection_and_the_matches_of_a_search_are_lit_in_their_own_colours() {
    use iyakki_ui_sdk::list::Op;
    let (_mem, mut a) = selectable();
    let lit = |l: &DisplayList| -> Vec<(f32, [u8; 4])> { l.ops.iter().filter_map(|o| if let Op::Rect(r, c) = o { (c[3] == 110).then_some((r.w, *c)) } else { None }).collect() };
    assert!(lit(&a.record()).is_empty(), "nothing is lit at first");
    ch(&mut a, '/');
    text(&mut a, "quick");
    key(&mut a, UiKey::Enter);
    a.settle();
    let found = lit(&a.record());
    assert_eq!(found.len(), 1, "one match on the shown page: {found:?}");
    let search_colour = found[0].1;
    a.h.key(UiKey::Char('a'), iyakki_ui_sdk::event::Mods::CTRL);
    let both = lit(&a.record());
    assert!(both.len() >= 3 && both.iter().any(|(_, c)| *c != search_colour), "the selection has its own colour: {both:?}");
}

#[test]
fn the_lit_boxes_follow_the_zoom() {
    use iyakki_ui_sdk::list::Op;
    let (_mem, mut a) = selectable();
    ch(&mut a, '/');
    text(&mut a, "quick");
    key(&mut a, UiKey::Enter);
    a.settle();
    let width = |a: &mut T| -> f32 { a.record().ops.iter().find_map(|o| if let Op::Rect(r, c) = o { (c[3] == 110).then_some(r.w) } else { None }).expect("a lit box") };
    let w1 = width(&mut a);
    ch(&mut a, '+');
    ch(&mut a, '+');
    a.settle();
    assert!(width(&mut a) > w1, "a bigger page has bigger boxes");
}

#[test]
fn a_finger_long_press_picks_a_word_and_a_tap_clears_it_on_a_touch_screen() {
    let mem = MemPdf::new();
    let mut a = T::of(PdfApp::new(Box::new(mem.clone())));
    a.h.touch = true;
    a.settle();
    key(&mut a, UiKey::Enter);
    a.settle();
    a.settle();
    let p = first_line_char(&a, 19); // "quick" of "The quick"
    a.h.event(&UiEvent::Gesture(iyakki_ui_sdk::event::Gesture::LongPress { x: p.0, y: p.1 }));
    assert_eq!(a.selected_text().as_deref(), Some("quick"));
    a.h.event(&UiEvent::Gesture(iyakki_ui_sdk::event::Gesture::Tap { x: p.0, y: p.1 }));
    assert!(a.selected_text().is_none());
}

#[test]
fn the_select_tool_does_what_the_mouse_does_and_the_copy_tool_takes_the_selection() {
    let (mem, mut a) = selectable();
    assert!(a.run_tool("pdf_view_select", "{\"what\":\"words\",\"words\":\"zebra\"}").unwrap_err().contains("is not on this page"));
    assert!(a.run_tool("pdf_view_select", "{\"what\":\"sideways\"}").is_err());
    let r = a.run_tool("pdf_view_select", "{\"what\":\"words\",\"words\":\"quick\"}").unwrap();
    assert!(r.contains("quick"), "{r}");
    assert_eq!(a.selected_text().as_deref(), Some("quick"));
    let r = a.run_tool("pdf_view_copy", "{\"selection\":true}").unwrap();
    assert!(r.contains("5 characters"), "{r}");
    assert_eq!(mem.copied(), vec!["quick".to_string()]);
    assert!(a.run_tool("pdf_view_select", "{\"what\":\"all\"}").unwrap().contains("whole page"));
    assert_eq!(a.run_tool("pdf_view_select", "{\"what\":\"none\"}").unwrap(), "Nothing is selected.");
    assert!(a.selected_text().is_none());
    let mut b = app(&MemPdf::new());
    assert_eq!(b.run_tool("pdf_view_select", "{\"what\":\"all\"}").unwrap_err(), "No file is open.");
}

#[test]
fn a_port_with_no_characters_leaves_the_page_unselectable_and_says_so() {
    use iyakki_ui_sdk::pdf::{PdfEvent, PdfPort};
    // a port that drops the characters: the page cannot be selected, and the app says why
    struct NoChars(MemPdf);
    impl PdfPort for NoChars {
        fn downloads(&mut self) -> Vec<(String, String)> {
            self.0.downloads()
        }
        fn open(&mut self, p: &str) -> Result<(), String> {
            self.0.open(p)
        }
        fn give_password(&mut self, p: &str) {
            self.0.give_password(p)
        }
        fn render(&mut self, g: u64, p: usize, s: f32) {
            self.0.render(g, p, s)
        }
        fn search(&mut self, g: u64, q: &str) {
            self.0.search(g, q)
        }
        fn page_text(&mut self, p: usize) {
            self.0.page_text(p)
        }
        fn all_text(&mut self) {
            self.0.all_text()
        }
        fn close(&mut self) {
            self.0.close()
        }
        fn poll(&mut self) -> Vec<PdfEvent> {
            self.0.poll().into_iter().filter(|e| !matches!(e, PdfEvent::Chars { .. })).collect()
        }
        fn copy_text(&mut self, t: &str) {
            self.0.copy_text(t)
        }
    }
    let mut a = T::of(PdfApp::new(Box::new(NoChars(MemPdf::new()))));
    a.settle();
    key(&mut a, UiKey::Enter);
    a.settle();
    assert_eq!(a.run_tool("pdf_view_select", "{\"what\":\"all\"}").unwrap_err(), "The text of this page has not come yet.");
}

// ---- form fields and Save copy (F-SDK-3600)

use iyakki_ui_sdk::pdf::{PdfField, PdfFieldKind};

fn form_fields() -> Vec<PdfField> {
    vec![
        PdfField { name: "name".into(), kind: PdfFieldKind::Text, value: String::new() },
        PdfField { name: "agree".into(), kind: PdfFieldKind::Check, value: "false".into() },
        PdfField { name: "size".into(), kind: PdfFieldKind::Choice(vec!["S".into(), "M".into(), "L".into()]), value: "M".into() },
    ]
}

fn form_app() -> (MemPdf, T) {
    let mem = MemPdf::new();
    mem.add_form("form.pdf", &["Name: ____"], form_fields());
    let mut a = T::of(PdfApp::new(Box::new(mem.clone())));
    a.settle();
    a.open_path("/downloads/form.pdf").unwrap();
    a.settle();
    a.settle();
    (mem, a)
}

#[test]
fn the_fields_of_a_form_are_asked_for_once_and_the_form_button_names_how_many() {
    let (mem, mut a) = form_app();
    assert_eq!(mem.asked().iter().filter(|s| *s == "fields").count(), 1);
    assert!(names_of(&a.record()).iter().any(|n| n == "Form (3)"), "{:?}", names_of(&a.record()));
    let mut plain = open_notes(&MemPdf::new());
    assert!(!names_of(&plain.record()).iter().any(|n| n.starts_with("Form")), "a file with no fields has no Form button");
}

#[test]
fn the_form_screen_saves_a_copy_with_only_the_changed_fields_and_says_where() {
    let (mem, mut a) = form_app();
    tap(&mut a, "Form (3)");
    text(&mut a, "Ada");
    tap(&mut a, "Save copy");
    a.settle();
    assert_eq!(mem.saved(), vec![vec![("name".to_string(), "Ada".to_string())]], "the unchanged check box and choice are not sent");
    assert!(said(&mut a).contains("form (filled).pdf"), "{}", said(&mut a));
}

#[test]
fn the_tools_fill_a_field_and_save_a_copy_and_both_ask_while_listing_is_free() {
    let (mem, mut a) = form_app();
    let specs = super::tool_specs();
    let asks = |n: &str| specs.iter().find(|s| s.name == n).unwrap_or_else(|| panic!("no tool {n}")).ask;
    assert!(!asks("pdf_view_form") && asks("pdf_view_fill") && asks("pdf_view_save_copy"));
    let l = a.run_tool("pdf_view_form", "{}").unwrap();
    assert!(l.contains("name") && l.contains("agree") && l.contains("S, M, L"), "{l}");
    assert!(a.run_tool("pdf_view_fill", "{\"field\":\"nope\",\"value\":\"x\"}").unwrap_err().contains("no field"));
    assert!(a.run_tool("pdf_view_fill", "{\"field\":\"size\",\"value\":\"XL\"}").unwrap_err().contains("not one of"));
    assert!(a.run_tool("pdf_view_save_copy", "{}").unwrap_err().contains("Nothing to save"));
    a.run_tool("pdf_view_fill", "{\"field\":\"agree\",\"value\":\"yes\"}").unwrap();
    a.run_tool("pdf_view_fill", "{\"field\":\"size\",\"value\":\"L\"}").unwrap();
    let r = a.run_tool("pdf_view_save_copy", "{}").unwrap();
    assert!(r.contains("2 fields"), "{r}");
    a.settle();
    assert_eq!(mem.saved(), vec![vec![("agree".to_string(), "true".to_string()), ("size".to_string(), "L".to_string())]]);
}

#[test]
fn a_save_the_file_rules_refuse_is_said_in_words_and_the_changes_stay() {
    let (mem, mut a) = form_app();
    mem.refuse_save("this folder is read only");
    a.run_tool("pdf_view_fill", "{\"field\":\"name\",\"value\":\"Ada\"}").unwrap();
    let e = a.run_tool("pdf_view_save_copy", "{}").unwrap_err();
    assert!(e.contains("read only"), "{e}");
    mem.refuse_save("");
    assert!(a.run_tool("pdf_view_save_copy", "{}").is_ok(), "the change was kept");
}

// ---- pinch zoom and swipe (F-SDK-3601)

#[test]
fn two_fingers_step_the_zoom_when_they_lift_and_a_pinch_that_barely_moves_does_nothing() {
    use iyakki_ui_sdk::event::Gesture;
    let mem = MemPdf::new();
    let mut a = open_notes(&mem);
    a.h.touch = true;
    a.settle();
    let before = a.zoom_percent();
    a.h.event(&UiEvent::Gesture(Gesture::Pinch { scale: 1.02, x: 100.0, y: 100.0 }));
    a.h.event(&UiEvent::Gesture(Gesture::PinchEnd { scale: 1.02 }));
    assert_eq!(a.zoom_percent(), before);
    a.h.event(&UiEvent::Gesture(Gesture::Pinch { scale: 1.6, x: 100.0, y: 100.0 }));
    a.h.event(&UiEvent::Gesture(Gesture::PinchEnd { scale: 1.6 }));
    assert!(!a.fits_width(), "a pinch leaves fit width for a fixed step");
    let up = a.zoom_percent().unwrap();
    a.h.event(&UiEvent::Gesture(Gesture::PinchEnd { scale: 0.5 }));
    assert!(a.zoom_percent().unwrap() < up, "pinching in steps the zoom down");
}

#[test]
fn a_horizontal_swipe_turns_the_page_and_stays_inside_the_file() {
    use iyakki_ui_sdk::event::{Dir, Gesture};
    let mem = MemPdf::new();
    let mut a = open_notes(&mem);
    a.h.touch = true;
    a.settle();
    a.h.event(&UiEvent::Gesture(Gesture::Swipe(Dir::Right)));
    assert_eq!(a.page_number(), 1, "a swipe back from the first page stays");
    a.h.event(&UiEvent::Gesture(Gesture::Swipe(Dir::Left)));
    assert_eq!(a.page_number(), 2, "a swipe to the left shows the next page");
    a.h.event(&UiEvent::Gesture(Gesture::Swipe(Dir::Right)));
    assert_eq!(a.page_number(), 1);
    a.h.event(&UiEvent::Gesture(Gesture::Swipe(Dir::Up)));
    assert_eq!(a.page_number(), 1, "a vertical swipe only scrolls");
}

/// F-SDK-7495 (F-SDK-284): the keyboard walk reaches every button and tab of PDF. The key decision: the screen uses no Tab key of its own and
/// the walk is not offered while a text field is in focus, so its own letter and Enter keys still work. Added with the `wants_walk` line in `lib.rs`;
/// remove both together.
#[test]
fn the_keyboard_walk_reaches_every_button_and_tab() {
    let mem = MemPdf::new();
    let mut a = app(&mem);
    let frame = a.record();
    let mut names: Vec<String> = Vec::new();
    for op in &frame.ops {
        if let iyakki_ui_sdk::list::Op::Hit(_, hit) = op {
            if matches!(hit.role, iyakki_ui_sdk::canvas::Role::Button | iyakki_ui_sdk::canvas::Role::Tab) && hit.state & iyakki_ui_sdk::canvas::Hit::DISABLED == 0 && !names.contains(&hit.name) {
                names.push(hit.name.clone());
            }
        }
    }
    assert!(!names.is_empty(), "the screen has buttons");
    let mut seen: Vec<String> = Vec::new();
    for _ in 0..names.len() * 2 + 2 {
        a.h.event(&UiEvent::Key(UiKey::Tab));
        if let Some(n) = a.h.walk_name() {
            seen.push(n);
        }
    }
    for n in &names {
        assert!(seen.contains(n), "the walk never reached `{n}`; it visited {seen:?}");
    }
}
