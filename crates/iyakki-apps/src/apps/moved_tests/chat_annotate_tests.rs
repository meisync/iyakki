// Slice 1 of the screen annotations: the chat tools that draw on the screen. Written before the tools.
use iyakki_chatrun::apps::chat_annotate::*;
use iyakki_chatrun::apps::chat_settings::Env;
use iyakki_shared::agent::Risk;
use iyakki_shared::annotate::{Annotations, Control, Rect};
use serde_json::json;
use std::sync::{Arc, Mutex};
use std::time::Instant;

struct Rig {
    tools: Vec<iyakki_shared::settingstools::Entry>,
    store: Arc<Annotations>,
    log: Arc<Mutex<Vec<String>>>,
}

impl Rig {
    fn tool(&self, n: &str) -> &iyakki_shared::settingstools::Entry {
        self.tools.iter().find(|t| t.name == n).unwrap_or_else(|| panic!("no tool {n}"))
    }
}

fn rig(screen: Option<Vec<Control>>) -> Rig {
    let dir = crate::apps::tests::temp_dir("annotate");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let settings = Arc::new(Mutex::new(iyakki_shared::settings::SettingsStore::open(&dir.join("settings.json")).unwrap()));
    let log: Arc<Mutex<Vec<String>>> = Arc::default();
    let l2 = log.clone();
    let env = Env { dir, user: "ann".into(), admin: false, settings: iyakki_shared::settings_ref::SettingsRef::of_store(&settings), audit: Arc::new(move |a, b| l2.lock().unwrap().push(format!("{a} {b}"))) };
    let store = Arc::new(Annotations::new());
    let desk = Desk { store: store.clone(), user: "ann".into(), controls: Arc::new(move || screen.clone().ok_or_else(|| "no screen program is connected".to_string())) };
    Rig { tools: entries_with(&env, desk), store, log }
}

fn controls() -> Vec<Control> {
    vec![Control { name: "Save story".into(), rect: Rect { x: 100, y: 200, w: 120, h: 40 } }, Control { name: "Cancel".into(), rect: Rect { x: 240, y: 200, w: 80, h: 40 } }]
}

#[test]
fn four_tools_drawing_asks_first_status_and_clear_are_free() {
    let r = rig(Some(controls()));
    assert_eq!(TOOLS.to_vec(), r.tools.iter().map(|t| t.name).collect::<Vec<_>>());
    assert_eq!(r.tool("screen_highlight").risk, Risk::Ask);
    assert_eq!(r.tool("screen_annotate").risk, Risk::Ask);
    assert_eq!(r.tool("screen_clear").risk, Risk::Safe);
    assert_eq!(r.tool("screen_annotations_status").risk, Risk::Safe);
    assert!(r.tools.iter().all(|t| !t.admin_only));
    assert!(iyakki_chatrun::apps::chat_settings::prompt_rules(false).contains("screen_highlight"), "the assistant is told about it");
    assert_eq!((r.tool("screen_highlight").describe)(&json!({"target": "Cancel"})), "Let the assistant point at something on your screen?");
    assert!(r.store.list("ann", Instant::now()).is_empty(), "listing the tools draws nothing");
}

#[test]
fn a_highlight_by_control_name_is_drawn_audited_with_its_label_and_found_again_by_status() {
    let r = rig(Some(controls()));
    let said = (r.tool("screen_highlight").call)(&json!({"target": "save story", "label": "Press this", "color": "success", "seconds": 30})).unwrap();
    assert!(said.contains("1 shape") && said.contains("Clear"), "{said}");
    let l = r.store.list("ann", Instant::now());
    assert_eq!((l.len(), l[0].ttl_secs, l[0].caption.as_deref(), l[0].color.name()), (1, 30, Some("Press this"), "success"));
    assert!(r.log.lock().unwrap().iter().any(|x| x.starts_with("annotate.draw screen_highlight") && x.contains("Press this")), "{:?}", r.log.lock().unwrap());
    assert!((r.tool("screen_annotations_status").call)(&json!({})).unwrap().contains("1 shape"));
}

