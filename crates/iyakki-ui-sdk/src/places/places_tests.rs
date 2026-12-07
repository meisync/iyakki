//! Tests of the places model and the connector contract on the made-up drive (F-SDK-5900 first slices, F-SDK-5901). Real vendor drives are parked: these run the contract,
//! not a provider. To remove: delete this file with `places.rs`.

use super::*;
use crate::files::MemFiles;

fn places() -> Places {
    let mut own = MemFiles::new();
    own.put("Documents/a.txt", "hello");
    let mut p = Places::new(Box::new(own));
    assert!(p.add(Box::new(MemDrive::new("drive-a", "Example Drive"))));
    p
}

#[test]
fn the_list_has_the_persons_own_files_first_then_each_connector_and_a_second_with_the_same_id_is_refused() {
    let mut p = places();
    let l = p.list();
    assert_eq!((l[0].id.as_str(), l[0].kind, l[0].state.clone()), ("own", PlaceKind::Own, PlaceState::Ready));
    assert_eq!((l[1].id.as_str(), l[1].kind), ("drive-a", PlaceKind::Drive));
    assert!(matches!(&l[1].state, PlaceState::NeedsConsent(c) if c.contains("Example Drive") && c.contains("share links")), "the card names what the app may reach");
    assert!(!p.add(Box::new(MemDrive::new("drive-a", "Again"))), "an id used twice is refused");
    assert!(!p.add(Box::new(MemDrive::new("own", "Sneaky"))), "nothing can take the id of the own files");
}

#[test]
fn the_own_files_open_through_the_files_port_and_a_place_not_allowed_is_never_called() {
    let mut p = places();
    let d = p.open("own", "Documents").unwrap();
    assert_eq!(d.entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["a.txt"]);
    assert_eq!(p.open("drive-a", ""), Err(PlaceError::NotAllowed), "before the person consented nothing is listed");
    assert!(p.ready("drive-a").is_err());
    assert_eq!(p.open("nope", ""), Err(PlaceError::NotFound));
    assert!(matches!(p.open("own", "../etc"), Err(PlaceError::Refused(_))), "a path that walks out is refused before any port is asked");
    p.grant("drive-a").unwrap();
    assert_eq!(p.list()[1].state, PlaceState::Ready);
    assert!(p.open("drive-a", "").unwrap().entries.is_empty());
}

#[test]
fn a_drive_lists_reads_writes_makes_folders_shares_and_deletes_and_asks_before_it_replaces() {
    let mut d = MemDrive::new("d", "Drive");
    assert_eq!(d.list(""), Err(PlaceError::NotAllowed));
    d.grant().unwrap();
    d.write("Trips/rome.txt", b"pasta", false).unwrap();
    d.make_dir("Empty").unwrap();
    let top = d.list("").unwrap();
    assert_eq!(top.entries.iter().map(|e| (e.name.as_str(), e.is_dir)).collect::<Vec<_>>(), [("Empty", true), ("Trips", true)], "folders first, sorted");
    assert_eq!(d.read("Trips/rome.txt").unwrap(), b"pasta");
    assert_eq!(d.write("Trips/rome.txt", b"x", false), Err(PlaceError::Exists), "a replace is asked for");
    d.write("Trips/rome.txt", b"more pasta", true).unwrap();
    assert_eq!(d.bytes_of("Trips/rome.txt").unwrap(), b"more pasta");
    assert!(d.share_link("Trips/rome.txt").unwrap().contains("Trips/rome.txt"));
    assert_eq!(d.share_link("missing"), Err(PlaceError::NotFound));
    d.delete("Trips").unwrap();
    assert_eq!(d.read("Trips/rome.txt"), Err(PlaceError::NotFound), "a folder takes what is below it");
    assert!(matches!(d.write("../x", b"", false), Err(PlaceError::Refused(_))) && matches!(d.make_dir("a//b"), Err(PlaceError::Refused(_))));
}

#[test]
fn a_large_file_goes_up_in_chunks_in_order_and_a_cut_upload_resumes_where_it_stopped() {
    let mut d = MemDrive::new("d", "Drive");
    d.max_chunk = 4;
    d.grant().unwrap();
    let s = d.upload_begin("big.bin", 10, false).unwrap();
    assert_eq!(d.upload_chunk(&s, 0, b"0123").unwrap(), 4);
    // the link broke and the app lost count: it asks where to continue
    assert_eq!(d.upload_chunk(&s, 8, b"89"), Err(PlaceError::WrongOffset(4)), "a chunk out of order says where the next one belongs");
    assert_eq!(d.upload_next(&s).unwrap(), 4);
    assert!(matches!(d.upload_chunk(&s, 4, b"456789"), Err(PlaceError::Refused(_))), "a chunk over the limit is refused");
    assert!(d.upload_finish(&s).is_err() && d.bytes_of("big.bin").is_none(), "no file appears before every byte arrived");
    assert_eq!(d.upload_chunk(&s, 4, b"4567").unwrap(), 8);
    assert_eq!(d.upload_chunk(&s, 8, b"89").unwrap(), 10);
    assert!(matches!(d.upload_chunk(&s, 10, b"x"), Err(PlaceError::Refused(_))), "more than announced is refused");
    d.upload_finish(&s).unwrap();
    assert_eq!(d.bytes_of("big.bin").unwrap(), b"0123456789");
    assert_eq!(d.upload_begin("big.bin", 1, false), Err(PlaceError::Exists));
}

