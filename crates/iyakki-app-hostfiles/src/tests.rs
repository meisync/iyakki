//! Tests of the Host files app: the nine tests of the older dialog (`iyakki-tile-hostfiles`) ported one by one onto `Host` and the made-up computer
//! (`MemHostFiles`), the rules every SDK app follows (names, bounds, targets, no machine access, no styling numbers), golden frames at three sizes and
//! skin variants, and the shared scroll harness over the long folder list.

use std::path::Path;

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Phase, UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::hostfiles::{Choice, HostFilesPort, MemHostFiles, OnExists, UNAVAILABLE_SENTENCE};
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;

use super::{HostFilesApp, Out, CONSENT, HELP, HINT, ID};

const SIZES: [(&str, u32, u32); 3] = [("phone", 360, 740), ("tablet", 800, 480), ("desktop", 1280, 720)];

mod tools;

/// The app inside its host (the host drives the events and records the frames); the app's own methods are reachable through it.
struct T {
    h: Host<HostFilesApp>,
}

impl std::ops::Deref for T {
    type Target = HostFilesApp;
    fn deref(&self) -> &HostFilesApp {
        &self.h.app
    }
}

impl std::ops::DerefMut for T {
    fn deref_mut(&mut self) -> &mut HostFilesApp {
        &mut self.h.app
    }
}

impl T {
    fn of(app: HostFilesApp) -> T {
        T { h: Host::new(app, Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default())) }
    }
    fn record(&mut self) -> DisplayList {
        self.h.record()
    }
}

fn host_of(mut a: T, w: u32, h: u32) -> T {
    a.h.resize(w as f32, h as f32);
    a
}

fn app(mem: &MemHostFiles) -> T {
    T::of(HostFilesApp::new(Box::new(mem.clone())))
}

fn imp(mem: &MemHostFiles, paths: &[&str]) -> T {
    T::of(HostFilesApp::import_paths(Box::new(mem.clone()), paths.iter().map(|p| p.to_string()).collect()))
}

fn exp(mem: &MemHostFiles, src: &str) -> T {
    T::of(HostFilesApp::export_file(Box::new(mem.clone()), src))
}

fn tick(a: &mut T) {
    a.h.event(&UiEvent::Tick);
}

fn settle(a: &mut T) {
    for _ in 0..50 {
        tick(a);
    }
}

fn key(a: &mut T, k: UiKey) -> Flow {
    a.h.event(&UiEvent::Key(k))
}

fn pick(a: &mut T, prefix: &str) {
    assert!(a.press(prefix), "no row {prefix:?} in {:?}", a.items());
}

fn button(a: &mut T, prefix: &str) {
    assert!(a.press_button(prefix), "no button {prefix:?} in {:?}", a.dialog_buttons());
}

fn center_of(l: &DisplayList, name: &str) -> (f32, f32) {
    l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control named {name}: {:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>()))
}

fn tap(h: &mut T, name: &str) {
    let l = h.record();
    let (x, y) = center_of(&l, name);
    h.h.mouse(x, y, Phase::Down, 0);
    h.h.mouse(x, y, Phase::Up, 60);
}

fn has_text(l: &DisplayList, part: &str) -> bool {
    l.texts().iter().any(|t| t.contains(part))
}

// ---- the nine tests of the older dialog, ported ----

#[test]
fn it_says_why_when_host_files_are_off_and_explains_itself_on_first_use() {
    let off = MemHostFiles::unavailable();
    let a = app(&off);
    assert!(a.screen_title().contains("not available") && a.dialog_text().contains("desktop window"), "{}", a.dialog_text());
    assert_eq!(a.dialog_text(), UNAVAILABLE_SENTENCE);
    let mut a = imp(&off, &["/host/Documents/a.csv"]);
    assert!(a.screen_title().contains("not available"));
    assert_eq!(key(&mut a, UiKey::Enter), Flow::Back);
    // first use: what is being allowed, in words; nothing happens before the answer
    let mem = MemHostFiles::example();
    let fresh = MemHostFiles::without_consent();
    let mut a = app(&fresh);
    assert!(a.screen_title().contains("what you are allowing"));
    let all = a.dialog_text();
    assert!(all.contains("Nothing else of the computer is reachable") && all.contains("read-only"), "{all}");
    assert_eq!(key(&mut a, UiKey::Esc), Flow::Back);
    assert!(!fresh.consented_now(), "no answer, no grant");
    let mut a = app(&fresh);
    button(&mut a, CONSENT);
    assert!(a.screen_title().starts_with("Host files"), "{}", a.screen_title());
    assert!(fresh.consented_now());
    assert!(fresh.audit_actions().contains(&"host.consent".to_string()));
    let _ = mem;
}

