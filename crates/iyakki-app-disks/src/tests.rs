//! Tests of the Disks app: the tests of the older tile (`iyakki-tile-disks` and its shell adapter) ported onto `Host` and the made-up machine (`MemDisks`):
//! the drives, the mount, unmount and eject, the roles, the encrypted volumes, the partition manager with its typed name and cancel window, the
//! assistant's requests; the rules every SDK app follows (names, bounds, targets, no machine access, no styling numbers), golden frames at three sizes
//! and skin variants, and the shared scroll harness over a long list of drives.

use std::path::Path;

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::disks::{mem_disk, mem_part, DisksPort, FormatFs, FormatRequest, Fs, MemDisks, PartOp, Role, Table, Transport};
use iyakki_ui_sdk::event::{Phase, UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;

use super::usb::AttachChoice;
use super::{DisksApp, HELP, HINT, ID};

const SIZES: [(&str, u32, u32); 3] = [("phone", 360, 740), ("tablet", 800, 480), ("desktop", 1280, 720)];

/// The app inside its host (the host drives the events and the clock and records the frames); the app's own methods are reachable through it.
struct T {
    h: Host<DisksApp>,
    ms: u64,
}

impl std::ops::Deref for T {
    type Target = DisksApp;
    fn deref(&self) -> &DisksApp {
        &self.h.app
    }
}

impl std::ops::DerefMut for T {
    fn deref_mut(&mut self) -> &mut DisksApp {
        &mut self.h.app
    }
}

impl T {
    fn of(app: DisksApp) -> T {
        T { h: Host::new(app, Look { motion: iyakki_ui_sdk::look::Motion::Reduced, ..Look::default() }, Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default())), ms: 0 }
    }
    fn record(&mut self) -> DisplayList {
        self.h.record()
    }
    /// One heartbeat, `step` milliseconds after the last.
    fn beat(&mut self, step: u64) {
        self.ms += step;
        self.h.tick(self.ms);
    }
    /// Let the port answer: the job, the scan that follows it, and what the change showed.
    fn settle(&mut self) {
        for _ in 0..4 {
            self.beat(10);
        }
    }
}

fn host_of(mut a: T, w: u32, h: u32) -> T {
    a.h.resize(w as f32, h as f32);
    a
}

