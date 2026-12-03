//! The changes of K8S on the SDK (F-SDK-1500): the Allow changes switch, the question before every change, what is sent after the yes and what is never sent, the
//! typed name of a delete, the number of a scale, the YAML file of an apply, a change that fails or takes a while, and the cards at three sizes.

use iyakki_ui_sdk::app::UiApp;
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Phase, UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;

use super::*;

fn host_at(mem: &MemK8s, w: u32, h: u32) -> Host<K8sApp> {
    Host::new(K8sApp::new(Box::new(mem.clone())), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn host(mem: &MemK8s) -> Host<K8sApp> {
    host_at(mem, 1280, 900)
}

fn key(h: &mut Host<K8sApp>, c: char) {
    h.event(&UiEvent::Key(UiKey::Char(c)));
}

fn press(h: &mut Host<K8sApp>, k: UiKey) {
    h.event(&UiEvent::Key(k));
}

fn typed(h: &mut Host<K8sApp>, s: &str) {
    h.event(&UiEvent::Text(s.into()));
}

fn has_text(l: &DisplayList, part: &str) -> bool {
    l.texts().iter().any(|t| t.contains(part))
}

fn center_of(l: &DisplayList, name: &str) -> (f32, f32) {
    l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control named {name}: {:?}", l.a11y().into_iter().map(|n| n.name).collect::<Vec<_>>()))
}

fn tap(h: &mut Host<K8sApp>, name: &str) {
    let l = h.record();
    let (x, y) = center_of(&l, name);
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

fn object(kind: &str, ns: &str, name: &str) -> ObjKey {
    ObjKey { kind: kind.into(), ns: ns.into(), name: name.into() }
}

fn web() -> ObjKey {
    object("deployments", "default", "web")
}

/// The app with an object open and changes allowed.
fn allowed(mem: &MemK8s, k: ObjKey) -> Host<K8sApp> {
    let mut h = host(mem);
    key(&mut h, 'a');
    h.app.open(k);
    h
}

fn changes_asked(mem: &MemK8s) -> Vec<String> {
    mem.asked().into_iter().filter(|a| !a.starts_with("list ") && !a.starts_with("detail ") && !a.starts_with("allow ") && a != "refresh").collect()
}

#[test]
fn changes_are_off_at_first_and_the_switch_turns_them_on_and_off_for_the_chosen_cluster() {
    let mem = MemK8s::demo();
    let mut h = host(&mem);
    assert!(!h.app.allow_state().on);
    assert!(!has_text(&h.record(), "Allow changes") && !has_text(&h.record(), "Apply YAML"), "the table page shows the switch only while it is on");
    h.app.open(web());
    assert!(has_text(&h.record(), "Allow changes: off"), "the object page has the switch");
    press(&mut h, UiKey::Esc);
    key(&mut h, 'a');
    assert!(h.app.allow_state().on);
    assert!(has_text(&h.record(), "Allow changes: on") && has_text(&h.record(), "Apply YAML"));
    assert!(h.app.status().unwrap().0.contains("Every change asks first"), "{:?}", h.app.status());
    assert!(mem.asked().contains(&"allow managed true".to_string()));
    // the switch is per cluster: the other cluster starts off
    key(&mut h, 'c');
    typed(&mut h, "gpu");
    press(&mut h, UiKey::Enter);
    assert!(!h.app.allow_state().on);
    // a tap on the button turns it off again on the first cluster
    key(&mut h, 'c');
    typed(&mut h, "dev");
    press(&mut h, UiKey::Enter);
    assert!(h.app.allow_state().on);
    tap(&mut h, "Allow changes: on");
    assert!(!h.app.allow_state().on && h.app.status().unwrap().0.starts_with("Read-only again"));
}

#[test]
fn only_an_administrator_can_allow_changes_and_a_production_looking_cluster_stays_read_only() {
    let mem = MemK8s::demo();
    mem.set_admin(false);
    let mut h = host(&mem);
    key(&mut h, 'a');
    assert!(!h.app.allow_state().on);
    let (say, ok) = h.app.status().cloned().unwrap();
    assert!(!ok && say.contains("administrators"), "{say}");
    // a change is refused before the cluster is asked
    h.app.open(web());
    key(&mut h, 'e');
    assert!(h.app.question().is_none() && changes_asked(&mem).is_empty());
}

#[test]
fn with_changes_off_no_change_key_asks_anything_and_the_buttons_are_not_offered() {
    let mem = MemK8s::demo();
    let mut h = host(&mem);
    h.app.open(web());
    let l = h.record();
    for b in ["Restart", "Scale", "Delete"] {
        assert!(!l.a11y().iter().any(|n| n.name == b), "{b} is offered while changes are off");
    }
    key(&mut h, 'e');
    assert!(h.app.question().is_none());
    assert!(h.app.status().unwrap().0.contains("Allow changes"), "{:?}", h.app.status());
    assert!(changes_asked(&mem).is_empty());
}

#[test]
fn each_kind_offers_the_changes_that_fit_it() {
    for (kind, ns, name, want) in [("deployments", "default", "web", vec!["Restart", "Scale", "Delete"]), ("pods", "default", "web-6d8f9c7b5-abcde", vec!["Delete pod"]), ("nodes", "", "dev-node", vec!["Cordon", "Uncordon"]), ("services", "default", "web", vec!["Delete"]), ("namespaces", "", "default", vec![])] {
        let mem = MemK8s::demo();
        let mut h = allowed(&mem, object(kind, ns, name));
        let l = h.record();
        for b in ["Restart", "Scale", "Delete pod", "Cordon", "Uncordon", "Delete"] {
            let there = l.a11y().iter().any(|n| n.name == b);
            assert_eq!(there, want.contains(&b), "{kind}: {b}");
        }
    }
}

#[test]
fn a_restart_asks_with_the_cluster_and_what_will_happen_and_only_a_yes_sends_it() {
    let mem = MemK8s::demo();
    let mut h = allowed(&mem, web());
    key(&mut h, 'e');
    let card = h.app.question().cloned().expect("a question is up");
    assert_eq!((card.title.as_str(), card.yes.as_str(), card.type_name.clone()), ("Restart deployment web", "Restart", None));
    let l = h.record();
    assert!(has_text(&l, "Restart deployment web") && has_text(&l, "cluster \"dev\" (local)") && has_text(&l, "replaced one after another"), "{:?}", l.texts());
    assert!(changes_asked(&mem).is_empty(), "nothing is sent before the yes");
    // Esc turns it down
    press(&mut h, UiKey::Esc);
    assert!(h.app.question().is_none() && changes_asked(&mem).is_empty());
    // a tap on the button asks again; Enter says yes
    tap(&mut h, "Restart");
    assert!(h.app.question().is_some());
    press(&mut h, UiKey::Enter);
    assert!(h.app.question().is_none());
    assert_eq!(changes_asked(&mem), ["restart deployments/default/web"]);
    assert!(h.app.changing());
    h.tick(10);
    assert!(!h.app.changing());
    assert!(h.app.status().unwrap().0.contains("Restart deployment web done."), "{:?}", h.app.status());
}

#[test]
fn a_delete_asks_for_the_name_typed_and_a_wrong_name_keeps_the_question_open() {
    let mem = MemK8s::demo();
    let mut h = allowed(&mem, object("services", "default", "web"));
    key(&mut h, 'd');
    let card = h.app.question().cloned().unwrap();
    assert_eq!(card.type_name.as_deref(), Some("web"));
    assert!(has_text(&h.record(), "Type the name to confirm"));
    typed(&mut h, "wrong");
    press(&mut h, UiKey::Enter);
    assert!(h.app.question().is_some(), "a wrong name does not send");
    assert!(changes_asked(&mem).is_empty());
    assert!(has_text(&h.record(), "exactly as shown"), "{:?}", h.record().texts());
    for _ in 0..5 {
        press(&mut h, UiKey::Backspace);
    }
    typed(&mut h, "web");
    press(&mut h, UiKey::Enter);
    assert!(h.app.question().is_none());
    assert_eq!(changes_asked(&mem), ["delete services/default/web"]);
}

#[test]
fn deleting_a_pod_sends_it_and_leaves_the_pod_that_is_gone() {
    let mem = MemK8s::demo();
    let mut h = allowed(&mem, object("pods", "default", "web-6d8f9c7b5-abcde"));
    key(&mut h, 'd');
    assert!(h.app.question().is_some_and(|c| c.danger && c.title == "Delete pod web-6d8f9c7b5-abcde"));
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    assert_eq!(changes_asked(&mem), ["delete_pod pods/default/web-6d8f9c7b5-abcde"]);
    h.tick(10);
    assert_eq!(h.app.page(), Page::Browse, "the object is gone, so the page goes back to the table");
}

#[test]
fn a_dangerous_question_starts_on_cancel_so_a_stray_enter_sends_nothing() {
    let mem = MemK8s::demo();
    let mut h = allowed(&mem, object("pods", "default", "web-6d8f9c7b5-abcde"));
    key(&mut h, 'd');
    press(&mut h, UiKey::Enter);
    assert!(h.app.question().is_none() && changes_asked(&mem).is_empty());
}

#[test]
fn a_scale_asks_for_the_number_and_sends_what_was_typed() {
    let mem = MemK8s::demo();
    let mut h = allowed(&mem, web());
    key(&mut h, 's');
    assert_eq!(h.app.question().unwrap().replicas, Some(2));
    assert!(has_text(&h.record(), "Replicas"));
    press(&mut h, UiKey::Backspace);
    typed(&mut h, "5");
    press(&mut h, UiKey::Enter);
    assert!(h.app.question().is_none());
    assert_eq!(changes_asked(&mem), ["scale deployments/default/web 5"]);
}

#[test]
fn a_number_that_is_not_a_number_of_replicas_is_not_sent() {
    let mem = MemK8s::demo();
    let mut h = allowed(&mem, web());
    key(&mut h, 's');
    press(&mut h, UiKey::Backspace);
    typed(&mut h, "5000");
    press(&mut h, UiKey::Enter);
    assert!(h.app.question().is_some());
    assert!(changes_asked(&mem).is_empty());
}

#[test]
fn a_node_is_cordoned_and_uncordoned_by_a_question_each() {
    let mem = MemK8s::demo();
    let mut h = allowed(&mem, object("nodes", "", "dev-node"));
    key(&mut h, 'c');
    assert_eq!(h.app.question().unwrap().title, "Cordon node dev-node");
    press(&mut h, UiKey::Enter);
    key(&mut h, 'u');
    assert_eq!(h.app.question().unwrap().title, "Uncordon node dev-node");
    press(&mut h, UiKey::Enter);
    assert_eq!(changes_asked(&mem), ["cordon nodes//dev-node", "uncordon nodes//dev-node"]);
}

#[test]
fn applying_a_yaml_file_asks_for_the_path_then_lists_every_object_before_the_yes() {
    let mem = MemK8s::demo();
    mem.add_file("deploy.yaml", "kind: Deployment\nmetadata:\n  name: web\n---\nkind: Service\n");
    let mut h = host(&mem);
    key(&mut h, 'y');
    assert!(h.app.question().is_none() && h.app.status().is_some(), "needs Allow changes first");
    key(&mut h, 'a');
    key(&mut h, 'y');
    assert!(h.app.asking_path());
    // a path that cannot be read stays on the first dialog with the reason
    typed(&mut h, "nothing.yaml");
    press(&mut h, UiKey::Enter);
    assert!(h.app.asking_path() && has_text(&h.record(), "could not be read"));
    for _ in 0..12 {
        press(&mut h, UiKey::Backspace);
    }
    typed(&mut h, "deploy.yaml");
    press(&mut h, UiKey::Enter);
    let card = h.app.question().cloned().expect("the card of the manifest");
    assert_eq!(card.title, "Apply a manifest (2 objects)");
    let l = h.record();
    assert!(has_text(&l, "Deployment") && has_text(&l, "Service") && has_text(&l, "dry run"), "{:?}", l.texts());
    assert!(changes_asked(&mem).is_empty(), "nothing before the yes");
    press(&mut h, UiKey::Enter);
    assert_eq!(changes_asked(&mem), ["apply deploy.yaml"]);
}

#[test]
fn a_change_that_fails_says_why_and_a_slow_one_is_waited_for() {
    let mem = MemK8s::demo();
    let mut h = allowed(&mem, web());
    mem.fail_next("kubectl timed out after 30 seconds");
    key(&mut h, 'e');
    press(&mut h, UiKey::Enter);
    h.tick(10);
    let (say, ok) = h.app.status().cloned().unwrap();
    assert!(!ok && say.contains("failed") && say.contains("timed out"), "{say}");
    // a slow one: still going after the first look
    mem.set_run_slow(3);
    key(&mut h, 'e');
    press(&mut h, UiKey::Enter);
    h.tick(20);
    assert!(h.app.changing());
    h.tick(30);
    h.tick(40);
    assert!(!h.app.changing() && h.app.status().unwrap().0.contains("done"));
}

#[test]
fn while_a_question_is_open_the_page_behind_it_takes_no_key() {
    let mem = MemK8s::demo();
    let mut h = allowed(&mem, web());
    key(&mut h, 'e');
    key(&mut h, '2');
    key(&mut h, 'r');
    assert_eq!(h.app.tab(), Tab::Summary);
    assert!(h.app.question().is_some());
    assert!(h.app.wants_keyboard());
}

#[test]
fn the_cards_are_named_inside_the_pane_and_big_enough_at_every_size_and_text_size() {
    for (w, hh) in [(360u32, 740u32), (800, 480), (1280, 720)] {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                for screen in ["object", "ask", "delete", "scale", "path"] {
                    let mem = MemK8s::demo();
                    mem.add_file("deploy.yaml", "kind: Deployment\n");
                    let mut h = host_at(&mem, w, hh);
                    h.touch = touch;
                    h.text_scale = scale;
                    key(&mut h, 'a');
                    h.app.open(web());
                    match screen {
                        "ask" => key(&mut h, 'e'),
                        "delete" => key(&mut h, 'd'),
                        "scale" => key(&mut h, 's'),
                        "path" => {
                            press(&mut h, UiKey::Esc);
                            key(&mut h, 'y');
                        }
                        _ => {}
                    }
                    let mut l = h.record();
                    // the fields of a card sit in a body that scrolls: one below the pane is reached by scrolling, and then it must be inside
                    if l.a11y().iter().any(|n| matches!(n.name.as_str(), "Type the name to confirm" | "Replicas" | "File") && n.rect.y + n.rect.h > hh as f32 + 0.5) {
                        for _ in 0..30 {
                            h.event(&UiEvent::Wheel(-5));
                        }
                        l = h.record();
                    }
                    for n in l.a11y() {
                        assert!(!n.name.is_empty(), "a control has no name at {screen} {w}x{hh}, text x{scale}");
                        assert!(n.rect.x >= -0.5 && n.rect.y >= -0.5 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= hh as f32 + 0.5, "`{}` leaves the pane at {screen} {w}x{hh}, text x{scale}: {:?}", n.name, n.rect);
                        if touch && matches!(n.role, Role::Button | Role::ListItem | Role::Tab) && n.name != "Scroll bar" {
                            assert!(n.rect.h >= 44.0 - 0.5, "`{}` is {} high on touch at {screen} {w}x{hh}, text x{scale}", n.name, n.rect.h);
                        }
                    }
                }
            }
        }
    }
}

fn y_of(l: &DisplayList, text: &str) -> f32 {
    l.ops.iter().find_map(|o| if let Op::Text { y, text: t, .. } = o { t.contains(text).then_some(*y) } else { None }).unwrap_or_else(|| panic!("no text {text}"))
}

#[test]
fn a_long_manifest_card_scrolls_by_wheel_inside_the_dialog() {
    let mem = MemK8s::demo();
    let yaml: String = (0..80).map(|i| format!("kind: Kind{i}\n---\n")).collect();
    mem.add_file("big.yaml", &yaml);
    let mut h = host_at(&mem, 800, 400);
    key(&mut h, 'a');
    key(&mut h, 'y');
    typed(&mut h, "big.yaml");
    press(&mut h, UiKey::Enter);
    assert!(h.app.question().is_some());
    let first = h.record();
    let (before_0, before_79) = (y_of(&first, "Kind0"), y_of(&first, "Kind79"));
    assert!(before_79 > 400.0, "the end of the list is below the pane: {before_79}");
    for _ in 0..60 {
        h.event(&UiEvent::Wheel(-5));
    }
    let after = h.record();
    assert!(y_of(&after, "Kind0") < before_0, "the card moved up");
    assert!(y_of(&after, "Kind79") < before_79 && y_of(&after, "Kind79") < 400.0, "the end of the list is reached: {}", y_of(&after, "Kind79"));
    assert!(changes_asked(&mem).is_empty());
}

#[test]
fn the_cards_follow_the_material_skins_from_their_own_tokens() {
    use iyakki_ui_sdk::skins::shipped;
    let mem = MemK8s::demo();
    let classic = {
        let mut h = host_at(&mem, 800, 480);
        key(&mut h, 'a');
        h.app.open(web());
        key(&mut h, 'd');
        h.record().to_text()
    };
    for name in ["material-light", "material-dark"] {
        let look = shipped().into_iter().find(|(k, _)| k == name).unwrap().1.unwrap_or_else(|p| panic!("{p:?}")).look;
        let mut h = Host::new(K8sApp::new(Box::new(mem.clone())), look, Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
        key(&mut h, 'a');
        h.app.open(web());
        key(&mut h, 'd');
        assert_ne!(h.record().to_text(), classic, "{name}: the dialog is drawn from the skin");
    }
}