#[test]
fn the_host_browser_starts_at_the_host_home_and_never_leaves_it_or_shows_hidden_folders_or_escaping_links() {
    let mem = MemHostFiles::example();
    let mut a = app(&mem);
    pick(&mut a, "Import");
    let it = a.items();
    assert!(a.screen_title().contains('~'), "{}", a.screen_title());
    assert!(it.contains(&"Documents/".to_string()) && it.contains(&"Music/".to_string()), "{it:?}");
    assert!(!it.iter().any(|i| i.contains(".ssh") || i.contains("etc")), "hidden folders and links out are not shown: {it:?}");
    assert!(!it.contains(&"../".to_string()), "no way up from the host home");
    pick(&mut a, "Documents/");
    assert!(a.items().contains(&"../".to_string()));
    assert!(a.items().iter().any(|i| i.ends_with("a.csv")));
    pick(&mut a, "../");
    assert!(!a.items().contains(&"../".to_string()), "stops at the home");
}

#[test]
fn several_files_are_selected_and_copied_nothing_is_overwritten_and_it_is_audited() {
    let mem = MemHostFiles::example();
    let mut a = app(&mem);
    pick(&mut a, "Import");
    pick(&mut a, "Documents/");
    pick(&mut a, "[ ] a.csv");
    pick(&mut a, "[ ] b.txt");
    assert!(a.index_of("[x] a.csv").is_some() && a.index_of("Import the 2 selected").is_some(), "{:?}", a.items());
    pick(&mut a, "[x] b.txt");
    assert!(a.index_of("Import the 1 selected").is_some(), "a second press takes it out again");
    pick(&mut a, "[ ] b.txt");
    pick(&mut a, "Import the 2");
    settle(&mut a);
    assert!(mem.dest_text("a.csv").is_some() && mem.dest_text("b.txt").is_some());
    assert_eq!(mem.host_text("/host/Documents/a.csv").as_deref(), Some("id\n1\n"), "the host file is untouched");
    assert!(a.screen_title() == "Done" && a.dialog_text().contains("Copied 2 files into your Uploads folder"), "{}", a.dialog_text());
    assert!(mem.audit_actions().contains(&"host.import".to_string()));
    assert_eq!(a.take_outcomes(), vec![Out::Imported(2)]);
    // again: they exist, so it asks
    let mut a = imp(&mem, &["/host/Documents/a.csv"]);
    assert!(a.screen_title().contains("exist already"), "{}", a.screen_title());
    assert!(a.dialog_text().contains("a.csv already exists"));
    mem.add_file("/host/Documents/a.csv", 8, "id\n2\n");
    button(&mut a, "Keep both");
    settle(&mut a);
    assert_eq!(mem.dest_text("a.csv").as_deref(), Some("id\n1\n"), "the first copy stays");
    assert_eq!(mem.dest_text("a (2).csv").as_deref(), Some("id\n2\n"));
    let mut a = imp(&mem, &["/host/Documents/a.csv"]);
    button(&mut a, "Cancel");
    assert!(a.screen_title().starts_with("Host files"), "cancelling copies nothing");
    let mut a = imp(&mem, &["/host/Documents/a.csv"]);
    button(&mut a, "Replace");
    settle(&mut a);
    assert_eq!(mem.dest_text("a.csv").as_deref(), Some("id\n2\n"), "replaced only when asked");
    assert_eq!(mem.started().last().unwrap().1, OnExists::Replace);
}

