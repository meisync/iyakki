//! Tests of `PortPlace` (F-SDK-5900): a place that is a folder tree behind a `FilesPort` the core supplies (a server, a host folder, a mounted drive).
//! Read only for now: nothing is listed or read before the person says yes, the consent card says what the place may do, a sign-out closes it,
//! an offline place says why, a dotted path never reaches the port, and every change is refused in words. The port is `MemFiles` (made up).

use super::files::MemFiles;
use super::placeport::PortPlace;
use super::places::{PlaceError, PlaceKind, PlaceState, PlaceConnector, Places};

fn server_files() -> MemFiles {
    let mut m = MemFiles::new();
    m.put("notes/todo.txt", "buy milk");
    m
}

fn server() -> PortPlace {
    PortPlace::new("srv-1", "Office server", PlaceKind::Remote, Box::new(server_files()))
}

#[test]
fn nothing_is_listed_or_read_before_the_person_says_yes() {
    let mut p = server();
    assert!(matches!(p.place().state, PlaceState::NeedsConsent(_)), "the place asks for consent");
    assert_eq!(p.list("").unwrap_err(), PlaceError::NotAllowed, "no listing before yes");
    assert_eq!(p.read("notes/todo.txt").unwrap_err(), PlaceError::NotAllowed, "no read before yes");
}

#[test]
fn after_yes_a_folder_lists_and_a_file_reads_as_bytes() {
    let mut p = server();
    p.grant().unwrap();
    assert_eq!(p.place().state, PlaceState::Ready);
    let top = p.list("").unwrap();
    assert!(top.entries.iter().any(|e| e.name == "notes"), "the folder is listed");
    assert_eq!(p.read("notes/todo.txt").unwrap(), b"buy milk".to_vec());
}

#[test]
fn a_change_is_refused_in_words_because_the_place_is_read_only_for_now() {
    let mut p = server();
    p.grant().unwrap();
    let w = p.write("notes/new.txt", b"x", false).unwrap_err();
    assert!(matches!(&w, PlaceError::Refused(s) if s.contains("read only")), "{w:?}");
    assert!(matches!(p.make_dir("docs"), Err(PlaceError::Refused(_))), "making a folder is refused too");
    assert!(matches!(p.delete("notes/todo.txt"), Err(PlaceError::Refused(_))), "delete is refused too");
    assert!(matches!(p.share_link("notes/todo.txt"), Err(PlaceError::Refused(_))), "a share link is refused too");
}

#[test]
fn the_consent_card_names_the_place_and_says_what_it_may_do() {
    let card = server().consent_card();
    assert!(card.contains("Office server"), "{card}");
    assert!(card.contains("the server"), "the card says what kind of place: {card}");
    assert!(card.contains("Nothing is changed"), "the card says nothing is changed: {card}");
}

#[test]
fn a_sign_out_closes_the_place_again() {
    let mut p = server();
    p.grant().unwrap();
    p.sign_out();
    assert!(matches!(p.place().state, PlaceState::NeedsConsent(_)));
    assert_eq!(p.list("").unwrap_err(), PlaceError::NotAllowed);
}

#[test]
fn an_offline_place_says_why_and_lists_nothing() {
    let mut p = server();
    p.grant().unwrap();
    p.set_offline("the server does not answer");
    match p.place().state {
        PlaceState::Offline(s) => assert!(s.contains("does not answer"), "{s}"),
        other => panic!("expected offline, got {other:?}"),
    }
    assert!(matches!(p.list(""), Err(PlaceError::Refused(s)) if s.contains("does not answer")));
}

#[test]
fn a_dotted_path_never_reaches_the_port() {
    let mut p = server();
    p.grant().unwrap();
    assert!(matches!(p.list("../etc"), Err(PlaceError::Refused(_))), "a path that climbs out is refused");
    assert!(matches!(p.read("notes/../../secret"), Err(PlaceError::Refused(_))));
}

#[test]
fn a_missing_file_is_an_error_not_a_panic() {
    let mut p = server();
    p.grant().unwrap();
    assert!(p.read("notes/missing.txt").is_err());
}

#[test]
fn the_places_list_opens_a_port_place_only_after_its_yes() {
    let mut places = Places::new(Box::new(MemFiles::new()));
    assert!(places.add(Box::new(server())), "the place is added");
    assert_eq!(places.open("srv-1", "").unwrap_err(), PlaceError::NotAllowed, "the list refuses before yes");
    places.grant("srv-1").unwrap();
    let listing = places.open("srv-1", "notes").unwrap();
    assert!(listing.entries.iter().any(|e| e.name == "todo.txt"));
}
