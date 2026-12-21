//! What the second slice of K8S adds (F-SDK-1122): the Forwards page (list, start after a card, stop after a question), the Related and Instances tabs, the reveal of a
//! secret's values, and the shell in a pod on the terminal view. Every test is over the in-memory cluster.

use iyakki_ui_sdk::app::UiApp;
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

/// The app with the namespace `default` chosen (a forward goes to one namespace).
fn in_default(mem: &MemK8s) -> Host<K8sApp> {
    mem.clone().set_view("default", "pods");
    host(mem)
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

/// What the cluster was asked to do that is not a read.
fn doings(mem: &MemK8s) -> Vec<String> {
    mem.asked().into_iter().filter(|a| a.starts_with("forward ") || a.starts_with("stop forward") || a.starts_with("reveal ") || a.starts_with("shell ")).collect()
}

// ---- the words of a forward

#[test]
fn the_words_a_person_types_give_an_object_a_port_and_maybe_a_local_port() {
    use iyakki_ui_sdk::k8s::parse_forward;
    assert_eq!(parse_forward("svc/web 80").unwrap(), ("svc".into(), "web".into(), 80, None));
    assert_eq!(parse_forward("Service/web 18080:80").unwrap(), ("svc".into(), "web".into(), 80, Some(18080)));
    assert_eq!(parse_forward("deploy/api 3000 18080").unwrap(), ("deployment".into(), "api".into(), 3000, Some(18080)));
    assert_eq!(parse_forward("  po/web-1   8080 ").unwrap().0, "pod");
    for (bad, word) in [("", "type what"), ("web 80", "kind/name"), ("node/n1 80", "pod, svc or deployment"), ("svc/ 80", "no name"), ("svc/web", "add the port"), ("svc/web 0", "not a port"), ("svc/web x", "not a port"), ("svc/web 99999", "not a port"), ("svc/web 1:2 3", "once"), ("svc/web 80 81 82", "more than")] {
        let e = parse_forward(bad).unwrap_err();
        assert!(e.contains(word), "{bad}: {e}");
    }
}

// ---- the Forwards page

#[test]
fn the_forwards_page_lists_what_runs_and_back_returns_to_where_it_came_from() {
    let mem = MemK8s::demo();
    mem.add_forward("default", "svc/web", 80, 40001);
    let mut h = host(&mem);
    tap(&mut h, "Forwards");
    assert_eq!(h.app.page(), Page::Forwards);
    let l = h.record();
    assert!(has_text(&l, "127.0.0.1:40001 \u{2192} default/svc/web:80") && has_text(&l, "1 running"), "{:?}", l.texts());
    tap(&mut h, "Back");
    assert_eq!(h.app.page(), Page::Browse);
    // from an object the way back is the object
    h.app.open(object("services", "default", "web"));
    key(&mut h, 'f');
    assert_eq!(h.app.page(), Page::Object, "f on an object opens the form, not the page");
    assert!(has_text(&h.record(), "Start a port-forward"));
    press(&mut h, UiKey::Esc);
    assert!(doings(&mem).is_empty());
}

#[test]
fn with_nothing_running_the_page_says_so_and_stop_asks_to_choose_first() {
    let mem = MemK8s::demo();
    let mut h = host(&mem);
    key(&mut h, 'f');
    assert!(has_text(&h.record(), "No forward runs"));
    key(&mut h, 'x');
    assert!(h.app.status().unwrap().0.contains("Choose a forward first") && !h.app.status().unwrap().1);
    assert!(doings(&mem).is_empty());
}

#[test]
fn a_forward_is_typed_reviewed_on_a_card_and_only_the_yes_starts_it() {
    let mem = MemK8s::demo();
    let mut h = in_default(&mem);
    key(&mut h, 'f');
    key(&mut h, 'n');
    assert!(has_text(&h.record(), "Start a port-forward") && has_text(&h.record(), "Forward to"), "{:?}", h.record().texts());
    typed(&mut h, "svc/web 80");
    press(&mut h, UiKey::Enter);
    let a = h.app.asking_forward().cloned().expect("the card is up");
    assert_eq!((a.namespace.as_str(), a.kind.as_str(), a.name.as_str(), a.remote, a.local), ("default", "svc", "web", 80, None));
    let l = h.record();
    assert!(has_text(&l, "Forward a port?") && has_text(&l, "cluster \"dev\" (local)") && has_text(&l, "a free port on 127.0.0.1") && has_text(&l, "svc/web port 80 in namespace default"), "{:?}", l.texts());
    assert!(doings(&mem).is_empty(), "nothing starts before the yes");
    // Esc turns it down
    press(&mut h, UiKey::Esc);
    assert!(h.app.asking_forward().is_none() && doings(&mem).is_empty());
    // again, and the yes
    key(&mut h, 'n');
    typed(&mut h, "svc/web 18080:80");
    press(&mut h, UiKey::Enter);
    assert!(has_text(&h.record(), "127.0.0.1:18080 on this computer"));
    press(&mut h, UiKey::Enter);
    assert_eq!(doings(&mem), ["forward svc/web 18080:80"]);
    assert_eq!(h.app.page(), Page::Forwards);
    assert!(h.app.status().unwrap().0.contains("Forwarding #1 127.0.0.1:18080") && h.app.status().unwrap().1, "{:?}", h.app.status());
    assert_eq!(h.app.forward_rows().len(), 1);
}

#[test]
fn a_forward_that_cannot_be_made_keeps_the_form_with_the_sentence_and_a_refusal_of_the_core_is_shown() {
    let mem = MemK8s::demo();
    // no namespace chosen: the form says to pick one
    let mut h = host(&mem);
    key(&mut h, 'f');
    key(&mut h, 'n');
    typed(&mut h, "svc/web 80");
    press(&mut h, UiKey::Enter);
    assert!(h.app.asking_forward().is_none());
    assert!(has_text(&h.record(), "Pick one namespace first"), "{:?}", h.record().texts());
    for _ in 0..10 {
        press(&mut h, UiKey::Backspace);
    }
    typed(&mut h, "node/n1 80");
    press(&mut h, UiKey::Enter);
    assert!(has_text(&h.record(), "pod, svc or deployment"), "{:?}", h.record().texts());
    press(&mut h, UiKey::Esc);
    assert!(doings(&mem).is_empty());
    // the core says no
    let mut h = in_default(&mem);
    mem.refuse_forwards(Some("Only administrators can start port-forwards."));
    key(&mut h, 'f');
    key(&mut h, 'n');
    typed(&mut h, "pod/web-1 8080");
    press(&mut h, UiKey::Enter);
    press(&mut h, UiKey::Enter);
    let (say, ok) = h.app.status().cloned().unwrap();
    assert!(!ok && say.contains("administrators"), "{say}");
    assert!(doings(&mem).is_empty() && h.app.forward_rows().is_empty());
}

#[test]
fn on_an_object_f_types_the_words_for_it_and_the_namespace_is_the_objects() {
    let mem = MemK8s::demo();
    let mut h = host(&mem);
    h.app.open(object("services", "default", "web"));
    assert!(names(&h.record()).iter().any(|n| n == "Forward"), "the object page offers Forward");
    key(&mut h, 'f');
    assert!(has_text(&h.record(), "svc/web"), "{:?}", h.record().texts());
    typed(&mut h, "80");
    press(&mut h, UiKey::Enter);
    let a = h.app.asking_forward().cloned().unwrap();
    assert_eq!((a.namespace.as_str(), a.name.as_str(), a.remote), ("default", "web", 80), "no namespace was chosen on the table: the object's is used");
    press(&mut h, UiKey::Enter);
    assert_eq!(doings(&mem), ["forward svc/web 40001:80"]);
    // a secret has nothing to forward to
    h.app.open(object("secrets", "data", "db-password"));
    assert!(!names(&h.record()).iter().any(|n| n == "Forward"));
}

fn names(l: &DisplayList) -> Vec<String> {
    l.a11y().into_iter().map(|n| n.name).collect()
}

#[test]
fn stopping_a_forward_asks_first_and_the_list_follows() {
    let mem = MemK8s::demo();
    mem.add_forward("default", "svc/web", 80, 40001);
    mem.add_forward("data", "pod/db-0", 5432, 15432);
    let mut h = host(&mem);
    key(&mut h, 'f');
    press(&mut h, UiKey::Down);
    key(&mut h, 'x');
    assert!(has_text(&h.record(), "Stop this forward?") && has_text(&h.record(), "15432"), "{:?}", h.record().texts());
    press(&mut h, UiKey::Esc);
    assert!(doings(&mem).is_empty(), "a no stops nothing");
    tap(&mut h, "Stop");
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    assert_eq!(doings(&mem), ["stop forward 2"]);
    assert_eq!(h.app.forward_rows().len(), 1);
    assert!(h.app.status().unwrap().0.contains("Stopped #2"));
    assert!(!has_text(&h.record(), "15432") && has_text(&h.record(), "40001"));
}

#[test]
fn the_forwards_are_read_again_on_the_heartbeat_so_another_screens_forward_appears() {
    let mem = MemK8s::demo();
    let mut h = host(&mem);
    key(&mut h, 'f');
    assert!(h.app.forward_rows().is_empty());
    mem.add_forward("default", "svc/web", 80, 40001);
    h.tick(2500);
    assert_eq!(h.app.forward_rows().len(), 1);
}

// ---- Related and Instances

#[test]
fn the_related_tab_lists_what_belongs_with_the_object_and_a_tap_opens_it() {
    let mem = MemK8s::demo();
    let mut h = host(&mem);
    h.app.open(object("pods", "default", "web-6d8f9c7b5-abcde"));
    assert!(names(&h.record()).iter().any(|n| n == "Related"));
    key(&mut h, '5');
    assert_eq!(h.app.tab(), Tab::Related);
    let l = h.record();
    assert!(has_text(&l, "Owner \u{b7} web") && has_text(&l, "Service \u{b7} web") && has_text(&l, "Deployments in default"), "{:?}", l.texts());
    tap(&mut h, "Owner \u{b7} web");
    assert_eq!((h.app.page(), h.app.kind()), (Page::Object, "deployments"));
    let o = h.app.object().unwrap();
    assert_eq!((o.kind.as_str(), o.ns.as_str(), o.name.as_str()), ("deployments", "default", "web"));
    assert_eq!(h.app.tab(), Tab::Summary);
    // the table behind it follows: back lists the deployments
    press(&mut h, UiKey::Esc);
    assert_eq!((h.app.kind(), h.app.namespace()), ("deployments", "default"));
}

#[test]
fn an_object_with_nothing_related_says_so() {
    let mem = MemK8s::demo();
    let mut h = host(&mem);
    h.app.open(object("secrets", "data", "db-password"));
    key(&mut h, '5');
    assert!(has_text(&h.record(), "Nothing is related to this object."));
}

#[test]
fn enter_on_the_chosen_related_row_opens_it() {
    let mem = MemK8s::demo();
    let mut h = host(&mem);
    h.app.open(object("deployments", "default", "web"));
    key(&mut h, '5');
    assert!(has_text(&h.record(), "Pods \u{b7} web-6d8f9c7b5-abcde"));
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.object().unwrap().kind, "pods", "Enter on the chosen row opens it");
}