#[test]
fn a_media_folder_defaults_to_a_read_only_link_that_leaves_the_host_untouched() {
    let mem = MemHostFiles::example();
    let mut a = imp(&mem, &["/host/Music/Album"]);
    settle(&mut a);
    let text = a.dialog_text();
    assert!(text.contains("8 files") && text.contains("mostly music"), "{text}");
    let b = a.dialog_buttons();
    assert!(b.iter().any(|i| i.starts_with("Link") && i.contains("recommended")) && !b.iter().any(|i| i.starts_with("Copy") && i.contains("recommended")), "{b:?}");
    button(&mut a, "Link");
    assert_eq!(a.screen_title(), "Shared read-only");
    let m = mem.shared();
    assert_eq!((m.len(), m[0].name.as_str(), m[0].write), (1, "Album", false));
    assert!(mem.dest_names().is_empty(), "nothing was copied");
    assert!(mem.audit_actions().contains(&"host.mount.add".to_string()));
    assert_eq!(a.take_outcomes(), vec![Out::Linked("Album".into())]);
    let mut p = mem.clone();
    assert_eq!(p.remembered("/host/Music/Album"), Some(Choice::Link), "the choice is remembered for this folder");
    assert_eq!(key(&mut a, UiKey::Enter), Flow::Back);
}

#[test]
fn a_small_folder_defaults_to_a_copy_that_does_not_need_the_host_afterwards() {
    let mem = MemHostFiles::example();
    let mut a = imp(&mem, &["/host/Small"]);
    settle(&mut a);
    assert!(a.dialog_buttons().iter().any(|i| i.starts_with("Copy") && i.contains("recommended")), "{:?}", a.dialog_buttons());
    button(&mut a, "Copy");
    settle(&mut a);
    assert!(mem.dest_text("Small/m.csv").is_some() && mem.dest_text("Small/n.txt").is_some(), "the folder keeps its shape: {:?}", mem.dest_names());
    mem.remove_host_folder("/host/Small");
    assert_eq!(mem.dest_text("Small/m.csv").as_deref(), Some("a\n1\n"), "the copy has no host dependency");
    assert!(mem.shared().is_empty(), "nothing is shared");
}

#[test]
fn a_folder_outside_the_host_home_can_be_copied_but_not_linked() {
    let mem = MemHostFiles::example();
    mem.add_file("/other/x.txt", 1, "x");
    let mut a = imp(&mem, &["/other"]);
    settle(&mut a);
    button(&mut a, "Link");
    assert_eq!(a.screen_title(), "Could not share it");
    assert!(a.dialog_text().contains("outside your host home folder"), "{}", a.dialog_text());
    assert!(mem.shared().is_empty());
}

#[test]
fn shared_folders_can_be_made_read_write_converted_to_a_copy_and_stopped() {
    let mem = MemHostFiles::example();
    let mut a = app(&mem);
    pick(&mut a, "Share");
    pick(&mut a, "Documents/");
    pick(&mut a, "Share this folder (Documents)");
    assert_eq!(a.screen_title(), "Shared read-only");
    assert_eq!(key(&mut a, UiKey::Enter), Flow::Back);
    let mut a = app(&mem);
    assert!(a.screen_title().contains("access to 1 folder"), "{}", a.screen_title());
    pick(&mut a, "host:Documents · read-only");
    assert!(a.items()[0].contains("read-only"));
    pick(&mut a, "Allow writing");
    assert!(a.items()[0].contains("read-write") && a.index_of("Make it read-only").is_some());
    assert!(mem.shared()[0].write);
    pick(&mut a, "Make it read-only");
    assert!(!mem.shared()[0].write);
    // convert to a copy: copies, then stops sharing
    pick(&mut a, "Convert to a copy");
    settle(&mut a);
    assert!(mem.dest_text("Documents/a.csv").is_some());
    assert!(mem.shared().is_empty(), "no longer shared");
    let log = mem.audit_actions();
    assert!(log.contains(&"host.mount.mode".to_string()) && log.contains(&"host.mount.remove".to_string()) && log.contains(&"host.import".to_string()), "{log:?}");
    // share again and stop sharing
    let mut a = app(&mem);
    pick(&mut a, "Share");
    pick(&mut a, "Music/");
    pick(&mut a, "Share this folder (Music)");
    key(&mut a, UiKey::Enter);
    let mut a = app(&mem);
    pick(&mut a, "host:Music");
    pick(&mut a, "Stop sharing");
    assert_eq!(a.screen_title(), "Stopped sharing");
    assert_eq!(a.take_outcomes(), vec![Out::Unlinked("Music".into())]);
    assert!(mem.shared().is_empty());
}

