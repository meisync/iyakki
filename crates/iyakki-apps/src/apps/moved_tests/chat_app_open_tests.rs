// KI-30301: a chat tool that opens an app for the person ("open Tales for me"). Written before the tool.
use iyakki_chatrun::apps::chat_app_open::*;
use iyakki_chatrun::apps::chat_settings::Env;
use iyakki_shared::agent::Risk;
use serde_json::json;
use std::sync::{Arc, Mutex};

struct Rig {
    tool: iyakki_shared::settingstools::Entry,
    opened: Arc<Mutex<Vec<String>>>,
    log: Arc<Mutex<Vec<String>>>,
}

fn rig(locked: bool) -> Rig {
    let dir = crate::apps::tests::temp_dir("appopen");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let settings = Arc::new(Mutex::new(iyakki_shared::settings::SettingsStore::open(&dir.join("settings.json")).unwrap()));
    let log: Arc<Mutex<Vec<String>>> = Arc::default();
    let l2 = log.clone();
    let env = Env { dir, user: "ann".into(), admin: false, settings: iyakki_shared::settings_ref::SettingsRef::of_store(&settings), audit: Arc::new(move |a, b| l2.lock().unwrap().push(format!("{a} {b}"))) };
    let opened: Arc<Mutex<Vec<String>>> = Arc::default();
    let o2 = opened.clone();
    // the person's role lets them open these three
    let apps = vec![("tales".to_string(), "Tales".to_string()), ("calendar".to_string(), "Calendar".to_string()), ("chat".to_string(), "Chat".to_string())];
    let desk = Desk { apps, open: Arc::new(move |id| if locked { Err("the screen is locked: the person has to unlock it first".into()) } else { o2.lock().unwrap().push(id.to_string()); Ok(format!("{id} is in front.")) }) };
    Rig { tool: entries_with(&env, desk).remove(0), opened, log }
}

#[test]
fn the_tool_is_named_app_open_asks_first_and_says_what_it_is_for() {
    let r = rig(false);
    assert_eq!(r.tool.name, "app_open");
    assert_eq!(r.tool.risk, Risk::Ask);
    assert!(!r.tool.admin_only);
    let d = r.tool.description.to_lowercase();
    assert!(d.contains("open") && d.contains("launch") && d.contains("start") && d.contains("app"), "{d}");
    assert_eq!((r.tool.describe)(&json!({"app": "tales"})), "Open Tales?");
    assert!(r.opened.lock().unwrap().is_empty(), "listing opens nothing");
    assert!(iyakki_chatrun::apps::chat_settings::prompt_rules(false).contains("app_open"), "the assistant is told about it");
}

#[test]
fn an_app_is_opened_by_its_id_or_its_title_in_any_case_and_audited() {
    let r = rig(false);
    for a in ["tales", "Tales", " CALENDAR "] {
        (r.tool.call)(&json!({"app": a})).unwrap();
    }
    assert_eq!(*r.opened.lock().unwrap(), vec!["tales", "tales", "calendar"]);
    assert!(r.log.lock().unwrap().iter().any(|l| l == "app.open tales"), "{:?}", r.log.lock().unwrap());
}

#[test]
fn an_unknown_app_or_none_is_refused_before_the_card_with_the_list_of_valid_ids() {
    let r = rig(false);
    let why = r.tool.refusal.as_ref().unwrap()(&json!({"app": "tails"})).expect("refused before the card");
    assert!(why.contains("tails") && why.contains("tales") && why.contains("calendar"), "{why}");
    let e = (r.tool.call)(&json!({"app": "tails"})).unwrap_err();
    assert!(e.contains("calendar"), "{e}");
    assert!((r.tool.call)(&json!({})).unwrap_err().contains("app"));
    assert!(r.opened.lock().unwrap().is_empty());
}

#[test]
fn a_locked_screen_is_said_in_words_and_nothing_is_audited_as_opened() {
    let r = rig(true);
    assert!((r.tool.call)(&json!({"app": "tales"})).unwrap_err().contains("locked"));
    assert!(!r.log.lock().unwrap().iter().any(|l| l.starts_with("app.open")));
}

// KI-36201: BOARD is a tab of the AI IDE and no app of the policy; whoever may open the IDE may ask for the Board, and nobody else.
#[test]
fn the_board_is_in_the_list_of_apps_for_whoever_may_open_the_ide_and_for_nobody_else() {
    use iyakki_sec::policy::App;
    let with = desk_apps(&|a| matches!(a, App::Tales | App::Ide));
    assert_eq!(with.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>(), ["ide", "tales", "board"]);
    let without = desk_apps(&|a| matches!(a, App::Tales));
    assert!(!without.iter().any(|(id, _)| id == "board"), "{without:?}");
    assert!(with.contains(&("board".to_string(), "Board".to_string())));
}

// KI-36800: app_open opens an app, it changes no setting: the card may offer "Allow for this session".
#[test]
fn the_card_of_app_open_does_not_claim_a_settings_change_and_allows_a_session_grant() {
    use iyakki_shared::agent::Tools;
    struct NoInner;
    impl Tools for NoInner {
        fn defs(&self) -> Vec<iyakki_shared::agent::ToolDef> { vec![] }
        fn call(&self, name: &str, _a: &serde_json::Value) -> Result<String, String> { Err(format!("no tool {name}")) }
        fn describe(&self, name: &str, _a: &serde_json::Value) -> String { name.to_string() }
    }
    let r = rig(false);
    let t = iyakki_shared::settingstools::SettingsTools::new(Arc::new(NoInner), false, vec![r.tool]);
    assert_eq!(t.grant_blocker("app_open", &json!({})), None);
    assert!(!t.approved_always("app_open"));
}
