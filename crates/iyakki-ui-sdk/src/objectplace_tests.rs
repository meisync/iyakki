//! F-SDK-5902: the object storage (S3) place of the Files app over an `ObjectPort`, tested on the in-memory `MemObjects`: the consent card first, one level of
//! "folders" read from key prefixes, a write that never replaces without being told, a share link only after a question, an upload in pieces that resumes, and
//! a details block that names the bucket and no key.

use super::objectplace::{MemObjects, ObjectPlace};
use super::places::{PlaceConnector, PlaceError, PlaceKind, PlaceState};

fn place() -> ObjectPlace {
    let mut mem = MemObjects::new("photos");
    mem.put_object("2026/a.jpg", b"AAAA");
    mem.put_object("2026/b.jpg", b"BB");
    mem.put_object("top.txt", b"top");
    ObjectPlace::new("s3-photos", "Photos bucket", Box::new(mem))
}

fn ready() -> ObjectPlace {
    let mut p = place();
    p.grant().unwrap();
    p
}

#[test]
fn nothing_is_listed_or_read_before_the_person_says_yes_on_the_card() {
    let mut p = place();
    assert_eq!(p.place().kind, PlaceKind::Object);
    match p.place().state {
        PlaceState::NeedsConsent(card) => assert!(card.contains("Photos bucket") && card.contains("sign"), "{card}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(p.list("").unwrap_err(), PlaceError::NotAllowed);
    assert_eq!(p.read("top.txt").unwrap_err(), PlaceError::NotAllowed);
    p.grant().unwrap();
    assert_eq!(p.place().state, PlaceState::Ready);
    p.sign_out();
    assert_eq!(p.list("").unwrap_err(), PlaceError::NotAllowed);
}

#[test]
fn prefixes_are_folders_one_level_at_a_time_folders_first() {
    let mut p = ready();
    let top = p.list("").unwrap();
    let names: Vec<(String, bool)> = top.entries.iter().map(|e| (e.name.clone(), e.is_dir)).collect();
    assert_eq!(names, vec![("2026".to_string(), true), ("top.txt".to_string(), false)]);
    let inner = p.list("2026").unwrap();
    assert_eq!(inner.entries.iter().map(|e| (e.name.as_str(), e.size)).collect::<Vec<_>>(), vec![("a.jpg", 4), ("b.jpg", 2)]);
    assert_eq!(p.list("../x").unwrap_err(), PlaceError::Refused("That path is not allowed.".into()));
}

#[test]
fn a_write_does_not_replace_unless_told_and_a_read_gives_the_bytes_back() {
    let mut p = ready();
    p.write("new.txt", b"hello", false).unwrap();
    assert_eq!(p.read("new.txt").unwrap(), b"hello");
    assert_eq!(p.write("new.txt", b"again", false).unwrap_err(), PlaceError::Exists);
    p.write("new.txt", b"again", true).unwrap();
    assert_eq!(p.read("new.txt").unwrap(), b"again");
    assert_eq!(p.read("nope").unwrap_err(), PlaceError::NotFound);
}

#[test]
fn a_folder_is_a_marker_key_and_a_delete_takes_a_key_away() {
    let mut p = ready();
    p.make_dir("docs").unwrap();
    assert!(p.list("").unwrap().entries.iter().any(|e| e.name == "docs" && e.is_dir));
    p.delete("top.txt").unwrap();
    assert!(!p.list("").unwrap().entries.iter().any(|e| e.name == "top.txt"));
    assert_eq!(p.delete("top.txt").unwrap_err(), PlaceError::NotFound);
}

#[test]
fn a_share_link_asks_first_names_the_time_and_is_made_only_for_a_yes() {
    let mut p = ready();
    let (call, card) = p.share_ask("top.txt").unwrap().expect("a question");
    assert!(card.contains("top.txt") && card.contains("nyone") && card.contains("hour"), "{card}");
    assert_eq!(p.share_answer(&call, false).unwrap(), None, "a no makes no link");
    let (call, _) = p.share_ask("top.txt").unwrap().unwrap();
    let url = p.share_answer(&call, true).unwrap().expect("a link");
    assert!(url.contains("top.txt") && url.contains("expires"), "{url}");
    assert!(p.share_ask("missing").is_err());
}

#[test]
fn an_upload_in_pieces_resumes_from_where_it_stopped_and_shows_up_only_when_finished() {
    let mut p = ready();
    let s = p.upload_begin("big.bin", 6, false).unwrap();
    assert_eq!(p.upload_chunk(&s, 0, b"abc").unwrap(), 3);
    assert_eq!(p.upload_chunk(&s, 0, b"abc").unwrap_err(), PlaceError::WrongOffset(3));
    assert_eq!(p.upload_next(&s).unwrap(), 3);
    assert!(p.read("big.bin").is_err(), "nothing appears before the last byte");
    assert_eq!(p.upload_chunk(&s, 3, b"def").unwrap(), 6);
    p.upload_finish(&s).unwrap();
    assert_eq!(p.read("big.bin").unwrap(), b"abcdef");
    assert_eq!(p.upload_begin("big.bin", 1, false).unwrap_err(), PlaceError::Exists);
}

#[test]
fn the_details_name_the_bucket_and_never_a_key_and_an_offline_store_says_why() {
    let mut p = ready();
    let d = p.details().join(" ");
    assert!(d.contains("photos"), "{d}");
    assert!(!d.to_lowercase().contains("secret"), "{d}");
    let mut off = ObjectPlace::new("s3-x", "X", Box::new(MemObjects::offline("photos", "The storage did not answer: connection refused.")));
    off.grant().unwrap();
    assert_eq!(off.list("").unwrap_err(), PlaceError::Refused("The storage did not answer: connection refused.".into()));
}