/// An app over `mem` that has taken its first scan; it asks about changes at every heartbeat and its cancel window is zero unless a test wants it.
fn app(mem: &MemDisks) -> T {
    let mut app = DisksApp::new(Box::new(mem.clone()));
    app.set_poll_ms(0);
    app.set_cancel_window_ms(0);
    let mut t = T::of(app);
    t.settle();
    t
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

fn center_of(l: &DisplayList, name: &str) -> (f32, f32) {
    l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control named {name}: {:?}", names_of(l)))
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

/// Every word the frame draws, as one text (the display list's own text is escaped).
fn said(a: &mut T) -> String {
    a.record().texts().join(" ")
}

fn has(a: &mut T, name: &str) -> bool {
    names_of(&a.record()).iter().any(|n| n == name)
}

/// The app with the USB stick `sdb` opened on its Drive screen and its only partition chosen.
fn on_stick(mem: &MemDisks) -> T {
    let mut a = app(mem);
    ch(&mut a, 'r');
    a.settle();
    assert!(a.press_drive("Acme Stick"));
    assert!(a.in_drive());
    a
}

impl DisksApp {
    /// Press the drive whose label starts with `prefix` (what a tap on its card does).
    fn press_drive(&mut self, prefix: &str) -> bool {
        let found = {
            let items = self.drives.items();
            self.drives.rows().into_iter().enumerate().find(|(_, i)| items[*i].label.starts_with(prefix)).map(|(row, i)| (row, items[i].id.clone()))
        };
        let Some((row, id)) = found else { return false };
        self.drives.pick.cursor = row;
        let name = id.trim_start_matches("d:").to_string();
        self.enter_drive(&name);
        true
    }
}

// ---- the drives

#[test]
fn the_app_lists_every_drive_the_port_scanned_and_the_system_drive_is_marked() {
    let mem = MemDisks::new();
    let a = app(&mem);
    assert_eq!(a.shown_drives(), vec!["Acme NVMe 512".to_string(), "Acme Stick".to_string()]);
    assert!(mem.asked().iter().any(|s| s == "scan"));
    let subs: Vec<String> = a.drives.items().iter().map(|i| i.sub.clone()).collect();
    assert!(subs[0].contains("SYSTEM") && !subs[1].contains("SYSTEM"), "{subs:?}");
    assert!(subs[1].contains("8.0 GB") && subs[1].contains("USB"), "{subs:?}");
}

#[test]
fn a_machine_with_no_drives_says_so_and_a_drive_screen_walks_back_to_the_list_and_out() {
    let mem = MemDisks::none();
    let mut a = app(&mem);
    assert!(said(&mut a).contains("No drives found"));
    let mem = MemDisks::new();
    let mut a = on_stick(&mem);
    assert!(a.in_drive() && a.shown_parts().len() == 1);
    assert_eq!(key(&mut a, UiKey::Esc), Flow::Stay);
    assert!(!a.in_drive());
    assert_eq!(key(&mut a, UiKey::Esc), Flow::Back);
}

#[test]
fn the_filter_keeps_the_drives_that_match_by_name_size_type_or_serial() {
    let mem = MemDisks::new();
    let mut a = app(&mem);
    ch(&mut a, '/');
    text(&mut a, "ser123");
    assert_eq!(a.shown_drives(), vec!["Acme Stick".to_string()]);
    key(&mut a, UiKey::Esc);
    assert_eq!(a.shown_drives().len(), 2, "Esc clears the filter");
    ch(&mut a, '/');
    text(&mut a, "nothing like it");
    assert!(a.shown_drives().is_empty());
    assert!(said(&mut a).contains("Nothing matches"));
}

#[test]
fn a_new_usb_drive_is_announced_and_the_unplugged_one_leaves_the_list() {
    let mem = MemDisks::new();
    let mut a = app(&mem);
    mem.plug(mem_disk("sdc", "Acme", "Card", "CARD0001", 32_000_000_000, Transport::Usb, vec![mem_part("sdc1", 1, Fs::Fat32, "CARD", 32_000_000_000)]));
    a.settle();
    assert_eq!(a.shown_drives().len(), 3);
    assert!(a.status_text().contains("USB drive connected"), "{}", a.status_text());
    assert_eq!(mem.announced().len(), 1);
    // a screen on the drive that is then unplugged goes back to the list
    assert!(a.press_drive("Acme Card"));
    mem.unplug("sdc");
    a.settle();
    assert!(!a.in_drive());
    assert_eq!(a.shown_drives().len(), 2);
}

// ---- mount, unmount, eject

#[test]
fn the_keyboard_mounts_unmounts_and_ejects_only_through_the_port_and_the_audit_line_says_what_happened() {
    let mem = MemDisks::new();
    let mut a = on_stick(&mem);
    ch(&mut a, 'm');
    assert_eq!(a.working(), Some("Opening the drive"));
    a.settle();
    assert!(a.status_text().starts_with("Opened at /home/ada/media/STICK"), "{}", a.status_text());
    assert_eq!(mem.snapshot().disk("sdb").unwrap().parts[0].mountpoints, vec!["/home/ada/media/STICK".to_string()]);
    assert!(a.can_unmount());
    ch(&mut a, 'o');
    assert_eq!(mem.copied(), vec!["/home/ada/media/STICK".to_string()]);
    assert!(a.status_text().contains("copied"));
    ch(&mut a, 'u');
    a.settle();
    assert!(mem.snapshot().disk("sdb").unwrap().parts[0].mountpoints.is_empty());
    ch(&mut a, 'e');
    a.settle();
    assert!(mem.snapshot().disk("sdb").is_none());
    assert!(!a.in_drive(), "an ejected drive is gone from the screen");
    let audit: Vec<String> = mem.audit().into_iter().map(|(w, _)| w).collect();
    assert_eq!(audit, vec!["disks.mount", "disks.unmount", "disks.eject"]);
}

#[test]
fn a_second_job_waits_for_the_first_and_the_screen_shows_the_work_line() {
    let mem = MemDisks::new();
    let mut a = on_stick(&mem);
    mem.hold_jobs(true);
    ch(&mut a, 'm');
    ch(&mut a, 'u');
    assert!(a.status_text().contains("Wait for the current job"), "{}", a.status_text());
    let t = said(&mut a);
    assert!(t.contains("Opening the drive"), "{t}");
    mem.hold_jobs(false);
    a.settle();
    assert!(a.working().is_none());
}

#[test]
fn the_buttons_do_what_the_keys_do_and_every_key_has_a_button() {
    let mem = MemDisks::new();
    let mut a = on_stick(&mem);
    for b in ["Mount", "Unmount", "Open", "Eject", "Properties", "Refresh", "Back"] {
        assert!(has(&mut a, b), "no `{b}` button: {:?}", names_of(&a.record()));
    }
    tap(&mut a, "Mount");
    a.settle();
    assert!(mem.snapshot().disk("sdb").unwrap().parts[0].mounted());
    tap(&mut a, "Unmount");
    a.settle();
    assert!(!mem.snapshot().disk("sdb").unwrap().parts[0].mounted());
    tap(&mut a, "Properties");
    assert!(said(&mut a).contains("Device: /dev/sdb1"));
    key(&mut a, UiKey::Enter);
    tap(&mut a, "Refresh");
    assert!(a.status_text().contains("again"));
    assert!(mem.forgets() >= 1);
    tap(&mut a, "Back");
    assert!(!a.in_drive());
}

#[test]
fn what_cannot_be_opened_says_why_in_plain_words() {
    let mem = MemDisks::new();
    let mut a = on_stick(&mem);
    // the read-only switch asks the port again with the other option
    tap(&mut a, "Read-only: off");
    assert!(a.plan.as_ref().is_ok_and(|p| p.flags.rdonly));
    tap(&mut a, "Read-only: on");
    assert!(a.plan.as_ref().is_ok_and(|p| !p.flags.rdonly));
    // an empty partition cannot be opened
    mem.plug(mem_disk("sdd", "Acme", "Blank", "BLANK999", 4_000_000_000, Transport::Usb, vec![mem_part("sdd1", 1, Fs::Empty, "", 4_000_000_000)]));
    key(&mut a, UiKey::Esc);
    a.settle();
    assert!(a.press_drive("Acme Blank"));
    assert!(a.plan.is_err());
    let t = said(&mut a);
    assert!(t.contains("Empty: there is no file system on it."), "{t}");
    ch(&mut a, 'm');
    assert!(a.status_text().contains("Empty"), "{}", a.status_text());
    assert!(!mem.asked().iter().any(|s| s.starts_with("job:Mount sdd1")));
}

// ---- roles and the system drive

#[test]
fn the_system_drive_cannot_be_unmounted_ejected_or_changed() {
    let mem = MemDisks::new();
    let mut a = app(&mem);
    assert!(a.press_drive("Acme NVMe"));
    assert!(!a.can_eject(), "no eject for the system drive");
    ch(&mut a, 'e');
    assert!(!mem.asked().iter().any(|s| s.starts_with("job:Eject")));
    assert!(said(&mut a).contains("It cannot be unmounted, ejected or changed."));
    assert!(!has(&mut a, "Advanced…"), "the manager is not offered for the system drive");
    ch(&mut a, 'a');
    assert!(!a.in_manager());
    assert!(a.status_text().contains("never changed"), "{}", a.status_text());
    ch(&mut a, 'u');
    assert!(!mem.asked().iter().any(|s| s.starts_with("job:Unmount")));
}

#[test]
fn roles_decide_what_the_buttons_do() {
    let mem = MemDisks::new();
    mem.set_role(Role::User);
    let mut a = app(&mem);
    // a User may use removable drives only
    assert!(a.press_drive("Acme NVMe"));
    assert!(!a.can_eject());
    assert!(said(&mut a).contains("removable drives"));
    assert!(!has(&mut a, "Advanced…") && !has(&mut a, "Programs may run: off"), "no administrator buttons");
    key(&mut a, UiKey::Esc);
    assert!(a.press_drive("Acme Stick"));
    ch(&mut a, 'm');
    a.settle();
    assert!(mem.snapshot().disk("sdb").unwrap().parts[0].mounted());
    ch(&mut a, 'a');
    assert!(!a.in_manager());
    assert!(a.status_text().contains("Only an administrator"), "{}", a.status_text());
    // a guest gets a sentence
    let mem = MemDisks::new();
    mem.set_role(Role::Guest);
    let mut g = app(&mem);
    assert!(said(&mut g).contains("Drives are not available to guests"));
}

#[test]
fn the_administrator_programs_switch_changes_what_the_port_is_asked_to_mount() {
    let mem = MemDisks::new();
    let mut a = on_stick(&mem);
    assert!(a.plan.as_ref().is_ok_and(|p| p.flags.noexec));
    tap(&mut a, "Programs may run: off");
    assert!(a.plan.as_ref().is_ok_and(|p| !p.flags.noexec));
}

// ---- encrypted volumes

fn on_vault(mem: &MemDisks) -> T {
    let mut a = app(mem);
    assert!(a.press_drive("Acme Vault"));
    a
}

#[test]
fn an_encrypted_partition_offers_unlock_and_says_what_it_is() {
    let mem = MemDisks::with_encrypted();
    let mut a = on_vault(&mem);
    for b in ["Unlock…", "Allow writing", "Lock"] {
        assert!(has(&mut a, b), "no `{b}`");
    }
    let t = said(&mut a);
    assert!(t.contains("Encrypted: LUKS2"), "{t}");
    assert!(a.parts.items()[0].detail.contains("locked: unlock needs the password"), "{}", a.parts.items()[0].detail);
    // Mount is greyed with the reason
    assert!(a.plan.is_err());
    assert!(t.contains("choose Unlock and type the password"));
}

#[test]
fn the_password_box_is_masked_unlocks_read_only_then_writing_and_lock_are_separate_steps() {
    let mem = MemDisks::with_encrypted();
    let mut a = on_vault(&mem);
    ch(&mut a, 'k');
    assert!(a.unlock_box_open());
    text(&mut a, "correct horse");
    let frame = said(&mut a);
    assert!(!frame.contains("correct horse"), "the password is never drawn");
    key(&mut a, UiKey::Enter);
    assert!(!a.unlock_box_open(), "the box closes and the text is gone");
    a.settle();
    assert!(a.status_text().contains("(read-only)"), "{}", a.status_text());
    let p = mem.snapshot().disk("sdc").unwrap().parts[0].clone();
    assert!(p.unlocked && p.mounted_ro);
    assert!(!said(&mut a).contains("correct horse"));
    ch(&mut a, 'w');
    a.settle();
    assert!(!mem.snapshot().disk("sdc").unwrap().parts[0].mounted_ro);
    ch(&mut a, 'l');
    a.settle();
    let p = mem.snapshot().disk("sdc").unwrap().parts[0].clone();
    assert!(!p.unlocked && !p.mounted());
    let audit: Vec<String> = mem.audit().into_iter().map(|(w, _)| w).collect();
    assert_eq!(audit, vec!["disks.unlock", "disks.allow_writing", "disks.lock"]);
    assert!(mem.audit().iter().all(|(_, d)| !d.contains("correct horse")), "the key never reaches an audit line");
}

#[test]
fn a_wrong_password_is_a_plain_message_and_an_empty_box_asks_for_it() {
    let mem = MemDisks::with_encrypted();
    let mut a = on_vault(&mem);
    ch(&mut a, 'k');
    key(&mut a, UiKey::Enter);
    assert!(a.unlock_box_open(), "an empty box does not close");
    text(&mut a, "nope");
    key(&mut a, UiKey::Enter);
    a.settle();
    assert!(a.status_text().contains("did not open"), "{}", a.status_text());
    assert!(!mem.snapshot().disk("sdc").unwrap().parts[0].unlocked);
    // Esc closes the box and nothing is asked
    ch(&mut a, 'k');
    key(&mut a, UiKey::Esc);
    assert!(!a.unlock_box_open());
    assert_eq!(mem.asked().iter().filter(|s| s.starts_with("job:Unlock")).count(), 1);
}

#[test]
fn a_bitlocker_volume_takes_a_recovery_key_and_the_box_says_so() {
    let mem = MemDisks::new();
    mem.plug(mem_disk("sde", "Acme", "Bit", "BITLK001", 16_000_000_000, Transport::Usb, vec![iyakki_ui_sdk::disks::mem_crypt_part("sde1", 1, iyakki_ui_sdk::disks::CryptKind::BitLocker, 16_000_000_000)]));
    let mut a = app(&mem);
    assert!(a.press_drive("Acme Bit"));
    ch(&mut a, 'k');
    let t = said(&mut a);
    assert!(t.contains("Password or 48-digit recovery key"), "{t}");
    key(&mut a, UiKey::Esc);
    assert!(!a.can_allow_writing(), "a BitLocker volume always stays read-only here");
}

#[test]
fn the_assistants_request_opens_the_box_for_that_partition_once() {
    let mem = MemDisks::with_encrypted();
    let mut a = app(&mem);
    mem.set_unlock_request("sdc1");
    a.beat(2000);
    a.beat(10);
    assert!(a.unlock_box_open());
    assert!(a.in_drive());
    key(&mut a, UiKey::Esc);
    a.beat(2000);
    assert!(!a.unlock_box_open(), "taken once");
    // an unknown partition is said
    mem.set_unlock_request("sdz9");
    a.beat(2000);
    a.beat(10);
    assert!(a.status_text().contains("no such partition"), "{}", a.status_text());
}

// ---- the partition manager

#[test]
fn the_manager_shows_the_plan_asks_for_the_typed_name_and_the_engine_checks_it_again() {
    let mem = MemDisks::new();
    let mut a = on_stick(&mem);
    tap(&mut a, "Advanced…");
    assert!(a.in_manager());
    for b in ["New table", "Add partition", "Delete", "Format", "Rename", "Resize", "Read table again", "Done"] {
        assert!(has(&mut a, b), "no `{b}`");
    }
    tap(&mut a, "Delete");
    assert!(a.review_open());
    let t = said(&mut a);
    assert!(t.contains("Delete partition 1") && t.contains("Type one of these exactly to confirm: sdb, 2345, sdb1, STICK"), "{t}");
    assert!(mem.asked().iter().any(|s| s == "plan_partition sdb delete"));
    // the wrong name is refused in the box and nothing is asked of the engine
    text(&mut a, "sda");
    key(&mut a, UiKey::Enter);
    assert!(a.review_open());
    assert!(said(&mut a).contains("is not one of"), "{}", said(&mut a));
    assert!(mem.applied().is_empty());
    // the right name goes through (the window is zero in this test)
    for _ in 0..3 {
        key(&mut a, UiKey::Backspace);
    }
    text(&mut a, "sdb");
    key(&mut a, UiKey::Enter);
    a.settle();
    assert_eq!(mem.applied().len(), 1);
    assert_eq!(mem.applied()[0].1, PartOp::Delete { number: 1 });
    assert!(mem.applied()[0].2.second);
    assert!(mem.snapshot().disk("sdb").unwrap().parts.is_empty());
}

#[test]
fn the_cancel_window_counts_down_in_a_dialog_and_cancel_or_escape_changes_nothing() {
    let mem = MemDisks::new();
    let mut a = on_stick(&mem);
    a.set_cancel_window_ms(5000);
    ch(&mut a, 'a');
    ch(&mut a, 'd');
    text(&mut a, "sdb");
    key(&mut a, UiKey::Enter);
    assert_eq!(a.countdown_left(), Some(5));
    let t = said(&mut a);
    assert!(t.contains("Starting in 5 s") && t.contains("Nothing has been written yet."), "{t}");
    a.beat(2000);
    assert_eq!(a.countdown_left(), Some(3));
    assert!(mem.applied().is_empty());
    key(&mut a, UiKey::Esc);
    assert!(a.countdown_left().is_none());
    assert!(a.status_text().contains("Cancelled. Nothing was changed."));
    a.beat(10_000);
    assert!(mem.applied().is_empty(), "a cancelled window never fires");
    // tapping Cancel is the same
    ch(&mut a, 'd');
    text(&mut a, "sdb");
    key(&mut a, UiKey::Enter);
    tap(&mut a, "Cancel");
    assert!(a.countdown_left().is_none() && mem.applied().is_empty());
}

#[test]
fn the_end_of_the_cancel_window_starts_the_change() {
    let mem = MemDisks::new();
    let mut a = on_stick(&mem);
    a.set_cancel_window_ms(3000);
    ch(&mut a, 'a');
    ch(&mut a, 'r');
    // Rename: the label field is filled with the old label
    text(&mut a, "2");
    key(&mut a, UiKey::Enter);
    assert!(a.review_open());
    text(&mut a, "sdb1");
    key(&mut a, UiKey::Enter);
    assert!(a.countdown_left().is_some());
    a.beat(1000);
    a.beat(1000);
    assert!(mem.applied().is_empty());
    a.beat(1500);
    a.settle();
    assert_eq!(mem.applied().len(), 1);
    assert!(matches!(&mem.applied()[0].1, PartOp::Rename { number: 1, label } if label == "STICK2"));
    assert_eq!(mem.snapshot().disk("sdb").unwrap().parts[0].label, "STICK2");
}

#[test]
fn adding_formatting_resizing_and_a_new_table_go_through_their_forms() {
    let mem = MemDisks::new();
    let mut a = on_stick(&mem);
    ch(&mut a, 'a');
    // format: the label and the file system
    ch(&mut a, 'f');
    text(&mut a, "DATA");
    key(&mut a, UiKey::Enter);
    key(&mut a, UiKey::Enter);
    assert!(a.review_open());
    text(&mut a, "sdb");
    key(&mut a, UiKey::Enter);
    a.settle();
    assert!(matches!(&mem.applied()[0].1, PartOp::Format { number: 1, fs: FormatFs::Ext4, label } if label == "DATA"));
    // resize: a bad size stays in the form with the reason
    ch(&mut a, 'z');
    text(&mut a, "banana");
    key(&mut a, UiKey::Enter);
    assert!(a.in_form() && !a.review_open());
    assert!(said(&mut a).contains("is not a size"), "{}", said(&mut a));
    key(&mut a, UiKey::Esc);
    ch(&mut a, 'z');
    text(&mut a, "2 GB");
    key(&mut a, UiKey::Enter);
    assert!(a.review_open());
    key(&mut a, UiKey::Esc);
    assert!(!a.in_form());
    // a new table is offered with GPT first, and MBR is one Down away
    ch(&mut a, 'n');
    key(&mut a, UiKey::Enter);
    assert!(a.review_open());
    assert!(said(&mut a).contains("GPT"));
    key(&mut a, UiKey::Esc);
    // add a partition of 1 GB
    ch(&mut a, 'a');
    text(&mut a, "1 GB");
    for _ in 0..3 {
        key(&mut a, UiKey::Enter);
    }
    assert!(a.review_open());
    assert!(matches!(mem.asked().last().map(String::as_str), Some("plan_partition sdb add")));
}

#[test]
fn a_user_never_gets_the_manager_and_a_mounted_drive_is_refused_by_the_ports_own_rule() {
    let mem = MemDisks::new();
    let mut a = on_stick(&mem);
    ch(&mut a, 'm');
    a.settle();
    ch(&mut a, 'a');
    ch(&mut a, 'd');
    assert!(!a.review_open(), "a mounted drive cannot be changed");
    assert!(a.status_text().contains("is open at"), "{}", a.status_text());
}

#[test]
fn what_the_assistant_asked_for_opens_the_review_but_the_person_does_the_confirming() {
    let mem = MemDisks::new();
    let mut a = app(&mem);
    mem.set_format_request(FormatRequest::Format { part: "sdb1".into(), fs: FormatFs::Fat32, label: "SHARED".into() });
    a.beat(2000);
    a.beat(10);
    assert!(a.review_open());
    assert!(a.in_drive() && a.in_manager());
    let t = said(&mut a);
    assert!(t.contains("Format partition 1 as FAT32"), "{t}");
    assert!(mem.applied().is_empty(), "nothing is changed until the person types the name");
    // an ordinary account gets a sentence and no review
    let mem = MemDisks::new();
    mem.set_role(Role::User);
    let mut u = app(&mem);
    mem.set_format_request(FormatRequest::Resize { part: "sdb1".into(), bytes: 1 << 30 });
    u.beat(2000);
    u.beat(10);
    assert!(!u.review_open());
    assert!(u.status_text().contains("Only an administrator"), "{}", u.status_text());
}

#[test]
fn a_filesystem_without_a_partition_table_is_not_offered_partition_changes() {
    let mem = MemDisks::new();
    let mut raw = mem_disk("sdf", "Acme", "Raw", "RAW00001", 2_000_000_000, Transport::Usb, vec![mem_part("sdf", 0, Fs::Ext4, "RAW", 2_000_000_000)]);
    raw.table = Table::None;
    mem.plug(raw);
    let mut a = app(&mem);
    assert!(a.press_drive("Acme Raw"));
    ch(&mut a, 'a');
    ch(&mut a, 'f');
    assert!(a.status_text().contains("no partition table"), "{}", a.status_text());
    ch(&mut a, 'd');
    assert!(a.status_text().contains("no partition to delete"), "{}", a.status_text());
}

// ---- sizes

#[test]
fn sizes_are_parsed_in_plain_units() {
    use iyakki_ui_sdk::disks::parse_size;
    assert_eq!(parse_size("").unwrap(), None);
    assert_eq!(parse_size("8 GB").unwrap(), Some(8 * 1024 * 1024 * 1024));
    assert_eq!(parse_size("500mb").unwrap(), Some(500 * 1024 * 1024));
    assert_eq!(parse_size("2GiB").unwrap(), Some(2 * 1024 * 1024 * 1024));
    assert_eq!(parse_size("1.5 G").unwrap(), Some(1610612736));
    assert!(parse_size("banana").is_err() && parse_size("8 parsecs").is_err() && parse_size("0").is_err());
}

#[test]
fn id_title_hint_and_help_are_the_apps_own_words() {
    let a = DisksApp::empty();
    assert_eq!(a.id(), "disks");
    assert_eq!(a.title(), "Disks");
    assert_eq!(a.hint(), HINT);
    assert_eq!(a.help().len(), HELP.len());
    assert!(a.dock_status().is_none());
}

#[test]
fn a_host_without_the_engine_shows_the_empty_machine_and_never_panics_at_any_size() {
    for (_, w, h) in SIZES {
        let mut a = host_of(T::of(DisksApp::empty()), w, h);
        a.settle();
        let _ = a.record();
        let mut a = host_of(app(&MemDisks::with_encrypted()), w, h);
        a.press_drive("Acme Vault");
        for k in ['k', 'a', 'p'] {
            ch(&mut a, k);
            let _ = a.record();
            key(&mut a, UiKey::Esc);
            key(&mut a, UiKey::Esc);
        }
    }
    // a collapsed pane
    let mut a = host_of(app(&MemDisks::new()), 40, 40);
    let _ = a.record();
}

// ---- the rules every SDK app follows

#[test]
fn every_control_is_named_inside_the_pane_and_big_enough_at_every_size_and_text_size() {
    for (_, w, h) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                for stage in 0..3 {
                    let mem = MemDisks::with_encrypted();
                    let mut a = app(&mem);
                    match stage {
                        1 => {
                            a.press_drive("Acme Stick");
                        }
                        2 => {
                            a.press_drive("Acme Stick");
                            ch(&mut a, 'a');
                        }
                        _ => {}
                    }
                    let mut hst = host_of(a, w, h);
                    hst.h.touch = touch;
                    hst.h.text_scale = scale;
                    let l = hst.record();
                    let nodes = l.a11y();
                    assert!(nodes.iter().any(|n| n.name == "Close" || n.name == "Back"), "{w}x{h} x{scale} stage {stage}: {:?}", names_of(&l));
                    for n in nodes {
                        assert!(!n.name.is_empty(), "a control has no name at {w}x{h}, text x{scale}");
                        assert!(n.rect.x >= 0.0 && n.rect.y >= 0.0 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= h as f32 + 0.5, "`{}` leaves the pane at {w}x{h}, text x{scale}: {:?}", n.name, n.rect);
                        if touch && matches!(n.name.as_str(), "Close" | "Back" | "Open" | "Refresh" | "Mount") {
                            assert!(n.rect.h >= 44.0 - 0.5, "`{}` is {} high on touch at {w}x{h}", n.name, n.rect.h);
                        }
                    }
                }
            }
        }
    }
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
    for bad in ["rgb(", "rgba(", "std::fs", "std::process", "Command::new", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_tile", "iyakki_disks_model", "\"/proc", "\"/sys", "\"/dev"] {
        assert!(!code.contains(bad), "src/lib.rs contains `{bad}`: colours come from cx.colors(), the drives only through the port");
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
    assert!(manifest.contains(&format!("id = \"{ID}\"")) && manifest.contains("ports = [\"disks\"]"));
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
        golden(&format!("list-{name}"), &host_of(app(&MemDisks::with_encrypted()), w, h).record().to_text());
        let mut d = on_stick(&MemDisks::with_encrypted());
        d.settle();
        golden(&format!("drive-{name}"), &host_of(d, w, h).record().to_text());
        let mut m = on_stick(&MemDisks::new());
        ch(&mut m, 'a');
        golden(&format!("manager-{name}"), &host_of(m, w, h).record().to_text());
        let mut f = on_stick(&MemDisks::new());
        ch(&mut f, 'a');
        ch(&mut f, 'a');
        golden(&format!("addform-{name}"), &host_of(f, w, h).record().to_text());
        let mut r = on_stick(&MemDisks::new());
        ch(&mut r, 'a');
        ch(&mut r, 'd');
        golden(&format!("review-{name}"), &host_of(r, w, h).record().to_text());
        let mem = MemDisks::with_encrypted();
        let mut u = app(&mem);
        u.press_drive("Acme Vault");
        ch(&mut u, 'k');
        golden(&format!("unlock-{name}"), &host_of(u, w, h).record().to_text());
        let mut c = on_stick(&MemDisks::new());
        c.set_cancel_window_ms(5000);
        ch(&mut c, 'a');
        ch(&mut c, 'd');
        text(&mut c, "sdb");
        key(&mut c, UiKey::Enter);
        golden(&format!("countdown-{name}"), &host_of(c, w, h).record().to_text());
    }
}

