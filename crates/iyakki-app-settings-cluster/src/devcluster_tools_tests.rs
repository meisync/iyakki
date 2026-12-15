//! F-SDK-2900 (lane W9, test first): the dev cluster page runs its tools through `SettingsPanel::run_tool` over the in-memory port. Reads answer at once;
//! a start or a stop is planned by the port and then approved (only administrators); the Offline switch is set only when it differs. Nothing is typed here.

use super::kit_tests::*;
use crate::devcluster::DevClusterPanel;
use crate::ports::*;
use iyakki_settings_panel::SettingsPanel;

fn managed(state: &str, offline: bool) -> Machine {
    Machine { situation: Situation::Managed, state: state.into(), backend: "native k3s".into(), autostart: false, fixed_ip: false, offline, line: "v1.31, node Ready, 12 pods, disk 30%".into() }
}

#[test]
fn the_host_runs_the_dev_cluster_reads_and_the_planned_start_and_offline_switch() {
    let m = MemDevCluster::new();
    m.set_machine(managed("stopped", false));
    let mut h = host(DevClusterPanel::new(Box::new(m.clone())), TALL);
    let p = &mut h.app.p;
    assert!(p.runs_tools());
    let st = p.run_tool("cluster_status", "{}").unwrap();
    assert!(st.contains("stopped") && st.contains("node Ready"), "{st}");
    assert!(p.run_tool("cluster_offline_status", "{}").unwrap().contains("off"));
    assert!(p.run_tool("k3s_environment", "{}").unwrap().contains("native k3s"));
    p.run_tool("cluster_start", "{}").unwrap();
    assert!(matches!(m.approved().as_slice(), [PlanKind::Start]), "the start is approved once through the port");
    p.run_tool("cluster_offline_set", r#"{"on":true}"#).unwrap();
    assert!(m.machine().offline);
    assert!(p.run_tool("cluster_offline_set", r#"{"on":true}"#).unwrap().starts_with("No change"));
    assert!(p.run_tool("cluster_offline_set", "{}").is_err(), "on is required");
    assert!(p.run_tool("cluster_setup_plan", "{}").is_err(), "the set-up plan is made on the page");
    assert!(p.run_tool("nothing", "{}").is_err());
}

#[test]
fn a_start_that_does_not_apply_says_why_and_a_person_who_is_not_an_administrator_is_refused() {
    let m = MemDevCluster::new();
    m.set_machine(managed("running", false));
    let mut h = host(DevClusterPanel::new(Box::new(m.clone())), TALL);
    let p = &mut h.app.p;
    let why = p.run_tool("cluster_start", "{}").unwrap_err();
    assert!(!why.is_empty(), "the refusal says why in words");
    assert!(m.approved().is_empty(), "nothing is approved when the plan is refused");
    m.set_admin(false);
    let who = p.run_tool("cluster_offline_set", r#"{"on":false}"#).unwrap_err();
    assert!(who.contains("administrator"), "{who}");
    assert!(p.run_tool("cluster_stop", "{}").unwrap_err().contains("administrator"));
}
