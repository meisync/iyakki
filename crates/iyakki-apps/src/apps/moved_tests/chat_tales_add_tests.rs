// KI-24300: the core's own tool that adds a story to Tales from any app (Tales closed). Written before the tool (red), then the tool made them pass.
use iyakki_chatrun::apps::chat_settings::Env;
use iyakki_chatrun::apps::chat_tales_add::*;
use iyakki_shared::agent::Risk;
use serde_json::json;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

const STORY: &str = "# The Moon Boat\n\n## Page 1\n\nA boy found a boat made of moonlight.\n\n## Page 2\n\nHe sailed away.\n\n## Page 3\n\nThe sea sang.\n\n## Page 4\n\nA whale said hello.\n\n## Page 5\n\nHe went home and slept.";

struct Rig {
    entries: Vec<iyakki_shared::settingstools::Entry>,
    store: iyakki_shared::story::StoryStore,
    shown: Arc<Mutex<Vec<String>>>,
    log: Arc<Mutex<Vec<String>>>,
    dir: PathBuf,
}

fn rig(tag: &str, allowed: bool, show_fails: bool) -> Rig {
    let dir = crate::apps::tests::temp_dir(&format!("talesadd-{tag}"));
    let _ = std::fs::remove_dir_all(&dir);
    let home = dir.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let home = std::fs::canonicalize(home).unwrap();
    let mut policy = iyakki_sec::policy::Policy::resolve(iyakki_sec::policy::Role::User, &Default::default());
    policy.fs_read = vec![home.to_string_lossy().into_owned()];
    policy.fs_write = vec![home.to_string_lossy().into_owned()];
    let store = iyakki_agent::storykit::open_at(&policy, "ann", &dir, home);
    let shown: Arc<Mutex<Vec<String>>> = Arc::default();
    let log: Arc<Mutex<Vec<String>>> = Arc::default();
    let (s2, l2, st) = (shown.clone(), log.clone(), store.clone());
    let policy2 = policy.clone();
    let settings = Arc::new(Mutex::new(iyakki_shared::settings::SettingsStore::open(&dir.join("settings.json")).unwrap()));
    let env = Env { dir: dir.clone(), user: "ann".into(), admin: false, settings: iyakki_shared::settings_ref::SettingsRef::of_store(&settings), audit: Arc::new(move |a, b| l2.lock().unwrap().push(format!("{a} {b}"))) };
    let desk = Desk {
        store: Arc::new(move || Some(st.clone())),
        tales_allowed: allowed,
        now: Arc::new(|| 1_700_000_000),
        read: Arc::new(move |p| read_story_file(&policy2, "ann", p)),
        show: Arc::new(move |id| if show_fails { Err("the screen is locked".into()) } else { s2.lock().unwrap().push(id.to_string()); Ok(()) }),
    };
    Rig { entries: entries_with(&env, desk), store, shown, log, dir }
}

#[test]
fn the_tool_is_listed_asks_first_and_is_for_everyone_whose_policy_allows_tales() {
    let r = rig("list", true, false);
    let names: Vec<&str> = r.entries.iter().map(|e| e.name).collect();
    assert_eq!(names, TOOLS);
    assert_eq!(r.entries[0].risk, Risk::Ask);
    assert!(!r.entries[0].admin_only);
    assert!(PROMPT_RULE.contains("tales_story_add"));
    assert!(iyakki_chatrun::apps::chat_settings::prompt_rules(false).contains("tales_story_add"), "the assistant is told to use it");
    let _ = std::fs::remove_dir_all(r.dir);
}

