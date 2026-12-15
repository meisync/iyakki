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

#[test]
fn the_list_goes_waiting_then_running_then_done_each_group_in_the_order_sent_and_the_words_read_back() {
    let mut r = Registry::new();
    r.send("ann", "a-done", Status::Done, "").unwrap();
    r.send("ann", "b-run", Status::Running, "").unwrap();
    r.send("ann", "c-wait", Status::Waiting, "").unwrap();
    r.send("ann", "d-run", Status::Running, "").unwrap();
    r.send("ann", "e-wait", Status::Waiting, "").unwrap();
    let order: Vec<String> = r.list("ann").into_iter().map(|e| e.app).collect();
    assert_eq!(order, ["c-wait", "e-wait", "b-run", "d-run", "a-done"]);
    assert_eq!(r.words("ann").lines().last(), Some("a-done: done"), "an empty note adds no brackets");
    for s in [Status::Running, Status::Waiting, Status::Done] {
        assert_eq!(Status::from_word(s.word()), Some(s));
    }
    assert_eq!(Status::from_word("waiting"), Some(Status::Waiting));
    assert_eq!(Status::from_word("asleep"), None);
}

#[test]
fn a_waiting_app_keeps_one_keyed_line_however_often_it_is_sent_and_raises_it_again_when_it_waits_again() {
    let mut r = Registry::new();
    r.send("ann", "ide", Status::Waiting, "").unwrap();
    r.send("ann", "ide", Status::Waiting, "").unwrap();
    assert_eq!(r.waiting_lines("ann"), vec![("background/ide".to_string(), "ide waits for you".to_string())], "one line, no note, no colon");
    assert_eq!(r.list("ann").len(), 1, "sending again only updates");
    assert!(r.update("ann", "ide", Status::Done, "ready"));
    assert!(r.waiting_lines("ann").is_empty());
    assert!(r.update("ann", "ide", Status::Waiting, "Allow push?"));
    assert_eq!(r.waiting_lines("ann"), vec![("background/ide".to_string(), "ide waits for you: Allow push?".to_string())]);
    assert!(r.waiting_lines("bob").is_empty(), "another person has no such line");
}

#[test]
fn the_same_app_of_two_people_is_two_entries_and_bringing_one_back_leaves_the_other() {
    let mut r = Registry::new();
    r.send("ann", "ide", Status::Running, "ann's build").unwrap();
    r.send("bob", "ide", Status::Waiting, "bob's card").unwrap();
    assert_eq!(r.bring_front("ann", "ide").map(|e| e.note), Some("ann's build".to_string()));
    assert!(r.is_background("bob", "ide") && !r.is_background("ann", "ide"));
    assert!(!r.update("ann", "ide", Status::Done, ""), "ann has nothing to update any more");
    assert_eq!(r.list("bob")[0].note, "bob's card");
}

#[test]
fn the_foreground_tool_needs_an_app_id_and_good_arguments_and_audits_only_what_it_did() {
    let mut r = Registry::new();
    r.send("ann", "ide", Status::Running, "").unwrap();
    r.take_audit();
    let asked = std::cell::Cell::new(0);
    let mut ok = |_: &str| -> Result<(), String> {
        asked.set(asked.get() + 1);
        Ok(())
    };
    assert!(run_tool(&mut r, "ann", "app_foreground", "{}", &mut ok).unwrap_err().contains("app id is needed"));
    assert!(run_tool(&mut r, "ann", "app_foreground", "not json", &mut ok).is_err());
    assert!(run_tool(&mut r, "ann", "app_foreground", r#"{"app":"nope"}"#, &mut ok).is_err());
    assert!(run_tool(&mut r, "ann", "app_sleep", "{}", &mut ok).unwrap_err().contains("not a background tool"));
    assert!(run_tool(&mut r, "bob", "app_foreground", r#"{"app":"ide"}"#, &mut ok).is_err(), "bob cannot bring back ann's app");
    assert_eq!(asked.get(), 0, "the host was never asked for a refused call");
    assert!(r.take_audit().is_empty() && r.is_background("ann", "ide"), "a refusal leaves no audit line and moves nothing");
    run_tool(&mut r, "ann", "app_foreground", r#"{"app":"ide"}"#, &mut ok).unwrap();
    assert_eq!(r.take_audit().len(), 1);
    assert!(r.take_audit().is_empty(), "the audit lines are handed over once");
}
