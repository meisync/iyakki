//! F-SDK-9200 (tests first): the real `RegistryPort` of the Clusters registry page over the registry file the old `clusters_panel.rs` kept, with the
//! old page's rules (a guest sees nothing, a user switches among what is visible, only operators and administrators manage). A private data folder per test;
//! nothing starts a cluster.

use iyakki_shared::clusters::{Kind, Registry};

use super::{cluster, Env};
use crate::apps::tests::cx_with_admin_store;

fn world(tag: &str) -> Env {
    cx_with_admin_store(tag).settings_env()
}

/// An administrator's registry with one remote profile and one extra local cluster added through the old store.
fn two_more(env: &Env) {
    let mut reg = Registry::load(&env.dir, &env.user);
    reg.add_remote("gpu box", Kind::Remote, "/tmp/never-read-kubeconfig", "", "").unwrap();
    reg.add_local("second").unwrap();
    reg.save(&env.dir, &env.user).unwrap();
}

#[test]
fn the_registry_lists_what_the_account_sees_with_the_active_mark_and_the_kind() {
    let env = world("rg-rows");
    let r = cluster::registry_port(&env);
    let rows = r.rows().unwrap();
    assert_eq!(rows.len(), 1, "only the machine's own cluster at first");
    assert!(rows[0].id == "local" && rows[0].active && !rows[0].local && rows[0].kind == "this machine", "{rows:?}");
    two_more(&env);
    let rows = r.rows().unwrap();
    assert_eq!(rows.len(), 3);
    let gpu = rows.iter().find(|x| x.name == "gpu box").unwrap();
    assert!(!gpu.local && gpu.kind == "remote" && !gpu.active && !gpu.status.is_empty(), "{gpu:?}");
    let second = rows.iter().find(|x| x.name == "second").unwrap();
    assert!(second.local && !second.autostart, "{second:?}");
}

#[test]
fn switching_makes_a_cluster_active_is_saved_and_a_name_that_is_not_there_is_refused() {
    let env = world("rg-switch");
    two_more(&env);
    let r = cluster::registry_port(&env);
    assert!(r.set_active("nothing-here").is_err());
    r.set_active("gpu-box").unwrap();
    assert_eq!(Registry::load(&env.dir, &env.user).active, "gpu-box");
    assert!(r.rows().unwrap().iter().any(|x| x.id == "gpu-box" && x.active));
}

#[test]
fn autostart_is_for_an_extra_local_cluster_only_and_is_saved() {
    let env = world("rg-auto");
    two_more(&env);
    let r = cluster::registry_port(&env);
    assert!(r.set_autostart("gpu-box", true).unwrap_err().contains("local"), "a remote cluster does not start with the computer");
    assert!(r.set_autostart("local", true).unwrap_err().contains("own"), "the machine's own cluster has its own switch");
    r.set_autostart("second", true).unwrap();
    assert!(Registry::load(&env.dir, &env.user).get("second").unwrap().autostart);
}

#[test]
fn forgetting_a_remote_profile_and_removing_a_local_cluster_change_only_the_list_and_refuse_the_wrong_kind() {
    let env = world("rg-remove");
    two_more(&env);
    let r = cluster::registry_port(&env);
    assert!(r.forget_remote("second").unwrap_err().contains("local"), "a local cluster is removed, not forgotten");
    assert!(r.remove_local("gpu-box", false).is_err(), "a remote profile is forgotten, not removed");
    assert!(r.remove_local("local", false).unwrap_err().contains("built-in"), "the machine's own cluster stays in the list");
    r.forget_remote("gpu-box").unwrap();
    r.remove_local("second", false).unwrap();
    let reg = Registry::load(&env.dir, &env.user);
    assert!(reg.get("gpu-box").is_none() && reg.get("second").is_none() && reg.get("local").is_some());
    assert!(r.forget_remote("gpu-box").is_err(), "the second time there is nothing to forget");
}

