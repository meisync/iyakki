//! F-SDK-7412: the registry of apps in the background (written with the module; no separate red run). HOW TO REMOVE: with `background.rs`.

use crate::background::*;

#[test]
fn an_app_sent_to_the_background_is_listed_with_its_status_and_comes_back_once() {
    let mut r = Registry::new();
    r.send("ann", "ide", Status::Running, "Build 40 %").unwrap();
    r.send("ann", "chat", Status::Waiting, "a card asks").unwrap();
    r.send("ann", "ide", Status::Running, "Build 70 %").unwrap(); // the same app again only updates it
    let l = r.list("ann");
    assert_eq!(l.iter().map(|e| e.app.as_str()).collect::<Vec<_>>(), ["chat", "ide"], "the app that waits for the person is first");
    assert_eq!(l[1].note, "Build 70 %");
    assert_eq!(r.words("ann"), "chat: waiting for you (a card asks)\nide: running (Build 70 %)");
    assert_eq!(r.bring_front("ann", "ide").map(|e| e.app), Some("ide".to_string()));
    assert!(r.bring_front("ann", "ide").is_none(), "it left the list");
    assert_eq!(r.words("bob"), "No apps are in the background.");
}

#[test]
fn one_person_never_sees_or_brings_back_the_apps_of_another() {
    let mut r = Registry::new();
    r.send("ann", "ide", Status::Running, "").unwrap();
    assert!(r.list("bob").is_empty());
    assert!(r.bring_front("bob", "ide").is_none());
    assert!(r.is_background("ann", "ide") && !r.is_background("bob", "ide"));
}

#[test]
fn a_background_app_draws_nothing_holds_no_keys_and_a_waiting_one_raises_one_keyed_line() {
    let mut r = Registry::new();
    r.send("ann", "ide", Status::Waiting, "Allow git push?").unwrap();
    assert!(!r.may_draw("ann", "ide") && !r.may_hold_keys("ann", "ide") && r.may_draw("ann", "chat"));
    assert_eq!(r.waiting_lines("ann"), vec![("background/ide".to_string(), "ide waits for you: Allow git push?".to_string())]);
    assert!(r.update("ann", "ide", Status::Done, "pushed"));
    assert!(r.waiting_lines("ann").is_empty(), "the line goes when the app does not wait any more");
    assert!(!r.update("ann", "nope", Status::Done, ""));
}

#[test]
fn the_list_is_capped_per_person_and_an_app_id_is_a_plain_word() {
    let mut r = Registry::new();
    for i in 0..MAX_BACKGROUND {
        r.send("ann", &format!("app{i}"), Status::Running, "").unwrap();
    }
    assert!(r.send("ann", "one-more", Status::Running, "").unwrap_err().contains("already"));
    r.send("bob", "one-more", Status::Running, "").unwrap();
    assert!(r.send("bob", "../x", Status::Running, "").is_err() && r.send("bob", "", Status::Running, "").is_err());
}

#[test]
fn the_note_is_cut_and_has_no_control_characters() {
    let mut r = Registry::new();
    r.send("ann", "ide", Status::Running, &format!("a\u{7}b{}", "x".repeat(200))).unwrap();
    let n = &r.list("ann")[0].note;
    assert!(n.chars().count() <= 80 && !n.contains('\u{7}'));
}

#[test]
fn the_tools_list_for_free_and_bringing_back_asks_and_a_refusal_keeps_the_app_where_it_was() {
    let specs = tool_specs();
    assert_eq!(specs.iter().map(|t| (t.name.as_str(), t.ask)).collect::<Vec<_>>(), [("apps_background_list", false), ("app_foreground", true)]);
    let mut r = Registry::new();
    r.send("ann", "ide", Status::Running, "").unwrap();
    let mut said = Vec::new();
    let mut ok = |a: &str| -> Result<(), String> {
        said.push(a.to_string());
        Ok(())
    };
    assert_eq!(run_tool(&mut r, "ann", "apps_background_list", "{}", &mut ok).unwrap(), "ide: running");
    assert!(run_tool(&mut r, "ann", "app_foreground", r#"{"app":"nope"}"#, &mut ok).unwrap_err().contains("not in the background"));
    let mut no = |_: &str| -> Result<(), String> { Err("The screen is locked.".into()) };
    assert_eq!(run_tool(&mut r, "ann", "app_foreground", r#"{"app":"ide"}"#, &mut no).unwrap_err(), "The screen is locked.");
    assert!(r.is_background("ann", "ide"), "a refusal keeps the app where it was");
    assert_eq!(run_tool(&mut r, "ann", "app_foreground", r#"{"app":"ide"}"#, &mut ok).unwrap(), "ide is in front.");
    assert_eq!(said, ["ide"]);
    assert_eq!(r.take_audit(), vec![("app.background".to_string(), "ann ide".to_string()), ("app.foreground".to_string(), "ann ide".to_string())]);
}
