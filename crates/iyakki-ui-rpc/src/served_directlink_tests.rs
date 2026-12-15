//! The pure parts of the served direct link: the account name that may have a folder, the refusing end, and the state as plain data.

use super::*;

#[test]
fn only_a_plain_account_name_makes_a_folder() {
    assert!(plain_account("ann"));
    assert!(plain_account("ann-2.work_x"));
    assert!(!plain_account(""));
    assert!(!plain_account(".hidden"));
    assert!(!plain_account("../root"));
    assert!(!plain_account("a/b"));
    assert!(!plain_account("a b"));
    assert!(!plain_account(&"x".repeat(65)));
}

#[test]
fn the_refusing_end_says_why_in_every_answer_and_shows_no_made_up_cable() {
    let r = RefusingDirectLink("the core has none".into());
    let e = r.engine(std::path::Path::new("/x"), std::path::Path::new("/y")).expect("an engine that refuses");
    let rep = e.check();
    assert_eq!(rep.last, "the core has none");
    assert!(rep.checks.iter().all(|c| c.state == iyakki_shared::directlink::checks::State::Wait));
    assert!(rep.link.is_none() && rep.peer.is_none());
    assert_eq!(e.authorize().unwrap_err(), "the core has none");
    assert_eq!(e.pair("code").unwrap_err(), "the core has none");
    assert!(e.speed().is_err());
    assert_eq!(e.watch(5), (false, "the core has none".to_string()));
    assert!(e.diagnostic().is_none());
    assert!(e.save_config(&Config::default()).is_err());
}

#[test]
fn the_state_is_plain_data_both_ways() {
    let st = StateWire { running: Some("Pairing...".into()), note: Some((false, "no".into())), report: Some(ReportWire::from_report(&empty_report("x"))), speed: None, done: 3 };
    let back: StateWire = serde_json::from_value(serde_json::to_value(&st).unwrap()).unwrap();
    assert_eq!(back.done, 3);
    assert_eq!(back.note, Some((false, "no".to_string())));
    assert_eq!(back.report.unwrap().into_report().unwrap().last, "x");
}
