//! Host access, the parts of F-SDK-3705 that were left (rows F-SDK-9700 and F-SDK-9701): a chooser over the host computer's own files, and an import or a
//! convert-to-copy that shows a plan (what is copied, what is already there), copies on a worker with progress read at each heartbeat, and asks whether to keep
//! both or replace. Written before the code: each test was run and seen to fail (the keys `f`, `o` and `p` did nothing; the plan form never opened).

use crate::hostaccess::HostAccessPanel;
use crate::kit_tests::*;
use crate::ports::*;
use iyakki_ui_sdk::event::UiKey;
use iyakki_ui_sdk::host::Host;

type H = Host<PanelApp<HostAccessPanel>>;

fn page() -> (MemHost, H) {
    let m = MemHost::new(true).with_plan();
    let h = host(HostAccessPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

fn said(h: &H) -> String {
    h.app.p.status().map(|s| s.1.clone()).unwrap_or_default()
}

/// Choose the second folder the chooser lists (Pictures, which has no folder inside), open it and confirm it.
fn choose_pictures(h: &mut H) {
    press(h, UiKey::Down);
    press(h, UiKey::Enter);
    press(h, UiKey::Enter);
}

#[test]
fn the_chooser_lists_the_host_computers_folders_and_the_chosen_one_fills_the_form() {
    let (m, mut h) = page();
    key(&mut h, 'f');
    assert!(h.app.p.choosing(), "f opens the chooser over the host computer's files");
    let l = h.record();
    assert!(has_text(&l, "Documents/") && has_text(&l, "Pictures/"), "{:?}", names(&l));
    choose_pictures(&mut h);
    assert!(!h.app.p.choosing() && h.app.p.form_open(), "the choice closes the chooser and opens the share form");
    assert_eq!(h.app.p.form_value(0), "/home/person/Pictures", "the full path of the host folder is in the field");
    fill(&mut h, &[F::S, F::S]);
    assert!(m.mounts_now().iter().any(|x| x.path == "/home/person/Pictures" && x.name == "Pictures"), "{:?}", m.mounts_now());
}

#[test]
fn escape_closes_the_chooser_and_changes_nothing() {
    let (m, mut h) = page();
    key(&mut h, 'f');
    press(&mut h, UiKey::Esc);
    assert!(!h.app.p.choosing() && !h.app.p.form_open());
    assert_eq!(m.mounts_now().len(), 2);
}

#[test]
fn a_computer_without_host_files_gets_no_chooser_and_is_told_to_type_the_path() {
    let m = MemHost::new(true).with_plan().without_host_files();
    let mut h = host(HostAccessPanel::new(Box::new(m)), TALL);
    key(&mut h, 'f');
    assert!(!h.app.p.choosing());
    assert!(said(&h).contains("type the path"), "{}", said(&h));
}

#[test]
fn an_import_shows_the_plan_first_and_nothing_is_copied_until_it_is_confirmed() {
    let (m, mut h) = page();
    key(&mut h, 'i');
    fill(&mut h, &[F::T("/home/person/Documents")]);
    assert!(h.app.p.form_open(), "the plan form is open");
    let note = h.app.p.plan_note();
    assert!(note.contains("3 files") && note.contains("a.csv") && note.contains("already in your account"), "{note}");
    assert!(has_text(&h.record(), "Copy these files into your account"), "the plan form is drawn");
    assert!(m.imports().is_empty(), "the plan alone copies nothing");
    press(&mut h, UiKey::Esc);
    assert!(m.imports().is_empty() && !h.app.p.form_open(), "a no copies nothing");
}

#[test]
fn the_copy_runs_with_progress_and_keeps_both_unless_told_to_replace() {
    let (m, mut h) = page();
    key(&mut h, 'i');
    fill(&mut h, &[F::T("/home/person/Documents"), F::S]);
    assert_eq!(m.imports(), vec!["/home/person/Documents keep-both".to_string()]);
    assert!(h.app.p.copying(), "a job is running");
    assert!(said(&h).contains("Copying 0 of 3 files"), "{}", said(&h));
    h.tick(10);
    assert!(said(&h).contains("Copying 1 of 3 files") && said(&h).contains("33%"), "{}", said(&h));
    h.tick(20);
    h.tick(30);
    h.tick(40);
    assert!(!h.app.p.copying());
    assert_eq!(said(&h), "Copied 3 files.");
    assert!(m.audited().contains(&("host.import".to_string(), "3 files (kept both)".to_string())), "{:?}", m.audited());
    // replace is the other choice, and it is said in the audit
    let (m, mut h) = page();
    key(&mut h, 'i');
    fill(&mut h, &[F::T("/home/person/Documents"), F::C(1)]);
    assert_eq!(m.imports(), vec!["/home/person/Documents replace".to_string()]);
    for t in 1..=5 {
        h.tick(t * 10);
    }
    assert!(m.audited().contains(&("host.import".to_string(), "3 files (replaced)".to_string())), "{:?}", m.audited());
}

#[test]
fn the_progress_bar_is_drawn_while_a_copy_runs() {
    let (_m, mut h) = page();
    key(&mut h, 'i');
    fill(&mut h, &[F::T("/home/person/Documents"), F::S]);
    h.tick(10);
    let l = h.record();
    assert!(has_text(&l, "Copying 1 of 3 files"), "{:?}", names(&l));
    assert!(names(&l).iter().any(|n| n.contains("progress")), "the bar has a name for a screen reader: {:?}", names(&l));
}

#[test]
fn nothing_to_copy_and_a_path_outside_the_home_are_said_in_words() {
    let (m, mut h) = page();
    key(&mut h, 'i');
    fill(&mut h, &[F::T("/home/person/Empty")]);
    assert!(!h.app.p.form_open() && said(&h).contains("Nothing to copy"), "{}", said(&h));
    key(&mut h, 'i');
    fill(&mut h, &[F::T("/etc")]);
    assert!(h.app.p.form_open(), "the refusal keeps the form open");
    assert!(said(&h).contains("inside your home folder"), "{}", said(&h));
    assert!(m.imports().is_empty());
}

#[test]
fn convert_to_copy_shows_the_plan_copies_then_ends_the_share_only_when_the_copy_worked() {
    let (m, mut h) = page();
    key(&mut h, 'c');
    assert!(h.app.p.form_open() && h.app.p.plan_note().contains("3 files"), "the plan comes first");
    assert_eq!(m.mounts_now().len(), 2, "still shared");
    fill(&mut h, &[F::S]);
    assert_eq!(m.imports(), vec!["/home/person/Documents keep-both".to_string()]);
    assert_eq!(m.mounts_now().len(), 2, "the share stays while the copy runs");
    for t in 1..=5 {
        h.tick(t * 10);
    }
    assert!(!m.mounts_now().iter().any(|x| x.name == "docs"), "the share ended after the copy");
    assert!(m.audited().iter().any(|(a, d)| a == "host.mount.remove" && d.contains("converted to a copy")), "{:?}", m.audited());
    // a copy that failed keeps the share
    let (m, mut h) = page();
    m.fail_copy("the disk is full");
    key(&mut h, 'c');
    fill(&mut h, &[F::S]);
    for t in 1..=5 {
        h.tick(t * 10);
    }
    assert!(m.mounts_now().iter().any(|x| x.name == "docs"), "a failed copy changes nothing");
    assert!(said(&h).contains("the disk is full"), "{}", said(&h));
}

#[test]
fn a_port_without_the_plan_keeps_the_old_direct_import() {
    let m = MemHost::new(true);
    let mut h = host(HostAccessPanel::new(Box::new(m.clone())), TALL);
    key(&mut h, 'i');
    fill(&mut h, &[F::T("/home/person/Documents")]);
    assert_eq!(m.imports(), vec!["/home/person/Documents".to_string()]);
}
