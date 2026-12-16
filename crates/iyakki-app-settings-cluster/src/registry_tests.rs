//! The cluster registry panel (F-SDK-3701, first slice: the list, switching the active cluster, autostart of a local cluster, removing a local one and
//! forgetting a remote one) on the in-memory port. Written before the panel: each test was run and seen to fail (the module did not exist) before the code.

use super::kit_tests::*;
use crate::ports::*;
use crate::registry::RegistryPanel;
use iyakki_settings_panel::SettingsPanel;
use iyakki_ui_sdk::event::UiKey;

type H = iyakki_ui_sdk::host::Host<PanelApp<RegistryPanel>>;

fn page() -> (MemRegistry, H) {
    let m = MemRegistry::new();
    let h = host(RegistryPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

fn status(h: &H) -> String {
    h.app.p.status().map(|s| s.1.clone()).unwrap_or_default()
}

fn choose(h: &mut H, row: usize) {
    for _ in 0..row {
        press(h, UiKey::Down);
    }
}

#[test]
fn the_panel_is_for_everyone_who_may_switch_with_its_port_name_two_tools_and_a_summary() {
    let m = MemRegistry::new();
    let p = RegistryPanel::new(Box::new(m.clone()));
    assert_eq!((p.id(), p.port(), p.title().as_str()), ("registry", "RegistryPort", "Cluster registry"));
    assert!(!p.gate().admin_only, "a user switches among the clusters they see");
    assert!(p.keywords().contains("kubeconfig") && p.keywords().contains("autostart"));
    assert_eq!(p.tool_specs().iter().map(|t| (t.name.as_str(), t.ask)).collect::<Vec<_>>(), [("clusters_registry_status", false), ("clusters_registry_set_active", true)]);
    assert!(p.runs_tools());
    assert_eq!(p.summary().unwrap(), "3 clusters, active: This machine");
}

#[test]
fn the_page_lists_every_cluster_with_its_kind_status_and_the_active_mark() {
    let (_m, mut h) = page();
    let l = h.record();
    assert!(has_text(&l, "This machine") && has_text(&l, "active") && has_text(&l, "this machine \u{b7} running"));
    assert!(has_text(&l, "Lab k3s") && has_text(&l, "local \u{b7} stopped"));
    assert!(has_text(&l, "Prod") && has_text(&l, "remote \u{b7} unreachable: connection refused"));
    assert!(!names(&l).iter().any(|n| n == "Prod [active]"));
}

#[test]
fn enter_makes_the_chosen_cluster_active_and_it_is_audited_by_name() {
    let (m, mut h) = page();
    choose(&mut h, 1);
    press(&mut h, UiKey::Enter);
    assert_eq!(m.active(), "lab");
    assert!(m.audit_log().contains(&("settings.clusters".to_string(), "active=lab".to_string())));
    assert!(status(&h).contains("Lab k3s is the active cluster"));
    assert!(has_text(&h.record(), "active") && !names(&h.record()).iter().any(|n| n == "Make active (Lab k3s)"));
}

#[test]
fn a_user_may_switch_but_not_start_remove_or_forget_and_each_refusal_is_audited() {
    let (m, mut h) = page();
    m.set_admin(false);
    choose(&mut h, 1);
    key(&mut h, 's');
    assert!(status(&h).contains("Only administrators"));
    assert!(m.calls().is_empty());
    key(&mut h, 'x');
    assert!(!h.app.p.asking(), "no card is opened for a person who may not remove");
    assert!(m.audit_log().iter().any(|(a, d)| a == "settings.denied" && d == "Cluster registry"));
    press(&mut h, UiKey::Enter);
    assert_eq!(m.active(), "lab", "switching is for everyone");
}

#[test]
fn autostart_is_for_a_local_cluster_only_and_flips_the_setting() {
    let (m, mut h) = page();
    choose(&mut h, 1);
    key(&mut h, 's');
    assert_eq!(m.calls(), vec!["autostart lab true".to_string()]);
    assert!(m.audit_log().contains(&("settings.clusters".to_string(), "autostart lab=on".to_string())));
    choose(&mut h, 1);
    key(&mut h, 's');
    assert!(status(&h).contains("A remote cluster starts by itself"), "{}", status(&h));
    assert_eq!(m.calls().len(), 1);
}

#[test]
fn removing_asks_first_keeps_the_data_unless_told_otherwise_and_this_machine_cannot_go() {
    let (m, mut h) = page();
    choose(&mut h, 1);
    key(&mut h, 'x');
    assert!(h.app.p.asking() && h.app.p.question().unwrap().contains("keeps its data"), "{:?}", h.app.p.question());
    press(&mut h, UiKey::Esc);
    assert!(m.calls().is_empty() && !h.app.p.asking(), "a no changes nothing");
    key(&mut h, 'x');
    press(&mut h, UiKey::Enter);
    assert_eq!(m.calls(), vec!["remove lab keep".to_string()]);
    assert!(status(&h).contains("Lab k3s was removed") && !names(&h.record()).iter().any(|n| n.starts_with("Lab k3s:")), "gone from the list; only the status line names it");
    // deleting the data is a different, dangerous card
    let (m, mut h) = page();
    choose(&mut h, 1);
    key(&mut h, 'D');
    assert!(h.app.p.question().unwrap().contains("deletes its data"));
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    assert_eq!(m.calls(), vec!["remove lab delete".to_string()]);
    // the cluster of this machine is never offered for removal
    let (m, mut h) = page();
    key(&mut h, 'x');
    assert!(!h.app.p.asking() && status(&h).contains("This machine cannot be removed"));
    assert!(m.calls().is_empty());
}

#[test]
fn forgetting_a_remote_cluster_only_forgets_the_profile_and_says_so() {
    let (m, mut h) = page();
    choose(&mut h, 2);
    key(&mut h, 'x');
    assert!(h.app.p.question().unwrap().contains("only forgets the profile"), "{:?}", h.app.p.question());
    press(&mut h, UiKey::Enter);
    assert_eq!(m.calls(), vec!["forget prod".to_string()]);
    assert!(m.audit_log().contains(&("settings.clusters".to_string(), "forget=prod".to_string())));
}

#[test]
fn the_tools_say_the_registry_and_switch_through_the_same_checks_as_the_keys() {
    let (m, mut h) = page();
    let said = h.app.p.run_tool("clusters_registry_status", "{}").unwrap();
    assert!(said.contains("This machine (active)") && said.contains("Lab k3s") && said.contains("Prod"), "{said}");
    assert!(h.app.p.run_tool("clusters_registry_set_active", r#"{"cluster":"nowhere"}"#).is_err());
    h.app.p.run_tool("clusters_registry_set_active", r#"{"cluster":"lab k3s"}"#).unwrap();
    assert_eq!(m.active(), "lab");
    assert!(h.app.p.run_tool("clusters_registry_set_active", "{}").is_err(), "a call that names no cluster is refused");
    assert!(h.app.p.run_tool("nope", "{}").is_err());
}

#[test]
fn an_unreadable_registry_says_why_and_the_port_can_refuse_a_change() {
    let (m, mut h) = page();
    m.refuse_next("The registry file is busy.");
    choose(&mut h, 1);
    press(&mut h, UiKey::Enter);
    assert!(status(&h).contains("The registry file is busy."));
    assert_eq!(m.active(), "this-machine");
    m.set_error(Some("The registry cannot be read."));
    assert!(has_text(&h.record(), "The registry cannot be read."));
}

#[test]
fn the_page_draws_at_five_sizes_and_both_text_sizes_and_every_control_answers_a_finger() {
    let make = || RegistryPanel::new(Box::new(MemRegistry::new()));
    at_every_size(&make, &["Make active (Lab k3s)", "Lab k3s on/off", "More (Lab k3s)"], None);
    touchable(&make);
}

// ---- F-SDK-9201: the other actions of the old registry page (rename, start and stop, test, add remote and local, visibility, Advanced, detail, GPU badge).
// Written before the code: each test was run and seen to fail (the keys did nothing, `calls()` stayed empty) before the panel learned them.

use crate::kit_tests::{fill, F};

#[test]
fn rename_asks_for_the_new_name_keeps_the_id_and_an_empty_name_is_refused() {
    let (m, mut h) = page();
    choose(&mut h, 1);
    key(&mut h, 'n');
    assert!(h.app.p.form_open(), "n opens the rename form");
    fill(&mut h, &[F::T("Workshop")]);
    assert_eq!(m.calls(), vec!["rename lab Workshop".to_string()]);
    assert!(m.audit_log().contains(&("settings.clusters".to_string(), "rename=lab".to_string())));
    assert!(has_text(&h.record(), "Workshop"), "the list shows the new name");
    // an empty name keeps the form open and says why; nothing is changed
    let (m, mut h) = page();
    choose(&mut h, 1);
    key(&mut h, 'n');
    fill(&mut h, &[F::S]);
    assert!(h.app.p.form_open() && m.calls().is_empty(), "{:?}", status(&h));
}

#[test]
fn start_and_stop_ask_first_start_names_the_cost_and_a_remote_cluster_has_neither() {
    let (m, mut h) = page();
    choose(&mut h, 1);
    key(&mut h, 'b');
    assert!(h.app.p.asking() && h.app.p.question().unwrap().contains("uses memory and processor"), "{:?}", h.app.p.question());
    press(&mut h, UiKey::Esc);
    assert!(m.calls().is_empty(), "a no starts nothing");
    key(&mut h, 'b');
    press(&mut h, UiKey::Enter);
    assert_eq!(m.calls(), vec!["start lab".to_string()]);
    assert!(m.audit_log().contains(&("settings.clusters".to_string(), "start=lab".to_string())));
    // now it runs: the same key stops it
    key(&mut h, 'b');
    assert!(h.app.p.question().unwrap().starts_with("Stop"), "{:?}", h.app.p.question());
    press(&mut h, UiKey::Enter);
    assert_eq!(m.calls(), vec!["start lab".to_string(), "stop lab".to_string()]);
    choose(&mut h, 1);
    key(&mut h, 'b');
    assert!(!h.app.p.asking() && status(&h).contains("only a local cluster"), "{}", status(&h));
}

#[test]
fn the_connection_test_runs_on_a_worker_and_the_answer_is_read_by_polling() {
    let (m, mut h) = page();
    choose(&mut h, 2);
    key(&mut h, 't');
    assert_eq!(m.calls(), vec!["test prod".to_string()]);
    assert!(status(&h).contains("Testing Prod"), "{}", status(&h));
    h.tick(10);
    assert!(status(&h).contains("Testing Prod"), "the first poll has no answer yet: {}", status(&h));
    h.tick(20);
    assert!(status(&h).contains("Prod: connection refused"), "{}", status(&h));
    // a test is a read: a user may run it
    let (m, mut h) = page();
    m.set_admin(false);
    choose(&mut h, 2);
    key(&mut h, 't');
    assert_eq!(m.calls(), vec!["test prod".to_string()]);
}

#[test]
fn adding_a_remote_cluster_takes_a_name_and_a_kubeconfig_path_and_is_for_administrators() {
    let (m, mut h) = page();
    key(&mut h, 'R');
    assert!(h.app.p.form_open());
    fill(&mut h, &[F::T("gpu-box"), F::T("/data/gpu-box.yaml")]);
    assert_eq!(m.calls(), vec!["add-remote gpu-box /data/gpu-box.yaml".to_string()]);
    assert!(m.audit_log().contains(&("settings.clusters".to_string(), "add remote=gpu-box".to_string())));
    assert!(has_text(&h.record(), "gpu-box"), "the new cluster is in the list");
    // without a name nothing is added and the form stays
    let (m, mut h) = page();
    key(&mut h, 'R');
    fill(&mut h, &[F::S, F::T("/data/x.yaml")]);
    assert!(h.app.p.form_open() && m.calls().is_empty());
    // a user is refused before a form opens
    let (m, mut h) = page();
    m.set_admin(false);
    key(&mut h, 'R');
    assert!(!h.app.p.form_open() && status(&h).contains("Only administrators"));
}

#[test]
fn adding_a_local_cluster_shows_the_cost_warning_and_asks_before_it_adds() {
    let (m, mut h) = page();
    key(&mut h, 'L');
    fill(&mut h, &[F::T("scratch")]);
    assert!(h.app.p.asking() && h.app.p.question().unwrap().contains("uses memory and processor"), "{:?}", h.app.p.question());
    assert!(m.calls().is_empty(), "the form alone changes nothing");
    press(&mut h, UiKey::Enter);
    assert_eq!(m.calls(), vec!["add-local scratch".to_string()]);
    assert!(has_text(&h.record(), "scratch"));
}

#[test]
fn this_machine_stays_visible_and_the_page_says_so_instead_of_saying_it_is_hidden() {
    // KI-22001 (found on the Lenovo 2026-12-15): Hide from users on the built-in row answered "This machine is hidden to users." while the registry
    // keeps it visible (the built-in cluster is always visible to users), and the row showed no badge.
    let (m, mut h) = page();
    key(&mut h, 'v');
    assert!(m.calls().is_empty(), "nothing is asked of the registry for the built-in cluster: {:?}", m.calls());
    assert!(status(&h).contains("always visible"), "{}", status(&h));
    assert!(!status(&h).contains("hidden"), "{}", status(&h));
}

#[test]
fn visibility_to_users_and_advanced_flip_and_say_what_they_do() {
    let (m, mut h) = page();
    choose(&mut h, 1);
    key(&mut h, 'v');
    assert_eq!(m.calls(), vec!["visible lab false".to_string()]);
    assert!(has_text(&h.record(), "hidden from users"), "{:?}", names(&h.record()));
    key(&mut h, 'v');
    assert_eq!(m.calls().last().unwrap(), "visible lab true");
    key(&mut h, 'A');
    assert_eq!(m.calls().last().unwrap(), "advanced true");
    assert!(status(&h).contains("memory and processor"), "the cost is said: {}", status(&h));
    key(&mut h, 'A');
    assert_eq!(m.calls().last().unwrap(), "advanced false");
    // visibility is for administrators
    let (m, mut h) = page();
    m.set_admin(false);
    choose(&mut h, 1);
    key(&mut h, 'v');
    assert!(m.calls().is_empty() && status(&h).contains("Only administrators"));
}

#[test]
fn the_detail_says_version_nodes_and_last_error_and_the_list_shows_the_gpu_badge() {
    let (m, mut h) = page();
    m.set_gpu("lab", Some("1 x RTX"));
    assert!(has_text(&h.record(), "GPU 1 x RTX"), "{:?}", names(&h.record()));
    choose(&mut h, 2);
    key(&mut h, 'i');
    assert!(status(&h).contains("Prod: unreachable") && status(&h).contains("last error: connection refused"), "{}", status(&h));
    let (_m2, mut h2) = page();
    key(&mut h2, 'i');
    assert!(status(&h2).contains("version v1.30.2") && status(&h2).contains("3 of 3 nodes ready"), "{}", status(&h2));
}

/// F-SDK-870 (kit): a long form in a short pane moves under a finger's drag (the Settings host gives the finger to the page). Before the kit routed
/// `Gesture` to an open form, the drag was dropped and the form stayed where it was.
#[test]
fn a_long_form_moves_under_a_finger_drag() {
    use iyakki_ui_sdk::event::{Gesture, UiEvent};
    let mut h = host(RegistryPanel::new(Box::new(MemRegistry::new())), (360, 220));
    key(&mut h, 'R');
    let before = h.record();
    assert!(has_text(&before, "Add a remote cluster"), "the remote cluster form is open");
    h.event(&UiEvent::Gesture(Gesture::DragStart { x: 180.0, y: 110.0 }));
    h.event(&UiEvent::Gesture(Gesture::Drag { dx: 0.0, dy: -90.0 }));
    assert_ne!(before.to_text(), h.record().to_text(), "the finger moved the form's body");
}
