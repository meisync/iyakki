use super::*;
use std::collections::HashSet;

#[test]
fn presence_missing_is_not_present() {
    assert!(!Presence::Missing.present());
}

#[test]
fn presence_installed_and_elsewhere_are_present() {
    assert!(Presence::Installed(String::new()).present());
    assert!(Presence::Earlier("x".into()).present());
    assert!(Presence::Elsewhere("x".into()).present());
}

#[test]
fn presence_word_missing() {
    assert_eq!(Presence::Missing.word(), "not installed");
}

#[test]
fn presence_word_installed_without_detail() {
    assert_eq!(Presence::Installed(String::new()).word(), "installed");
}

#[test]
fn presence_word_installed_with_detail() {
    assert_eq!(Presence::Installed("1.2".into()).word(), "installed · 1.2");
}

#[test]
fn presence_word_earlier_without_detail() {
    assert_eq!(Presence::Earlier(String::new()).word(), "installed earlier, not running");
}

#[test]
fn presence_word_earlier_with_detail() {
    assert_eq!(Presence::Earlier("old".into()).word(), "installed earlier, not running · old");
}

#[test]
fn presence_word_earlier_after_failed_attempt() {
    let p = Presence::Earlier(format!("{LAST_FAILED}disk full"));
    assert_eq!(p.word(), "installed earlier; the last attempt failed: disk full");
}

#[test]
fn presence_word_elsewhere() {
    assert_eq!(Presence::Elsewhere("k3s 1.30".into()).word(), "present (not IYAKKI's) · k3s 1.30");
}

#[test]
fn failure_reason_reads_the_failed_detail() {
    let p = Presence::Earlier(format!("{LAST_FAILED}disk full"));
    assert_eq!(failure_reason(&p), Some("disk full"));
}

#[test]
fn failure_reason_none_for_plain_earlier() {
    assert_eq!(failure_reason(&Presence::Earlier("old".into())), None);
}

#[test]
fn failure_reason_none_for_missing_and_installed() {
    assert_eq!(failure_reason(&Presence::Missing), None);
    assert_eq!(failure_reason(&Presence::Installed(format!("{LAST_FAILED}x"))), None);
}