#[test]
fn the_instances_tab_is_only_for_a_custom_resource_definition_and_lists_each_instance() {
    let mem = MemK8s::demo();
    let mut h = host(&mem);
    h.app.open(object("pods", "default", "web-6d8f9c7b5-abcde"));
    assert!(!names(&h.record()).iter().any(|n| n == "Instances"));
    key(&mut h, '6');
    assert!(h.app.status().unwrap().0.contains("Instances are for custom resource definitions") && !h.app.status().unwrap().1);
    assert_ne!(h.app.tab(), Tab::Instances);
    h.app.open(object("customresourcedefinitions", "", "widgets.example.org"));
    assert!(names(&h.record()).iter().any(|n| n == "Instances") && !names(&h.record()).iter().any(|n| n == "Logs"));
    tap(&mut h, "Instances");
    assert_eq!(h.app.tab(), Tab::Instances);
    let l = h.record();
    assert!(has_text(&l, "gear") && has_text(&l, "default \u{b7} Ready \u{b7} 2d") && has_text(&l, "spring") && has_text(&l, "data \u{b7} Not ready: Pending \u{b7} 1d"), "{:?}", l.texts());
}

// ---- reveal

#[test]
fn a_secrets_values_show_only_after_the_question_and_hide_again_by_the_button_and_by_leaving() {
    let mem = MemK8s::demo();
    let mut h = host(&mem);
    h.app.open(object("secrets", "data", "db-password"));
    key(&mut h, '2');
    assert!(has_text(&h.record(), "\u{2022}\u{2022}\u{2022}") && !has_text(&h.record(), "hunter2"));
    assert!(names(&h.record()).iter().any(|n| n == "Show values"));
    tap(&mut h, "Show values");
    assert!(h.app.asking_reveal());
    let l = h.record();
    assert!(has_text(&l, "Show the values of this secret?") && has_text(&l, "never the values") && has_text(&l, "data/db-password"), "{:?}", l.texts());
    assert!(doings(&mem).is_empty(), "nothing is fetched before the yes");
    press(&mut h, UiKey::Esc);
    assert!(!h.app.asking_reveal() && doings(&mem).is_empty());
    key(&mut h, 'v');
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    assert_eq!(doings(&mem), ["reveal secrets data/db-password"]);
    assert!(h.app.detail().revealed && h.app.tab() == Tab::Yaml);
    let l = h.record();
    assert!(has_text(&l, "hunter2") && has_text(&l, "shown in clear text") && names(&l).iter().any(|n| n == "Hide values"), "{:?}", l.texts());
    // hide by the button
    tap(&mut h, "Hide values");
    assert!(!h.app.detail().revealed && !has_text(&h.record(), "hunter2"));
    assert!(h.app.status().unwrap().0.contains("masked again"));
    // show again and leave: the next look is masked, without a question to hide
    key(&mut h, 'v');
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    assert!(has_text(&h.record(), "hunter2"));
    press(&mut h, UiKey::Esc);
    h.app.open(object("secrets", "data", "db-password"));
    key(&mut h, '2');
    assert!(!has_text(&h.record(), "hunter2"), "leaving the secret masked it again");
}

