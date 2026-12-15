//! F-SDK-9965 (written FIRST): the core's "picked file" door. An app that needs one file of the person's holds no folder of the home: the shell's chooser tells the core what the person chose
//! (`pick_grant`), the core keeps the path, and the app takes the text or the bytes ONCE (`pick_take_*`). These run the trait's own rules over the made-up home (the rules are defaults of the
//! `Files` facet, so the real core in `iyakki-agent` inherits the same ones).

use iyakki_core_api::files::{PickedInfo, PICK_TTL};
use iyakki_core_api::Core;
use iyakki_core_fake::FakeCore;

fn rig() -> FakeCore {
    let core = FakeCore::new();
    let t = core.file_tree_fake();
    t.put_file("amy", "Documents/story.txt", "once upon a time");
    t.put_file("amy", "Documents/other.txt", "not chosen");
    t.put_file("amy", ".secret/key.txt", "hidden");
    t.put_file("bob", "Documents/story.txt", "bob's story");
    t.put_bytes("amy", "Pictures/p.bin", &[1, 2, 3]);
    core
}

#[test]
fn an_app_cannot_take_a_file_the_person_did_not_pick() {
    let core = rig();
    let f = core.files();
    assert_eq!(f.pick_info("amy", "voice"), Ok(None));
    let e = f.pick_take_text("amy", "voice", 1000).unwrap_err();
    assert!(e.contains("no file was chosen"), "{e}");
    // another file in the same folder is not reachable through the ticket
    f.pick_grant("amy", "voice", "Documents/story.txt").unwrap();
    assert_eq!(f.pick_take_text("amy", "voice", 1000).unwrap().text, "once upon a time");
}

#[test]
fn a_picked_file_reads_once_and_the_ticket_is_then_gone() {
    let core = rig();
    let f = core.files();
    let info = f.pick_grant("amy", "voice", "Documents/story.txt").unwrap();
    assert_eq!(info, PickedInfo { name: "story.txt".into(), size: 16 });
    assert_eq!(f.pick_info("amy", "voice"), Ok(Some(info.clone())), "looking does not use it up");
    let got = f.pick_take_text("amy", "voice", 1000).unwrap();
    assert_eq!((got.name.as_str(), got.text.as_str()), ("story.txt", "once upon a time"));
    assert!(f.pick_take_text("amy", "voice", 1000).is_err(), "the second read is refused");
    assert_eq!(f.pick_info("amy", "voice"), Ok(None));
}

#[test]
fn a_refused_read_uses_the_ticket_up_too_and_bytes_work_the_same_way() {
    let core = rig();
    let f = core.files();
    f.pick_grant("amy", "voice", "Documents/story.txt").unwrap();
    assert!(f.pick_take_text("amy", "voice", 3).is_err(), "too big for the limit the app gave");
    assert!(f.pick_take_text("amy", "voice", 1000).is_err(), "the ticket went with the refusal: the person chooses again");
    f.pick_grant("amy", "voice", "Pictures/p.bin").unwrap();
    let b = f.pick_take_bytes("amy", "voice", 100).unwrap();
    assert_eq!((b.name.as_str(), b.bytes.as_slice()), ("p.bin", &[1u8, 2, 3][..]));
    assert!(f.pick_take_bytes("amy", "voice", 100).is_err());
}

#[test]
fn a_ticket_belongs_to_one_person_and_one_app() {
    let core = rig();
    let f = core.files();
    f.pick_grant("amy", "voice", "Documents/story.txt").unwrap();
    assert!(f.pick_take_text("amy", "sample", 1000).is_err(), "another app cannot take it");
    assert!(f.pick_take_text("bob", "voice", 1000).is_err(), "another person cannot take it");
    assert_eq!(f.pick_info("bob", "voice"), Ok(None));
    assert_eq!(f.pick_take_text("amy", "voice", 1000).unwrap().text, "once upon a time");
    // bob's own choice reads bob's file, not amy's
    f.pick_grant("bob", "voice", "Documents/story.txt").unwrap();
    assert_eq!(f.pick_take_text("bob", "voice", 1000).unwrap().text, "bob's story");
}

#[test]
fn only_a_plain_file_of_the_home_can_be_picked() {
    let core = rig();
    let f = core.files();
    for bad in ["", "Documents", "../etc/passwd", "/etc/passwd", "Documents/../../x", ".secret/key.txt", "Documents/none.txt", "Documents//story.txt"] {
        assert!(f.pick_grant("amy", "voice", bad).is_err(), "{bad:?} must be refused");
    }
    assert_eq!(f.pick_info("amy", "voice"), Ok(None), "a refused choice leaves no ticket");
    for app in ["", "../x", ".hidden", "a b", &"x".repeat(65)] {
        assert!(f.pick_grant("amy", app, "Documents/story.txt").is_err(), "app {app:?}");
    }
}

#[test]
fn a_new_choice_replaces_the_old_one() {
    let core = rig();
    let f = core.files();
    f.pick_grant("amy", "voice", "Documents/story.txt").unwrap();
    f.pick_grant("amy", "voice", "Documents/other.txt").unwrap();
    assert_eq!(f.pick_take_text("amy", "voice", 1000).unwrap().text, "not chosen");
    assert!(f.pick_take_text("amy", "voice", 1000).is_err());
}

#[test]
fn a_core_with_no_files_says_so_and_a_ticket_has_a_lifetime() {
    let none = iyakki_core_api::files::NoFiles;
    use iyakki_core_api::Files;
    assert!(none.pick_grant("amy", "voice", "a.txt").unwrap_err().contains("no file browser"));
    assert!(none.pick_take_text("amy", "voice", 10).is_err() && none.pick_info("amy", "voice").is_err());
    assert!(PICK_TTL.as_secs() >= 60 && PICK_TTL.as_secs() <= 3600, "a choice is kept minutes, not forever");
}
