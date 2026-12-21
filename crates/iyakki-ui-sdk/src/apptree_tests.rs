//! The running-apps tree of Shift+Super (F-SHELL-APPTREE): written before the code (TDD-RULE.md). HOW TO REMOVE: with `apptree.rs`.

use crate::apptree::*;

fn inst(id: &str, title: &str, dirty: bool) -> InstanceInfo {
    InstanceInfo { id: id.into(), title: title.into(), dirty }
}

fn app(id: &str, title: &str, current: bool, instances: Vec<InstanceInfo>) -> RunningApp {
    RunningApp { app: id.into(), title: title.into(), current, background: false, instances, private: false }
}

fn fake() -> Vec<RunningApp> {
    vec![
        app("chat", "Chat", true, vec![]),
        app("browser", "Browser", false, vec![inst("t1", "Docs", false), inst("t2", "Shop", false), inst("t3", "Mail", true)]),
        app("edit", "Editor", false, vec![inst("f1", "main.rs", true), inst("f2", "notes.md", false)]),
        app("terminal", "Terminal", false, vec![inst("s1", "build", false)]),
    ]
}

fn titles(s: &Switcher) -> Vec<String> {
    s.rows().iter().map(|r| format!("{}{}", "  ".repeat(r.depth as usize), r.title)).collect()
}

#[test]
fn apps_are_parents_their_instances_children_and_an_app_without_instances_is_one_row() {
    let s = Switcher::new(fake());
    // the current app is a row of its own (first); only the app in front is open, the others fold
    assert_eq!(titles(&s), ["Chat", "Browser", "Editor", "Terminal"]);
    let r = s.rows();
    assert!(r[0].current && !r[0].expandable, "no instances: a single row, nothing to open");
    assert!(r[1].expandable && !r[1].expanded);
    assert!(!r[3].expandable, "one instance is one row (its name is the note)");
    assert_eq!(r[3].note, "build");
}

#[test]
fn right_opens_an_app_left_folds_it_or_goes_to_the_parent_and_up_down_wrap() {
    let mut s = Switcher::new(fake());
    assert_eq!(s.selected().unwrap().title, "Browser", "starts on the app after the one in front, like Alt+Tab");
    assert_eq!(s.key(TKey::Right), Outcome::None);
    assert_eq!(titles(&s), ["Chat", "Browser", "  Docs", "  Shop", "  Mail", "Editor", "Terminal"]);
    s.key(TKey::Right); // on an open parent: the first child
    assert_eq!(s.selected().unwrap().title, "Docs");
    s.key(TKey::Down);
    s.key(TKey::Left); // a child: the parent
    assert_eq!(s.selected().unwrap().title, "Browser");
    s.key(TKey::Left); // a parent: folds
    assert_eq!(titles(&s).len(), 4);
    s.key(TKey::Up);
    s.key(TKey::Up);
    assert_eq!(s.selected().unwrap().title, "Terminal", "wraps over the top");
}

#[test]
fn enter_switches_to_the_instance_or_the_app_and_esc_leaves() {
    let mut s = Switcher::new(fake());
    assert_eq!(s.key(TKey::Enter), Outcome::Switch { app: "browser".into(), instance: None });
    s.key(TKey::Right);
    s.key(TKey::Down);
    s.key(TKey::Down);
    assert_eq!(s.key(TKey::Enter), Outcome::Switch { app: "browser".into(), instance: Some("t2".into()) });
    assert_eq!(s.key(TKey::Esc), Outcome::Leave);
}

#[test]
fn typing_filters_apps_and_instances_and_opens_the_matching_parents() {
    let mut s = Switcher::new(fake());
    for c in "shop".chars() {
        s.key(TKey::Char(c));
    }
    assert_eq!(titles(&s), ["Browser", "  Shop"], "the matching instance with its parent");
    assert_eq!(s.key(TKey::Esc), Outcome::None, "the first Esc clears the filter");
    assert_eq!(titles(&s).len(), 4);
    for c in "term".chars() {
        s.key(TKey::Char(c));
    }
    assert_eq!(titles(&s), ["Terminal"]);
    s.key(TKey::Backspace);
    s.key(TKey::Backspace);
    s.key(TKey::Backspace);
    s.key(TKey::Backspace);
    assert_eq!(titles(&s).len(), 4);
    assert_eq!(s.filter(), "");
}

#[test]
fn x_closes_unless_the_person_started_a_filter_with_a_slash() {
    let mut s = Switcher::new(fake());
    s.key(TKey::Down); // Editor
    s.key(TKey::Right);
    s.key(TKey::Right); // main.rs, unsaved
    assert!(matches!(s.key(TKey::Char('x')), Outcome::Ask(_)));
    s.cancel();
    let mut s = Switcher::new(fake());
    s.key(TKey::Char('/'));
    s.key(TKey::Char('x'));
    assert_eq!(s.filter(), "x", "after a slash every letter is typed");
}

#[test]
fn closing_a_clean_instance_acts_at_once_and_one_with_unsaved_work_asks_first() {
    let mut s = Switcher::new(fake());
    s.key(TKey::Right); // Browser open
    s.key(TKey::Right);
    assert_eq!(s.key(TKey::Delete), Outcome::Close { app: "browser".into(), instance: Some("t1".into()) }, "Docs is clean");
    let mut s = Switcher::new(fake());
    s.key(TKey::Right);
    s.key(TKey::Right);
    s.key(TKey::Down);
    s.key(TKey::Down);
    let Outcome::Ask(card) = s.key(TKey::Delete) else { panic!("Mail has unsaved work") };
    assert_eq!(card.app, "browser");
    assert_eq!(card.instance.as_deref(), Some("t3"));
    assert!(card.what.contains("Mail"), "{}", card.what);
    assert!(s.asking());
    assert_eq!(s.key(TKey::Down), Outcome::None, "the card takes the keys");
    assert_eq!(s.key(TKey::Enter), Outcome::Close { app: "browser".into(), instance: Some("t3".into()) }, "Enter keeps the answer: close anyway");
    assert!(!s.asking());
}