#[test]
fn signing_out_closes_the_place_and_drops_the_uploads_in_flight() {
    let mut d = MemDrive::new("d", "Drive");
    d.grant().unwrap();
    let s = d.upload_begin("a", 3, false).unwrap();
    d.sign_out();
    assert_eq!(d.place().state, PlaceState::NeedsConsent(d.consent_card()));
    assert_eq!(d.upload_next(&s), Err(PlaceError::NotAllowed));
    d.grant().unwrap();
    assert_eq!(d.upload_next(&s), Err(PlaceError::NotFound), "the upload did not survive the sign-out");
}

/// F-SDK-9910: a connector that needs no sign-in page, share card, details or switches answers the additive defaults, so the made-up drive and every older place stay as they were.
#[test]
fn a_place_without_a_sign_in_page_answers_the_vendor_defaults_quietly() {
    let mut d = MemDrive::new("drive-a", "Example Drive");
    d.put("a.txt", b"x");
    assert_eq!(d.sign_in_address(), None);
    assert_eq!(d.poll_sign_in(), None);
    d.sign_in_cancel();
    assert_eq!(d.share_ask("a.txt").unwrap(), None, "no question of its own: the link is made at once, as before");
    assert_eq!(d.share_answer("c", true).unwrap_err(), PlaceError::Unavailable);
    assert!(d.details().is_empty());
    assert_eq!(d.switch("share", true).unwrap_err(), PlaceError::Unavailable);
    assert!(d.remove().is_none());
    d.grant().unwrap();
    assert_eq!(d.delete_words("a.txt").unwrap(), "Deleted a.txt.");
    let mut p = Places::new(Box::new(MemFiles::new()));
    p.add(Box::new(MemDrive::new("drive-b", "B")));
    assert_eq!(p.sign_in_address("drive-b"), None);
    assert!(p.details("drive-b").is_empty());
    assert!(p.remove("drive-b").is_none());
    assert!(p.share_ask("drive-b", "x").is_err(), "a place that is not ready is not asked");
}

// ---- F-SDK-9950a / b: rename, move inside a place, and a read in ranges on the made-up drive (written before the code)

#[test]
fn a_drive_renames_and_moves_inside_itself_and_refuses_a_name_that_is_taken_or_a_folder_into_itself() {
    let mut d = MemDrive::new("d", "Drive");
    d.grant().unwrap();
    d.write("Docs/a.txt", b"x", false).unwrap();
    d.write("Docs/taken.txt", b"y", false).unwrap();
    d.make_dir("Archive").unwrap();
    assert!(d.renames());
    assert!(d.rename("Docs/a.txt", "b.txt").unwrap().contains("Renamed Docs/a.txt to b.txt"));
    assert_eq!(d.bytes_of("Docs/b.txt").unwrap(), b"x");
    assert_eq!(d.read("Docs/a.txt"), Err(PlaceError::NotFound));
    assert_eq!(d.rename("Docs/b.txt", "taken.txt"), Err(PlaceError::Exists));
    assert!(matches!(d.rename("Docs/b.txt", "a/b"), Err(PlaceError::Refused(_))), "a new name is one plain name");
    assert!(d.move_within("Docs/b.txt", "Archive/b.txt").unwrap().contains("Moved Docs/b.txt to Archive/b.txt"));
    assert_eq!(d.bytes_of("Archive/b.txt").unwrap(), b"x");
    // a folder moves with what is below it, never into itself
    d.write("Docs/sub/c.txt", b"z", false).unwrap();
    d.move_within("Docs/sub", "Archive/sub").unwrap();
    assert_eq!(d.bytes_of("Archive/sub/c.txt").unwrap(), b"z");
    assert!(matches!(d.move_within("Archive", "Archive/sub/Archive"), Err(PlaceError::Refused(_))));
    assert_eq!(d.move_within("nope", "x"), Err(PlaceError::NotFound));
}

#[test]
fn places_asks_a_ready_place_to_rename_and_move_and_a_place_not_allowed_is_never_called() {
    let mut p = places();
    assert_eq!(p.rename("drive-a", "a", "b"), Err(PlaceError::NotAllowed));
    p.grant("drive-a").unwrap();
    p.ready("drive-a").unwrap().write("a.txt", b"x", false).unwrap();
    assert!(p.rename("drive-a", "a.txt", "b.txt").is_ok());
    assert!(p.move_within("drive-a", "b.txt", "c.txt").is_ok());
    assert!(p.allows_changes("drive-a").is_ok());
}

#[test]
fn a_big_file_is_read_in_ranges_from_the_made_up_drive_and_a_range_out_of_order_says_where_to_continue() {
    let mut d = MemDrive::new("d", "Drive");
    d.grant().unwrap();
    let data: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
    d.put("big.bin", &data);
    let o = d.read_open("big.bin", 0).unwrap();
    assert_eq!(o.size, 300_000);
    let mut got = Vec::new();
    while (got.len() as u64) < o.size {
        got.extend(d.read_range(&o.session, got.len() as u64, 100_000).unwrap());
    }
    assert_eq!(got, data);
    // resume from byte 250000
    let o = d.read_open("big.bin", 250_000).unwrap();
    assert_eq!(d.read_range(&o.session, 0, 10).unwrap_err(), PlaceError::WrongOffset(250_000));
    assert_eq!(d.read_range(&o.session, 250_000, 100_000).unwrap(), data[250_000..]);
    assert_eq!(d.read_open("nope", 0), Err(PlaceError::NotFound));
    assert!(matches!(d.read_open("big.bin", 300_001), Err(PlaceError::Refused(_))));
}
