//! Tests of the Remote files app: the twelve tests of the older tile (`iyakki-tile-remotefiles`) ported one by one onto `Host` and the made-up server
//! (`MemRemote`), what the SDK version adds (the file chooser for an upload, a download into a folder, the words when the manager is not there), the rules
//! every SDK app follows (names, bounds, targets, no machine access, no styling numbers), golden frames at three sizes and skin variants, and the shared
//! scroll harness over a long folder.

use std::path::Path;

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Phase, UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::remotefiles::{entry, Auth, Conn, Job, MemRemote, Proto, SortBy, State, TransferInfo, UNAVAILABLE_SENTENCE};

use super::{RemoteFilesApp, HELP, HINT, ID};

mod tools;

const SIZES: [(&str, u32, u32); 3] = [("phone", 360, 740), ("tablet", 800, 480), ("desktop", 1280, 720)];

/// The app inside its host (the host drives the events and records the frames); the app's own methods are reachable through it.
struct T {
    h: Host<RemoteFilesApp>,
}

impl std::ops::Deref for T {
    type Target = RemoteFilesApp;
    fn deref(&self) -> &RemoteFilesApp {
        &self.h.app
    }
}

impl std::ops::DerefMut for T {
    fn deref_mut(&mut self) -> &mut RemoteFilesApp {
        &mut self.h.app
    }
}