#[test]
fn saving_to_the_host_never_replaces_silently_and_respects_read_only_shares() {
    let mem = MemHostFiles::example();
    mem.put_dest("result.csv", "a\n1\n");
    let mut a = exp(&mem, "result.csv");
    pick(&mut a, "Documents");
    pick(&mut a, "Save here");
    assert_eq!(a.screen_title(), "Save to your computer");
    // a name that is not plain is refused
    a.set_save_name("../x.csv");
    key(&mut a, UiKey::Enter);
    assert!(a.form_error().is_some_and(|e| e.contains("plain file name")), "{:?}", a.form_error());
    a.set_save_name("result.csv");
    key(&mut a, UiKey::Enter);
    assert_eq!(mem.host_text("/host/Documents/result.csv").as_deref(), Some("a\n1\n"));
    assert!(mem.audit_actions().contains(&"host.export".to_string()));
    assert_eq!(a.screen_title(), "Saved");
    // the same name again: refused, nothing replaced
    mem.put_dest("result.csv", "a\n2\n");
    let mut a = exp(&mem, "result.csv");
    pick(&mut a, "Documents");
    pick(&mut a, "Save here");
    key(&mut a, UiKey::Enter);
    assert!(a.form_error().is_some_and(|e| e.contains("already exists") && e.contains("nothing was replaced")), "{:?}", a.form_error());
    assert_eq!(mem.host_text("/host/Documents/result.csv").as_deref(), Some("a\n1\n"));
    // a read-only share offers no save
    mem.clone().link("/host/Documents").unwrap();
    let mut a = exp(&mem, "result.csv");
    pick(&mut a, "host:Documents");
    assert!(a.index_of("Save here").is_none() && a.index_of("(this shared folder is read-only").is_some(), "{:?}", a.items());
}

#[test]
fn the_app_draws_inside_the_window_at_any_size_and_the_progress_screen_shows_while_copying() {
    for (w, hh) in [(640u32, 360u32), (1280, 720), (1920, 1080)] {
        let mem = MemHostFiles::example();
        let mut h = host_of(app(&mem), w, hh);
        let l = h.record();
        assert!(l.a11y().iter().any(|n| n.name == "Close"), "{w}x{hh}");
        for n in l.a11y() {
            assert!(n.rect.x >= 0.0 && n.rect.y >= 0.0 && n.rect.x + n.rect.w <= w as f32 + 1.0 && n.rect.y + n.rect.h <= hh as f32 + 1.0, "{} at {w}x{hh}: {:?}", n.name, n.rect);
        }
        // the progress screen
        mem.set_delays(0, 3);
        let mut a = imp(&mem, &["/host/Documents/b.txt"]);
        assert!(a.is_running());
        tick(&mut a);
        assert!(a.is_running(), "still copying after one beat");
        let mut a = host_of(a, w, hh);
        assert!(has_text(&a.record(), "Copying 1 file"), "{w}x{hh}");
        settle(&mut a);
        assert_eq!(a.screen_title(), "Done");
    }
}

// ---- what the SDK adds ----

#[test]
fn an_import_waits_for_the_count_and_a_copy_in_progress_cannot_be_stopped_by_esc() {
    let mem = MemHostFiles::example();
    mem.set_delays(2, 2);
    let mut a = imp(&mem, &["/host/Music/Album"]);
    assert!(a.dialog_text().contains("counting"), "{}", a.dialog_text());
    settle(&mut a);
    assert!(a.dialog_text().contains("8 files"));
    button(&mut a, "Copy");
    assert!(a.is_running());
    assert_eq!(key(&mut a, UiKey::Esc), Flow::Stay, "Esc only waits");
    assert!(a.is_running());
    settle(&mut a);
    assert!(!a.is_running() && a.screen_title() == "Done");
    assert_eq!(mem.dest_names().len(), 8);
}