#[test]
fn only_a_secret_has_values_to_show() {
    let mem = MemK8s::demo();
    let mut h = host(&mem);
    h.app.open(object("pods", "default", "web-6d8f9c7b5-abcde"));
    assert!(!names(&h.record()).iter().any(|n| n == "Show values"));
    key(&mut h, 'v');
    assert!(!h.app.asking_reveal() && h.app.status().unwrap().0.contains("Only a secret"));
    assert!(doings(&mem).is_empty());
}

// ---- the shell in a pod

#[test]
fn the_shell_of_a_pod_opens_on_the_terminal_view_asks_first_and_back_leaves_it() {
    let mem = MemK8s::demo();
    let mut h = host(&mem);
    h.app.open(object("pods", "default", "web-6d8f9c7b5-abcde"));
    assert!(names(&h.record()).iter().any(|n| n == "Shell"));
    tap(&mut h, "Shell");
    assert_eq!(h.app.page(), Page::Shell);
    assert_eq!(doings(&mem), ["shell default/web-6d8f9c7b5-abcde app"], "the first container of a pod with two");
    assert!(h.app.terminal().is_some());
    let l = h.record();
    assert!(has_text(&l, "Shell in default/web-6d8f9c7b5-abcde") && has_text(&l, "Open a shell inside pod web-6d8f9c7b5-abcde"), "{:?}", l.texts());
    assert!(h.app.wants_keyboard());
    tap(&mut h, "Back");
    assert_eq!((h.app.page(), h.app.terminal().is_some()), (Page::Object, false));
}

