//! F-SDK-9966 (written first): the core's network share of ONE folder, as the made-up core keeps it. The same rules are tested on the real manager in `iyakki-agent` (`foldershare_tests`):
//! a card in words at every start, nothing started before a yes, one folder only, read only unless ticked, a stop, and the end of a share with its folder.

use iyakki_core_api::files::{check_net_share, NetShareRequest, MAX_NET_SHARES_ASKED, MAX_NET_SHARES_RUNNING};
use iyakki_core_api::Core;
use iyakki_core_fake::FakeCore;

fn req(folder: &str, writable: bool) -> NetShareRequest {
    NetShareRequest { protocol: "sftp".into(), folder: folder.into(), writable }
}

fn rig() -> FakeCore {
    let core = FakeCore::new();
    let t = core.file_tree_fake();
    t.put_file("amy", "Music/song.mp3", "la");
    t.put_file("amy", "Documents/tax.txt", "secret");
    t.put_file("amy", ".ssh/key", "private");
    allow_files(&core, "amy");
    core
}

/// FILES (the built-in file app) holds ALL the person's files, as after its first-use yes.
fn allow_files(core: &FakeCore, user: &str) {
    let a = core.files().app_home_ask(user, "files", "").unwrap();
    core.files().app_decide(user, "files", &a.call, true).unwrap();
}

#[test]
fn an_app_that_cannot_see_the_folder_cannot_share_it() {
    let core = FakeCore::new();
    core.file_tree_fake().put_file("amy", "Music/song.mp3", "la");
    let f = core.files();
    let e = f.net_share_ask("amy", "files", &req("Music", false)).unwrap_err();
    assert!(e.contains("no permission"), "{e}");
    let a = f.app_home_ask("amy", "notes", "Documents").unwrap();
    f.app_decide("amy", "notes", &a.call, true).unwrap();
    assert!(f.net_share_ask("amy", "notes", &req("Music", false)).is_err(), "a folder grant for Documents does not cover Music");
    allow_files(&core, "amy");
    assert!(f.net_share_ask("amy", "files", &req("Music", false)).is_ok());
}

#[test]
fn the_plain_checks_refuse_the_whole_home_a_hidden_folder_a_climbing_path_and_a_protocol_not_built() {
    assert!(check_net_share(&req("Music", false)).is_ok());
    for bad in ["", "..", "../x", "/etc", ".ssh", "Music/.hidden", "a//b"] {
        assert!(check_net_share(&req(bad, false)).is_err(), "{bad:?}");
    }
    // DLNA is built since 2026-12-05 (read only); FTPS since F-SDK-9986; plain FTP is parked and never offered
    assert!(check_net_share(&NetShareRequest { protocol: "dlna".into(), folder: "Music".into(), writable: false }).is_ok());
    assert!(check_net_share(&NetShareRequest { protocol: "dlna".into(), folder: "Music".into(), writable: true }).is_err(), "a DLNA share is read only");
    for writable in [false, true] {
        assert!(check_net_share(&NetShareRequest { protocol: "ftps".into(), folder: "Music".into(), writable }).is_ok(), "FTPS may be read only or writable");
    }
    assert!(check_net_share(&NetShareRequest { protocol: "ftps".into(), folder: "".into(), writable: false }).is_err(), "FTPS shares a folder, not the whole home");
    let e = check_net_share(&NetShareRequest { protocol: "ftp".into(), folder: "Music".into(), writable: false }).unwrap_err();
    assert!(e.contains("plain FTP") && e.contains("FTPS"), "{e}");
    assert!(check_net_share(&NetShareRequest { protocol: "telnet".into(), folder: "Music".into(), writable: false }).is_err());
}

#[test]
fn a_card_in_words_comes_first_and_nothing_is_shared_before_a_yes() {
    let core = rig();
    let f = core.files();
    let ask = f.net_share_ask("amy", "files", &req("Music", false)).unwrap();
    for word in ["SFTP", "Music", "read only", ":"] {
        assert!(ask.card.contains(word), "the card names `{word}`: {}", ask.card);
    }
    assert!(!ask.card.contains("Documents"), "{}", ask.card);
    assert!(f.net_share_list("amy").unwrap().is_empty(), "asking starts nothing");
    let info = f.net_share_answer("amy", &ask.call, true).unwrap().unwrap();
    assert_eq!((info.folder.as_str(), info.protocol.as_str(), info.writable, info.running), ("Music", "sftp", false, true));
    assert!(info.address.contains(':'), "the address names a port: {}", info.address);
    assert_eq!(f.net_share_list("amy").unwrap().len(), 1);
    assert!(f.net_share_answer("amy", &ask.call, true).is_err(), "a card is answered once");
}