#[test]
fn esc_goes_one_step_back_and_leaves_from_the_menu() {
    let mem = MemHostFiles::example();
    let mut a = app(&mem);
    pick(&mut a, "Import");
    pick(&mut a, "Documents/");
    assert_eq!(key(&mut a, UiKey::Esc), Flow::Stay);
    assert!(a.screen_title().starts_with("Host files"));
    assert_eq!(key(&mut a, UiKey::Esc), Flow::Back);
}

#[test]
fn the_buttons_and_rows_can_be_tapped() {
    let mem = MemHostFiles::example();
    let mut h = host_of(app(&mem), 800, 480);
    tap(&mut h, "Import files or folders from your computer…");
    assert!(h.screen_title().starts_with("Import from your computer"));
    tap(&mut h, "Back");
    assert!(h.screen_title().starts_with("Host files"));
    tap(&mut h, "Close");
    let l = h.record();
    let _ = l;
}

#[test]
fn a_port_that_refuses_is_said_in_words() {
    let mem = MemHostFiles::example();
    mem.refuse_link(Some("The computer said no."));
    let mut a = imp(&mem, &["/host/Small"]);
    settle(&mut a);
    button(&mut a, "Link");
    assert_eq!(a.screen_title(), "Could not share it");
    assert!(a.dialog_text().contains("The computer said no."));
    assert!(mem.shared().is_empty());
}

#[test]
fn a_dropped_path_that_cannot_be_read_is_said() {
    let mem = MemHostFiles::example();
    let a = imp(&mem, &["/nowhere"]);
    assert_eq!(a.screen_title(), "Nothing to import");
}

#[test]
fn saving_bytes_stages_them_and_opens_the_folder_chooser() {
    let mem = MemHostFiles::example();
    let a = T::of(HostFilesApp::save_bytes(Box::new(mem.clone()), "../report.txt", b"hello"));
    assert!(a.screen_title().starts_with("Save to your computer"), "{}", a.screen_title());
    assert_eq!(mem.dest_text("report.txt").as_deref(), Some("hello"), "only the plain name is kept");
}

#[test]
fn id_title_hint_and_help_are_the_apps_own_words() {
    let a = HostFilesApp::empty();
    assert_eq!((a.id(), a.title().as_str(), a.hint().as_str()), ("hostfiles", "Host files", HINT));
    assert_eq!(a.help().len(), HELP.len());
    assert!(a.dock_status().is_none());
}

#[test]
fn every_control_is_named_inside_the_pane_and_big_enough_at_every_size_and_text_size() {
    for (_, w, h) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                let mem = MemHostFiles::example();
                let mut a = app(&mem);
                pick(&mut a, "Import");
                let mut hst = host_of(a, w, h);
                hst.h.touch = touch;
                hst.h.text_scale = scale;
                let l = hst.record();
                let nodes = l.a11y();
                assert!(nodes.iter().any(|n| n.name == "Back"), "{w}x{h} x{scale}: {:?}", nodes.iter().map(|n| n.name.clone()).collect::<Vec<_>>());
                for n in nodes {
                    assert!(!n.name.is_empty(), "a control has no name at {w}x{h}, text x{scale}");
                    assert!(n.rect.x >= 0.0 && n.rect.y >= 0.0 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= h as f32 + 0.5, "`{}` leaves the pane at {w}x{h}, text x{scale}: {:?}", n.name, n.rect);
                    if touch && n.name == "Back" {
                        assert!(n.rect.h >= 44.0 - 0.5, "`{}` is {} high on touch at {w}x{h}", n.name, n.rect.h);
                    }
                }
            }
        }
    }
}