#[test]
fn the_container_chosen_in_the_logs_is_the_one_the_shell_opens_in_and_a_missing_terminal_is_said() {
    let mem = MemK8s::demo();
    let mut h = host(&mem);
    h.app.open(object("pods", "default", "web-6d8f9c7b5-abcde"));
    h.app.choose_tab(Tab::Logs);
    key(&mut h, 'o');
    key(&mut h, 'x');
    assert_eq!(doings(&mem), ["shell default/web-6d8f9c7b5-abcde sidecar"]);
    tap(&mut h, "Back");
    let mem = MemK8s::demo();
    mem.set_shell(false);
    let mut h = host(&mem);
    h.app.open(object("pods", "default", "web-6d8f9c7b5-abcde"));
    key(&mut h, 'x');
    assert_eq!(h.app.page(), Page::Object);
    assert!(h.app.status().unwrap().0.contains("no terminal") && !h.app.status().unwrap().1);
    // only a pod has a shell
    h.app.open(object("deployments", "default", "web"));
    key(&mut h, 'x');
    assert!(h.app.status().unwrap().0.contains("open a pod first"));
}

// ---- the pages, drawn: names, sizes, goldens, scrolling

const SIZES: [(&str, u32, u32); 3] = [("360x740", 360, 740), ("800x480", 800, 480), ("1280x720", 1280, 720)];