#[test]
fn the_skins_change_the_drawing_not_the_controls_and_every_skin_fits_the_pane() {
    use iyakki_ui_sdk::look::Chrome;
    use iyakki_ui_sdk::skin;
    let base = Look::default();
    let mut frames = Vec::new();
    for chrome in [Chrome::Classic, Chrome::Futuristic, Chrome::Material] {
        let mem = MemDisks::with_encrypted();
        let mut a = on_stick(&mem);
        let look = skin::compose(&base, &base.theme, chrome);
        let mut h = Host::new(std::mem::replace(&mut *a, DisksApp::empty()), Look { motion: iyakki_ui_sdk::look::Motion::Reduced, ..look }, Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
        h.resize(800.0, 480.0);
        let l = h.record();
        for n in l.a11y() {
            assert!(n.rect.x >= 0.0 && n.rect.x + n.rect.w <= 800.5 && n.rect.y + n.rect.h <= 480.5, "{chrome:?}: `{}` leaves the pane", n.name);
        }
        golden(&format!("drive-skin-{chrome:?}"), &l.to_text());
        frames.push((names_of(&l), l.to_text()));
    }
    assert_eq!(frames[0].0, frames[1].0, "the same controls under every skin");
    assert_eq!(frames[0].0, frames[2].0);
    assert_ne!(frames[0].1, frames[2].1, "Material draws differently");
}

// ---- the shared scroll harness over a long list of drives

/// F-SDK-740 (lane LD): a finger drags the long drive list, and the last drive can be reached.
#[test]
fn a_finger_drag_scrolls_the_drive_list_and_the_last_drive_can_be_reached() {
    use iyakki_ui_sdk::scrolltest::{check, finger_to_end, Probe, Touch};
    let mem = MemDisks::new();
    for i in 0..60 {
        let n = format!("sd{}{}", (b'g' + (i / 26) as u8) as char, (b'a' + (i % 26) as u8) as char);
        mem.plug(mem_disk(&n, "Acme", &format!("Stick {i}"), &format!("SERIAL{i:04}"), 4_000_000_000, Transport::Usb, vec![mem_part(&format!("{n}1"), 1, Fs::Fat32, "S", 4_000_000_000)]));
    }
    let mut a = app(&mem);
    a.settle();
    let mut h = host_of(a, 360, 740);
    h.record();
    let area = h.list_area();
    let s = check(&mut h.h, &Probe::new("the drive list", area)).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(s.touch, Touch::Dragged, "the drive list takes the finger's drags");
    let n = finger_to_end(&mut h.h, &Probe::new("the drive list", area), "Stick 59").unwrap_or_else(|e| panic!("{e}"));
    assert!(n > 1, "{n}");
}

#[test]
fn a_long_list_of_drives_scrolls_by_wheel_trackpad_finger_and_keys() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mem = MemDisks::new();
    for i in 0..60 {
        let n = format!("sd{}{}", (b'g' + (i / 26) as u8) as char, (b'a' + (i % 26) as u8) as char);
        mem.plug(mem_disk(&n, "Acme", &format!("Stick {i}"), &format!("SERIAL{i:04}"), 4_000_000_000, Transport::Usb, vec![mem_part(&format!("{n}1"), 1, Fs::Fat32, "S", 4_000_000_000)]));
    }
    let mut a = app(&mem);
    a.settle();
    let mut h = host_of(a, 360, 740);
    h.record();
    let area = h.list_area();
    let s = check(&mut h.h, &Probe::new("the drive list", area).with_keys()).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end >= 1, "{s:?}");
}

