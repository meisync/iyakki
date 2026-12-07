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
    assert_eq!(p.tool_specs().iter().map(|t| (t.name.as_str(), t.ask)).collect::<Vec<_>>(), [("platform_services_status", false), ("platform_service_open", false), ("platform_service_backup", true)]);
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
    assert!(has_text(&l, "Deploying a new service and its wizard are not on this page yet"), "the page says what it does not do");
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
    at_every_size(&|| PlatformPanel::new(Box::new(MemPlatform::new())), &["Gitea", "Platform services"], None);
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