#[test]
fn esc_on_the_card_keeps_the_instance_and_closing_an_app_with_one_unsaved_instance_asks() {
    let mut s = Switcher::new(fake());
    s.key(TKey::Down); // Editor (main.rs unsaved)
    let Outcome::Ask(card) = s.key(TKey::Delete) else { panic!() };
    assert_eq!((card.app.as_str(), card.instance), ("edit", None));
    assert_eq!(s.key(TKey::Esc), Outcome::None);
    assert!(!s.asking());
    assert_eq!(s.key(TKey::Esc), Outcome::Leave);
}

#[test]
fn the_list_can_be_refreshed_after_a_close_and_the_cursor_stays_on_a_row() {
    let mut s = Switcher::new(fake());
    s.key(TKey::Down);
    s.key(TKey::Down);
    s.key(TKey::Down); // Terminal
    let mut apps = fake();
    apps.pop();
    s.set_apps(apps);
    assert!(s.selected().is_some());
    assert_eq!(s.rows().len(), 3);
    s.set_apps(vec![]);
    assert!(s.selected().is_none());
    assert_eq!(s.key(TKey::Enter), Outcome::None);
}

#[test]
fn a_click_on_a_row_switches_and_a_click_on_its_close_mark_closes() {
    let mut s = Switcher::new(fake());
    assert_eq!(s.click(2), Outcome::Switch { app: "edit".into(), instance: None });
    assert!(matches!(s.click_close(2), Outcome::Ask(_)));
    s.cancel();
    assert_eq!(s.click_close(3), Outcome::Close { app: "terminal".into(), instance: None });
    assert_eq!(s.click(99), Outcome::None);
}

#[test]
fn the_tree_in_words_for_the_chat_tool() {
    let w = words(&fake());
    assert_eq!(
        w,
        "chat: Chat (in front)\nbrowser: Browser\n  browser/t1: Docs\n  browser/t2: Shop\n  browser/t3: Mail (unsaved work)\nedit: Editor\n  edit/f1: main.rs (unsaved work)\n  edit/f2: notes.md\nterminal: Terminal (build)"
    );
    assert_eq!(words(&[]), "No apps are running.");
}

struct Ctl {
    did: Vec<String>,
}

impl Control for Ctl {
    fn focus(&mut self, app: &str, instance: Option<&str>) -> Result<String, String> {
        self.did.push(format!("focus {app} {instance:?}"));
        Ok(format!("{app} is in front."))
    }
    fn close(&mut self, app: &str, instance: Option<&str>) -> Result<String, String> {
        self.did.push(format!("close {app} {instance:?}"));
        Ok(format!("{app} closed."))
    }
}

#[test]
fn the_three_tools_read_focus_and_close_and_a_close_with_unsaved_work_needs_a_discard() {
    let specs = tool_specs();
    let names: Vec<&str> = specs.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["apps_running_tree", "app_instance_focus", "app_instance_close"]);
    assert!(!specs[0].ask, "the list is a free read");
    assert!(specs[1].ask && specs[2].ask);
    let mut c = Ctl { did: vec![] };
    let apps = fake();
    assert!(run_tool(&apps, "apps_running_tree", "{}", &mut c).unwrap().starts_with("chat: Chat (in front)"));
    assert_eq!(run_tool(&apps, "app_instance_focus", r#"{"app":"browser","instance":"t2"}"#, &mut c).unwrap(), "browser is in front.");
    assert!(run_tool(&apps, "app_instance_focus", r#"{"app":"nope"}"#, &mut c).unwrap_err().contains("not running"));
    assert!(run_tool(&apps, "app_instance_focus", r#"{"app":"browser","instance":"zz"}"#, &mut c).unwrap_err().contains("no instance"));
    assert!(run_tool(&apps, "app_instance_close", r#"{"app":"browser","instance":"t1"}"#, &mut c).is_ok());
    let e = run_tool(&apps, "app_instance_close", r#"{"app":"browser","instance":"t3"}"#, &mut c).unwrap_err();
    assert!(e.contains("unsaved") && e.contains("discard"), "{e}");
    assert!(run_tool(&apps, "app_instance_close", r#"{"app":"browser","instance":"t3","discard":true}"#, &mut c).is_ok());
    assert!(run_tool(&apps, "app_instance_close", r#"{"app":"edit"}"#, &mut c).is_err(), "an app with an unsaved instance asks too");
    assert_eq!(c.did, ["focus browser Some(\"t2\")", "close browser Some(\"t1\")", "close browser Some(\"t3\")"]);
    assert!(run_tool(&apps, "other", "{}", &mut c).unwrap_err().contains("not a tool"));
}

#[test]
fn the_shortcut_is_in_the_registry_with_the_words_of_the_help_page() {
    assert_eq!(SHORTCUT, "Shift+Super");
    assert!(HELP_LINE.starts_with("Shift+Super"), "{HELP_LINE}");
    assert!(HELP_LINE.contains("running apps"));
}