impl T {
    fn of(app: RemoteFilesApp) -> T {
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

fn app(mem: &MemRemote) -> T {
    T::of(RemoteFilesApp::new(Box::new(mem.clone())))
}

fn key(a: &mut T, k: UiKey) -> Flow {
    a.h.event(&UiEvent::Key(k))
}

fn ch(a: &mut T, c: char) -> Flow {
    key(a, UiKey::Char(c))
}

fn tick(a: &mut T) {
    a.h.event(&UiEvent::Tick);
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

fn names_of(l: &DisplayList) -> Vec<String> {
    l.a11y().iter().map(|n| n.name.clone()).collect()
}

fn saved_server() -> MemRemote {
    MemRemote::new().with_saved()
}

/// A person who trusted the server already and is connected to `nas`.
fn browsing(mem: &MemRemote) -> T {
    mem.add_conn(Conn { name: "nas".into(), host: "nas.lan".into(), port: 22, user: "amy".into(), proto: Proto::Sftp, auth: Auth::Password, has_password: true, ..Conn::default() });
    mem.pin(Some("SHA256:abc"));
    let mut a = app(mem);
    key(&mut a, UiKey::Enter);
    assert!(a.in_browser() && a.connected(), "{:?}", a.note());
    a
}

fn enters(a: &mut T, n: usize) {
    for _ in 0..n {
        key(a, UiKey::Enter);
    }
}

fn select(a: &mut T, name: &str) {
    let i = a.names().iter().position(|n| n == name).unwrap_or_else(|| panic!("no {name} in {:?}", a.names()));
    a.h.app.list.pick.cursor = i;
}

fn transfer(id: u64, state: State, done: u64, total: u64, note: &str) -> TransferInfo {
    TransferInfo { id, download: true, remote: format!("/f{id}.bin"), local: format!("/x/f{id}.bin"), done, total, state, note: note.into(), rate: 1_500_000, resumed: false }
}

// ---- the twelve tests of the older tile, ported ----

#[test]
fn a_connection_is_added_through_the_form_and_the_password_goes_only_to_the_source() {
    let mem = MemRemote::new();
    let mut a = app(&mem);
    ch(&mut a, 'n');
    assert!(a.in_form() && a.screen_title() == "New connection");
    a.set_field(0, "office");
    a.set_field(2, "files.example.org");
    a.set_field(4, "amy");
    a.set_field(5, "s3cret-pw");
    enters(&mut a, 8);
    assert!(!a.in_form(), "saved: {:?}", a.form_error());
    let c = mem.conns()[0].clone();
    assert_eq!((c.name.as_str(), c.host.as_str(), c.port, c.proto, c.auth), ("office", "files.example.org", 22, Proto::Sftp, Auth::Password));
    assert_eq!(mem.passwords()[0], ("office".to_string(), Some("s3cret-pw".to_string())));
    // the connection record itself holds no secret anywhere, and the form never draws the password
    assert!(!format!("{c:?}").contains("s3cret"));
    let l = a.record();
    assert!(names_of(&l).iter().any(|n| n == "office"));
    assert!(!l.texts().iter().any(|t| t.contains("s3cret")));
}

#[test]
fn plain_ftp_needs_the_warning_toggle_and_keys_are_for_sftp_only() {
    let mem = MemRemote::new();
    let mut a = app(&mem);
    ch(&mut a, 'n');
    a.set_field(0, "old");
    a.set_field(2, "ftp.example.org");
    a.set_choice(1, 2);
    enters(&mut a, 8);
    assert!(a.form_error().is_some_and(|e| e.contains("unencrypted")), "{:?}", a.form_error());
    a.set_choice(7, 1);
    enters(&mut a, 1);
    assert!(!a.in_form());
    let c = mem.conns()[0].clone();
    assert_eq!((c.proto, c.plain_ok, c.port), (Proto::Ftp, true, 21));
    // FTPS and SFTP never carry the plain flag
    ch(&mut a, 'n');
    a.set_field(0, "tls");
    a.set_choice(1, 1);
    a.set_choice(7, 1);
    enters(&mut a, 8);
    let c = mem.conns().into_iter().find(|c| c.name == "tls").unwrap();
    assert_eq!((c.proto, c.plain_ok, c.port), (Proto::Ftps, false, 21));
    // a key with FTPS is refused; with SFTP it needs a key chosen
    ch(&mut a, 'n');
    a.set_field(0, "k");
    a.set_choice(1, 1);
    a.set_choice(6, 1);
    enters(&mut a, 8);
    assert!(a.form_error().is_some_and(|e| e.contains("keys are for SFTP")), "{:?}", a.form_error());
    a.set_choice(1, 0);
    a.set_choice(6, 0);
    a.set_choice(6, 1);
    enters(&mut a, 1);
    assert!(!a.in_form(), "{:?}", a.form_error());
    let c = mem.conns().into_iter().find(|c| c.name == "k").unwrap();
    assert_eq!((c.auth, c.key.as_str()), (Auth::Key, "ssh.laptop"));
    ch(&mut a, 'n');
    a.set_field(0, "p");
    a.set_field(3, "70000");
    enters(&mut a, 8);
    assert!(a.form_error().is_some_and(|e| e.contains("port")), "port out of range: {:?}", a.form_error());
}

#[test]
fn first_contact_shows_the_fingerprint_and_connects_only_after_the_person_trusts_it() {
    let mem = saved_server();
    let mut a = app(&mem);
    key(&mut a, UiKey::Enter);
    assert_eq!(a.on_card().map(|c| c.fingerprint.as_str()), Some("SHA256:abc"));
    assert!(!a.connected());
    assert!(a.dialog_text().contains("SHA256:abc") && a.dialog_buttons().iter().any(|b| b.contains("Trust")), "{} {:?}", a.dialog_text(), a.dialog_buttons());
    // other keys do nothing; Esc cancels and nothing was pinned
    ch(&mut a, 'x');
    assert!(a.on_card().is_some());
    key(&mut a, UiKey::Esc);
    assert!(a.on_card().is_none() && mem.pinned().is_none());
    key(&mut a, UiKey::Enter);
    ch(&mut a, 'y');
    assert_eq!(mem.pinned().as_deref(), Some("SHA256:abc"));
    assert!(a.in_browser() && a.connected());
    assert_eq!(a.path(), "/");
    assert_eq!(a.names(), vec!["docs", "alpha.bin", "Beta.txt", "zeta.txt"]);
}

#[test]
fn a_changed_identity_is_refused_loudly_with_no_way_to_accept_it_in_one_step() {
    let mem = saved_server();
    mem.pin(Some("SHA256:old"));
    let mut a = app(&mem);
    key(&mut a, UiKey::Enter);
    let card = a.on_card().cloned().expect("a card");
    assert_eq!(card.pinned.as_deref(), Some("SHA256:old"));
    assert!(!a.connected());
    assert!(a.screen_title().contains("changed") && a.dialog_text().contains("REFUSED"));
    assert!(a.dialog_buttons().iter().all(|b| !b.contains("Trust")), "no trust button on a changed identity: {:?}", a.dialog_buttons());
    ch(&mut a, 'y');
    assert!(!a.connected() && a.on_card().is_some(), "y does nothing here");
    assert_eq!(mem.pinned().as_deref(), Some("SHA256:old"), "the pin is untouched");
    // forgetting is a separate, confirmed step
    ch(&mut a, 'f');
    assert!(a.screen_title().contains("Forget"), "{}", a.screen_title());
    ch(&mut a, 'n');
    assert!(mem.forgotten().is_empty());
    key(&mut a, UiKey::Enter);
    ch(&mut a, 'f');
    ch(&mut a, 'y');
    assert_eq!(mem.forgotten(), vec!["nas".to_string()]);
    // now it is a first contact again, which still asks
    key(&mut a, UiKey::Enter);
    assert!(a.on_card().is_some_and(|c| c.pinned.is_none()));
}

#[test]
fn the_listing_sorts_by_name_size_and_date_with_folders_first_and_flips_on_a_second_press() {
    let mem = MemRemote::new();
    let mut a = browsing(&mem);
    assert_eq!(a.names(), vec!["docs", "alpha.bin", "Beta.txt", "zeta.txt"], "by name, case-insensitive, folder first");
    ch(&mut a, '2');
    assert_eq!(a.names(), vec!["docs", "zeta.txt", "Beta.txt", "alpha.bin"], "smallest first");
    ch(&mut a, '2');
    assert_eq!(a.names(), vec!["docs", "alpha.bin", "Beta.txt", "zeta.txt"], "biggest first");
    assert_eq!(a.sort_state(), (SortBy::Size, false));
    tap(&mut a, "Modified");
    assert_eq!(a.names(), vec!["docs", "Beta.txt", "alpha.bin", "zeta.txt"], "oldest first");
    tap(&mut a, "Name");
    assert_eq!(a.sort_state(), (SortBy::Name, true));
    a.record();
}

#[test]
fn folders_open_and_the_way_back_up_never_goes_above_the_root() {
    let mem = MemRemote::new();
    let mut a = browsing(&mem);
    key(&mut a, UiKey::Enter);
    assert_eq!((a.path(), a.names()), ("/docs", vec!["readme.md".to_string()]));
    key(&mut a, UiKey::Backspace);
    assert_eq!(a.path(), "/");
    let before = mem.jobs().len();
    key(&mut a, UiKey::Left);
    assert_eq!(mem.jobs().len(), before, "already at the root: nothing asked");
    // a failing listing is told, and the old one stays
    mem.remove_folder("/docs");
    key(&mut a, UiKey::Enter);
    assert_eq!(a.path(), "/");
    assert!(a.note().is_some_and(|n| !n.1 && n.0.contains("no such folder")), "{:?}", a.note());
    assert!(a.in_browser());
    a.record();
}

#[test]
fn a_hostile_name_from_the_server_cannot_become_a_local_path() {
    let mem = MemRemote::new();
    mem.set_folder("/", vec![entry("../../.ssh/authorized_keys", false, 3, 0), entry("ok.txt", false, 3, 0), entry("evil\u{1b}[31m", false, 1, 0)]);
    let mut a = browsing(&mem);
    assert_eq!(a.names().len(), 3);
    let l = a.record();
    assert!(!l.a11y().is_empty());
    assert!(!l.texts().iter().any(|t| t.contains('\u{1b}')), "a control character is never drawn");
    for i in 0..3 {
        a.h.app.list.pick.cursor = i;
        key(&mut a, UiKey::Enter);
    }
    let started = mem.started();
    assert_eq!(started.len(), 3);
    for r in &started {
        assert!(r.local.starts_with("Downloads/"), "{}", r.local);
        assert!(!r.local["Downloads/".len()..].contains('/'), "no folder tricks: {}", r.local);
        assert!(!r.local.contains('\u{1b}'));
    }
    assert!(started.iter().any(|r| r.local.ends_with("ok.txt")));
    assert!(started.iter().all(|r| !r.overwrite && r.download && r.session == 7));
}

#[test]
fn an_upload_into_an_existing_name_asks_before_replacing() {
    let mem = MemRemote::new();
    let mut a = browsing(&mem);
    a.start_upload("Documents/new.txt");
    assert_eq!(mem.started().len(), 1);
    let first = mem.started()[0].clone();
    assert_eq!((first.remote.as_str(), first.overwrite, first.download), ("/new.txt", false, false));
    a.start_upload("Documents/zeta.txt");
    assert!(a.screen_title().contains("Replace"), "{}", a.screen_title());
    assert!(a.dialog_text().contains("zeta.txt"));
    assert_eq!(mem.started().len(), 1, "nothing queued before the answer");
    a.record();
    ch(&mut a, 'n');
    assert_eq!(mem.started().len(), 1);
    a.start_upload("Documents/zeta.txt");
    ch(&mut a, 'y');
    assert_eq!(mem.started().len(), 2);
    assert!(mem.started()[1].overwrite);
}

#[test]
fn delete_asks_first_and_rename_and_new_folder_take_a_plain_name_only() {
    let mem = MemRemote::new();
    let mut a = browsing(&mem);
    select(&mut a, "zeta.txt");
    ch(&mut a, 'x');
    assert!(a.screen_title().contains("Delete") && a.dialog_text().contains("zeta.txt"));
    a.record();
    key(&mut a, UiKey::Esc);
    assert!(!mem.jobs().iter().any(|j| matches!(j, Job::Delete(..))), "cancelled: nothing deleted");
    ch(&mut a, 'x');
    ch(&mut a, 'y');
    assert!(mem.jobs().iter().any(|j| matches!(j, Job::Delete(7, p, false) if p == "/zeta.txt")));
    assert!(!a.names().contains(&"zeta.txt".to_string()), "the listing was reloaded");
    // new folder
    ch(&mut a, 'n');
    a.set_field(0, "../up");
    key(&mut a, UiKey::Enter);
    assert!(a.in_form() && a.form_error().is_some_and(|e| e.contains("not a path")), "a path is refused");
    a.set_field(0, "photos");
    key(&mut a, UiKey::Enter);
    assert!(mem.jobs().iter().any(|j| matches!(j, Job::Mkdir(7, p) if p == "/photos")));
    assert!(a.names().contains(&"photos".to_string()));
    // rename
    select(&mut a, "alpha.bin");
    ch(&mut a, 'm');
    a.set_field(0, "omega.bin");
    key(&mut a, UiKey::Enter);
    assert!(mem.jobs().iter().any(|j| matches!(j, Job::Rename(7, x, y) if x == "/alpha.bin" && y == "/omega.bin")));
    assert!(a.names().contains(&"omega.bin".to_string()));
}

#[test]
fn the_queue_shows_progress_and_cancels_resumes_and_clears() {
    let mem = MemRemote::new();
    let mut a = browsing(&mem);
    mem.set_transfers(vec![transfer(1, State::Running, 5_000_000, 10_000_000, ""), transfer(2, State::Failed, 100, 1000, "connection lost"), transfer(3, State::Done, 9, 9, "")]);
    ch(&mut a, 't');
    assert!(a.in_queue());
    assert_eq!(a.items().len(), 3);
    let l = a.record();
    assert!(l.texts().iter().any(|t| t.contains("5.0 MB of 9.5 MB") || t.contains("of 9.5 MB")), "{:?}", l.texts());
    ch(&mut a, 'c');
    assert_eq!(mem.cancelled(), vec![1]);
    key(&mut a, UiKey::Down);
    ch(&mut a, 'r');
    assert_eq!(mem.retried(), vec![2]);
    ch(&mut a, 'o');
    assert!(a.screen_title().contains("Replace") && a.dialog_text().contains("f2.bin"), "{}", a.dialog_text());
    key(&mut a, UiKey::Esc);
    assert!(a.in_browser());
    ch(&mut a, 't');
    ch(&mut a, 'x');
    assert!(mem.cleared());
    key(&mut a, UiKey::Esc);
    assert!(a.in_browser());
}

#[test]
fn leaving_closes_the_session_and_waiting_can_be_stopped() {
    let mem = MemRemote::new();
    let mut a = browsing(&mem);
    mem.hold(true);
    ch(&mut a, 'u');
    assert!(a.in_form());
    key(&mut a, UiKey::Esc);
    assert!(a.in_browser());
    key(&mut a, UiKey::Enter);
    assert!(a.is_waiting(), "listing held back");
    a.record();
    ch(&mut a, 'x');
    assert!(a.is_waiting(), "keys wait while the server is working");
    key(&mut a, UiKey::Esc);
    assert!(!a.is_waiting());
    mem.hold(false);
    key(&mut a, UiKey::Esc);
    assert!(!a.in_browser() && !a.connected());
    assert_eq!(mem.closed(), vec![7]);
    assert_eq!(key(&mut a, UiKey::Esc), Flow::Back);
    assert!(!a.help().is_empty());
}

#[test]
fn removing_a_connection_asks_first() {
    let mem = saved_server();
    let mut a = app(&mem);
    ch(&mut a, 'd');
    assert!(a.screen_title().contains("Remove") && a.dialog_text().contains("nas"));
    a.record();
    key(&mut a, UiKey::Esc);
    assert_eq!(mem.conns().len(), 1);
    ch(&mut a, 'd');
    ch(&mut a, 'y');
    assert!(mem.conns().is_empty());
    let l = a.record();
    assert!(names_of(&l).iter().any(|n| n == "New connection"), "{:?}", names_of(&l));
    assert!(l.texts().iter().any(|t| t.contains("No saved connections")));
}

// ---- what the SDK version adds or changes ----

#[test]
fn the_buttons_do_what_the_keys_do_and_every_screen_can_be_left() {
    let mem = saved_server();
    let mut a = app(&mem);
    tap(&mut a, "New connection");
    assert!(a.in_form());
    key(&mut a, UiKey::Esc);
    tap(&mut a, "Transfers");
    assert!(a.in_queue());
    tap(&mut a, "Back");
    assert!(!a.in_queue());
    mem.pin(Some("SHA256:abc"));
    key(&mut a, UiKey::Enter);
    assert!(a.in_browser());
    for name in ["Up", "Upload", "Download", "New folder", "Rename", "Delete", "Reload", "Queue", "Disconnect"] {
        assert!(names_of(&a.record()).iter().any(|n| n == name), "no button {name}");
    }
    tap(&mut a, "Queue");
    assert!(a.in_queue());
    key(&mut a, UiKey::Esc);
    tap(&mut a, "Disconnect");
    assert!(!a.connected());
    assert_eq!(mem.closed(), vec![7]);
}

#[test]
fn an_upload_is_chosen_with_the_file_chooser_or_typed_and_goes_to_the_queue() {
    let mem = MemRemote::new();
    mem.put_local("Documents/report.txt", "numbers");
    let mut a = browsing(&mem);
    tap(&mut a, "Upload");
    assert!(a.in_form() && a.screen_title().contains("Upload"));
    // the chooser lists the person's own files through the port
    tap(&mut a, "Browse for File on this computer");
    let l = a.record();
    assert!(l.texts().iter().any(|t| t.contains("Documents")), "the chooser lists the home: {:?}", l.texts());
    key(&mut a, UiKey::Esc);
    a.set_field(0, "Documents/report.txt");
    key(&mut a, UiKey::Enter);
    assert!(a.in_browser(), "{:?}", a.form_error());
    let r = mem.started()[0].clone();
    assert_eq!((r.remote.as_str(), r.local.as_str(), r.download, r.overwrite), ("/report.txt", "Documents/report.txt", false, false));
    assert!(a.note().is_some_and(|n| n.1 && n.0.contains("Upload queued")));
    // an empty path is not sent
    ch(&mut a, 'u');
    key(&mut a, UiKey::Enter);
    assert!(a.in_form(), "an empty path stays in the form");
}

#[test]
fn a_download_goes_to_the_download_folder_or_to_a_folder_the_person_names() {
    let mem = MemRemote::new();
    let mut a = browsing(&mem);
    select(&mut a, "alpha.bin");
    tap(&mut a, "Download");
    assert_eq!(mem.started()[0].local, "Downloads/alpha.bin");
    ch(&mut a, 'D');
    assert!(a.in_form(), "D asks for the folder");
    a.set_field(0, "Documents");
    key(&mut a, UiKey::Enter);
    assert_eq!(mem.started()[1].local, "Documents/alpha.bin");
    // a folder is never downloaded whole
    select(&mut a, "docs");
    ch(&mut a, 'd');
    assert!(a.note().is_some_and(|n| !n.1 && n.0.contains("not downloaded whole")));
    assert_eq!(mem.started().len(), 2);
}

#[test]
fn a_tap_on_a_file_chooses_it_and_a_tap_on_a_folder_opens_it() {
    let mem = MemRemote::new();
    let mut a = browsing(&mem);
    assert!(a.press("zeta"));
    assert!(mem.started().is_empty(), "a tap on a file only chooses it");
    assert!(a.note().is_some_and(|n| n.0.contains("zeta.txt")));
    assert!(a.press("docs/"));
    assert_eq!(a.path(), "/docs");
    key(&mut a, UiKey::Left);
    assert_eq!(a.path(), "/");
}

#[test]
fn a_manager_that_is_not_there_is_said_in_words_and_nothing_is_saved() {
    let mut a = T::of(RemoteFilesApp::empty());
    assert!(a.items().is_empty());
    assert!(a.record().texts().iter().any(|t| t.contains("No saved connections")));
    ch(&mut a, 'n');
    a.set_field(0, "x");
    enters(&mut a, 8);
    assert!(a.form_error().is_some_and(|e| e == UNAVAILABLE_SENTENCE), "{:?}", a.form_error());
}

#[test]
fn editing_a_connection_keeps_its_password_when_the_field_is_left_empty() {
    let mem = saved_server();
    let mut a = app(&mem);
    ch(&mut a, 'e');
    assert_eq!(a.screen_title(), "Edit connection");
    a.set_field(4, "bob");
    enters(&mut a, 8);
    assert!(!a.in_form(), "{:?}", a.form_error());
    let c = mem.conns();
    assert_eq!((c.len(), c[0].name.as_str(), c[0].user.as_str()), (1, "nas", "bob"));
    assert_eq!(mem.passwords().last().unwrap(), &("nas".to_string(), None), "an empty password field keeps the stored one");
}

#[test]
fn id_title_hint_and_help_are_the_apps_own_words() {
    let a = RemoteFilesApp::empty();
    assert_eq!((a.id(), a.title().as_str(), a.hint().as_str()), ("remote", "Remote files", HINT));
    assert_eq!(a.help().len(), HELP.len());
    assert!(a.dock_status().is_none());
}

#[test]
fn the_queue_polls_about_twice_a_second_from_the_heartbeat() {
    let mem = MemRemote::new();
    let mut a = browsing(&mem);
    mem.set_transfers(vec![transfer(1, State::Running, 1, 10, "")]);
    for _ in 0..40 {
        tick(&mut a);
    }
    let l = host_of(a, 800, 480).record();
    assert!(l.texts().iter().any(|t| t.contains("1 transfer(s) running")), "{:?}", l.texts());
}

#[test]
fn every_control_is_named_inside_the_pane_and_big_enough_at_every_size_and_text_size() {
    for (_, w, h) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                let mem = MemRemote::new();
                let mut a = browsing(&mem);
                ch(&mut a, 'x');
                key(&mut a, UiKey::Esc);
                let mut hst = host_of(a, w, h);
                hst.h.touch = touch;
                hst.h.text_scale = scale;
                let l = hst.record();
                let nodes = l.a11y();
                assert!(nodes.iter().any(|n| n.name == "Disconnect"), "{w}x{h} x{scale}: {:?}", names_of(&l));
                for n in nodes {
                    assert!(!n.name.is_empty(), "a control has no name at {w}x{h}, text x{scale}");
                    assert!(n.rect.x >= 0.0 && n.rect.y >= 0.0 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= h as f32 + 0.5, "`{}` leaves the pane at {w}x{h}, text x{scale}: {:?}", n.name, n.rect);
                    if touch && matches!(n.name.as_str(), "Disconnect" | "Upload" | "Queue") {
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
    for bad in ["rgb(", "rgba(", "std::fs", "std::net", "std::process", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_tile", "\"/proc", "\"/sys", "\"/dev"] {
        assert!(!code.contains(bad), "src/lib.rs contains `{bad}`: colours come from cx.colors(), the servers only through the port");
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
    assert!(manifest.contains(&format!("id = \"{ID}\"")) && manifest.contains("ports = [\"remotefiles\", \"files\"]"));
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
        let mem = saved_server();
        golden(&format!("connections-{name}"), &host_of(app(&mem), w, h).record().to_text());
        golden(&format!("empty-{name}"), &host_of(app(&MemRemote::new()), w, h).record().to_text());
        let mut a = app(&mem);
        key(&mut a, UiKey::Enter);
        golden(&format!("card-{name}"), &host_of(a, w, h).record().to_text());
        let m2 = MemRemote::new();
        golden(&format!("browse-{name}"), &host_of(browsing(&m2), w, h).record().to_text());
        let m3 = MemRemote::new();
        let mut b = browsing(&m3);
        m3.set_transfers(vec![transfer(1, State::Running, 5_000_000, 10_000_000, ""), transfer(2, State::Failed, 100, 1000, "connection lost"), transfer(3, State::Done, 9, 9, "")]);
        ch(&mut b, 't');
        golden(&format!("queue-{name}"), &host_of(b, w, h).record().to_text());
        let mut f = app(&MemRemote::new());
        ch(&mut f, 'n');
        golden(&format!("form-{name}"), &host_of(f, w, h).record().to_text());
    }
}

#[test]
fn the_skins_change_the_drawing_not_the_controls_and_every_skin_fits_the_pane() {
    use iyakki_ui_sdk::look::Chrome;
    use iyakki_ui_sdk::skin;
    let base = Look::default();
    let mut frames = Vec::new();
    for ch in [Chrome::Classic, Chrome::Futuristic, Chrome::Material] {
        let mem = MemRemote::new();
        let mut a = browsing(&mem);
        let look = skin::compose(&base, &base.theme, ch);
        let mut h = Host::new(std::mem::replace(&mut *a, RemoteFilesApp::empty()), look, Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
        let l = h.record();
        for n in l.a11y() {
            assert!(n.rect.x >= 0.0 && n.rect.x + n.rect.w <= 800.5 && n.rect.y + n.rect.h <= 480.5, "{ch:?}: `{}` leaves the pane", n.name);
        }
        golden(&format!("browse-skin-{ch:?}"), &l.to_text());
        frames.push((names_of(&l), l.to_text()));
    }
    assert_eq!(frames[0].0, frames[1].0, "the same controls under every skin");
    assert_eq!(frames[0].0, frames[2].0);
    assert_ne!(frames[0].1, frames[2].1, "Material draws differently");
}

// ---- the shared scroll harness over the long folder

#[test]
fn a_long_folder_scrolls_by_wheel_trackpad_finger_and_keys() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mem = MemRemote::new();
    mem.set_folder("/", (0..80).map(|i| entry(&format!("file{i:02}.txt"), false, 100 + i, 0)).collect());
    let mut a = browsing(&mem);
    let mut h = host_of(std::mem::replace(&mut a, T::of(RemoteFilesApp::empty())), 360, 740);
    h.record();
    let area = h.list_area();
    let s = check(&mut h.h, &Probe::new("the folder list", area).with_keys()).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end >= 1, "{s:?}");
}

/// F-SDK-2471 (lane sdk-70-amd-d19b, found by the real run against a real sshd): when an upload into the open folder finishes, the folder is read again, so the file is
/// in the list and a second drop of the same name asks before it replaces instead of queueing a copy that the server refuses.
#[test]
fn a_finished_upload_into_the_open_folder_is_listed_so_the_next_drop_of_the_same_name_asks() {
    let mem = MemRemote::new();
    let mut a = browsing(&mem);
    assert!(!a.names().contains(&"new.txt".to_string()));
    a.drop_paths(&["/host/Documents/new.txt".to_string()]);
    let before = mem.jobs().len();
    // the server now holds the file and the queue says the upload is done
    mem.set_folder("/", vec![entry("new.txt", false, 3, 0)]);
    let mut done = transfer(1, State::Done, 3, 3, "");
    done.download = false;
    done.remote = "/new.txt".into();
    mem.set_transfers(vec![done]);
    for _ in 0..16 {
        tick(&mut a);
    }
    assert!(mem.jobs().len() > before, "the folder was read again after the upload: {:?}", mem.jobs());
    assert!(a.names().contains(&"new.txt".to_string()), "{:?}", a.names());
    a.drop_paths(&["/host/Documents/new.txt".to_string()]);
    assert!(a.screen_title().contains("Replace"), "{}", a.screen_title());
}

/// F-SDK-2471 (lane Z): a file dropped on the window is uploaded into the open folder, asks before it replaces, and with no server open says so and uploads nothing.
#[test]
fn a_file_dropped_on_the_window_is_uploaded_into_the_open_folder_and_asks_before_it_replaces() {
    let mem = MemRemote::new();
    let mut idle = app(&mem);
    let note = idle.drop_paths(&["/host/Documents/a.txt".to_string()]).expect("the app takes drops");
    assert!(note.contains("Open a server"), "{note}");
    assert!(mem.started().is_empty(), "nothing is uploaded with no server open");
    let mut a = browsing(&mem);
    assert_eq!(a.drop_paths(&["/host/Documents/new.txt".to_string()]), Some(String::new()));
    let first = mem.started()[0].clone();
    assert_eq!((first.remote.as_str(), first.local.as_str(), first.download, first.overwrite), ("/new.txt", "/host/Documents/new.txt", false, false));
    // a name that is there asks; the file after it waits and the person is told
    let note = a.drop_paths(&["/host/Documents/zeta.txt".to_string(), "/host/Documents/other.txt".to_string()]).unwrap();
    assert!(a.screen_title().contains("Replace") && mem.started().len() == 1, "nothing queued before the answer");
    assert!(note.contains("1 dropped file"), "{note}");
}

/// F-SDK-7495 (F-SDK-284): the keyboard walk reaches every button and tab of REMOTEFILES. The key decision: the screen uses no Tab key of its own and
/// the walk is not offered while a text field is in focus, so its own letter and Enter keys still work. Added with the `wants_walk` line in `lib.rs`;
/// remove both together.
#[test]
fn the_keyboard_walk_reaches_every_button_and_tab() {
    let mem = MemRemote::new();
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

// F-SDK-2471, test-phase 2026-12-04 (lane test-sdk3): the answers to the Replace question after a drop, several new files at once, and an empty or hostile drop.
#[test]
fn several_new_files_dropped_at_once_are_all_uploaded_under_their_own_names_and_no_one_is_told_to_wait() {
    let mem = MemRemote::new();
    let mut a = browsing(&mem);
    let note = a.drop_paths(&["/host/Documents/n1.txt".to_string(), "/host/Documents/n2.txt".to_string(), "/host/Pictures/n3.png".to_string()]).unwrap();
    assert_eq!(note, "", "nothing waits");
    let remote: Vec<String> = mem.started().iter().map(|t| t.remote.clone()).collect();
    assert_eq!(remote, ["/n1.txt", "/n2.txt", "/n3.png"], "each file keeps its own name in the open folder");
    assert!(mem.started().iter().all(|t| !t.download && !t.overwrite), "uploads, none replaces");
}

#[test]
fn the_answer_to_replace_after_a_drop_decides_and_the_dropped_files_after_it_are_not_lost_silently() {
    let mem = MemRemote::new();
    let mut a = browsing(&mem);
    let note = a.drop_paths(&["/host/Documents/zeta.txt".to_string(), "/host/Documents/n1.txt".to_string(), "/host/Documents/n2.txt".to_string()]).unwrap();
    assert!(note.contains("2 dropped file"), "the two behind the question are named: {note}");
    assert!(a.screen_title().contains("Replace") && a.dialog_text().contains("zeta.txt"));
    a.record();
    ch(&mut a, 'n');
    assert!(mem.started().is_empty(), "No: nothing is uploaded, the file is not replaced");
    assert!(a.in_browser(), "back on the folder");
    // the person drops them again; this time the answer is Yes
    let note = a.drop_paths(&["/host/Documents/zeta.txt".to_string()]).unwrap();
    assert!(note.is_empty());
    ch(&mut a, 'y');
    let s = mem.started();
    assert_eq!(s.len(), 1);
    assert_eq!((s[0].remote.as_str(), s[0].overwrite), ("/zeta.txt", true), "Yes uploads with the replace flag");
}

#[test]
fn an_empty_drop_does_nothing_and_a_drop_on_the_server_list_is_refused_in_words() {
    let mem = MemRemote::new();
    let mut a = browsing(&mem);
    assert_eq!(a.drop_paths(&[]), Some(String::new()), "an empty drop is taken and changes nothing");
    assert!(mem.started().is_empty());
    key(&mut a, UiKey::Esc);
    if !a.in_browser() {
        let note = a.drop_paths(&["/host/Documents/a.txt".to_string()]).unwrap();
        assert!(note.contains("Open a server"), "off the folder the drop is refused in words: {note}");
        assert!(mem.started().is_empty());
    }
}
