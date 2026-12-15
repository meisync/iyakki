//! The Platform services page (F-SDK-3701, second slice: the read-only list of the services and what is installed of each, the details line, and start or stop
//! of an installed service) on the in-memory port. Written before the panel: each test was run and seen to fail (the module did not exist) before the code.

use super::kit_tests::*;
use crate::platform::PlatformPanel;
use crate::ports::*;
use iyakki_settings_panel::SettingsPanel;
use iyakki_ui_sdk::event::UiKey;

type H = iyakki_ui_sdk::host::Host<PanelApp<PlatformPanel>>;

fn page() -> (MemPlatform, H) {
    let m = MemPlatform::new();
    let h = host(PlatformPanel::new(Box::new(m.clone())), TALL);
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
fn the_panel_is_for_administrators_with_its_port_name_a_free_tool_and_a_summary() {
    let m = MemPlatform::new();
    let p = PlatformPanel::new(Box::new(m.clone()));
    assert_eq!((p.id(), p.port(), p.title().as_str()), ("platform", "PlatformPort", "Platform services"));
    assert!(p.gate().admin_only, "services run on the clusters: for administrators");
    assert!(p.keywords().contains("gitea") && p.keywords().contains("deploy"));
    assert_eq!(p.tool_specs().iter().map(|t| (t.name.as_str(), t.ask)).collect::<Vec<_>>(), [("platform_services_status", false), ("platform_service_open", false), ("platform_service_backup", true), ("platform_service_upgrade", true), ("platform_service_remove", true), ("platform_service_deploy", true), ("platform_service_connect_workspace", true), ("platform_service_connect", false)]);
    assert!(p.runs_tools());
    assert_eq!(p.summary().unwrap(), "3 services, 2 installed");
}

#[test]
fn the_page_lists_every_service_with_what_is_installed_of_it_and_where_it_runs() {
    let (_m, mut h) = page();
    let l = h.record();
    assert!(has_text(&l, "Gitea") && has_text(&l, "1 installed"), "{:?}", l.texts());
    assert!(has_text(&l, "Private store") && has_text(&l, "not installed"));
    assert!(has_text(&l, "gitea-main on Lab k3s") && has_text(&l, "running"), "{:?}", l.texts());
    assert!(has_text(&l, "registry-1 on This machine") && has_text(&l, "stopped"), "{:?}", l.texts());
    assert!(!has_text(&l, "is not on this page yet"), "the page no longer says it cannot connect a workspace: {:?}", l.texts());
}

#[test]
fn the_details_line_names_what_the_service_is_for_and_where_its_page_is() {
    let (_m, mut h) = page();
    key(&mut h, 'i');
    assert!(status(&h).contains("Gitea") && status(&h).contains("git hosting"), "{}", status(&h));
    choose(&mut h, 1);
    key(&mut h, 'i');
    assert!(status(&h).contains("http://lab.local:3000"), "an instance says its address: {}", status(&h));
}

#[test]
fn stop_and_start_ask_first_name_the_instance_and_are_audited_by_name() {
    let (m, mut h) = page();
    choose(&mut h, 1);
    key(&mut h, 'b');
    assert!(h.app.p.asking() && h.app.p.question().unwrap().contains("gitea-main"), "{:?}", h.app.p.question());
    press(&mut h, UiKey::Esc);
    assert!(m.calls().is_empty() && !h.app.p.asking(), "a no changes nothing");
    key(&mut h, 'b');
    press(&mut h, UiKey::Enter);
    assert_eq!(m.calls(), vec!["stop gitea-main".to_string()]);
    assert!(m.audit_log().contains(&("platform.stop".to_string(), "gitea-main".to_string())));
    assert!(has_text(&h.record(), "gitea-main on Lab k3s") && has_text(&h.record(), "stopped"));
    // a stopped instance is started the same way
    key(&mut h, 'b');
    press(&mut h, UiKey::Enter);
    assert_eq!(m.calls().last().unwrap(), "start gitea-main");
}

/// F-SDK-3701, Backup slice (red first: no `k` key, no `backup` on the port, no tool): Back up asks first with the port's own words about what will be
/// copied, names the instance, runs on a yes, is audited by name and says where the copy is.
#[test]
fn back_up_asks_first_with_what_will_be_copied_runs_on_a_yes_and_is_audited_by_name() {
    let (m, mut h) = page();
    choose(&mut h, 1);
    key(&mut h, 'k');
    assert!(h.app.p.asking(), "a question first");
    let q = h.app.p.question().unwrap();
    assert!(q.contains("gitea-main") && q.contains("copy of its data"), "{q}");
    press(&mut h, UiKey::Esc);
    assert!(m.calls().is_empty() && !h.app.p.asking(), "a no changes nothing");
    key(&mut h, 'k');
    press(&mut h, UiKey::Enter);
    assert_eq!(m.calls(), vec!["backup gitea-main".to_string()]);
    assert!(m.audit_log().contains(&("platform.backup".to_string(), "gitea-main".to_string())));
    assert!(status(&h).contains("/backups/gitea-main.tar"), "the page says where the copy is: {}", status(&h));
    assert!(names(&h.record()).iter().any(|n| n.starts_with("More (")), "the menu holds Back up");
}

#[test]
fn back_up_is_refused_on_a_service_line_for_a_user_and_when_the_port_says_no() {
    let (m, mut h) = page();
    key(&mut h, 'k');
    assert!(!h.app.p.asking() && status(&h).contains("installed instance"), "{}", status(&h));
    m.set_admin(false);
    choose(&mut h, 1);
    key(&mut h, 'k');
    assert!(!h.app.p.asking() && status(&h).contains("Only administrators"), "{}", status(&h));
    assert!(m.audit_log().iter().any(|(a, d)| a == "settings.denied" && d == "Platform services"));
    m.set_admin(true);
    m.refuse_next("The cluster does not answer.");
    key(&mut h, 'k');
    press(&mut h, UiKey::Enter);
    assert!(status(&h).contains("The cluster does not answer."), "{}", status(&h));
    assert!(m.calls().is_empty(), "nothing was backed up");
    assert!(!m.audit_log().iter().any(|(a, _)| a == "platform.backup"), "a refused backup is not audited as done");
}

#[test]
fn the_backup_tool_asks_names_the_instance_and_runs_the_same_way_as_the_page() {
    let (m, mut h) = page();
    let spec = h.app.p.tool_specs().into_iter().find(|t| t.name == "platform_service_backup").expect("the tool");
    assert!(spec.ask, "a backup writes a copy: the person approves a card first");
    let said = h.app.p.run_tool("platform_service_backup", r#"{"name":"gitea-main"}"#).unwrap();
    assert!(said.contains("/backups/gitea-main.tar"), "{said}");
    assert_eq!(m.calls(), vec!["backup gitea-main".to_string()]);
    assert!(m.audit_log().contains(&("platform.backup".to_string(), "gitea-main".to_string())));
    assert!(h.app.p.run_tool("platform_service_backup", r#"{"name":"nobody"}"#).unwrap_err().contains("nobody"));
    m.set_admin(false);
    assert!(h.app.p.run_tool("platform_service_backup", r#"{"name":"gitea-main"}"#).unwrap_err().contains("Only administrators"));
    assert_eq!(m.calls().len(), 1);
}

#[test]
fn a_service_line_has_nothing_to_stop_a_user_is_refused_and_a_port_refusal_is_said() {
    let (m, mut h) = page();
    key(&mut h, 'b');
    assert!(!h.app.p.asking() && status(&h).contains("installed instance"), "{}", status(&h));
    m.set_admin(false);
    choose(&mut h, 1);
    key(&mut h, 'b');
    assert!(!h.app.p.asking() && status(&h).contains("Only administrators"), "{}", status(&h));
    assert!(m.audit_log().iter().any(|(a, d)| a == "settings.denied" && d == "Platform services"));
    m.set_admin(true);
    m.refuse_next("The cluster does not answer.");
    key(&mut h, 'b');
    press(&mut h, UiKey::Enter);
    assert!(status(&h).contains("does not answer"), "{}", status(&h));
    assert!(m.calls().is_empty());
}

#[test]
fn the_tool_says_the_services_and_an_unreadable_list_says_why() {
    let (m, mut h) = page();
    let said = h.app.p.run_tool("platform_services_status", "{}").unwrap();
    assert!(said.contains("Gitea") && said.contains("gitea-main on Lab k3s (running)") && said.contains("Private store (not installed)"), "{said}");
    assert!(h.app.p.run_tool("nope", "{}").is_err());
    m.set_error(Some("The platform file cannot be read."));
    assert!(has_text(&h.record(), "The platform file cannot be read."));
    assert!(h.app.p.run_tool("platform_services_status", "{}").is_err());
}

#[test]
fn the_page_draws_at_five_sizes_and_every_control_answers_a_finger() {
    at_every_size(&|| PlatformPanel::new(Box::new(MemPlatform::new())), &["Gitea", "Connect an existing service"], None);
    touchable(&|| PlatformPanel::new(Box::new(MemPlatform::new())));
}

/// F-SDK-3701, Open (red first: no `o` key and no tool): a running instance with a page opens it in the Browser through the host's request; one that is
/// stopped, one with no page and a service line say why and ask nothing; the chat tool does the same by the instance's name.
#[test]
fn open_shows_the_page_of_a_running_instance_in_the_browser_and_says_why_when_it_cannot() {
    use iyakki_settings_panel::Open;
    let (_m, mut h) = page();
    key(&mut h, 'o');
    assert!(status(&h).contains("Choose an installed instance"), "a service line: {}", status(&h));
    assert!(h.app.p.take_open().is_none());
    choose(&mut h, 1);
    key(&mut h, 'o');
    assert_eq!(h.app.p.take_open(), Some(Open::App("browser".into(), "newtab:http://lab.local:3000".into())));
    assert!(status(&h).contains("gitea-main"), "{}", status(&h));
    assert!(h.app.p.take_open().is_none(), "asked once");
    // the registry is stopped and has no page
    choose(&mut h, 2);
    key(&mut h, 'o');
    assert!(h.app.p.take_open().is_none());
    assert!(status(&h).contains("registry-1") && status(&h).contains("no page"), "{}", status(&h));
    // the tool
    let said = h.app.p.run_tool("platform_service_open", r#"{"name":"gitea-main"}"#).unwrap();
    assert!(said.contains("gitea-main") && said.contains("http://lab.local:3000"), "{said}");
    assert_eq!(h.app.p.take_open(), Some(Open::App("browser".into(), "newtab:http://lab.local:3000".into())));
    assert!(h.app.p.run_tool("platform_service_open", r#"{"name":"registry-1"}"#).is_err());
    assert!(h.app.p.run_tool("platform_service_open", r#"{"name":"nope"}"#).is_err());
    assert!(h.app.p.take_open().is_none());
}

// ---- KI-4026: what the cluster has, not what IYAKKI recorded ---------------------------------------------------------------------------

/// A port whose services come from a list the test gives (one has an instance the cluster runs that IYAKKI never recorded).
struct Fixed(Vec<PlatformService>);
impl crate::ports::AreaPort for Fixed {
    fn is_admin(&self) -> bool {
        true
    }
    fn audit(&self, _: &str, _: &str) {}
    fn copy(&self, _: &str) {}
}
impl PlatformPort for Fixed {
    fn services(&self) -> Result<Vec<PlatformService>, String> {
        Ok(self.0.clone())
    }
}

fn found(name: &str, cluster: &str) -> PlatformInstance {
    PlatformInstance { name: name.into(), cluster: cluster.into(), state: format!("{FOUND_UNMANAGED} (1 of 1 ready)"), url: None }
}

fn svc(id: &str, title: &str, kind: &str, i: Vec<PlatformInstance>) -> PlatformService {
    PlatformService { id: id.into(), title: title.into(), kind: kind.into(), description: String::new(), instances: i }
}

#[test]
fn a_service_the_cluster_runs_without_a_record_is_not_called_not_installed() {
    let mut h = host(PlatformPanel::new(Box::new(Fixed(vec![svc("gitea", "Gitea", "git hosting", vec![found("gitea in iyakki-gitea", "k3s")]), svc("store", "Private store", "app store", vec![])]))), TALL);
    let l = h.record();
    assert!(has_text(&l, "Gitea") && has_text(&l, "git hosting") && has_text(&l, "found, not managed by IYAKKI"), "{:?}", l.texts());
    assert!(!has_text(&l, "not installed") || has_text(&l, "Private store"), "it runs: {:?}", l.texts());
    assert!(has_text(&l, "Private store") && has_text(&l, "not installed"), "a service the cluster does not have is still not installed");
    assert!(has_text(&l, "gitea in iyakki-gitea on k3s") && has_text(&l, "found, not managed by IYAKKI (1 of 1 ready)"), "{:?}", l.texts());
}

#[test]
fn a_recorded_and_a_found_instance_are_counted_apart() {
    let mine = PlatformInstance { name: "gitea-main".into(), cluster: "Lab".into(), state: "running".into(), url: None };
    let mut h = host(PlatformPanel::new(Box::new(Fixed(vec![svc("gitea", "Gitea", "git hosting", vec![mine, found("gitea in other", "Lab")])]))), TALL);
    assert!(has_text(&h.record(), "1 installed, 1 found, not managed by IYAKKI"));
}

#[test]
fn the_summary_counts_only_what_iyakki_installed() {
    let p = PlatformPanel::new(Box::new(Fixed(vec![svc("gitea", "Gitea", "git hosting", vec![found("gitea in iyakki-gitea", "k3s")]), svc("store", "Private store", "app store", vec![])])));
    assert_eq!(p.summary().unwrap(), "2 services, 0 installed, 1 found");
}

#[test]
fn stop_on_a_found_service_is_refused_in_words_and_asks_nothing() {
    let mut h = host(PlatformPanel::new(Box::new(Fixed(vec![svc("gitea", "Gitea", "git hosting", vec![found("gitea in iyakki-gitea", "k3s")])]))), TALL);
    choose(&mut h, 1);
    key(&mut h, 'b');
    assert!(!h.app.p.asking(), "no question for something IYAKKI does not manage");
    assert!(status(&h).contains("not managed by IYAKKI") && status(&h).contains("does not start or stop"), "{}", status(&h));
}

// ---- Upgrade (F-SDK-9971, first slice of the rest of the old page): asks with the plan, audited by name, a user and a found service are refused ----

#[test]
fn upgrade_asks_with_the_plan_runs_on_a_yes_and_is_audited_by_name() {
    let (m, mut h) = page();
    choose(&mut h, 1);
    key(&mut h, 'u');
    assert!(h.app.p.asking(), "a question first");
    let q = h.app.p.question().unwrap();
    assert!(q.contains("gitea-main") && q.contains("1.21") && q.contains("1.22"), "the card names the instance and both versions: {q}");
    press(&mut h, UiKey::Esc);
    assert!(m.calls().is_empty() && !h.app.p.asking(), "a no changes nothing");
    key(&mut h, 'u');
    press(&mut h, UiKey::Enter);
    assert_eq!(m.calls(), vec!["upgrade gitea-main".to_string()]);
    assert!(m.audit_log().contains(&("platform.upgrade".to_string(), "gitea-main".to_string())));
    assert!(status(&h).contains("1.22"), "the page says what it is now: {}", status(&h));
}

#[test]
fn upgrade_is_refused_on_a_service_line_for_a_user_and_when_the_plan_has_a_blocker_or_the_port_says_no() {
    let (m, mut h) = page();
    key(&mut h, 'u');
    assert!(!h.app.p.asking() && status(&h).contains("installed instance"), "{}", status(&h));
    m.set_admin(false);
    choose(&mut h, 1);
    key(&mut h, 'u');
    assert!(!h.app.p.asking() && status(&h).contains("Only administrators"), "{}", status(&h));
    assert!(m.audit_log().iter().any(|(a, d)| a == "settings.denied" && d == "Platform services"));
    m.set_admin(true);
    // the plan itself says no (a blocker): no card, the reason in words
    choose(&mut h, 2);
    key(&mut h, 'u');
    assert!(!h.app.p.asking() && status(&h).contains("already the newest"), "{}", status(&h));
    for _ in 0..2 {
        press(&mut h, UiKey::Up);
    }
    m.refuse_next("The cluster does not answer.");
    key(&mut h, 'u');
    press(&mut h, UiKey::Enter);
    assert!(status(&h).contains("The cluster does not answer."), "{}", status(&h));
    assert!(m.calls().is_empty(), "nothing was upgraded");
    assert!(!m.audit_log().iter().any(|(a, _)| a == "platform.upgrade"), "a refused upgrade is not audited as done");
}

#[test]
fn the_upgrade_tool_asks_names_the_instance_and_runs_the_same_way_as_the_page() {
    let (m, mut h) = page();
    let spec = h.app.p.tool_specs().into_iter().find(|t| t.name == "platform_service_upgrade").expect("the tool");
    assert!(spec.ask, "an upgrade changes a running service: the person approves a card first");
    let said = h.app.p.run_tool("platform_service_upgrade", r#"{"name":"gitea-main"}"#).unwrap();
    assert!(said.contains("1.22"), "{said}");
    assert_eq!(m.calls(), vec!["upgrade gitea-main".to_string()]);
    assert!(m.audit_log().contains(&("platform.upgrade".to_string(), "gitea-main".to_string())));
    assert!(h.app.p.run_tool("platform_service_upgrade", r#"{"name":"nobody"}"#).unwrap_err().contains("nobody"));
    m.set_admin(false);
    assert!(h.app.p.run_tool("platform_service_upgrade", r#"{"name":"gitea-main"}"#).unwrap_err().contains("Only administrators"));
    assert_eq!(m.calls().len(), 1);
}

#[test]
fn a_found_service_is_not_upgraded_by_iyakki() {
    let mut h = host(PlatformPanel::new(Box::new(Fixed(vec![svc("gitea", "Gitea", "git hosting", vec![found("gitea in iyakki-gitea", "k3s")])]))), TALL);
    choose(&mut h, 1);
    key(&mut h, 'u');
    assert!(!h.app.p.asking() && status(&h).contains("does not upgrade"), "{}", status(&h));
}

// ---- Remove (F-SDK-9971, second slice): a danger card that says what is kept, data kept unless the person chooses otherwise, audited by name ----

#[test]
fn remove_keeps_the_data_by_default_asks_with_a_danger_card_and_is_audited_by_name() {
    let (m, mut h) = page();
    choose(&mut h, 1);
    key(&mut h, 'x');
    assert!(h.app.p.asking(), "a question first");
    let q = h.app.p.question().unwrap();
    assert!(q.contains("gitea-main") && q.contains("data is kept"), "the card says the data stays: {q}");
    press(&mut h, UiKey::Esc);
    assert!(m.calls().is_empty(), "a no changes nothing");
    key(&mut h, 'x');
    press(&mut h, UiKey::Enter);
    assert_eq!(m.calls(), vec!["remove gitea-main keep-data".to_string()]);
    assert!(m.audit_log().contains(&("platform.remove".to_string(), "gitea-main".to_string())));
    assert!(!has_text(&h.record(), "gitea-main on Lab k3s"), "the instance is gone from the list: {:?}", h.record().texts());
    assert!(status(&h).contains("Removed gitea-main"), "{}", status(&h));
}

#[test]
fn removing_with_its_data_is_a_separate_key_and_a_card_that_says_the_data_is_deleted() {
    let (m, mut h) = page();
    choose(&mut h, 3);
    key(&mut h, 'X');
    let q = h.app.p.question().unwrap();
    assert!(q.contains("registry-1") && q.contains("deleted") && q.contains("cannot be undone"), "{q}");
    press(&mut h, UiKey::Enter);
    assert!(m.calls().is_empty(), "a danger card does not answer yes on a bare Enter");
    key(&mut h, 'X');
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    assert_eq!(m.calls(), vec!["remove registry-1 delete-data".to_string()]);
    assert!(m.audit_log().contains(&("platform.remove".to_string(), "registry-1 (data deleted)".to_string())));
}

#[test]
fn remove_is_refused_on_a_service_line_for_a_user_a_found_service_and_when_the_port_says_no() {
    let (m, mut h) = page();
    key(&mut h, 'x');
    assert!(!h.app.p.asking() && status(&h).contains("installed instance"), "{}", status(&h));
    m.set_admin(false);
    choose(&mut h, 1);
    key(&mut h, 'x');
    assert!(!h.app.p.asking() && status(&h).contains("Only administrators"), "{}", status(&h));
    assert!(m.audit_log().iter().any(|(a, d)| a == "settings.denied" && d == "Platform services"));
    m.set_admin(true);
    m.refuse_next("The cluster does not answer.");
    key(&mut h, 'x');
    press(&mut h, UiKey::Enter);
    assert!(status(&h).contains("The cluster does not answer."), "{}", status(&h));
    assert!(m.calls().is_empty() && !m.audit_log().iter().any(|(a, _)| a == "platform.remove"), "a refused removal is not audited as done");
    let mut f = host(PlatformPanel::new(Box::new(Fixed(vec![svc("gitea", "Gitea", "git hosting", vec![found("gitea in iyakki-gitea", "k3s")])]))), TALL);
    choose(&mut f, 1);
    key(&mut f, 'x');
    assert!(!f.app.p.asking() && status(&f).contains("does not remove"), "{}", status(&f));
}

#[test]
fn the_remove_tool_asks_keeps_the_data_unless_told_and_runs_the_same_way_as_the_page() {
    let (m, mut h) = page();
    let spec = h.app.p.tool_specs().into_iter().find(|t| t.name == "platform_service_remove").expect("the tool");
    assert!(spec.ask, "removing a service: the person approves a card first");
    m.set_admin(false);
    assert!(h.app.p.run_tool("platform_service_remove", r#"{"name":"gitea-main"}"#).unwrap_err().contains("Only administrators"));
    assert!(m.calls().is_empty());
    m.set_admin(true);
    let said = h.app.p.run_tool("platform_service_remove", r#"{"name":"gitea-main"}"#).unwrap();
    assert!(said.contains("Removed gitea-main") && said.contains("data is kept"), "{said}");
    let said = h.app.p.run_tool("platform_service_remove", r#"{"name":"registry-1","delete_data":true}"#).unwrap();
    assert!(said.contains("deleted"), "{said}");
    assert_eq!(m.calls(), vec!["remove gitea-main keep-data".to_string(), "remove registry-1 delete-data".to_string()]);
    assert!(h.app.p.run_tool("platform_service_remove", r#"{"name":"nobody"}"#).unwrap_err().contains("nobody"));
    assert_eq!(m.calls().len(), 2);
}

// ---- F-SDK-9971, third slice (tests first): the deploy wizard's core and Connect to an existing service ----------------------------------------------

fn tick(h: &mut H) {
    h.record();
    h.event(&iyakki_ui_sdk::event::UiEvent::Tick);
}

#[test]
fn deploy_chooses_a_usable_cluster_shows_the_exact_plan_runs_on_a_yes_and_the_end_is_audited_when_it_arrives() {
    let (m, mut h) = page();
    choose(&mut h, 4);
    key(&mut h, 'd');
    assert!(h.app.p.form_open(), "the choice of the cluster comes first");
    let l = h.record();
    assert!(has_text(&l, "Lab k3s") && !has_text(&l, "Edge k3s"), "the first usable cluster, not the refused one: {:?}", l.texts());
    press(&mut h, UiKey::Right);
    let l = h.record();
    assert!(has_text(&l, "This machine"), "the next usable cluster: {:?}", l.texts());
    press(&mut h, UiKey::Right);
    let l = h.record();
    assert!(!has_text(&l, "Edge k3s"), "a refused cluster is never offered: {:?}", l.texts());
    press(&mut h, UiKey::Left);
    press(&mut h, UiKey::Left);
    press(&mut h, UiKey::Enter);
    assert!(!h.app.p.form_open() && h.app.p.asking(), "the exact plan is a card");
    let q = h.app.p.question().unwrap();
    assert!(q.contains("Private store") && q.contains("Lab k3s") && q.contains("images"), "{q}");
    press(&mut h, UiKey::Esc);
    assert!(m.calls().is_empty() && !h.app.p.asking(), "a no changes nothing");
    key(&mut h, 'd');
    press(&mut h, UiKey::Enter);
    press(&mut h, UiKey::Enter);
    assert_eq!(m.calls(), vec!["deploy store lab".to_string()]);
    assert!(status(&h).contains("Deploying store on Lab k3s"), "it says it started: {}", status(&h));
    assert!(!m.audit_log().iter().any(|(a, _)| a == "platform.deploy"), "nothing is audited as done before it is done");
    tick(&mut h);
    assert!(status(&h).contains("Deployed store on Lab k3s"), "the end is said: {}", status(&h));
    assert!(m.audit_log().contains(&("platform.deploy".to_string(), "store on Lab k3s".to_string())));
    tick(&mut h);
    assert_eq!(m.audit_log().iter().filter(|(a, _)| a == "platform.deploy").count(), 1, "one end is written once");
}

#[test]
fn deploy_is_for_administrators_says_when_no_cluster_is_usable_and_a_failure_is_said_and_not_audited_as_done() {
    let (m, mut h) = page();
    m.set_admin(false);
    key(&mut h, 'd');
    assert!(!h.app.p.form_open() && status(&h).contains("Only administrators"), "{}", status(&h));
    assert!(m.audit_log().iter().any(|(a, d)| a == "settings.denied" && d == "Platform services"));
    m.set_admin(true);
    let c = |n: &str| PlatformCluster { id: n.into(), name: n.into(), refusal: Some(format!("{n} does not answer.")) };
    m.set_clusters(vec![c("lab")]);
    key(&mut h, 'd');
    assert!(!h.app.p.form_open() && status(&h).contains("lab does not answer."), "the reason, not an empty choice: {}", status(&h));
    m.set_clusters(vec![PlatformCluster { id: "lab".into(), name: "Lab k3s".into(), refusal: None }]);
    m.fail_deploy(Some("The images could not be copied."));
    key(&mut h, 'd');
    press(&mut h, UiKey::Enter);
    press(&mut h, UiKey::Enter);
    tick(&mut h);
    assert!(status(&h).contains("The images could not be copied."), "{}", status(&h));
    assert!(!m.audit_log().iter().any(|(a, _)| a == "platform.deploy"), "a failed deploy is not audited as done");
}

#[test]
fn the_deploy_tool_asks_names_the_service_and_cluster_and_refuses_what_the_page_refuses() {
    let (m, mut h) = page();
    let spec = h.app.p.tool_specs().into_iter().find(|t| t.name == "platform_service_deploy").expect("the tool");
    assert!(spec.ask);
    m.set_admin(false);
    assert!(h.app.p.run_tool("platform_service_deploy", r#"{"service":"store","cluster":"lab"}"#).unwrap_err().contains("Only administrators"));
    m.set_admin(true);
    assert!(h.app.p.run_tool("platform_service_deploy", r#"{"service":"nothing","cluster":"lab"}"#).unwrap_err().contains("nothing"));
    assert!(h.app.p.run_tool("platform_service_deploy", r#"{"service":"store","cluster":"edge"}"#).unwrap_err().contains("does not answer"));
    assert!(m.calls().is_empty());
    let said = h.app.p.run_tool("platform_service_deploy", r#"{"service":"store","cluster":"lab"}"#).unwrap();
    assert!(said.contains("Deploying store on Lab k3s"), "{said}");
    tick(&mut h);
    assert!(m.audit_log().contains(&("platform.deploy".to_string(), "store on Lab k3s".to_string())), "the tool's deploy is audited at its end like the page's");
}

const TOKEN: &str = "0123456789abcdef0123456789abcdef01234567";

#[test]
fn connect_asks_for_the_address_and_a_token_shows_what_it_does_and_does_not_do_and_never_shows_or_audits_the_token() {
    let (m, mut h) = page();
    key(&mut h, 'c');
    assert!(h.app.p.form_open());
    fill(&mut h, &[F::T("https://git.example.org"), F::T(TOKEN), F::S, F::T("")]);
    assert!(h.app.p.asking(), "a card before anything is connected: {}", status(&h));
    let q = h.app.p.question().unwrap();
    assert!(q.contains("https://git.example.org") && q.contains("installs nothing") && !q.contains(TOKEN), "{q}");
    press(&mut h, UiKey::Esc);
    assert!(m.calls().is_empty(), "a no connects nothing");
    key(&mut h, 'c');
    fill(&mut h, &[F::T("https://git.example.org"), F::T(TOKEN), F::S, F::T("")]);
    press(&mut h, UiKey::Enter);
    assert_eq!(m.calls(), vec!["connect https://git.example.org cluster=none namespace=".to_string()]);
    tick(&mut h);
    assert!(status(&h).contains("Connected https://git.example.org"), "{}", status(&h));
    assert!(m.audit_log().contains(&("platform.connect".to_string(), "https://git.example.org".to_string())));
    let all = format!("{:?} {}", m.audit_log(), status(&h));
    assert!(!all.contains(TOKEN), "the token is in no audit line and no sentence");
}

#[test]
fn connect_refuses_a_bad_address_an_empty_token_a_user_and_a_failure_in_words() {
    let (m, mut h) = page();
    m.set_admin(false);
    key(&mut h, 'c');
    assert!(!h.app.p.form_open() && status(&h).contains("Only administrators"), "{}", status(&h));
    m.set_admin(true);
    key(&mut h, 'c');
    fill(&mut h, &[F::T("git.example.org"), F::T(TOKEN), F::S, F::T("")]);
    assert!(h.app.p.form_open() && status(&h).contains("http"), "a bad address keeps the form: {}", status(&h));
    press(&mut h, UiKey::Esc);
    key(&mut h, 'c');
    fill(&mut h, &[F::T("https://git.example.org"), F::S, F::S, F::T("")]);
    assert!(h.app.p.form_open() && !h.app.p.asking(), "an empty token keeps the form: {}", status(&h));
    press(&mut h, UiKey::Esc);
    key(&mut h, 'c');
    fill(&mut h, &[F::T("https://git.example.org"), F::T("short"), F::S, F::T("")]);
    press(&mut h, UiKey::Enter);
    assert!(status(&h).contains("does not look like an access token"), "the port's refusal is said: {}", status(&h));
    m.fail_deploy(Some("https://git.example.org did not answer."));
    key(&mut h, 'c');
    fill(&mut h, &[F::T("https://git.example.org"), F::T(TOKEN), F::S, F::T("")]);
    press(&mut h, UiKey::Enter);
    tick(&mut h);
    assert!(status(&h).contains("did not answer") && !m.audit_log().iter().any(|(a, _)| a == "platform.connect"), "{}", status(&h));
}

#[test]
fn the_connect_tool_opens_the_form_and_never_takes_a_token_from_the_chat() {
    let (_m, mut h) = page();
    let spec = h.app.p.tool_specs().into_iter().find(|t| t.name == "platform_service_connect").expect("the tool");
    assert!(!spec.schema.contains("token"), "a secret is typed by the person, never passed through the chat: {}", spec.schema);
    let said = h.app.p.run_tool("platform_service_connect", r#"{"address":"https://git.example.org"}"#).unwrap();
    assert!(said.contains("token") && h.app.p.form_open(), "{said}");
}

// ---- F-SDK-9971a, first slice (tests first): the options made from the service's schema and the live progress view ----------------------------------

fn options_form(h: &mut H) {
    choose(h, 4);
    key(h, 'D');
    assert!(h.app.p.form_open(), "the cluster comes first");
    press(h, UiKey::Enter);
}

#[test]
fn deploy_with_options_asks_the_cluster_then_the_options_of_the_schema_then_a_card_with_the_changed_ones_and_runs_with_them() {
    let (m, mut h) = page();
    options_form(&mut h);
    assert!(h.app.p.form_open() && !h.app.p.asking(), "the options form follows the cluster: {}", status(&h));
    let l = h.record();
    for w in ["Namespace", "Version", "Storage size", "Mirror images"] {
        assert!(has_text(&l, w), "{w}: {:?}", l.texts());
    }
    assert!(has_text(&l, "10Gi"), "the usual value is shown as the hint: {:?}", l.texts());
    fill(&mut h, &[F::T("lab-store"), F::S, F::T("20Gi"), F::C(1)]);
    assert!(h.app.p.asking(), "the exact plan is a card: {}", status(&h));
    let q = h.app.p.question().unwrap();
    assert!(q.contains("lab-store") && q.contains("20Gi"), "the card names what was changed: {q}");
    press(&mut h, UiKey::Esc);
    assert!(m.calls().is_empty(), "a no changes nothing");
    options_form(&mut h);
    fill(&mut h, &[F::T("lab-store"), F::S, F::T("20Gi"), F::C(1)]);
    press(&mut h, UiKey::Enter);
    assert_eq!(m.calls(), vec!["deploy store lab mirror=true,namespace=lab-store,storage_size=20Gi".to_string()]);
    tick(&mut h);
    assert!(m.audit_log().contains(&("platform.deploy".to_string(), "store on Lab k3s".to_string())));
}

#[test]
fn a_value_the_core_refuses_keeps_the_options_form_open_in_its_words_and_nothing_runs() {
    let (m, mut h) = page();
    options_form(&mut h);
    fill(&mut h, &[F::S, F::S, F::T("lots"), F::S]);
    assert!(h.app.p.form_open() && !h.app.p.asking(), "the form stays: {}", status(&h));
    assert!(status(&h).contains("Storage size") && status(&h).contains("lots"), "{}", status(&h));
    assert!(m.calls().is_empty());
}

#[test]
fn leaving_every_option_as_it_is_is_the_usual_deploy() {
    let (m, mut h) = page();
    options_form(&mut h);
    fill(&mut h, &[F::S, F::S, F::S, F::S]);
    assert!(h.app.p.asking());
    press(&mut h, UiKey::Enter);
    assert_eq!(m.calls(), vec!["deploy store lab".to_string()]);
}

#[test]
fn the_progress_lines_show_while_a_deploy_runs_and_are_gone_when_it_ends() {
    let (m, mut h) = page();
    m.hold_deploy(true);
    choose(&mut h, 4);
    key(&mut h, 'd');
    press(&mut h, UiKey::Enter);
    press(&mut h, UiKey::Enter);
    tick(&mut h);
    let l = h.record();
    assert!(has_text(&l, "Deploying store on Lab k3s") && has_text(&l, "Copying the images"), "{:?}", l.texts());
    assert!(has_text(&l, "Waiting for the pods"), "{:?}", l.texts());
    m.release_deploy();
    tick(&mut h);
    let l = h.record();
    assert!(!has_text(&l, "Copying the images") && has_text(&l, "Deployed store on Lab k3s"), "{:?}", l.texts());
}

#[test]
fn the_deploy_tool_takes_options_refuses_a_bad_one_in_words_and_runs_the_same_way() {
    let (m, mut h) = page();
    let spec = h.app.p.tool_specs().into_iter().find(|t| t.name == "platform_service_deploy").expect("the tool");
    assert!(spec.ask && spec.schema.contains("options"), "{}", spec.schema);
    let bad = h.app.p.run_tool("platform_service_deploy", r#"{"service":"store","cluster":"lab","options":{"storage_size":"lots"}}"#).unwrap_err();
    assert!(bad.contains("Storage size"), "{bad}");
    assert!(m.calls().is_empty());
    let said = h.app.p.run_tool("platform_service_deploy", r#"{"service":"store","cluster":"lab","options":{"storage_size":"20Gi"}}"#).unwrap();
    assert!(said.contains("Deploying store on Lab k3s"), "{said}");
    assert_eq!(m.calls(), vec!["deploy store lab storage_size=20Gi".to_string()]);
}

// ---- Connect a workspace (F-SDK-9971a): which workspace, the core's plan as a card, a yes connects, audited by names ----

#[test]
fn connect_a_workspace_asks_which_one_shows_the_cores_plan_connects_on_a_yes_and_is_audited_by_names() {
    let (m, mut h) = page();
    choose(&mut h, 1);
    key(&mut h, 'w');
    assert!(h.app.p.form_open(), "the choice of the workspace comes first");
    let l = h.record();
    assert!(has_text(&l, "notes"), "the person's workspaces are offered: {:?}", l.texts());
    press(&mut h, UiKey::Right);
    assert!(has_text(&h.record(), "site"));
    press(&mut h, UiKey::Left);
    fill(&mut h, &[F::S, F::T("")]);
    assert!(!h.app.p.form_open() && h.app.p.asking(), "the core's plan is a card: {}", status(&h));
    let q = h.app.p.question().unwrap();
    assert!(q.contains("gitea-main") && q.contains("notes") && q.contains("private"), "the card names the service, the workspace and what is made: {q}");
    press(&mut h, UiKey::Esc);
    assert!(m.calls().is_empty() && !h.app.p.asking(), "a no connects nothing");
    key(&mut h, 'w');
    fill(&mut h, &[F::C(1), F::T("docs")]);
    assert!(h.app.p.question().unwrap().contains("docs"), "a repository name given is in the plan");
    press(&mut h, UiKey::Enter);
    assert_eq!(m.calls(), vec!["connect_workspace gitea-main site docs".to_string()]);
    assert!(m.audit_log().contains(&("platform.connect_workspace".to_string(), "gitea-main site".to_string())));
    assert!(status(&h).contains("site") && status(&h).contains("gitea-main"), "{}", status(&h));
}

#[test]
fn connect_a_workspace_is_refused_on_a_service_line_for_a_user_for_a_service_that_is_no_git_host_and_when_the_core_says_no() {
    let (m, mut h) = page();
    key(&mut h, 'w');
    assert!(!h.app.p.form_open() && status(&h).contains("installed instance"), "{}", status(&h));
    m.set_admin(false);
    choose(&mut h, 1);
    key(&mut h, 'w');
    assert!(!h.app.p.form_open() && status(&h).contains("Only administrators"), "{}", status(&h));
    assert!(m.audit_log().iter().any(|(a, d)| a == "settings.denied" && d == "Platform services"));
    m.set_admin(true);
    // the core's plan has a blocker: the form closes and the reason is said, no card
    choose(&mut h, 2);
    key(&mut h, 'w');
    fill(&mut h, &[F::S, F::T("")]);
    assert!(!h.app.p.asking() && status(&h).contains("not a git"), "{}", status(&h));
    // a person with no workspace is told where to make one
    m.set_workspaces(vec![]);
    key(&mut h, 'w');
    assert!(!h.app.p.form_open() && status(&h).contains("no workspace"), "{}", status(&h));
    assert!(m.calls().is_empty());
}

#[test]
fn the_connect_workspace_tool_asks_names_the_instance_and_the_workspace_and_runs_the_same_way_as_the_page() {
    let (m, mut h) = page();
    let spec = h.app.p.tool_specs().into_iter().find(|t| t.name == "platform_service_connect_workspace").expect("the tool");
    assert!(spec.ask, "it creates a repository and sets the origin: the person approves a card first");
    let said = h.app.p.run_tool("platform_service_connect_workspace", r#"{"name":"gitea-main","workspace":"notes"}"#).unwrap();
    assert!(said.contains("notes") && said.contains("gitea-main"), "{said}");
    assert_eq!(m.calls(), vec!["connect_workspace gitea-main notes ".to_string()]);
    assert!(m.audit_log().contains(&("platform.connect_workspace".to_string(), "gitea-main notes".to_string())));
    assert!(h.app.p.run_tool("platform_service_connect_workspace", r#"{"name":"nobody","workspace":"notes"}"#).unwrap_err().contains("nobody"));
    assert!(h.app.p.run_tool("platform_service_connect_workspace", r#"{"name":"gitea-main","workspace":"missing"}"#).unwrap_err().contains("missing"));
    m.set_admin(false);
    assert!(h.app.p.run_tool("platform_service_connect_workspace", r#"{"name":"gitea-main","workspace":"notes"}"#).unwrap_err().contains("Only administrators"));
    assert_eq!(m.calls().len(), 1);
}

// ---- the deep link of the Store and the AI IDE: `platform:ID` (F-SDK-3701) ----

#[test]
fn a_platform_link_selects_the_service_and_asks_which_cluster_and_the_manage_link_only_selects() {
    let (_m, mut h) = page();
    assert_eq!(h.app.p.deep_links(), &["platform:"]);
    // the Store's "Set up" link: the service is chosen and the wizard's first question is open (nothing runs yet)
    h.app.p.open_item("platform:gitea");
    assert!(h.app.p.form_open(), "the first step of the deploy wizard is asked");
    press(&mut h, UiKey::Esc);
    // the Store's "Manage" link: the list with that service chosen, no form
    h.app.p.open_item("platform:registry:manage");
    assert!(!h.app.p.form_open());
    assert_eq!(h.app.p.selected(), 2, "gitea, its instance, then the container registry");
    // a service that does not exist: said in words, nothing chosen or opened
    h.app.p.open_item("platform:nothing");
    assert!(!h.app.p.form_open());
    assert!(status(&h).contains("nothing") && status(&h).contains("no service"), "{}", status(&h));
}