fn page_of(screen: &str, mem: &MemK8s, look: Look, w: u32, hh: u32) -> Host<K8sApp> {
    let mut h = host_at_look(mem, look, w, hh);
    match screen {
        "forwards" => h.app.open_forwards(),
        "forward-card" => {
            h.app.open_forwards();
            h.app.begin_forward("");
            h.event(&UiEvent::Text("svc/web 80".into()));
            h.event(&UiEvent::Key(UiKey::Enter));
        }
        "related" => {
            h.app.open(object("pods", "default", "web-6d8f9c7b5-abcde"));
            h.app.choose_tab(Tab::Related);
        }
        "instances" => {
            h.app.open(object("customresourcedefinitions", "", "widgets.example.org"));
            h.app.choose_tab(Tab::Instances);
        }
        "revealed" => {
            h.app.open(object("secrets", "data", "db-password"));
            h.app.reveal_toggle();
            h.event(&UiEvent::Key(UiKey::Right));
            h.event(&UiEvent::Key(UiKey::Enter));
        }
        "reveal-card" => {
            h.app.open(object("secrets", "data", "db-password"));
            h.app.reveal_toggle();
        }
        "shell" => {
            h.app.open(object("pods", "default", "web-6d8f9c7b5-abcde"));
            h.app.open_shell();
        }
        other => panic!("{other}"),
    }
    h
}