#[test]
fn presence_serde_round_trip_shape() {
    let text = serde_json::to_string(&Presence::Installed("1.2".into())).unwrap();
    assert_eq!(text, r#"{"Installed":"1.2"}"#);
    let back: Presence = serde_json::from_str(&text).unwrap();
    assert_eq!(back, Presence::Installed("1.2".into()));
}

#[test]
fn item_id_of_node_and_copilot() {
    assert_eq!(Item::Node.id(), "nodejs");
    assert_eq!(Item::Copilot.id(), "github-copilot");
    assert_eq!(Item::GraphDb.id(), "graph-db");
}

#[test]
fn item_ids_are_unique() {
    let ids: HashSet<&str> = Item::ALL.iter().map(|i| i.id()).collect();
    assert_eq!(ids.len(), Item::ALL.len());
}

#[test]
fn item_parse_round_trips_every_id() {
    for item in Item::ALL {
        assert_eq!(Item::parse(item.id()), Some(item));
    }
}

#[test]
fn item_parse_ignores_case_and_spaces() {
    assert_eq!(Item::parse("  K3S "), Some(Item::K3s));
}

#[test]
fn item_parse_unknown_is_none() {
    assert_eq!(Item::parse("nope"), None);
}

#[test]
fn item_serde_uses_variant_name() {
    assert_eq!(serde_json::to_string(&Item::K3s).unwrap(), "\"K3s\"");
}

#[test]
fn group_titles() {
    assert_eq!(Group::Mac.title(), "Mac drivers");
    assert_eq!(Group::AiCoding.title(), "AI coding");
    assert_eq!(Group::Firmware.title(), "Hardware firmware");
}

#[test]
fn every_item_is_in_exactly_one_group() {
    let total: usize = Group::ALL.iter().map(|g| items_of(*g).len()).sum();
    assert_eq!(total, Item::ALL.len());
}

#[test]
fn items_of_media_in_menu_order() {
    assert_eq!(items_of(Group::Media), vec![Item::Ffmpeg, Item::FfmpegLibs, Item::YtDlp, Item::BrowserPackage]);
}

#[test]
fn group_of_runtimes_and_firmware() {
    assert_eq!(Item::Node.group(), Group::Runtimes);
    assert_eq!(Item::Python.group(), Group::Runtimes);
    assert_eq!(Item::FwHardware.group(), Group::Firmware);
}

#[test]
fn needs_of_items() {
    assert_eq!(Item::Node.needs(), &[] as &[Item]);
    assert_eq!(Item::DuckDb.needs(), &[Item::K3s]);
    assert_eq!(Item::Kokoro.needs(), &[Item::Lemonade]);
    assert_eq!(Item::DataScience.needs(), &[Item::LinuxApps]);
}

#[test]
fn needs_now_adds_python_for_pip_tool() {
    assert_eq!(Item::DuckDb.needs_now(), vec![Item::K3s, Item::Python]);
}

#[test]
fn needs_now_for_plain_dependency() {
    assert_eq!(Item::Kokoro.needs_now(), vec![Item::Lemonade]);
}

#[test]
fn pip_tool_only_duckdb() {
    assert!(Item::DuckDb.pip_tool());
    assert!(!Item::Node.pip_tool());
}

#[test]
fn cli_id_for_catalogue_tools() {
    assert_eq!(Item::Copilot.cli_id(), Some("github-copilot"));
    assert_eq!(Item::Node.cli_id(), Some("nodejs"));
    assert_eq!(Item::K3s.cli_id(), None);
}

#[test]
fn download_sizes() {
    assert_eq!(Item::Node.download_mb(), 45);
    assert_eq!(Item::Ollama.download_mb(), 1500);
    assert_eq!(Item::GpuRocm.download_mb(), 6000);
    assert_eq!(Item::MacHost.download_mb(), 0);
}

#[test]
fn time_text_for_items() {
    assert_eq!(Item::K3s.time_text(), "2 to 5 minutes");
    assert_eq!(Item::Node.time_text(), "about a minute");
    assert_eq!(Item::YtDlp.time_text(), "under a minute");
}

#[test]
fn service_and_hardware_flags() {
    assert!(Item::K3s.is_service());
    assert!(!Item::Node.is_service());
    assert!(Item::GpuNvidia.is_hardware());
    assert!(!Item::Node.is_hardware());
}

#[test]
fn min_ram_for_heavy_items() {
    assert_eq!(Item::Elasticsearch.min_ram_mb(), 6000);
    assert_eq!(Item::Ollama.min_ram_mb(), 7500);
    assert_eq!(Item::Node.min_ram_mb(), 0);
}

#[test]
fn runs_as_job_except_manual_steps() {
    assert!(Item::Node.runs_as_job());
    assert!(!Item::MacHost.runs_as_job());
    assert!(!Item::MacCamera.runs_as_job());
    assert!(!Item::FwHardware.runs_as_job());
}

#[test]
fn order_of_item_without_needs_is_itself() {
    assert_eq!(order(Item::K3s, &|_| false), vec![Item::K3s]);
}

#[test]
fn order_puts_dependency_first_when_missing() {
    assert_eq!(order(Item::Elasticsearch, &|_| false), vec![Item::K3s, Item::Elasticsearch]);
}

#[test]
fn order_skips_present_dependency() {
    assert_eq!(order(Item::Elasticsearch, &|i| i == Item::K3s), vec![Item::Elasticsearch]);
}

#[test]
fn order_chains_two_levels() {
    assert_eq!(order(Item::Kokoro, &|_| false), vec![Item::K3s, Item::Lemonade, Item::Kokoro]);
}

#[test]
fn order_includes_python_for_duckdb() {
    assert_eq!(order(Item::DuckDb, &|_| false), vec![Item::K3s, Item::Python, Item::DuckDb]);
}

#[test]
fn order_reinstalls_target_even_when_present() {
    assert_eq!(order(Item::K3s, &|_| true), vec![Item::K3s]);
}

#[test]
fn order_text_numbers_steps_with_arrows() {
    let titles = vec!["Node.js".to_string(), "GitHub Copilot CLI".to_string()];
    assert_eq!(titles_text(&titles), "1. Node.js  \u{2192}  2. GitHub Copilot CLI");
}

#[test]
fn order_text_of_steps_uses_titles() {
    assert_eq!(order_text(&[Item::Node]), "1. Node.js");
}

#[test]
fn state_paths_under_quick_install_folder() {
    let data = Path::new("/home/pat/iyakki-data");
    assert_eq!(state_dir(data), Path::new("/home/pat/iyakki-data/quick-install"));
    assert_eq!(marker(data, Item::Node), Path::new("/home/pat/iyakki-data/quick-install/nodejs.done"));
    assert_eq!(failed_path(data, Item::K3s), Path::new("/home/pat/iyakki-data/quick-install/k3s.failed"));
}

#[test]
fn workspace_and_namespaces_are_fixed() {
    assert_eq!(WORKSPACE, "iyakki-install");
    assert_eq!(NAMESPACE, "iyakki-data");
    assert_eq!(PROM_NAMESPACE, "iyakki-monitoring");
    assert_eq!(LEMONADE_NAMESPACE, "iyakki-ai");
}

#[test]
fn item_of_command_finds_quick_install_argument() {
    assert_eq!(item_of_command("iyakki quick-install k3s"), Some(Item::K3s));
    assert_eq!(item_of_command("iyakki quick-install"), None);
    assert_eq!(item_of_command("iyakki other k3s"), None);
}

#[test]
fn last_failed_prefix_text() {
    assert_eq!(LAST_FAILED, "the last attempt failed: ");
}