#[test]
fn a_drive_with_many_partitions_scrolls_its_partition_list() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mem = MemDisks::new();
    let parts: Vec<_> = (1..=40).map(|n| mem_part(&format!("sdx{n}"), n, Fs::Ext4, &format!("P{n}"), 100_000_000)).collect();
    mem.plug(mem_disk("sdx", "Acme", "Many", "MANY0001", 8_000_000_000, Transport::Usb, parts));
    let mut a = app(&mem);
    assert!(a.press_drive("Acme Many"));
    let mut h = host_of(a, 360, 740);
    h.record();
    let area = h.list_area();
    let s = check(&mut h.h, &Probe::new("the partition list", area).with_keys()).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end >= 1, "{s:?}");
}

#[test]
fn the_port_trait_is_object_safe_and_the_made_up_machine_refuses_a_second_job() {
    let mut p: Box<dyn DisksPort> = Box::new(MemDisks::new());
    p.job_start("one", iyakki_ui_sdk::disks::Job::Eject { disk: "sdb".into() }).unwrap();
    assert!(p.job_start("two", iyakki_ui_sdk::disks::Job::Eject { disk: "sdb".into() }).is_err());
    assert!(p.job_poll().is_some() && p.job_poll().is_none());
}

// ---- the assistant's tools

