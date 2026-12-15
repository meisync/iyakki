//! The chat tools of the second K8S slice: which ask and which are free, and that each one calls the function the screen's control calls (so the answer is what the
//! screen says, a refusal is the port's sentence, and a secret's values never come back in an answer).

use super::*;

fn app(mem: &MemK8s) -> K8sApp {
    K8sApp::new(Box::new(mem.clone()))
}

fn doings(mem: &MemK8s) -> Vec<String> {
    mem.asked().into_iter().filter(|a| a.starts_with("forward ") || a.starts_with("stop forward") || a.starts_with("reveal ") || a.starts_with("shell ")).collect()
}

#[test]
fn the_reads_are_free_and_what_starts_stops_shows_or_opens_something_asks() {
    let specs = tool_specs();
    let ask = |n: &str| specs.iter().find(|s| s.name == n).unwrap_or_else(|| panic!("no tool {n}")).ask;
    for free in ["k8s_forwards", "k8s_related", "k8s_instances", "k8s_secret_hide", "k8s_yaml_fold"] {
        assert!(!ask(free), "{free} only reads or hides");
    }
    for asks in ["k8s_forward_start", "k8s_forward_stop", "k8s_secret_reveal", "k8s_shell_open", "k8s_use_in_ide", "k8s_cloud_launch"] {
        assert!(ask(asks), "{asks} changes something");
    }
    assert_eq!(specs.len(), 14, "F-SDK-2100 added k8s_cloud_preview, k8s_cloud_launch, k8s_clusters and k8s_cluster_switch");
    assert!(specs.iter().all(|s| s.name.starts_with("k8s_")));
}

#[test]
fn a_forward_is_started_listed_and_stopped_by_tool_with_the_screens_own_words() {
    let mem = MemK8s::demo();
    let mut a = app(&mem);
    assert_eq!(a.run_tool("k8s_forwards", "{}").unwrap(), "No forward runs.");
    let said = a.run_tool("k8s_forward_start", "{\"kind\":\"svc\",\"name\":\"web\",\"remote\":80,\"local\":18080,\"namespace\":\"default\"}").unwrap();
    assert!(said.contains("Forwarding #1 127.0.0.1:18080") && said.contains("http://127.0.0.1:18080/"), "{said}");
    assert_eq!(doings(&mem), ["forward svc/web 18080:80"]);
    assert_eq!(a.run_tool("k8s_forwards", "{}").unwrap(), "#1: 127.0.0.1:18080 -> default/svc/web:80");
    assert!(a.run_tool("k8s_forward_stop", "{\"id\":7}").unwrap_err().contains("No forward #7"));
    assert_eq!(a.run_tool("k8s_forward_stop", "{\"id\":1}").unwrap(), "Stopped #1.");
    assert_eq!(doings(&mem), ["forward svc/web 18080:80", "stop forward 1"]);
}

#[test]
fn a_forward_the_tool_cannot_make_says_why_and_the_core_s_refusal_comes_back_as_it_is() {
    let mem = MemK8s::demo();
    let mut a = app(&mem);
    for (args, why) in [
        ("{\"kind\":\"node\",\"name\":\"n\",\"remote\":80,\"namespace\":\"default\"}", "pod, svc or deployment"),
        ("{\"kind\":\"svc\",\"name\":\"\",\"remote\":80,\"namespace\":\"default\"}", "Name the object"),
        ("{\"kind\":\"svc\",\"name\":\"web\",\"namespace\":\"default\"}", "port on the object"),
        ("{\"kind\":\"svc\",\"name\":\"web\",\"remote\":99999,\"namespace\":\"default\"}", "not a port"),
        ("{\"kind\":\"svc\",\"name\":\"web\",\"remote\":80}", "Give the namespace"),
    ] {
        let e = a.run_tool("k8s_forward_start", args).unwrap_err();
        assert!(e.contains(why), "{args}: {e}");
    }
    assert!(doings(&mem).is_empty());
    mem.refuse_forwards(Some("Only administrators can start port-forwards."));
    let e = a.run_tool("k8s_forward_start", "{\"kind\":\"pod\",\"name\":\"web-1\",\"remote\":80,\"namespace\":\"default\"}").unwrap_err();
    assert!(e.contains("administrators"), "{e}");
    assert!(a.run_tool("nothing", "{}").unwrap_err().contains("not a tool of this app"));
    assert!(a.run_tool("k8s_forwards", "not json").is_err());
}

