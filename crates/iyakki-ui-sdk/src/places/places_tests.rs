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