#[test]
fn a_pixel_rectangle_needs_no_screen_program() {
    let r = rig(None);
    (r.tool("screen_highlight").call)(&json!({"target": {"x": 5, "y": 6, "w": 70, "h": 20}})).unwrap();
    assert_eq!(r.store.list("ann", Instant::now()).len(), 1);
}

#[test]
fn a_control_that_is_not_there_is_refused_before_the_card_in_words_and_nothing_is_drawn() {
    let r = rig(Some(controls()));
    let why = r.tool("screen_highlight").refusal.as_ref().unwrap()(&json!({"target": "Delete"})).expect("refused before the card");
    assert!(why.contains("Delete") && why.contains("Save story"), "{why}");
    assert!((r.tool("screen_highlight").call)(&json!({"target": "Delete"})).unwrap_err().contains("Delete"));
    let r2 = rig(None);
    let e = (r2.tool("screen_highlight").call)(&json!({"target": "Save story"})).unwrap_err();
    assert!(e.contains("no screen program") && e.contains("rectangle") || e.contains("no screen program"), "{e}");
    assert!(r.store.list("ann", Instant::now()).is_empty() && r2.store.list("ann", Instant::now()).is_empty());
    assert!(!r.log.lock().unwrap().iter().any(|l| l.starts_with("annotate.draw")));
}

#[test]
fn several_shapes_are_all_checked_and_a_bad_one_is_named_by_its_number() {
    let r = rig(Some(controls()));
    let good = json!({"shapes": [{"kind": "highlight", "target": "Cancel"}, {"kind": "arrow", "from": {"x": 1, "y": 1}, "to": {"x": 90, "y": 90}}, {"kind": "step", "n": 1, "target": "Save story", "caption": "First"}]});
    assert!((r.tool("screen_annotate").call)(&good).unwrap().contains("3 shape"));
    assert_eq!((r.tool("screen_annotate").describe)(&good), "Let the assistant draw 3 shapes on your screen?");
    let bad = json!({"shapes": [{"kind": "highlight", "target": "Cancel", "id": "x1"}, {"kind": "highlight", "target": "Cancel", "color": "pink", "id": "x2"}]});
    let e = (r.tool("screen_annotate").call)(&bad).unwrap_err();
    assert!(e.contains("shape 2") && e.contains("pink"), "{e}");
    assert_eq!(r.store.list("ann", Instant::now()).len(), 3, "the refused request added nothing");
    assert!((r.tool("screen_annotate").call)(&json!({"shapes": []})).is_err());
    assert!((r.tool("screen_annotate").call)(&json!({})).is_err());
    let too_many = json!({"shapes": (0..25).map(|i| json!({"kind": "highlight", "id": format!("m{i}"), "target": {"x": 1, "y": 1, "w": 2, "h": 2}})).collect::<Vec<_>>()});
    assert!((r.tool("screen_annotate").call)(&too_many).unwrap_err().contains("24"));
}

#[test]
fn clear_removes_everything_says_how_many_and_is_audited() {
    let r = rig(Some(controls()));
    assert!((r.tool("screen_clear").call)(&json!({})).unwrap().contains("nothing"));
    (r.tool("screen_highlight").call)(&json!({"target": "Cancel"})).unwrap();
    assert!((r.tool("screen_clear").call)(&json!({})).unwrap().contains("1 shape"));
    assert!(r.store.list("ann", Instant::now()).is_empty());
    assert!(r.log.lock().unwrap().iter().any(|l| l.starts_with("annotate.clear")));
    assert!((r.tool("screen_annotations_status").call)(&json!({})).unwrap().contains("nothing"));
}

#[test]
fn the_screens_list_of_controls_is_read_from_its_json_and_a_broken_list_is_said() {
    let c = iyakki_shared::annotate::controls_from_json(r#"[{"name":"Save","x":1,"y":2,"w":3,"h":4},{"name":"bad"}]"#).unwrap();
    assert_eq!(c, vec![Control { name: "Save".into(), rect: Rect { x: 1, y: 2, w: 3, h: 4 } }]);
    assert!(iyakki_shared::annotate::controls_from_json("nonsense").unwrap_err().contains("could not be read"));
    assert!(iyakki_shared::annotate::controls_from_json("{}").unwrap_err().contains("not a list"));
}
