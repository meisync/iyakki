//! The chat tools of the Net scan app (F-SDK-923): which tools ask, that each one calls the function its button calls, that the account's host policy and the
//! administrator rule hold for a tool as they do for a key, that no tool types an API key, and that a form on screen is the person's. A submodule of the app's
//! tests: the helpers are the parent's.

use super::*;
use crate::tool_specs;

fn call(a: &mut T, tool: &str, args: &str) -> Result<String, String> {
    a.run_tool(tool, args)
}

#[test]
fn the_tools_that_scan_or_change_something_ask_and_the_reads_and_stop_do_not() {
    let specs = tool_specs();
    let names: Vec<(&str, bool)> = specs.iter().map(|t| (t.name.as_str(), t.ask)).collect();
    assert_eq!(
        names,
        [
            ("scan_status", false),
            ("scan_networks", false),
            ("scan_machines", false),
            ("scan_machine", false),
            ("scan_devices", false),
            ("scan_stop", false),
            ("scan_start", true),
            ("scan_add_model", true),
            ("scan_copy_address", true),
            ("scan_device_trust", true),
            ("scan_devices_trust_all", true),
            ("scan_device_name", true),
            ("scan_device_forget", true),
            ("scan_watch_set", true),
        ]
    );
    assert!(!specs.iter().any(|t| t.schema.contains("key") || t.schema.contains("password")), "no tool takes a secret: the key goes to the vault from the screen");
}

#[test]
fn the_reads_say_the_networks_the_state_and_what_was_found_and_start_nothing() {
    let mem = MemScan::new();
    let mut a = app(&mem);
    let n = call(&mut a, "scan_networks", "{}").unwrap();
    assert!(n.contains("0: eth0  192.168.7.4/30") && n.contains("1: This machine"), "{n}");
    assert!(call(&mut a, "scan_status", "{}").unwrap().contains("No scan has run"));
    assert_eq!(call(&mut a, "scan_machines", "{}").unwrap(), "No machine was found yet: start a scan.");
    assert!(mem.started().is_empty() && mem.audit_text().is_empty());
    let mem = MemScan::new();
    let mut a = mixed(&mem);
    let s = call(&mut a, "scan_status", "{}").unwrap();
    assert!(s.contains("5 machines") && s.contains("finished"), "{s}");
}