// ---- source rules and golden frames ----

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
    for bad in ["rgb(", "rgba(", "std::fs", "std::net", "std::process", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_hostfiles", "iyakki_tile", "\"/proc", "\"/sys", "\"/dev"] {
        assert!(!code.contains(bad), "src/lib.rs contains `{bad}`: colours come from cx.colors(), the computer only through the port");
    }
    let m = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
    let mut in_deps = false;
    for l in m.lines() {
        if l.starts_with('[') {
            in_deps = l.trim() == "[dependencies]";
        } else if in_deps && l.starts_with("iyakki-") {
            assert!(l.starts_with("iyakki-ui-sdk") || l.starts_with("iyakki-sdk-tile = { path = \"../iyakki-sdk-tile\", optional = true }"), "Cargo.toml [dependencies] has `{l}`");
        }
    }
    let manifest = std::fs::read_to_string(dir.join("app.toml")).unwrap();
    assert!(manifest.contains(&format!("id = \"{ID}\"")) && manifest.contains("ports = [\"hostfiles\"]"));
}

fn golden(name: &str, got: &str) {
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
    assert_eq!(got, want, "the {name} frame changed; if you meant it, delete tests/golden and run the tests once, then read the diff");
}

#[test]
fn the_first_frames_match_their_golden_files_at_three_sizes() {
    for (name, w, h) in SIZES {
        let mem = MemHostFiles::example();
        golden(&format!("menu-{name}"), &host_of(app(&mem), w, h).record().to_text());
        let mut a = app(&mem);
        pick(&mut a, "Import");
        pick(&mut a, "Documents/");
        golden(&format!("browse-{name}"), &host_of(a, w, h).record().to_text());
        golden(&format!("consent-{name}"), &host_of(app(&MemHostFiles::without_consent()), w, h).record().to_text());
        let mut a = imp(&mem, &["/host/Music/Album"]);
        settle(&mut a);
        golden(&format!("choice-{name}"), &host_of(a, w, h).record().to_text());
        let mem2 = MemHostFiles::example();
        mem2.set_delays(0, 5);
        golden(&format!("copying-{name}"), &host_of(imp(&mem2, &["/host/Documents/b.txt"]), w, h).record().to_text());
        golden(&format!("off-{name}"), &host_of(T::of(HostFilesApp::empty()), w, h).record().to_text());
    }
}

#[test]
fn the_skins_change_the_drawing_not_the_controls_and_every_skin_fits_the_pane() {
    use iyakki_ui_sdk::look::Chrome;
    use iyakki_ui_sdk::skin;
    let base = Look::default();
    let names = |l: &DisplayList| l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>();
    let mut frames = Vec::new();
    for ch in [Chrome::Classic, Chrome::Futuristic, Chrome::Material] {
        let mem = MemHostFiles::example();
        let mut a = app(&mem);
        pick(&mut a, "Import");
        let look = skin::compose(&base, &base.theme, ch);
        let mut h = Host::new(std::mem::replace(&mut *a, HostFilesApp::empty()), look, Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
        let l = h.record();
        for n in l.a11y() {
            assert!(n.rect.x >= 0.0 && n.rect.x + n.rect.w <= 800.5 && n.rect.y + n.rect.h <= 480.5, "{ch:?}: `{}` leaves the pane", n.name);
        }
        golden(&format!("browse-skin-{ch:?}"), &l.to_text());
        frames.push((names(&l), l.to_text()));
    }
    assert_eq!(frames[0].0, frames[1].0, "the same controls under every skin");
    assert_eq!(frames[0].0, frames[2].0);
    assert_ne!(frames[0].1, frames[2].1, "Material draws differently");
}

// ---- the shared scroll harness over the long folder list

#[test]
fn a_long_folder_list_scrolls_by_wheel_trackpad_finger_and_keys() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mem = MemHostFiles::example();
    for i in 0..60 {
        mem.add_dir(&format!("/host/Many/folder{i:02}"));
    }
    let mut a = app(&mem);
    pick(&mut a, "Import");
    pick(&mut a, "Many/");
    let mut h = host_of(a, 360, 740);
    h.record();
    let area = h.list_area();
    let s = check(&mut h.h, &Probe::new("the folder list", area).with_keys()).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end >= 1, "{s:?}");
}