#[test]
fn the_tools_mount_unmount_and_eject_ask_and_do_what_the_buttons_do() {
    let specs = super::tool_specs();
    let names: Vec<(String, bool)> = specs.iter().map(|t| (t.name.clone(), t.ask)).collect();
    assert_eq!(names, vec![("disks_mount".to_string(), true), ("disks_unmount".to_string(), true), ("disks_eject".to_string(), true), ("disks_attach".to_string(), true)]);
    let mem = MemDisks::new();
    let mut a = app(&mem);
    let r = a.run_tool("disks_mount", r#"{"partition":"sdb1"}"#).unwrap();
    assert!(r.contains("Opening the drive"), "{r}");
    a.settle();
    assert_eq!(mem.snapshot().disk("sdb").unwrap().parts[0].mountpoints, vec!["/home/ada/media/STICK".to_string()]);
    a.run_tool("disks_unmount", r#"{"partition":"sdb1"}"#).unwrap();
    a.settle();
    assert!(mem.snapshot().disk("sdb").unwrap().parts[0].mountpoints.is_empty());
    a.run_tool("disks_eject", r#"{"drive":"sdb"}"#).unwrap();
    a.settle();
    assert!(mem.snapshot().disk("sdb").is_none());
    let audit: Vec<String> = mem.audit().into_iter().map(|(w, _)| w).collect();
    assert_eq!(audit, vec!["disks.mount", "disks.unmount", "disks.eject"]);
}

#[test]
fn the_tools_refuse_the_system_drive_unknown_names_a_busy_port_and_other_tools() {
    let mem = MemDisks::new();
    let mut a = app(&mem);
    let sys = mem.snapshot().disks.iter().find(|d| d.system).map(|d| d.name.clone()).unwrap();
    let e = a.run_tool("disks_eject", &format!(r#"{{"drive":"{sys}"}}"#)).unwrap_err();
    assert!(e.contains("never ejected"), "{e}");
    assert!(!mem.asked().iter().any(|s| s.starts_with("job:Eject")));
    assert!(a.run_tool("disks_mount", r#"{"partition":"nope9"}"#).unwrap_err().contains("not a partition"));
    assert!(a.run_tool("disks_eject", r#"{"drive":"zzz"}"#).unwrap_err().contains("not a drive"));
    assert!(a.run_tool("disks_mount", "{}").unwrap_err().contains("needed"));
    assert!(a.run_tool("disks_format", "{}").unwrap_err().contains("no tool"));
    mem.hold_jobs(true);
    a.run_tool("disks_mount", r#"{"partition":"sdb1"}"#).unwrap();
    assert!(a.run_tool("disks_unmount", r#"{"partition":"sdb1"}"#).unwrap_err().contains("Wait"));
}

#[test]
fn a_guest_gets_the_sentence_of_the_rule_from_a_tool() {
    let mem = MemDisks::new();
    mem.set_role(Role::Guest);
    let mut a = app(&mem);
    let e = a.run_tool("disks_mount", r#"{"partition":"sdb1"}"#).unwrap_err();
    assert!(e.contains("Guests cannot use drives"), "{e}");
    assert!(!mem.asked().iter().any(|s| s.starts_with("job:")));
}

/// F-SDK-7495 (F-SDK-284): the keyboard walk reaches every button and tab of DISKS. The key decision: the screen uses no Tab key of its own and
/// the walk is not offered while a text field is in focus, so its own letter and Enter keys still work. Added with the `wants_walk` line in `lib.rs`;
/// remove both together.
#[test]
fn the_keyboard_walk_reaches_every_button_and_tab() {
    let mem = MemDisks::new();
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

// ---- F-SDK-2464 in the app: the attach card waits for the person's choice, a choice goes through the port, and an unplug is said.
// Written test first (TDD-RULE.md): the first run failed on these asserts before `waiting_card` and `answer_attach` did anything.

/// A USB stick with one FAT32 partition, made up.
fn stick_sdc() -> iyakki_ui_sdk::disks::Disk {
    mem_disk("sdc", "Acme", "Card", "CARD0001", 32_000_000_000, Transport::Usb, vec![mem_part("sdc1", 1, Fs::Fat32, "CARD", 32_000_000_000)])
}

#[test]
fn a_usb_stick_with_a_file_system_gets_a_card_the_screen_can_answer() {
    let mem = MemDisks::new();
    let mut a = app(&mem);
    mem.plug(stick_sdc());
    a.settle();
    let card = a.waiting_card().expect("a new USB drive waits for a choice");
    assert_eq!(card.disk, "sdc");
    assert!(a.status_text().contains("USB drive connected"), "{}", a.status_text());
}

#[test]
fn mount_and_open_on_the_card_mounts_read_only_through_the_port_and_the_card_goes() {
    let mem = MemDisks::new();
    let mut a = app(&mem);
    mem.plug(stick_sdc());
    a.settle();
    a.answer_attach(AttachChoice::MountAndOpen).expect("the card answers");
    assert!(a.waiting_card().is_none(), "the card is gone once answered");
    assert!(a.status_text().contains("read only"), "{}", a.status_text());
    a.settle();
    assert!(mem.asked().contains(&"job:Mount sdc1".to_string()), "{:?}", mem.asked());
}

#[test]
fn ignore_on_the_card_mounts_nothing() {
    let mem = MemDisks::new();
    let mut a = app(&mem);
    mem.plug(stick_sdc());
    a.settle();
    a.answer_attach(AttachChoice::Ignore).expect("ignore answers");
    a.settle();
    assert!(a.waiting_card().is_none());
    assert!(!mem.asked().iter().any(|s| s.starts_with("job:Mount")), "{:?}", mem.asked());
}

#[test]
fn an_answer_with_no_card_waiting_is_refused_with_a_sentence() {
    let mem = MemDisks::new();
    let mut a = app(&mem);
    let e = a.answer_attach(AttachChoice::MountOnly).unwrap_err();
    assert!(e.contains("No drive"), "{e}");
}

#[test]
fn an_unplug_of_an_open_stick_is_said_as_closed_and_its_card_goes() {
    let mem = MemDisks::new();
    let mut a = app(&mem);
    mem.plug(stick_sdc());
    a.settle();
    a.answer_attach(AttachChoice::MountAndOpen).expect("the card answers");
    a.settle();
    mem.unplug("sdc");
    a.settle();
    assert!(a.status_text().contains("unplugged while it was open"), "{}", a.status_text());
    assert!(a.waiting_card().is_none());
}

// ---- F-SDK-2500: the attach card drawn on the screen as a dialog, answered by a tap, a key or the chat tool, and "Mount and open" handing the folder to Files.
// Written test first (TDD-RULE.md).

fn plugged(mem: &MemDisks) -> T {
    let mut a = app(mem);
    mem.plug(stick_sdc());
    a.settle();
    a
}

#[test]
fn the_attach_card_is_drawn_with_the_drive_in_words_and_the_three_choices() {
    let mem = MemDisks::new();
    let mut a = plugged(&mem);
    let words = said(&mut a);
    assert!(words.contains("Acme Card"), "the card names the drive: {words}");
    assert!(words.contains("FAT32"), "the card says the file system: {words}");
    for b in ["Mount and open", "Mount only", "Ignore"] {
        assert!(has(&mut a, b), "no button `{b}`: {:?}", names_of(&a.record()));
    }
}

#[test]
fn tapping_mount_and_open_mounts_read_only_and_hands_the_folder_to_files_once_it_is_mounted() {
    let mem = MemDisks::new();
    let mut a = plugged(&mem);
    tap(&mut a, "Mount and open");
    a.settle();
    a.settle();
    assert!(mem.asked().contains(&"job:Mount sdc1".to_string()), "{:?}", mem.asked());
    let opened = mem.opened_in_files();
    assert_eq!(opened.len(), 1, "Files is asked once for the folder: {opened:?}");
    assert!(opened[0].contains("sdc1") || opened[0].starts_with('/'), "{opened:?}");
    assert!(a.waiting_card().is_none());
}

#[test]
fn mount_only_does_not_open_files_and_ignore_and_escape_mount_nothing() {
    let mem = MemDisks::new();
    let mut a = plugged(&mem);
    tap(&mut a, "Mount only");
    a.settle();
    a.settle();
    assert!(mem.asked().contains(&"job:Mount sdc1".to_string()));
    assert!(mem.opened_in_files().is_empty(), "no window for Mount only");
    let mem2 = MemDisks::new();
    let mut b = plugged(&mem2);
    tap(&mut b, "Ignore");
    b.settle();
    assert!(b.waiting_card().is_none() && !mem2.asked().iter().any(|s| s.starts_with("job:Mount")));
    let mem3 = MemDisks::new();
    let mut c = plugged(&mem3);
    key(&mut c, UiKey::Esc);
    c.settle();
    assert!(c.waiting_card().is_none(), "Esc is Ignore");
    assert!(!mem3.asked().iter().any(|s| s.starts_with("job:Mount")), "{:?}", mem3.asked());
}

#[test]
fn a_failed_mount_does_not_open_files() {
    let mem = MemDisks::new();
    let mut a = plugged(&mem);
    mem.unplug("sdc");
    a.settle();
    assert!(a.waiting_card().is_none());
    assert!(mem.opened_in_files().is_empty());
}

#[test]
fn the_chat_tool_answers_the_card_and_asks_like_the_buttons() {
    assert!(super::tool_specs().iter().any(|t| t.name == "disks_attach"), "a tool for the attach card");
    let mem = MemDisks::new();
    let mut a = plugged(&mem);
    let e = a.run_tool("disks_attach", r#"{"choice":"format everything"}"#).unwrap_err();
    assert!(e.contains("mount_and_open"), "the refusal lists the choices: {e}");
    let said = a.run_tool("disks_attach", r#"{"choice":"mount_only"}"#).unwrap();
    assert!(said.contains("read only"), "{said}");
    a.settle();
    assert!(mem.asked().contains(&"job:Mount sdc1".to_string()));
    let none = a.run_tool("disks_attach", r#"{"choice":"ignore"}"#).unwrap_err();
    assert!(none.contains("No drive"), "{none}");
}

#[test]
fn the_card_fits_three_sizes_at_text_one_and_three_and_every_button_is_big_enough() {
    for (_n, w, h) in SIZES {
        for scale in [1.0f32, 3.0] {
            let mem = MemDisks::new();
            let mut hst = host_of(plugged(&mem), w, h);
            hst.h.touch = true;
            hst.h.text_scale = scale;
            let l = hst.record();
            let nodes = l.a11y();
            for b in ["Mount and open", "Mount only", "Ignore"] {
                let n = nodes.iter().find(|n| n.name == b).unwrap_or_else(|| panic!("no `{b}` at {w}x{h} x{scale}: {:?}", names_of(&l)));
                assert!(n.rect.h >= 44.0 - 0.5, "`{b}` is {} high at {w}x{h} x{scale}", n.rect.h);
                assert!(n.rect.x >= 0.0 && n.rect.y >= 0.0 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= h as f32 + 0.5, "`{b}` leaves the pane at {w}x{h} x{scale}: {:?}", n.rect);
            }
        }
    }
}

/// F-SDK-811a: a dialog the app keeps is ticked with the host clock at the foot of the page too (the Properties card is drawn by `finish`, which has no
/// `cx`): the first frame is partway in, and a later one is whole.
#[test]
fn the_properties_card_fades_in_with_the_host_clock() {
    let mem = MemDisks::new();
    let mut a = on_stick(&mem);
    a.h.set_look(Look { motion: iyakki_ui_sdk::look::Motion::Full, ..Look::default() });
    tap(&mut a, "Properties");
    a.beat(1000);
    let first = a.record();
    a.beat(10_000);
    let later = a.record();
    assert!(first != later, "the first frame of the card was drawn whole: it was never ticked");
}

/// F-SDK-811a: with reduced motion there is no entry to see: the Properties card is whole in the first frame and the same later.
#[test]
fn with_reduced_motion_the_properties_card_is_whole_in_the_first_frame() {
    let mem = MemDisks::new();
    let mut a = on_stick(&mem);
    a.h.set_look(Look { motion: iyakki_ui_sdk::look::Motion::Reduced, ..Look::default() });
    tap(&mut a, "Properties");
    a.beat(1000);
    let first = a.record();
    a.beat(10_000);
    let later = a.record();
    assert!(first == later, "the card was still moving under reduced motion");
}

// ---- F-SDK-9581: the shell is asked to open Files at the mounted folder (the app's `take_request`), once, in a sentence.
// Written test first (TDD-RULE.md).

#[test]
fn mount_and_open_asks_the_shell_for_files_at_the_folder_once_and_says_so() {
    let mem = MemDisks::new();
    let mut a = plugged(&mem);
    tap(&mut a, "Mount and open");
    a.settle();
    a.settle();
    let folder = mem.opened_in_files().pop().expect("Files was asked for the folder");
    assert_eq!(UiApp::take_request(&mut a.h.app), Some(("files".to_string(), format!("folder:{folder}"))), "the shell is asked for Files at the folder");
    assert_eq!(UiApp::take_request(&mut a.h.app), None, "a request is handed over once");
    assert!(a.status_text().contains("Opened"), "{}", a.status_text());
}

#[test]
fn mount_only_asks_the_shell_for_nothing() {
    let mem = MemDisks::new();
    let mut a = plugged(&mem);
    tap(&mut a, "Mount only");
    a.settle();
    a.settle();
    assert_eq!(UiApp::take_request(&mut a.h.app), None);
}