#[test]
fn a_scan_is_started_on_a_chosen_network_or_a_typed_target_with_the_policy_and_the_audit() {
    let mem = MemScan::new();
    let mut a = app(&mem);
    let r = call(&mut a, "scan_start", "{}").unwrap();
    assert!(r.contains("Scanning") && a.is_running(), "{r}");
    assert_eq!(mem.started()[0].0, vec![Ip::new(192, 168, 7, 6)]);
    assert!(mem.audit_text().contains("netscan.start eth0"));
    assert!(call(&mut a, "scan_start", "{}").unwrap_err().contains("already running"));
    assert!(call(&mut a, "scan_stop", "{}").unwrap().contains("Stopping"));
    assert_eq!(mem.stops(), 1);
    tick(&mut a);
    assert!(!a.is_running());
    // the second network (this machine) and a typed address
    call(&mut a, "scan_start", r#"{"network":1}"#).unwrap();
    assert_eq!(mem.started()[1].0, vec![Ip::LOCALHOST]);
    call(&mut a, "scan_stop", "{}").unwrap();
    tick(&mut a);
    call(&mut a, "scan_start", r#"{"target":"192.168.7.6"}"#).unwrap();
    assert_eq!(mem.started()[2].0, vec![Ip::new(192, 168, 7, 6)]);
    call(&mut a, "scan_stop", "{}").unwrap();
    tick(&mut a);
    assert!(call(&mut a, "scan_start", r#"{"target":"not an address"}"#).unwrap_err().contains("not an IPv4 address"));
    assert!(call(&mut a, "scan_start", r#"{"network":9}"#).unwrap_err().contains("no network 9"));
    assert_eq!(mem.started().len(), 3);
}

#[test]
fn the_host_policy_and_a_refusing_scanner_stop_a_tool_as_they_stop_the_key() {
    let mem = MemScan::new();
    mem.set_allow(false);
    let mut a = app(&mem);
    let e = call(&mut a, "scan_start", "{}").unwrap_err();
    assert!(e.contains("may not scan 192.168.7.6"), "{e}");
    assert!(mem.started().is_empty() && mem.audit_text().is_empty());
    let mem = MemScan::new();
    mem.set_start_error(Some("net.scan was not allowed"));
    let mut a = app(&mem);
    assert!(call(&mut a, "scan_start", "{}").unwrap_err().contains("net.scan was not allowed"));
    assert_eq!(call(&mut a, "scan_stop", "{}").unwrap(), "No scan is running.");
}

#[test]
fn the_machines_are_listed_by_filter_and_one_machine_shows_its_services() {
    let mem = MemScan::new();
    let mut a = mixed(&mem);
    let all = call(&mut a, "scan_machines", "{}").unwrap();
    assert_eq!(all.lines().count(), 5, "{all}");
    let cams = call(&mut a, "scan_machines", r#"{"filter":"cameras"}"#).unwrap();
    assert!(cams.lines().count() == 1 && cams.contains("192.168.7.7") && cams.contains("risk"), "{cams}");
    assert_eq!(a.filter(), 0, "a tool reads a filter without changing the screen's");
    assert!(call(&mut a, "scan_machines", r#"{"filter":"toasters"}"#).unwrap_err().contains("filter is one of"));
    let m = call(&mut a, "scan_machine", r#"{"ip":"192.168.7.6"}"#).unwrap();
    assert!(m.contains("Ollama 0.5.7") && m.contains("11434") && m.contains("llama3.2:3b"), "{m}");
    assert!(call(&mut a, "scan_machine", r#"{"ip":"10.9.9.9"}"#).unwrap_err().contains("no machine"));
    assert!(call(&mut a, "scan_machine", r#"{"ip":"oops"}"#).unwrap_err().contains("address"));
}

#[test]
fn a_model_server_is_added_by_an_administrator_with_no_key_typed_by_the_tool() {
    let mem = MemScan::new();
    let mut a = scanned(&mem);
    let r = call(&mut a, "scan_add_model", r#"{"ip":"192.168.7.6"}"#).unwrap();
    assert_eq!(r, "Added");
    let added = mem.added();
    assert_eq!(added.len(), 1);
    assert_eq!(added[0].0, Ip::new(192, 168, 7, 6));
    assert_eq!((added[0].1.as_str(), added[0].3.as_str(), added[0].4.as_str()), (provider_id(Ip::new(192, 168, 7, 6), &ollama()).as_str(), "llama3.2:3b", ""), "{added:?}");
    assert_eq!(added[0].2, base_url(Ip::new(192, 168, 7, 6), &ollama()));
    call(&mut a, "scan_add_model", r#"{"ip":"192.168.7.6","name":"lab-box","model":"qwen3:32b"}"#).unwrap();
    assert_eq!(mem.added()[1].1, "lab-box");
    assert_eq!(mem.added()[1].3, "qwen3:32b");
    assert!(call(&mut a, "scan_add_model", r#"{"ip":"192.168.7.6","model":"nothing"}"#).unwrap_err().contains("not one of its models"));
    // a server that needs a key says so: the answer of the port is shown as it is
    mem.set_add_result(Err("The server asks for an API key: add it from the screen."));
    assert!(call(&mut a, "scan_add_model", r#"{"ip":"192.168.7.6"}"#).unwrap_err().contains("API key"));
    // not an administrator, not a model server, not found
    let q = MemScan::new();
    q.set_admin(false);
    let mut u = scanned(&q);
    assert!(call(&mut u, "scan_add_model", r#"{"ip":"192.168.7.6"}"#).unwrap_err().contains("Only an administrator"));
    assert!(q.added().is_empty());
    let mem = MemScan::new();
    let mut a = mixed(&mem);
    assert!(call(&mut a, "scan_add_model", r#"{"ip":"192.168.7.8"}"#).unwrap_err().contains("Only model servers"));
    assert!(call(&mut a, "scan_add_model", r#"{"ip":"10.9.9.9"}"#).unwrap_err().contains("no machine"));
}

#[test]
fn an_address_is_copied_for_the_person_to_paste() {
    let mem = MemScan::new();
    let mut a = scanned(&mem);
    assert!(call(&mut a, "scan_copy_address", r#"{"ip":"192.168.7.6"}"#).unwrap().contains("Copied http://192.168.7.6:11434"));
    assert_eq!(mem.copied(), ["http://192.168.7.6:11434"]);
    assert!(call(&mut a, "scan_copy_address", r#"{"ip":"192.168.7.6","port":1}"#).unwrap_err().contains("no service on port 1"));
}

#[test]
fn the_devices_are_read_by_anyone_and_changed_only_by_an_administrator_with_every_change_audited() {
    let mem = MemScan::new();
    mem.set_devices(vec![device("aa:aa:aa:aa:aa:01", false), device("aa:aa:aa:aa:aa:02", true)]);
    let mut a = app(&mem);
    let d = call(&mut a, "scan_devices", "{}").unwrap();
    assert!(d.contains("aa:aa:aa:aa:aa:01") && d.contains("NEW") && d.contains("trusted") && d.contains("1h 1m"), "{d}");
    assert!(call(&mut a, "scan_device_trust", r#"{"mac":"aa:aa:aa:aa:aa:01"}"#).unwrap().contains("is trusted now"));
    assert_eq!(mem.trusted(), ["aa:aa:aa:aa:aa:01"]);
    call(&mut a, "scan_device_name", r#"{"mac":"aa:aa:aa:aa:aa:02","name":"Printer"}"#).unwrap();
    assert_eq!(mem.renamed(), [("aa:aa:aa:aa:aa:02".to_string(), "Printer".to_string())]);
    assert!(call(&mut a, "scan_device_name", r#"{"mac":"gone","name":"x"}"#).unwrap_err().contains("no longer listed"));
    assert!(call(&mut a, "scan_device_forget", r#"{"mac":"aa:aa:aa:aa:aa:02"}"#).unwrap().contains("Forgot"));
    assert_eq!(mem.forgotten(), ["aa:aa:aa:aa:aa:02"]);
    mem.set_devices(vec![device("aa:aa:aa:aa:aa:03", false), device("aa:aa:aa:aa:aa:04", false)]);
    assert!(call(&mut a, "scan_devices_trust_all", "{}").unwrap().contains("2 device(s) trusted"));
    assert!(call(&mut a, "scan_watch_set", r#"{"on":true}"#).unwrap().contains("Watching"));
    assert!(mem.watch_on());
    assert!(call(&mut a, "scan_watch_set", r#"{"on":false}"#).unwrap().contains("Not watching"));
    let log = mem.audit_text();
    assert!(log.contains("netsec.trust aa:aa:aa:aa:aa:01") && log.contains("netsec.trust_all 2") && log.contains("netsec.watch on") && log.contains("netsec.watch off"), "{log}");
    assert!(call(&mut a, "scan_device_trust", r#"{"mac":""}"#).unwrap_err().contains("mac"));
    // everyone may look, nobody but an administrator changes
    let q = MemScan::new();
    q.set_admin(false);
    q.set_devices(vec![device("aa:aa:aa:aa:aa:09", false)]);
    let mut u = app(&q);
    assert!(call(&mut u, "scan_devices", "{}").unwrap().contains("aa:aa:aa:aa:aa:09"));
    for (t, args) in [("scan_device_trust", r#"{"mac":"aa:aa:aa:aa:aa:09"}"#), ("scan_devices_trust_all", "{}"), ("scan_device_name", r#"{"mac":"aa:aa:aa:aa:aa:09","name":"x"}"#), ("scan_device_forget", r#"{"mac":"aa:aa:aa:aa:aa:09"}"#), ("scan_watch_set", r#"{"on":true}"#)] {
        let e = call(&mut u, t, args).unwrap_err();
        assert!(e.contains("Only administrators"), "{t}: {e}");
    }
    assert!(q.trusted().is_empty() && q.renamed().is_empty() && q.forgotten().is_empty() && !q.watch_on() && q.audit_text().is_empty());
}

#[test]
fn a_form_on_screen_is_the_persons_and_an_unknown_tool_is_refused() {
    let mem = MemScan::new();
    let mut a = app(&mem);
    ch(&mut a, 't');
    assert!(a.in_form());
    for (t, args) in [("scan_start", "{}"), ("scan_add_model", r#"{"ip":"192.168.7.6"}"#), ("scan_device_trust", r#"{"mac":"x"}"#)] {
        assert!(call(&mut a, t, args).unwrap_err().contains("form is open"), "{t}");
    }
    assert!(call(&mut a, "scan_nothing", "{}").unwrap_err().contains("no tool"));
    // the empty app says why it cannot scan
    let mut off = T::of(ScanApp::empty());
    assert!(call(&mut off, "scan_start", "{}").unwrap_err().contains("not available here"));
}