#[test]
fn a_story_written_in_chat_is_saved_into_the_story_library_and_tales_is_opened_on_it() {
    let r = rig("add", true, false);
    let said = (r.entries[0].call)(&json!({"title": "The Moon Boat", "text": STORY, "audience": "kids", "language": "English"})).unwrap();
    assert_eq!(said, "Added 'The Moon Boat' to Tales and opened it.");
    let list = r.store.list();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].title, "The Moon Boat");
    assert_eq!(list[0].language, "English");
    let doc = r.store.load(&list[0].id).unwrap();
    assert_eq!(doc.story.blocks.len(), 10, "five headings and five paragraphs");
    assert_eq!(*r.shown.lock().unwrap(), vec![list[0].id.clone()]);
    assert!(r.log.lock().unwrap().iter().any(|l| l.starts_with("tales.story.add") && l.contains(&list[0].id)), "{:?}", r.log.lock().unwrap());
    let _ = std::fs::remove_dir_all(r.dir);
}

#[test]
fn a_person_without_tales_in_their_policy_saves_nothing_and_opens_nothing() {
    let r = rig("denied", false, false);
    let args = json!({"title": "X", "text": STORY});
    assert!(r.entries[0].refusal.as_ref().unwrap()(&args).is_some_and(|w| w.contains("Tales")), "refused before the card");
    let e = (r.entries[0].call)(&args).unwrap_err();
    assert!(e.contains("Tales"), "{e}");
    assert!(r.store.list().is_empty() && r.shown.lock().unwrap().is_empty());
    let _ = std::fs::remove_dir_all(r.dir);
}

#[test]
fn an_empty_or_enormous_text_is_refused_and_nothing_is_saved() {
    let r = rig("bad", true, false);
    for a in [json!({}), json!({"title": "X"}), json!({"title": "X", "text": "   "}), json!({"title": "X", "text": "a".repeat(MAX_TEXT + 1)}), json!({"title": "X", "text": STORY, "audience": "robots"})] {
        assert!((r.entries[0].call)(&a).is_err(), "{a}");
    }
    assert!(r.store.list().is_empty() && r.shown.lock().unwrap().is_empty());
    let _ = std::fs::remove_dir_all(r.dir);
}

#[test]
fn when_the_screen_cannot_open_tales_the_story_is_still_kept_and_the_answer_says_so() {
    let r = rig("noshow", true, false.then_some(true).unwrap_or(true));
    let said = (r.entries[0].call)(&json!({"title": "The Moon Boat", "text": STORY})).unwrap();
    assert!(said.contains("Added 'The Moon Boat' to Tales") && said.contains("could not be opened") && said.contains("screen is locked"), "{said}");
    assert_eq!(r.store.list().len(), 1);
    let _ = std::fs::remove_dir_all(r.dir);
}

#[test]
fn a_title_that_looks_like_a_path_never_writes_outside_the_story_folder() {
    let r = rig("path", true, false);
    (r.entries[0].call)(&json!({"title": "../../escape", "text": STORY})).unwrap();
    let outside = r.dir.join("escape");
    assert!(!outside.exists() && !r.dir.join("home").join("escape").exists());
    let e = r.store.list().remove(0);
    assert!(r.store.dir().join(&e.id).starts_with(r.store.dir()), "{}", e.id);
    assert!(!e.id.contains(".."), "{}", e.id);
    let _ = std::fs::remove_dir_all(r.dir);
}

#[test]
fn nothing_is_saved_into_tales_unasked_the_rule_says_to_offer_first_and_every_call_asks_a_card() {
    assert!(PROMPT_RULE.contains("Save this in Tales?") && PROMPT_RULE.contains("only if they say yes") && PROMPT_RULE.contains("Never save a story into Tales on your own"), "{PROMPT_RULE}");
    let r = rig("unasked", true, false);
    assert_eq!(r.entries[0].risk, Risk::Ask, "a call is never run without the person's card");
    assert!(r.store.list().is_empty() && r.shown.lock().unwrap().is_empty(), "listing the tool saves nothing");
    let _ = std::fs::remove_dir_all(r.dir);
}

