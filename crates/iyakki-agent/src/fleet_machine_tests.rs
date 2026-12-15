//! What a work host says about itself (F-FLEET-37, F-FLEET-36): figures through the core, clean lists, layer versions from the record.

use iyakki_core_api::{LoadAvg, MemInfo};
use iyakki_core_fake::{Canned, FakeOs};
use iyakki_work_model::HostCaps;

use super::*;

fn os(cpus: u32, mem_gb: u64) -> FakeOs {
    let mut c = Canned::default();
    c.meminfo = Some(MemInfo { total_kb: mem_gb * 1024 * 1024, free_kb: 1, available_kb: 1, swap_total_kb: 0, swap_free_kb: 0 });
    c.loadavg = Some(LoadAvg { one: 0.0, five: 0.0, fifteen: 0.0 });
    c.cpu_count = Some(cpus);
    FakeOs::with(c)
}

fn s(l: &[&str]) -> Vec<String> {
    l.iter().map(|x| x.to_string()).collect()
}

#[test]
fn the_figures_come_through_the_core_and_land_in_the_hosts_caps_with_its_slots_kept() {
    let f = MachineFacts::read(&os(12, 32), true, s(&["rust:1.99"]), s(&["cargo"]), s(&["vision"]), s(&["core=0.1.0-alpha.14"]));
    assert_eq!((f.cpus, f.mem_mb, f.gpu), (12, 32 * 1024, true));
    let mut caps = HostCaps { slots: 3, tools: s(&["job-runner"]), ..Default::default() };
    f.apply(&mut caps);
    assert_eq!((caps.slots, caps.cpus, caps.mem_mb, caps.gpu), (3, 12, 32 * 1024, true));
    assert_eq!(caps.tools, s(&["cargo", "job-runner"]), "the tool the runner named stays, the machine's are added");
    assert_eq!((caps.images, caps.models, caps.layers), (s(&["rust:1.99"]), s(&["vision"]), s(&["core=0.1.0-alpha.14"])));
}

#[test]
fn a_name_the_master_would_refuse_is_dropped_here_so_one_bad_name_never_refuses_the_whole_hello() {
    let long = "x".repeat(MAX_NAME + 1);
    let f = MachineFacts::read(&os(2, 4), false, s(&["ok:1", "bad name", "semi;colon", "ok:1", ""]), vec![long], vec![], vec![]);
    assert!(f.images.contains(&"ok:1".to_string()) && !f.images.iter().any(|i| i.contains(' ') || i.contains(';')), "{:?}", f.images);
    assert_eq!(f.images.iter().filter(|i| *i == "ok:1").count(), 1, "once each");
    assert_eq!(f.images, s(&["ok:1"]));
    assert!(f.tools.is_empty());
    let many: Vec<String> = (0..MAX_LIST + 10).map(|i| format!("img{i:03}")).collect();
    assert_eq!(MachineFacts::read(&os(2, 4), false, many, vec![], vec![], vec![]).images.len(), MAX_LIST, "never more than the master takes");
}

#[test]
fn layer_versions_are_read_from_the_record_in_force_and_a_system_without_one_says_nothing() {
    let root = crate::testdir::outside_project("fleet-machine", "layers");
    let data = root.join("data");
    std::fs::create_dir_all(&data).unwrap();
    assert!(layer_words(&root, &data).is_empty(), "no record: no words");
    std::fs::create_dir_all(root.join("etc/iyakki")).unwrap();
    let rec = |layer: &str, version: &str| serde_json::json!({"layer": layer, "version": version, "commit": "abc1234", "commit_full": "abc1234abc1234abc1234abc1234abc1234abc12", "tree_clean": true, "profile": "release", "target": "x86_64-unknown-linux-gnu", "built": 1, "host_class": "x86_64", "sha256": "0".repeat(64), "via": {"kind": "image"}});
    std::fs::write(root.join("etc/iyakki/layers.json"), serde_json::json!({"schema": 1, "layers": [rec("core", "0.1.0-alpha.14"), rec("apps", "0.1.0-alpha.13")]}).to_string()).unwrap();
    assert_eq!(layer_words(&root, &data), s(&["core=0.1.0-alpha.14", "apps=0.1.0-alpha.13"]));
}