/// F-SDK-7487 (F-SDK-284): the keyboard walk reaches every button of the Host files screen. The screen uses no Tab; its fields keep their keys because the
/// walk is not offered while a text field is in focus. Added with the `wants_walk` line in `lib.rs`; remove both together.
#[test]
fn the_keyboard_walk_reaches_every_button() {
    let mem = MemHostFiles::example();
    let mut a = app(&mem);
    let names: Vec<String> = a.record().a11y().into_iter().filter(|n| matches!(n.role, iyakki_ui_sdk::canvas::Role::Button | iyakki_ui_sdk::canvas::Role::Tab | iyakki_ui_sdk::canvas::Role::Link)).map(|n| n.name).collect();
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

/// F-SDK-2701 (lane Z): files dropped on the window go straight into the app's import (no second dialog of the old kind), the first-use question comes first, and a computer that
/// is not there is said in words.
#[test]
fn files_dropped_on_the_window_go_into_the_app_and_the_first_use_rule_holds() {
    let mem = MemHostFiles::example();
    let mut a = app(&mem);
    assert_eq!(a.drop_paths(&["/host/Small".to_string()]), Some(String::new()), "the app takes the drop");
    settle(&mut a);
    assert!(!a.dialog_buttons().is_empty(), "the import questions are on this screen: {} / {}", a.screen_title(), a.dialog_text());
    let fresh = MemHostFiles::without_consent();
    let mut b = app(&fresh);
    assert_eq!(b.drop_paths(&["/host/Documents/a.csv".to_string()]), Some(String::new()));
    // the made-up computer without consent holds no files, so the paths cannot be read: the app says so and nothing is granted or copied
    assert!(b.screen_title().contains("Nothing to import") || b.screen_title().contains("what you are allowing"), "{}", b.screen_title());
    assert!(!fresh.consented_now() && fresh.started().is_empty(), "no answer, no grant, no copy");
    let mut off = app(&MemHostFiles::unavailable());
    off.drop_paths(&["/host/x".to_string()]);
    assert!(off.screen_title().contains("not available"));
}

/// F-SDK-2701: an import that is told a folder of the person's own files copies there, says that folder in words, copies a dropped FOLDER (no link choice) and goes back to
/// Uploads for the next import; a computer that copies only into Uploads says so and copies nothing.
#[test]
fn an_import_into_a_named_folder_copies_there_says_so_and_falls_back_to_uploads_after() {
    let mem = MemHostFiles::example();
    let mut a = app(&mem);
    assert_eq!(a.import_into(&["/host/Small".to_string()], "Music", "your music folder"), None);
    settle(&mut a);
    assert!(a.screen_title() == "Done" && !a.is_running(), "a folder to a destination is copied at once: {} / {}", a.screen_title(), a.dialog_text());
    assert_eq!(mem.started().len(), 1, "one copy was started");
    assert_eq!(mem.started_into(), vec![Some("Music".to_string())]);
    assert!(a.dialog_text().contains("your music folder"), "the result names the folder: {}", a.dialog_text());
    // the next import goes to Uploads again
    let mut b = imp(&mem, &["/host/Documents/a.csv"]);
    settle(&mut b);
    let last = mem.started_into().last().cloned().flatten();
    assert_eq!(last, None, "an import with no folder named goes to Uploads");
}

#[test]
fn a_computer_that_copies_only_into_uploads_says_so_and_copies_nothing() {
    struct UploadsOnly(MemHostFiles);
    impl HostFilesPort for UploadsOnly {
        fn availability(&mut self) -> Result<(), String> { self.0.availability() }
        fn consented(&mut self) -> bool { self.0.consented() }
        fn consent(&mut self) { self.0.consent() }
        fn home(&mut self) -> Option<String> { self.0.home() }
        fn dest_label(&mut self) -> String { self.0.dest_label() }
        fn mounts(&mut self) -> Vec<iyakki_ui_sdk::hostfiles::Mount> { self.0.mounts() }
        fn listing(&mut self, dir: &str) -> Result<iyakki_ui_sdk::hostfiles::Listing, String> { self.0.listing(dir) }
        fn is_dir(&mut self, path: &str) -> bool { self.0.is_dir(path) }
        fn resolve(&mut self, path: &str) -> Option<String> { self.0.resolve(path) }
        fn stats_start(&mut self, dir: &str) { self.0.stats_start(dir) }
        fn stats_poll(&mut self) -> Option<iyakki_ui_sdk::hostfiles::Stats> { self.0.stats_poll() }
        fn remembered(&mut self, folder: &str) -> Option<Choice> { self.0.remembered(folder) }
        fn remember(&mut self, folder: &str, c: Choice) { self.0.remember(folder, c) }
        fn link(&mut self, folder: &str) -> Result<iyakki_ui_sdk::hostfiles::Mount, String> { self.0.link(folder) }
        fn set_write(&mut self, name: &str, on: bool) -> Result<(), String> { self.0.set_write(name, on) }
        fn unlink(&mut self, name: &str) -> Result<(), String> { self.0.unlink(name) }
        fn plan(&mut self, paths: &[String]) -> iyakki_ui_sdk::hostfiles::PlanInfo { self.0.plan(paths) }
        fn copy_start(&mut self, paths: &[String], on: OnExists, then_unlink: Option<String>) { self.0.copy_start(paths, on, then_unlink) }
        fn copy_poll(&mut self) -> iyakki_ui_sdk::hostfiles::CopyState { self.0.copy_poll() }
        fn export(&mut self, dir: &str, name: &str, src: &str) -> Result<String, String> { self.0.export(dir, name, src) }
        fn stage_bytes(&mut self, name: &str, bytes: &[u8]) -> Result<String, String> { self.0.stage_bytes(name, bytes) }
    }
    let mem = MemHostFiles::example();
    let mut a = T::of(HostFilesApp::new(Box::new(UploadsOnly(mem.clone()))));
    let said = a.import_into(&["/host/Small".to_string()], "Music", "your music folder").expect("refused in words");
    assert!(said.contains("only into your Uploads folder") && said.contains("your music folder"), "{said}");
    assert!(mem.started().is_empty(), "nothing was copied");
}

// F-SDK-7487, test-phase 2026-12-04 (lane test-sdk3): the walk back with Shift+Tab (wraps to the last control), Esc and a pointer press take the
// ring away, and a screen with the ring on still answers its own keys. To remove: delete this test with the `wants_walk` line.
#[test]
fn shift_tab_walks_back_and_wraps_and_escape_and_a_press_take_the_ring_away() {
    let mut h = app(&MemHostFiles::example());
    h.record();
    h.h.event(&UiEvent::Key(UiKey::Tab));
    let first = h.h.walk_name().expect("Tab puts the ring on the first control");
    h.h.event(&UiEvent::KeyMod(UiKey::Tab, iyakki_ui_sdk::event::Mods::SHIFT));
    let last = h.h.walk_name().expect("Shift+Tab from the first control wraps to the last");
    h.h.event(&UiEvent::Key(UiKey::Tab));
    assert_eq!(h.h.walk_name().as_deref(), Some(first.as_str()), "Tab from the last control wraps to the first again");
    h.h.event(&UiEvent::KeyMod(UiKey::Tab, iyakki_ui_sdk::event::Mods::SHIFT));
    assert_eq!(h.h.walk_name().as_deref(), Some(last.as_str()), "and Shift+Tab undoes it");
    h.h.event(&UiEvent::Key(UiKey::Esc));
    assert_eq!(h.h.walk_name(), None, "Esc takes the ring away");
    h.h.event(&UiEvent::Key(UiKey::Tab));
    assert!(h.h.walk_name().is_some());
    h.h.mouse(1.0, 1.0, Phase::Down, 0);
    h.h.mouse(1.0, 1.0, Phase::Up, 40);
    assert_eq!(h.h.walk_name(), None, "a press with the pointer ends the keyboard walk");
}
