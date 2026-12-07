//! The Clusters (dev cluster) panel on the in-memory port: the list of clusters with their chips and the line for the chosen one, the person's own choices
//! (test, default for me or a workspace, hide, disconnect after a plan, vault profiles), the card about this machine's own cluster for each situation,
//! plans that are read on the page and run only when approved (set up, start, stop, restart, upgrade, registry), logs, the typed confirmation of reset
//! and uninstall, jobs that the port runs and the page reads on its heartbeat, who may change the machine, and the page at five sizes at both text
//! sizes and under a finger.

use super::kit_tests::*;
use crate::devcluster::DevClusterPanel;
use crate::ports::*;
use iyakki_settings_panel::SettingsPanel;
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::event::UiKey;

type H = iyakki_ui_sdk::host::Host<PanelApp<DevClusterPanel>>;

fn managed(state: &str) -> Machine {
    Machine { situation: Situation::Managed, state: state.into(), backend: "native k3s".into(), autostart: false, fixed_ip: false, offline: false, line: "v1.31, node Ready, 12 pods, disk 30%".into() }
}

fn clusters() -> (MemDevCluster, H) {
    let m = MemDevCluster::new();
    m.put(MemDevCluster::local());
    m.put(MemDevCluster::remote());
    let h = host(DevClusterPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

fn status(h: &H) -> String {
    h.app.p.status().map(|s| s.1.clone()).unwrap_or_default()
}

fn plan(kind: PlanKind, title: &str, blocked: &str) -> Plan {
    Plan { title: title.into(), text: format!("{title}\n\nWhat happens:\n  - the first thing\n  - the second thing"), blocked: blocked.into(), kind }
}

#[test]
fn the_panel_is_an_administrator_page_with_the_old_names_and_the_seven_tools_of_the_old_page() {
    let m = MemDevCluster::new();
    let p = DevClusterPanel::new(Box::new(m.clone()));
    assert_eq!((p.id(), p.port(), p.title().as_str()), ("devcluster", "DevClusterPort", "Clusters"));
    assert_eq!(p.aliases(), ["clusters"]);
    assert!(p.gate().admin_only);
    assert!(p.keywords().contains("kubeconfig") && p.keywords().contains("podman"));
    let t = p.tool_specs();
    assert_eq!(t.iter().map(|x| (x.name.as_str(), x.ask)).collect::<Vec<_>>(), [("cluster_status", false), ("cluster_setup_plan", false), ("cluster_offline_status", false), ("k3s_environment", false), ("cluster_start", true), ("cluster_stop", true), ("cluster_offline_set", true)]);
    assert_eq!(p.summary().unwrap(), "0 clusters, 0 answering");
    m.put(MemDevCluster::local());
    assert_eq!(p.summary().unwrap(), "1 cluster, 1 answering");
}

#[test]
fn the_first_heartbeat_looks_for_clusters_once_and_the_page_says_so_while_it_looks() {
    let m = MemDevCluster::new();
    let mut h = host(DevClusterPanel::new(Box::new(m.clone())), TALL);
    assert!(has_text(&h.record(), "Looking for clusters..."));
    h.tick(10);
    assert_eq!(m.scans(), 1);
    h.tick(2000);
    assert_eq!(m.scans(), 1, "never twice by itself");
    assert!(has_text(&h.record(), "Looking for clusters..."), "still looking");
    m.finish_scan();
    assert!(has_text(&h.record(), "No kubeconfig was found"));
    key(&mut h, 'r');
    assert_eq!(m.scans(), 2);
    assert!(status(&h).contains("Looking for clusters again..."));
}

#[test]
fn every_cluster_is_listed_with_its_chips_and_the_chosen_ones_line_and_the_namespace_rule() {
    let (_m, mut h) = clusters();
    let l = h.record();
    assert!(has_text(&l, "k3s") && has_text(&l, "https://127.0.0.1:6443") && has_text(&l, "staging") && has_text(&l, "production-looking") && has_text(&l, "read-only"));
    assert!(has_text(&l, "Test the connection to check it."));
    assert!(has_text(&l, "Writes go only to the namespace shop.") && has_text(&l, "Workspace"));
    assert!(has_text(&l, "Registry") && has_text(&l, "none chosen") && has_text(&l, "A cluster whose name, context or server says"));
    press(&mut h, UiKey::Down);
    assert!(has_text(&h.record(), "The assistant only reads here: the name says"));
    tap(&mut h, "k3s");
    assert_eq!(h.app.p.selected(), 0);
}

#[test]
fn a_test_is_a_job_of_the_port_one_at_a_time_and_its_answer_is_read_on_the_heartbeat() {
    let (m, mut h) = clusters();
    key(&mut h, 't');
    assert_eq!(m.tests(), vec!["/etc/rancher/k3s/k3s.yaml".to_string()]);
    assert!(status(&h).contains("Testing the connection..."));
    assert!(has_text(&h.record(), "Working: testing the connection..."));
    key(&mut h, 't');
    assert!(!h.app.p.status().unwrap().0 && status(&h).contains("A job is still running: testing the connection."), "{}", status(&h));
    assert_eq!(m.tests().len(), 1);
    h.tick(100);
    assert!(status(&h).contains("A job is still running"), "no answer yet");
    m.finish_job(JobDone::Msg(Ok("reachable \u{b7} v1.31 \u{b7} node iyakki".into())));
    h.tick(200);
    assert!(h.app.p.status().unwrap().0 && status(&h).contains("reachable \u{b7} v1.31"), "{}", status(&h));
    assert!(!has_text(&h.record(), "Working:"));
    m.finish_job(JobDone::Msg(Err("did not answer \u{b7} check the server address".into())));
    h.tick(300);
    assert!(!h.app.p.status().unwrap().0 && status(&h).contains("did not answer"));
    assert!(m.audit_log().iter().any(|(a, _)| a == "devcluster.test"));
}

#[test]
fn defaults_for_me_and_for_a_workspace_are_recorded_and_shown_as_chips() {
    let (m, mut h) = clusters();
    key(&mut h, 'd');
    assert_eq!(m.default_me().as_deref(), Some("/etc/rancher/k3s/k3s.yaml"));
    assert!(status(&h).contains("k3s is now your default cluster"));
    assert!(has_text(&h.record(), "your default"));
    press(&mut h, UiKey::Down);
    key(&mut h, 'w');
    assert_eq!(m.default_workspaces(), vec![("shop".to_string(), "/srv/kube/staging.yaml".to_string())]);
    assert!(status(&h).contains("staging is now the cluster of workspace shop"));
    key(&mut h, 'k');
    assert_eq!(h.app.p.workspace(), 1);
    assert!(status(&h).contains("Workspace choices now apply to blog."));
    key(&mut h, 'w');
    assert_eq!(m.default_workspaces().len(), 2);
    key(&mut h, 'k');
    assert_eq!(h.app.p.workspace(), 0, "the list of workspaces wraps");
    let log: Vec<String> = m.audit_log().into_iter().map(|(a, _)| a).collect();
    assert_eq!(log, ["devcluster.default.user", "devcluster.default.workspace", "devcluster.default.workspace"]);
}

#[test]
fn an_unreadable_file_and_a_hidden_cluster_cannot_be_made_a_default_and_a_hidden_one_is_never_tested() {
    let (m, mut h) = clusters();
    let mut bad = MemDevCluster::local();
    bad.id = "/root/.kube/config".into();
    bad.title = "root's cluster".into();
    bad.unreadable = "This file is not yours to read: ask its owner for a copy.".into();
    m.put(bad);
    choose_row(&mut h, 2);
    key(&mut h, 'd');
    assert!(status(&h).contains("not yours to read") && m.default_me().is_none());
    choose_row(&mut h, 0);
    key(&mut h, 'h');
    assert_eq!(m.hidden(), vec!["/etc/rancher/k3s/k3s.yaml".to_string()]);
    assert!(has_text(&h.record(), "hidden") && has_text(&h.record(), "hidden in IYAKKI: never probed"));
    key(&mut h, 't');
    assert!(status(&h).contains("A hidden cluster is never checked. Show it first, then test it.") && m.tests().is_empty());
    key(&mut h, 'd');
    assert!(status(&h).contains("That cluster is hidden. Show it first."));
    key(&mut h, 'w');
    assert!(status(&h).contains("That cluster is hidden. Show it first."));
    key(&mut h, 'h');
    assert!(m.hidden().is_empty() && status(&h).contains("Shown again (the next look probes it)."));
}

fn choose_row(h: &mut H, i: usize) {
    for _ in 0..4 {
        press(h, UiKey::Up);
    }
    for _ in 0..i {
        press(h, UiKey::Down);
    }
}

#[test]
fn the_default_cluster_cannot_be_hidden_and_disconnect_shows_a_plan_that_changes_nothing_until_approved() {
    let (m, mut h) = clusters();
    key(&mut h, 'x');
    assert!(status(&h).contains("Nothing of yours points at this cluster, so there is nothing to disconnect.") && h.app.p.sheet().is_none());
    key(&mut h, 'd');
    key(&mut h, 'h');
    assert!(status(&h).contains("That is your default cluster.") && m.hidden().is_empty());
    key(&mut h, 'x');
    let (title, text) = h.app.p.sheet().expect("the plan is on the page");
    assert_eq!(title, "Disconnect: review, then approve");
    assert!(text.contains("Disconnect from k3s") && text.contains("- your default cluster") && text.contains("Nothing in the cluster and no kubeconfig file is changed."));
    let l = h.record();
    assert!(has_text(&l, "Disconnect from k3s") && action_of(&l, "Approve").is_some() && action_of(&l, "Cancel").is_some());
    assert!(!has_text(&l, "Test") || action_of(&l, "Test").is_none(), "the list is not on the page while a plan is");
    // Esc cancels the plan and leaves the page where it was; a second Esc leaves
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay);
    assert!(h.app.p.sheet().is_none() && m.default_me().is_some() && m.approved().is_empty());
    key(&mut h, 'x');
    tap(&mut h, "Approve");
    assert!(m.default_me().is_none() && m.approved() == vec![PlanKind::Disconnect("/etc/rancher/k3s/k3s.yaml".into())] && status(&h).contains("Disconnected."));
    assert!(m.audit_log().iter().any(|(a, _)| a == "devcluster.disconnect"));
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

#[test]
fn a_kubeconfig_held_in_a_vault_is_added_with_a_checked_entry_and_removed_after_asking() {
    let (m, mut h) = clusters();
    key(&mut h, 'v');
    fill(&mut h, &[F::T("staging eks"), F::T("missing"), F::S]);
    assert!(h.app.p.form_open() && status(&h).contains("There is no entry named `missing` in your vault."), "{}", status(&h));
    press(&mut h, UiKey::Esc);
    key(&mut h, 'v');
    fill(&mut h, &[F::T("staging eks"), F::T("kube-staging"), F::S]);
    assert!(!h.app.p.form_open() && status(&h).contains("Added the profile staging eks. The kubeconfig stays in the vault"), "{}", status(&h));
    assert!(m.audit_log().iter().any(|(a, d)| a == "devcluster.vault_profile.add" && d == "staging eks uvault:kube-staging"));
    let l = h.record();
    assert!(has_text(&l, "staging eks") && has_text(&l, "not tested") && has_text(&l, "uvault:kube-staging"));
    key(&mut h, 'V');
    assert!(status(&h).contains("Select a vault profile to remove it"));
    choose_row(&mut h, 2);
    key(&mut h, 'V');
    assert!(h.app.p.asking() && h.app.p.question().unwrap().contains("Remove the profile staging eks?"));
    press(&mut h, UiKey::Esc);
    assert_eq!(m.clusters_now().len(), 3);
    key(&mut h, 'V');
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    assert_eq!(m.clusters_now().len(), 2);
    assert!(status(&h).contains("Removed the profile staging eks (the vault entry itself is kept)."));
    // the system vault is for administrators
    m.set_admin(false);
    key(&mut h, 'v');
    fill(&mut h, &[F::T("sys"), F::T("kube-sys"), F::C(1)]);
    assert!(h.app.p.form_open() && status(&h).contains("Only administrators use the system vault."));
}

#[test]
fn the_card_follows_the_situation_and_setup_is_only_offered_when_no_cluster_exists() {
    let (m, mut h) = clusters();
    let l = h.record();
    assert!(has_text(&l, "No cluster on this machine") && has_text(&l, "IYAKKI can install k3s in its own data folder.") && action_of(&l, "Set up a local cluster").is_some());
    m.set_machine(Machine { situation: Situation::Free(vec!["no free disk".into()]), ..managed("stopped") });
    let l = h.record();
    assert!(has_text(&l, "Cannot be set up yet: no free disk.") && action_of(&l, "Set up a local cluster").is_none());
    key(&mut h, 's');
    assert!(status(&h).contains("The cluster cannot be set up here: no free disk."));
    m.set_machine(Machine { situation: Situation::Foreign(vec!["k3s run by systemd".into()]), ..managed("running") });
    let l = h.record();
    assert!(has_text(&l, "This machine already manages its own cluster") && has_text(&l, "k3s run by systemd") && action_of(&l, "Start").is_none());
    key(&mut h, 's');
    assert!(status(&h).contains("IYAKKI never installs, starts or stops another one here."));
    m.set_machine(Machine { situation: Situation::Window(Vec::new()), ..managed("stopped") });
    assert!(has_text(&h.record(), "In a desktop window IYAKKI never installs a cluster."));
    key(&mut h, 's');
    assert!(status(&h).contains("In a desktop window IYAKKI never installs a cluster"));
    m.set_machine(managed("stopped"));
    let l = h.record();
    assert!(has_text(&l, "Local cluster managed by IYAKKI") && has_text(&l, "stopped, native k3s \u{b7} autostart off \u{b7} v1.31, node Ready") && action_of(&l, "Start").is_some() && action_of(&l, "Uninstall").is_some());
    key(&mut h, 's');
    assert!(status(&h).contains("IYAKKI already manages a cluster here."));
}

#[test]
fn setting_up_shows_the_plan_first_and_only_the_approval_installs_and_starts() {
    let (m, mut h) = clusters();
    key(&mut h, 's');
    // the Podman variant is refused where podman is not installed, the form stays
    fill(&mut h, &[F::C(1), F::S]);
    assert!(h.app.p.form_open() && status(&h).contains("podman is not installed on this machine"), "{}", status(&h));
    assert!(m.lookups().is_empty());
    press(&mut h, UiKey::Esc);
    key(&mut h, 's');
    fill(&mut h, &[F::S, F::C(1)]);
    assert!(h.app.p.form_open() && status(&h).contains("The system registry (B) needs podman or docker"), "{}", status(&h));
    press(&mut h, UiKey::Esc);
    key(&mut h, 's');
    fill(&mut h, &[F::S, F::S]);
    assert!(!h.app.p.form_open() && status(&h).contains("Looking up the latest k3s release..."));
    assert_eq!(m.lookups(), vec!["setup native in-cluster".to_string()]);
    assert!(has_text(&h.record(), "Working: looking up the latest k3s release..."));
    assert!(h.app.p.sheet().is_none(), "no plan yet");
    m.finish_job(JobDone::Plan(plan(PlanKind::Setup, "Set up a local cluster: review, then approve", "")));
    h.tick(50);
    let (title, text) = h.app.p.sheet().unwrap();
    assert_eq!(title, "Set up a local cluster: review, then approve");
    assert!(text.contains("the first thing"));
    assert!(m.approved().is_empty(), "nothing is installed before the approval");
    tap(&mut h, "Approve");
    assert_eq!(m.approved(), vec![PlanKind::Setup]);
    assert!(status(&h).contains("Installed native k3s and started it.") && h.app.p.sheet().is_none());
    assert!(has_text(&h.record(), "Local cluster managed by IYAKKI"));
}

#[test]
fn a_plan_that_cannot_run_here_says_why_and_offers_no_approve() {
    let (m, mut h) = clusters();
    key(&mut h, 's');
    fill(&mut h, &[F::S, F::S]);
    m.finish_job(JobDone::Plan(plan(PlanKind::Setup, "Set up a local cluster: review, then approve", "Cannot set up here: not enough free disk.")));
    h.tick(50);
    let l = h.record();
    assert!(has_text(&l, "Cannot set up here: not enough free disk.") && action_of(&l, "Approve").is_none() && action_of(&l, "Cancel").is_some());
    key(&mut h, 'y');
    assert!(!h.app.p.status().unwrap().0 && status(&h).contains("not enough free disk") && h.app.p.sheet().is_some());
    press(&mut h, UiKey::Enter);
    assert!(m.approved().is_empty());
    key(&mut h, 'n');
    assert!(h.app.p.sheet().is_none());
}

#[test]
fn start_stop_and_restart_show_a_plan_first_and_say_when_they_do_not_apply() {
    let (m, mut h) = clusters();
    key(&mut h, 'b');
    assert!(status(&h).contains("IYAKKI has not installed a cluster here"));
    m.set_machine(managed("stopped"));
    key(&mut h, 'o');
    assert!(status(&h).contains("The cluster is not running."));
    key(&mut h, 'b');
    assert!(h.app.p.sheet().unwrap().0 == "Start the dev cluster" && h.app.p.sheet().unwrap().1.contains("refused if another cluster exists"));
    assert!(m.approved().is_empty());
    key(&mut h, 'y');
    assert_eq!(m.approved(), vec![PlanKind::Start]);
    assert!(status(&h).contains("Starting. The first start takes a minute or two."));
    key(&mut h, 'b');
    assert!(status(&h).contains("The cluster is already running."));
    key(&mut h, 'e');
    assert_eq!(h.app.p.sheet().unwrap().0, "Restart the dev cluster");
    press(&mut h, UiKey::Enter);
    key(&mut h, 'o');
    assert!(h.app.p.sheet().unwrap().1.contains("SIGTERM goes to the k3s process group"));
    key(&mut h, 'y');
    assert_eq!(m.approved(), vec![PlanKind::Start, PlanKind::Restart, PlanKind::Stop]);
    let log: Vec<String> = m.audit_log().into_iter().map(|(a, _)| a).collect();
    assert_eq!(log, ["devcluster.start", "devcluster.restart", "devcluster.stop"]);
}

#[test]
fn the_log_is_read_on_the_page_and_esc_closes_it_before_it_leaves() {
    let (m, mut h) = clusters();
    key(&mut h, 'l');
    assert!(status(&h).contains("no log of its own"));
    m.set_machine(managed("running"));
    key(&mut h, 'l');
    let (title, text) = h.app.p.sheet().unwrap();
    assert_eq!(title, "The cluster's log");
    assert!(text.contains("level=error msg=\"etcd is slow\""));
    let l = h.record();
    assert!(has_text(&l, "level=error msg=\"etcd is slow\"") && action_of(&l, "Close").is_some() && action_of(&l, "Approve").is_none());
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay);
    assert!(h.app.p.sheet().is_none());
    key(&mut h, 'l');
    tap(&mut h, "Close");
    assert!(h.app.p.sheet().is_none());
}

#[test]
fn an_upgrade_looks_for_a_release_then_shows_a_plan_and_the_switches_toggle_and_are_recorded() {
    let (m, mut h) = clusters();
    key(&mut h, 'p');
    assert!(status(&h).contains("IYAKKI has not installed a cluster here."));
    m.set_machine(managed("running"));
    key(&mut h, 'p');
    assert!(status(&h).contains("Looking for a newer k3s release...") && m.lookups() == vec!["upgrade".to_string()]);
    m.finish_job(JobDone::Plan(plan(PlanKind::Upgrade, "Upgrade the cluster: review, then approve", "")));
    h.tick(10);
    key(&mut h, 'y');
    assert_eq!(m.approved(), vec![PlanKind::Upgrade]);
    assert!(status(&h).contains("Upgraded. The old program is kept as k3s.prev next to it."));
    key(&mut h, 'a');
    assert!(status(&h).contains("Autostart is on") && m.machine().autostart);
    key(&mut h, 'f');
    assert!(status(&h).contains("A fixed node address (experimental) is on") && m.machine().fixed_ip);
    key(&mut h, 'n');
    assert!(status(&h).contains("Offline is on") && m.machine().offline);
    tap(&mut h, "Autostart");
    assert!(status(&h).contains("Autostart is off") && !m.machine().autostart);
    let log: Vec<String> = m.audit_log().into_iter().map(|(a, _)| a).collect();
    assert_eq!(log, ["devcluster.upgrade.lookup", "devcluster.upgrade", "devcluster.autostart", "devcluster.fixed_ip", "devcluster.offline", "devcluster.autostart"]);
}

#[test]
fn reset_and_uninstall_need_the_node_name_typed_exactly() {
    let (m, mut h) = clusters();
    key(&mut h, 'z');
    assert!(status(&h).contains("IYAKKI has not installed a cluster here."));
    m.set_machine(managed("stopped"));
    key(&mut h, 'z');
    assert!(h.app.p.form().unwrap().len() == 1);
    fill(&mut h, &[F::T("yes")]);
    assert!(h.app.p.form_open() && status(&h).contains("Type iyakki-dev exactly to confirm; nothing was changed."));
    assert!(m.typed().is_empty());
    press(&mut h, UiKey::Esc);
    key(&mut h, 'z');
    fill(&mut h, &[F::T("iyakki-dev")]);
    assert!(!h.app.p.form_open() && status(&h).contains("Reset: the cluster's data folder is empty again"));
    key(&mut h, 'U');
    fill(&mut h, &[F::T("iyakki-dev")]);
    assert!(status(&h).contains("Uninstalled: the cluster and its folder are gone."));
    assert_eq!(m.typed(), vec![("reset".to_string(), "iyakki-dev".to_string()), ("uninstall".to_string(), "iyakki-dev".to_string())]);
    assert!(has_text(&h.record(), "No cluster on this machine"));
}

#[test]
fn the_registry_is_chosen_per_workspace_planned_first_and_changes_nothing_until_approved() {
    let (m, mut h) = clusters();
    key(&mut h, 'g');
    assert!(h.app.p.form_open());
    fill(&mut h, &[F::C(2), F::S, F::S, F::S]);
    assert!(h.app.p.form_open() && status(&h).contains("Give the registry as host:port."), "{}", status(&h));
    assert!(m.registry_plans().is_empty());
    press(&mut h, UiKey::Up);
    press(&mut h, UiKey::Up);
    fill(&mut h, &[F::T("192.168.1.68:30500"), F::S, F::S]);
    assert!(!h.app.p.form_open() && status(&h).contains("Planning the registry..."));
    assert_eq!(m.registry_plans(), vec![(0, RegistryChoice { kind: "remote".into(), host_port: "192.168.1.68:30500".into(), https: false, node_port: String::new() })]);
    m.finish_job(JobDone::Plan(plan(PlanKind::Registry, "Set up the registry: review, then approve", "")));
    h.tick(10);
    assert!(h.app.p.sheet().unwrap().1.contains("the first thing") && m.approved().is_empty());
    key(&mut h, 'y');
    assert_eq!(m.approved(), vec![PlanKind::Registry]);
    assert!(status(&h).contains("Registry option in-cluster: done."));
}

#[test]
fn someone_who_is_not_an_administrator_may_choose_clusters_but_not_change_the_machine() {
    let (m, mut h) = clusters();
    m.set_machine(managed("stopped"));
    m.set_admin(false);
    for c in ['s', 'b', 'o', 'e', 'l', 'p', 'a', 'f', 'n', 'z', 'U'] {
        key(&mut h, c);
        assert!(status(&h).contains("Only an administrator can change this machine's cluster."), "{c}: {}", status(&h));
        assert!(!h.app.p.form_open() && h.app.p.sheet().is_none(), "{c}");
    }
    let l = h.record();
    assert!(action_of(&l, "Start").is_none(), "no machine buttons for them");
    key(&mut h, 'd');
    assert!(m.default_me().is_some(), "their own choice is theirs");
    // a plan opened while they were an administrator is refused when approved
    m.set_admin(true);
    key(&mut h, 'b');
    m.set_admin(false);
    key(&mut h, 'y');
    assert!(m.approved().is_empty() && status(&h).contains("Only an administrator can change this machine's cluster."));
}

#[test]
fn a_busy_engine_is_said_on_the_page_and_in_the_reply_to_a_change() {
    let (m, mut h) = clusters();
    m.set_busy(Some("The cluster service is busy: try again in a moment."));
    assert!(has_text(&h.record(), "The cluster service is busy"));
    key(&mut h, 'd');
    assert!(!h.app.p.status().unwrap().0 && status(&h).contains("The cluster service is busy") && m.default_me().is_none());
    m.set_busy(None);
    m.refuse_next("The workspace file is locked.");
    key(&mut h, 'd');
    assert!(status(&h).contains("The workspace file is locked."));
}

#[test]
fn the_page_draws_at_five_sizes_and_both_text_sizes_and_every_control_answers_a_finger() {
    let make = || {
        let m = MemDevCluster::new();
        m.put(MemDevCluster::local());
        m.put(MemDevCluster::remote());
        m.set_machine(managed("running"));
        DevClusterPanel::new(Box::new(m))
    };
    at_every_size(&make, &["Test", "Look again", "Registry"], Some('v'));
    touchable(&make);
}

// ---- the log with mouse selection (F-SDK-3702)

#[test]
fn the_log_lines_can_be_selected_with_the_pointer_and_copied_and_a_plan_is_selectable_too() {
    let (m, mut h) = clusters();
    m.set_machine(managed("running"));
    key(&mut h, 'l');
    h.record();
    assert!(h.app.p.selectable_lines() >= 2, "every line of the log is registered for selecting");
    // Ctrl+A selects the whole log, Ctrl+C copies it
    h.event(&iyakki_ui_sdk::event::UiEvent::KeyMod(UiKey::Char('a'), iyakki_ui_sdk::event::Mods::CTRL));
    h.event(&iyakki_ui_sdk::event::UiEvent::KeyMod(UiKey::Char('c'), iyakki_ui_sdk::event::Mods::CTRL));
    let c = m.copied();
    assert_eq!(c.len(), 1, "{c:?}");
    assert!(c[0].contains("k3s is up") && c[0].contains("etcd is slow"), "{}", c[0]);
    assert!(status(&h).starts_with("Copied "), "{}", status(&h));
    // the sheet is still open and Esc closes it
    assert!(h.app.p.sheet().is_some());
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay);
}

#[test]
fn a_page_with_no_log_registers_no_lines_and_ctrl_c_copies_nothing() {
    let (m, mut h) = clusters();
    h.record();
    assert_eq!(h.app.p.selectable_lines(), 0);
    h.event(&iyakki_ui_sdk::event::UiEvent::KeyMod(UiKey::Char('c'), iyakki_ui_sdk::event::Mods::CTRL));
    assert!(m.copied().is_empty());
}