#[test]
fn a_guest_sees_no_cluster_and_may_not_switch() {
    let mut env = world("rg-guest");
    two_more(&env);
    env.session.role = iyakki_sec::policy::Role::Guest;
    let r = cluster::registry_port(&env);
    assert!(r.rows().unwrap().is_empty());
    assert!(r.set_active("gpu-box").is_err());
}

/// F-SDK-9201 on the real port (written after the code: the panel side was test first on the fake): rename, visibility, Advanced, adding a remote and a local
/// cluster and the detail line go through the old registry file with the old rules. Nothing starts a cluster.
#[test]
fn the_other_actions_change_the_registry_file_with_the_old_rules_and_a_remote_test_answers_by_polling() {
    let env = world("rg-more");
    two_more(&env);
    let r = cluster::registry_port(&env);
    r.rename("gpu-box", "workshop").unwrap();
    assert_eq!(Registry::load(&env.dir, &env.user).get("gpu-box").unwrap().name, "workshop", "the id stays, the name changes");
    assert!(r.rename("nothing-here", "x").is_err() && r.rename("gpu-box", "").is_err(), "an unknown cluster and an empty name are refused in words");
    r.set_visible("gpu-box", false).unwrap();
    assert!(!r.rows().unwrap().iter().find(|x| x.id == "gpu-box").unwrap().visible);
    r.set_advanced(true).unwrap();
    assert!(Registry::load(&env.dir, &env.user).advanced);
    r.add_remote("far", "/tmp/never-read-kubeconfig-2").unwrap();
    // a third local cluster is over the usual limit: refused with the cost in words until Advanced is on (it is on here)
    r.add_local("third").unwrap();
    let rows = r.rows().unwrap();
    assert!(rows.iter().any(|x| x.name == "far" && !x.local) && rows.iter().any(|x| x.name == "third" && x.local), "{rows:?}");
    assert!(r.add_remote("far", "/tmp/again").is_err(), "the same name twice is refused");
    assert!(!r.detail("gpu-box").unwrap().is_empty());
    assert!(r.detail("nothing-here").is_err());
    // the machine's own cluster is not started or stopped from here
    assert!(r.set_running("local", true).unwrap_err().contains("Only an extra local cluster"));
    // a connection test that was never begun has no answer
    assert!(r.test_result("gpu-box").is_none());
}

/// F-SDK-7503 / Q-HP-CHECK-1203 (test first): the SDK Settings is the default, so the classic pages that have no SDK panel are LISTED here, each one named, and a page
/// that gets a panel (or a new classic page) fails this test until the list and `docs/development/SETTINGS-CLASSIC-ONLY-PAGES.md` say so. Each page of the list is
/// either ported (it leaves the list) or explicitly parked in that document with its reason. The list is by page label (`Tab::label`).
const CLASSIC_ONLY: &[&str] = &[];

/// A classic page that is ported under another title: (the classic label, the title of its SDK panel).
const RENAMED: &[(&str, &str)] = &[("RAG", "Documents (RAG)")];

#[test]
fn every_classic_page_without_an_sdk_panel_is_listed_and_the_list_is_in_the_parked_pages_document() {
    use crate::apps::settings::Tab;
    let env = world("rg-classic-only");
    let reg = super::real_registry(&env);
    let sdk: std::collections::BTreeSet<String> = reg.panels().iter().map(|p| p.title().to_string()).collect();
    let mut only: Vec<&str> = Tab::ORDER.iter().map(|t| t.label()).filter(|l| !sdk.contains(*l) && !RENAMED.iter().any(|(c, n)| c == l && sdk.contains(*n))).collect();
    only.sort();
    assert_eq!(only, CLASSIC_ONLY.to_vec(), "the classic pages with no SDK panel changed: update CLASSIC_ONLY and the document");
    let doc = include_str!("../../../../../docs/development/SETTINGS-CLASSIC-ONLY-PAGES.md");
    for page in CLASSIC_ONLY {
        assert!(doc.contains(&format!("| {page} |")), "{page} has no row (ported or parked, with the reason) in SETTINGS-CLASSIC-ONLY-PAGES.md");
    }
}