fn host_at_look(mem: &MemK8s, look: Look, w: u32, hh: u32) -> Host<K8sApp> {
    Host::new(K8sApp::new(Box::new(mem.clone())), look, Arrangement::single(w, hh), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

const NEW_SCREENS: [&str; 7] = ["forwards", "forward-card", "related", "instances", "revealed", "reveal-card", "shell"];

fn seeded() -> MemK8s {
    let mem = MemK8s::demo();
    mem.add_forward("default", "svc/web", 80, 40001);
    mem.add_forward("data", "pod/db-0", 5432, 15432);
    mem
}

#[test]
fn every_new_page_names_its_controls_keeps_them_inside_the_pane_and_big_enough_for_a_finger_at_every_size_and_text_size() {
    use iyakki_ui_sdk::canvas::Role;
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                for screen in NEW_SCREENS {
                    let mut h = page_of(screen, &seeded(), Look::default(), w, hh);
                    h.touch = touch;
                    h.text_scale = scale;
                    let l = h.record();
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

fn golden(dir: &std::path::Path, kind: &str, name: &str, got: &str) {
    let file = dir.join(format!("{kind}-{name}.txt"));
    let Ok(want) = std::fs::read_to_string(&file) else {
        // the first run makes the golden file; read it and commit it (a later run compares against it)
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(&file, got).unwrap();
        eprintln!("wrote {}: read it and commit it", file.display());
        return;
    };
    assert_eq!(got, want, "the {kind} {name} frame changed; if you meant it, delete the file and run the tests once, then read the diff");
}

#[test]
fn the_new_pages_match_their_golden_files_at_three_sizes() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for (name, w, hh) in SIZES {
        for screen in NEW_SCREENS {
            let mut h = page_of(screen, &seeded(), Look::default(), w, hh);
            golden(&dir, screen, name, &h.record().to_text());
        }
    }
}

#[test]
fn the_material_skins_draw_the_new_pages_from_their_own_tokens() {
    use iyakki_ui_sdk::skins::{shipped, MATERIAL_FLAVOURS};
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for key_name in ["material-light", "material-dark"] {
        assert!(MATERIAL_FLAVOURS.contains(&key_name));
        let look = shipped().into_iter().find(|(k, _)| k == key_name).unwrap().1.unwrap_or_else(|p| panic!("{p:?}")).look;
        for screen in ["forwards", "related", "reveal-card", "shell"] {
            let got = page_of(screen, &seeded(), look.clone(), 800, 480).record().to_text();
            let classic = page_of(screen, &seeded(), Look::default(), 800, 480).record().to_text();
            golden(&dir, &format!("{screen}-{key_name}"), "800x480", &got);
            assert_ne!(classic, got, "{key_name} {screen}: the skin changes how the page is drawn");
        }
    }
}

#[test]
fn a_long_list_of_forwards_scrolls_by_wheel_trackpad_and_keys() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mem = MemK8s::demo();
    for i in 0..60u16 {
        mem.add_forward("default", &format!("svc/web-{i}"), 80, 41000 + i);
    }
    let mut h = host_at_look(&mem, Look::default(), 800, 400);
    h.app.open_forwards();
    let l = h.record();
    let s = check(&mut h, &Probe::new("the forwards", iyakki_ui_sdk::geom::Rect::new(0.0, l.height * 0.65, l.width, l.height * 0.25)).with_keys()).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}

#[test]
fn many_instances_scroll_by_wheel_trackpad_and_keys() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mem = MemK8s::demo();
    mem.add_instances(120);
    let mut h = host_at_look(&mem, Look::default(), 800, 400);
    h.app.open(object("customresourcedefinitions", "", "widgets.example.org"));
    h.app.choose_tab(Tab::Instances);
    let l = h.record();
    let s = check(&mut h, &Probe::new("the instances", iyakki_ui_sdk::geom::Rect::new(0.0, l.height * 0.65, l.width, l.height * 0.25)).with_keys()).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}

#[test]
fn an_instance_list_the_port_cut_says_how_many_there_are() {
    let mem = MemK8s::demo();
    mem.add_instances(10);
    mem.cut_instances_to(5);
    let mut h = host(&mem);
    h.app.open(object("customresourcedefinitions", "", "widgets.example.org"));
    h.app.choose_tab(Tab::Instances);
    assert!(has_text(&h.record(), "5 of 12 instances are listed"), "{:?}", h.record().texts());
}

// ---- F-SDK-2100: the chosen cluster handed to the AI IDE

fn ide_asked(mem: &MemK8s) -> Vec<String> {
    mem.asked().into_iter().filter(|a| a.starts_with("use in ide")).collect()
}

#[test]
fn i_asks_first_and_only_the_yes_hands_the_chosen_cluster_to_the_ai_ide_at_three_sizes() {
    for (w, hh) in [(360, 740), (800, 480), (1280, 720)] {
        let mem = MemK8s::demo();
        let mut h = host_at(&mem, w, hh);
        key(&mut h, 'i');
        let l = h.record();
        assert!(has_text(&l, "The AI IDE will work on") && has_text(&l, "(local)"), "{w}x{hh}: {:?}", l.texts());
        assert!(ide_asked(&mem).is_empty(), "the card changes nothing");
        press(&mut h, UiKey::Esc);
        assert!(ide_asked(&mem).is_empty());
        key(&mut h, 'i');
        tap(&mut h, "Use in the AI IDE");
        assert_eq!(ide_asked(&mem), ["use in ide managed"], "{w}x{hh}");
        let l = h.record();
        assert!(has_text(&l, "AI IDE now uses"), "{:?}", l.texts());
    }
}

#[test]
fn a_person_who_may_not_hand_it_over_gets_the_refusal_in_words_and_nothing_changes() {
    let mem = MemK8s::demo();
    mem.set_admin(false);
    let mut h = host(&mem);
    key(&mut h, 'i');
    tap(&mut h, "Use in the AI IDE");
    assert_eq!(h.app.status().map(|s| s.1), Some(false));
    assert!(h.app.status().unwrap().0.contains("administrator"), "{:?}", h.app.status());
    assert!(mem.ide_cluster().is_none());
}

#[test]
fn the_hand_over_follows_the_cluster_the_person_chose() {
    let mem = MemK8s::demo();
    let mut h = host(&mem);
    key(&mut h, 'c');
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Enter);
    key(&mut h, 'i');
    tap(&mut h, "Use in the AI IDE");
    assert_eq!(mem.ide_cluster().as_deref(), Some("profile:gpu-box"));
}

/// F-SDK-2100 (lane W10): the cluster switcher with no cluster in the list says in one sentence what to do.
#[test]
fn the_switcher_with_no_cluster_says_what_to_do_in_one_sentence() {
    let mem = MemK8s::demo();
    mem.set_no_clusters();
    let mut h = host(&mem);
    key(&mut h, 'c');
    assert_eq!(h.app.page(), Page::Clusters);
    let l = h.record();
    assert!(has_text(&l, "No cluster is set up yet: press Start on the main screen to run the dev cluster here."), "{:?}", l.texts());
}