#[test]
fn a_no_starts_nothing_and_a_card_belongs_to_the_person_it_was_asked_of() {
    let core = rig();
    let f = core.files();
    let ask = f.net_share_ask("amy", "files", &req("Music", false)).unwrap();
    assert!(f.net_share_answer("bob", &ask.call, true).is_err(), "another person cannot say yes");
    assert_eq!(f.net_share_answer("amy", &ask.call, false).unwrap(), None);
    assert!(f.net_share_list("amy").unwrap().is_empty());
}

#[test]
fn the_card_says_who_can_change_files_and_changes_need_the_tick() {
    let core = rig();
    let f = core.files();
    let ro = f.net_share_ask("amy", "files", &req("Music", false)).unwrap();
    assert!(ro.card.contains("read only") && !ro.card.contains("change files in it"), "{}", ro.card);
    let rw = f.net_share_ask("amy", "files", &req("Documents", true)).unwrap();
    assert!(rw.card.to_lowercase().contains("change") && !rw.card.contains("read only"), "{}", rw.card);
    assert!(!f.net_share_answer("amy", &rw.call, true).unwrap().unwrap().connected.iter().any(|c| c.is_empty()));
}

#[test]
fn only_a_folder_that_is_there_can_be_shared_and_the_number_of_cards_and_shares_is_capped() {
    let core = rig();
    let f = core.files();
    assert!(f.net_share_ask("amy", "files", &req("Nothing", false)).is_err(), "no such folder");
    assert!(f.net_share_ask("amy", "files", &req("Music/song.mp3", false)).is_err(), "a file is not a folder");
    assert!(f.net_share_ask("amy", "files", &req(".ssh", false)).is_err(), "a hidden folder");
    assert!(f.net_share_ask("amy", "files", &req("", false)).is_err(), "not the whole home");
    for _ in 0..MAX_NET_SHARES_ASKED {
        f.net_share_ask("amy", "files", &req("Music", false)).unwrap();
    }
    assert!(f.net_share_ask("amy", "files", &req("Music", false)).unwrap_err().contains("waiting"));
    let t = core.file_tree_fake();
    for i in 0..MAX_NET_SHARES_RUNNING {
        t.put_file("cap", &format!("D{i}/x"), "x");
        if i == 0 {
            allow_files(&core, "cap");
        }
        let a = f.net_share_ask("cap", "files", &req(&format!("D{i}"), false)).unwrap();
        f.net_share_answer("cap", &a.call, true).unwrap();
    }
    t.put_file("cap", "Dx/x", "x");
    let a = f.net_share_ask("cap", "files", &req("Dx", false)).unwrap();
    assert!(f.net_share_answer("cap", &a.call, true).unwrap_err().contains("at most"), "the number of running shares is capped");
}

#[test]
fn stop_ends_one_share_and_a_share_ends_once_with_its_folder_and_says_so() {
    let core = rig();
    let f = core.files();
    let a = f.net_share_ask("amy", "files", &req("Music", false)).unwrap();
    let music = f.net_share_answer("amy", &a.call, true).unwrap().unwrap();
    let b = f.net_share_ask("amy", "files", &req("Documents", false)).unwrap();
    let docs = f.net_share_answer("amy", &b.call, true).unwrap().unwrap();
    assert!(f.net_share_stop("bob", &music.id).is_err(), "another person cannot stop it");
    f.net_share_stop("amy", &music.id).unwrap();
    assert_eq!(f.net_share_list("amy").unwrap().iter().map(|i| i.folder.as_str()).collect::<Vec<_>>(), ["Documents"]);
    assert!(f.net_share_stop("amy", &music.id).is_err(), "stopped already");
    // the folder goes away (a drive is pulled out): the share ends, says why once, and is not listed again
    core.file_tree_fake().remove_tree("amy", "Documents");
    let l = f.net_share_list("amy").unwrap();
    assert_eq!(l.len(), 1);
    assert!(!l[0].running && l[0].id == docs.id && l[0].note.contains("folder is gone"), "{l:?}");
    assert!(f.net_share_list("amy").unwrap().is_empty());
}