#[test]
fn related_objects_and_instances_are_read_by_tool_and_say_when_there_are_none() {
    let mem = MemK8s::demo();
    let mut a = app(&mem);
    let r = a.run_tool("k8s_related", "{\"kind\":\"pods\",\"namespace\":\"default\",\"name\":\"web-6d8f9c7b5-abcde\"}").unwrap();
    assert!(r.contains("Owner: deployments default/web (recreates this pod if it goes away)") && r.contains("Service: services default/web"), "{r}");
    assert_eq!(a.run_tool("k8s_related", "{\"kind\":\"secrets\",\"namespace\":\"data\",\"name\":\"db-password\"}").unwrap(), "Nothing is related to this object.");
    let i = a.run_tool("k8s_instances", "{\"name\":\"widgets.example.org\"}").unwrap();
    assert!(i.contains("default/gear Ready 2d") && i.contains("data/spring Not ready: Pending 1d"), "{i}");
    mem.add_instances(100);
    mem.cut_instances_to(80);
    let i = a.run_tool("k8s_instances", "{\"name\":\"widgets.example.org\"}").unwrap();
    assert!(i.starts_with("80 of 102 instances are listed") && i.contains("and "), "{}", &i[..80]);
}

#[test]
fn a_secret_is_shown_on_the_screen_by_tool_but_its_values_are_never_in_the_answer() {
    let mem = MemK8s::demo();
    let mut a = app(&mem);
    let said = a.run_tool("k8s_secret_reveal", "{\"namespace\":\"data\",\"name\":\"db-password\"}").unwrap();
    assert!(said.contains("shown on the screen") && !said.contains("hunter2"), "{said}");
    assert!(a.detail().revealed);
    assert_eq!(doings(&mem), ["reveal secrets data/db-password"]);
    assert!(a.run_tool("k8s_secret_hide", "{}").unwrap().contains("masked again"));
    assert!(!a.detail().revealed);
    assert_eq!(a.run_tool("k8s_secret_hide", "{}").unwrap(), "No secret is shown.");
    assert!(a.run_tool("k8s_secret_reveal", "{\"namespace\":\"data\",\"name\":\"db-password\"}").is_ok());
}

#[test]
fn a_shell_is_opened_on_the_screen_by_tool_and_a_host_without_a_terminal_says_so() {
    let mem = MemK8s::demo();
    let mut a = app(&mem);
    let said = a.run_tool("k8s_shell_open", "{\"namespace\":\"default\",\"pod\":\"web-6d8f9c7b5-abcde\",\"container\":\"sidecar\"}").unwrap();
    assert!(said.contains("asked before it starts"), "{said}");
    assert_eq!(a.page(), Page::Shell);
    assert_eq!(doings(&mem), ["shell default/web-6d8f9c7b5-abcde sidecar"]);
    let mem = MemK8s::demo();
    mem.set_shell(false);
    let mut a = app(&mem);
    let e = a.run_tool("k8s_shell_open", "{\"namespace\":\"default\",\"pod\":\"web-6d8f9c7b5-abcde\"}").unwrap_err();
    assert!(e.contains("no terminal"), "{e}");
}

#[test]
fn the_chosen_cluster_is_handed_to_the_ai_ide_by_tool_after_the_host_asked_and_a_refusal_is_the_ports_sentence() {
    let mem = MemK8s::demo();
    let mut a = app(&mem);
    let said = a.run_tool("k8s_use_in_ide", "{}").unwrap();
    assert!(said.contains("The AI IDE now uses cluster \"dev\" (local)"), "{said}");
    assert_eq!(mem.ide_cluster().as_deref(), Some("managed"));
    let mem = MemK8s::demo();
    mem.set_admin(false);
    let mut a = app(&mem);
    assert!(a.run_tool("k8s_use_in_ide", "{}").unwrap_err().contains("administrator"));
}

/// F-SDK-2100 (lane W10): the cluster list is read for free by tool, and a switch by tool asks and goes through the switcher's own rules.
#[test]
fn the_clusters_are_listed_by_tool_for_free_and_a_switch_by_tool_asks_and_uses_the_switcher() {
    let specs = tool_specs();
    let spec = |n: &str| specs.iter().find(|s| s.name == n).unwrap_or_else(|| panic!("no tool {n}")).clone();
    assert!(!spec("k8s_clusters").ask, "the list only reads");
    assert!(spec("k8s_cluster_switch").ask, "a switch changes the cluster the screen works on");
    let mem = MemK8s::demo();
    let mut a = app(&mem);
    let list = a.run_tool("k8s_clusters", "{}").unwrap();
    assert!(list.contains("* Dev cluster (managed k3s)") && list.contains("gpu-box"), "{list}");
    assert!(a.run_tool("k8s_cluster_switch", "{\"cluster\":\"nope\"}").unwrap_err().contains("There is no cluster"));
    assert!(a.run_tool("k8s_cluster_switch", "{}").unwrap_err().contains("Name the cluster"));
    let said = a.run_tool("k8s_cluster_switch", "{\"cluster\":\"gpu-box\"}").unwrap();
    assert!(said.contains("gpu-box"), "{said}");
    assert!(mem.asked().contains(&"select profile:gpu-box".to_string()));
    let list = a.run_tool("k8s_clusters", "{}").unwrap();
    assert!(list.contains("* gpu-box") && !list.contains("* Dev cluster"), "{list}");
    mem.set_no_clusters();
    assert!(a.run_tool("k8s_clusters", "{}").unwrap().starts_with("No cluster is set up yet"));
}