/// 2026-12-16 (Lenovo): the model had already written `adopted-city.md` in the chat work folder; the person said "save to Tales" and no tool took the file.
#[test]
fn a_story_file_the_person_may_read_is_added_by_its_path_without_sending_the_text_again() {
    let r = rig("import", true, false);
    let f = r.dir.join("home").join("adopted-city.md");
    std::fs::write(&f, STORY.replace("The Moon Boat", "The Adopted City")).unwrap();
    let said = (r.entries[0].call)(&json!({"path": f.to_string_lossy()})).unwrap();
    assert!(said.contains("The Adopted City") && said.contains("opened"), "{said}");
    let list = r.store.list();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].title, "The Adopted City", "the title is the file's heading");
    assert_eq!(r.store.load(&list[0].id).unwrap().story.blocks.len(), 10);
    assert!(r.log.lock().unwrap().iter().any(|l| l.starts_with("tales.story.add")));
    // a given title wins; text wins over a path
    (r.entries[0].call)(&json!({"path": f.to_string_lossy(), "title": "City Two"})).unwrap();
    assert!(r.store.list().iter().any(|e| e.title == "City Two"));
    let _ = std::fs::remove_dir_all(r.dir);
}

#[test]
fn a_path_outside_what_the_person_may_read_or_a_missing_file_is_refused_and_nothing_is_saved() {
    let r = rig("importbad", true, false);
    let outside = r.dir.join("secret.md");
    std::fs::write(&outside, STORY).unwrap();
    for p in [outside.to_string_lossy().into_owned(), r.dir.join("home").join("nothing.md").to_string_lossy().into_owned(), "relative.md".into(), "/etc/shadow".into()] {
        let a = json!({"path": p});
        assert!((r.entries[0].call)(&a).is_err(), "{p}");
    }
    // a link inside the folder that points outside is not followed
    let link = r.dir.join("home").join("link.md");
    std::os::unix::fs::symlink(&outside, &link).unwrap();
    assert!((r.entries[0].call)(&json!({"path": link.to_string_lossy()})).is_err(), "a link out of the folder is refused");
    assert!(r.store.list().is_empty() && r.shown.lock().unwrap().is_empty());
    let _ = std::fs::remove_dir_all(r.dir);
}

/// What the model reads before it chooses: the one-line purpose says "save", "story", "Tales", "library".
#[test]
fn the_tools_description_says_when_to_use_it_in_the_words_a_person_uses() {
    let r = rig("desc", true, false);
    let d = r.entries[0].description.to_lowercase();
    assert!(d.starts_with("save a finished story into the person's tales library"), "{d}");
    assert!(d.contains("path") && d.contains("file"), "it says a file already written can be saved by its path: {d}");
}

// KI-36800: the card of tales_story_add said "a Settings change asks every time" and offered no session grant; it changes no setting.
struct NoInner;
impl iyakki_shared::agent::Tools for NoInner {
    fn defs(&self) -> Vec<iyakki_shared::agent::ToolDef> { vec![] }
    fn call(&self, name: &str, _a: &serde_json::Value) -> Result<String, String> { Err(format!("no tool {name}")) }
    fn describe(&self, name: &str, _a: &serde_json::Value) -> String { name.to_string() }
}

#[test]
fn the_card_of_tales_story_add_does_not_claim_a_settings_change_and_allows_a_session_grant() {
    use iyakki_shared::agent::Tools;
    let r = rig("blocker", true, false);
    let t = iyakki_shared::settingstools::SettingsTools::new(Arc::new(NoInner), false, r.entries);
    assert_eq!(t.grant_blocker("tales_story_add", &json!({})), None, "still asks the first time (risk Ask), but may be allowed for the session");
    assert!(!t.approved_always("tales_story_add"));
    assert!(t.defs().iter().any(|d| d.spec.name == "tales_story_add" && d.risk == Risk::Ask));
}

#[test]
fn a_real_settings_change_still_gets_the_ask_every_time_card() {
    use iyakki_shared::agent::Tools;
    let e = iyakki_shared::settingstools::Entry::change("Time", "time_set", "d", json!({}), |_| "x".into(), |_| Ok("ok".into()));
    let t = iyakki_shared::settingstools::SettingsTools::new(Arc::new(NoInner), true, vec![e]);
    assert_eq!(t.grant_blocker("time_set", &json!({})).as_deref(), Some("a Settings change asks every time"));
}