fn full_motion_reveal_card(mem: &MemK8s) -> Host<K8sApp> {
    let mut h = host(mem);
    h.set_look(Look { motion: iyakki_ui_sdk::look::Motion::Full, ..Look::default() });
    h.tick(1000);
    h.app.open(object("secrets", "data", "db-password"));
    key(&mut h, '2');
    tap(&mut h, "Show values");
    h.tick(1050);
    h.record();
    h.tick(4000);
    assert!(has_text(&h.record(), "Show the values of this secret?"));
    h
}

/// F-SDK-811b: the questions of the cluster app keep being drawn after the answer until their exit is over.
#[test]
fn a_cancelled_reveal_card_fades_out_and_is_dropped_when_closed() {
    let mem = MemK8s::demo();
    let mut h = full_motion_reveal_card(&mem);
    press(&mut h, UiKey::Esc);
    h.tick(4010);
    assert!(!h.app.asking_reveal());
    assert!(has_text(&h.record(), "Show the values of this secret?"), "the card vanished at the answer: no exit was seen");
    h.tick(12000);
    assert!(!has_text(&h.record(), "Show the values of this secret?"), "the card stayed after its exit");
    assert!(doings(&mem).is_empty());
}

#[test]
fn a_confirmed_reveal_card_runs_at_once_and_fades_out_after() {
    let mem = MemK8s::demo();
    let mut h = full_motion_reveal_card(&mem);
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    h.tick(4010);
    assert_eq!(doings(&mem), ["reveal secrets data/db-password"], "the reveal waited for the fade");
    assert!(has_text(&h.record(), "Show the values of this secret?"));
    h.tick(12000);
    assert!(!has_text(&h.record(), "Show the values of this secret?"));
}

// ---- the cluster state follows the cluster while the screen stays open (KI-47163, KI-48371)

fn has_control(l: &DisplayList, name: &str) -> bool {
    names(l).iter().any(|n| n == name)
}

#[test]
fn an_open_screen_learns_that_the_dev_cluster_was_stopped_and_offers_start_without_being_reopened() {
    // KI-47163: after Stop in Settings the open tile said `not running (stopped). Start it to read it.` with no Start button until it was closed and opened again
    let mem = MemK8s::demo();
    let mut h = host(&mem);
    h.tick(2500);
    assert!(!has_control(&h.record(), "Start"), "running: no Start");
    mem.set_cluster_state("managed", ClusterState::Stopped);
    mem.set_down(Some("The dev cluster is not running (stopped). Start it to read it."));
    h.tick(5000);
    let l = h.record();
    assert!(has_control(&l, "Start"), "the Start button appears on the next beat: {:?}", names(&l));
    // Refresh reads the state too
    mem.set_cluster_state("managed", ClusterState::Running);
    mem.set_down(None);
    tap(&mut h, "Refresh");
    assert!(!has_control(&h.record(), "Start"), "running again after Refresh: no Start");
}

#[test]
fn after_start_the_starting_line_and_the_start_button_go_when_the_cluster_runs() {
    // KI-48371: `Starting the dev cluster...` and Start stayed on the screen although the nodes were Ready
    let mem = MemK8s::demo();
    mem.set_cluster_state("managed", ClusterState::Stopped);
    let mut h = host(&mem);
    h.tick(2500);
    tap(&mut h, "Start");
    let l = h.record();
    assert!(has_text(&l, "Starting the dev cluster"), "{:?}", l.texts());
    assert!(mem.asked().iter().any(|a| a == "start"));
    mem.set_cluster_state("managed", ClusterState::Starting(String::new()));
    h.tick(5000);
    assert!(has_text(&h.record(), "Starting the dev cluster"), "still starting: the line stays");
    mem.set_cluster_state("managed", ClusterState::Running);
    h.tick(7500);
    let l = h.record();
    assert!(!has_text(&l, "Starting the dev cluster"), "the line goes once it runs: {:?}", l.texts());
    assert!(!has_control(&l, "Start"), "{:?}", names(&l));
}
