//! The command-line tool catalogue's pure parts: the catalogue's ids, the integrity warnings and size limits of a tool, the
//! download address templates for each processor and C library, the host check, the job line, and the stored records. No
//! download, no unpack and no program is run; the system check reads the disk and is not covered.

use super::*;
use std::collections::BTreeSet;

fn tool(id: &'static str, source: Source, checksum: Option<Checksum>) -> CliDef {
    CliDef {
        id,
        name: "test tool",
        about: "",
        home: "",
        license: "MIT",
        pin: "1.0",
        version: VersionFrom::Latest,
        source,
        checksum,
        bins: &[],
        hosts: &[],
        net_host: None,
        version_args: &[],
        note: "",
    }
}

#[test]
fn every_catalogue_entry_has_its_own_id() {
    let ids: BTreeSet<&str> = CATALOG.iter().map(|d| d.id).collect();
    assert_eq!(ids.len(), CATALOG.len());
    assert!(CATALOG.len() >= 20);
}

#[test]
fn a_tool_is_found_in_the_catalogue_by_its_id() {
    assert_eq!(def("kubectl").map(|d| d.license), Some("Apache-2.0"));
    assert!(def("no-such-tool").is_none());
}

#[test]
fn the_download_limits_are_900_mb_and_2_gb_except_for_ollama() {
    assert_eq!(MAX_DOWNLOAD, 900 << 20);
    assert_eq!(MAX_UNPACKED, 2 << 30);
    assert_eq!(tool("kubectl", Source::Setting("k"), None).limits(), (MAX_DOWNLOAD, MAX_UNPACKED));
    assert_eq!(tool("ollama", Source::Setting("k"), None).limits(), (3 << 30, 12 << 30));
}

#[test]
fn a_sha256_is_written_as_lower_case_hex() {
    assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    assert_eq!(sha256_hex(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
}

#[test]
fn a_tool_with_a_vendor_checksum_or_on_the_system_has_no_warning() {
    assert!(tool("x", Source::Pip("p"), Some(Checksum::Single("c"))).integrity_warning().is_none());
    assert!(tool("x", Source::System, None).integrity_warning().is_none());
}

#[test]
fn a_tool_without_a_vendor_checksum_says_why_it_cannot_be_proven() {
    let w = tool("x", Source::Pip("p"), None).integrity_warning().unwrap();
    assert!(w.starts_with("Warning: IYAKKI cannot prove this download is the vendor's file: PyPI lists a SHA-256"), "{w}");
    assert!(w.ends_with("Version 1.0 is pinned in this IYAKKI release and fetched over HTTPS only."), "{w}");
    let g = tool("gcloud", Source::Setting("k"), None).integrity_warning().unwrap();
    assert!(g.contains("Google publishes no checksum file for this download"));
    let other = tool("something", Source::Setting("k"), None).integrity_warning().unwrap();
    assert!(other.contains("the vendor publishes no checksum for this download"));
}

#[test]
fn a_npm_or_uv_tool_names_its_own_weak_point() {
    let npm = tool("x", Source::Npm("pkg"), None).integrity_warning().unwrap();
    assert!(npm.contains("npm checks the registry's integrity value"));
    let uv = tool("x", Source::Python("3.12"), None).integrity_warning().unwrap();
    assert!(uv.contains("uv checks each Python build against the SHA-256 table"));
}

#[test]
fn a_template_fills_the_version_and_the_processor_words_for_x86_64() {
    assert_eq!(template_for("https://x/{v}/{arch}.tar.gz", "v1.2.3", false, "x86_64").unwrap(), "https://x/v1.2.3/amd64.tar.gz");
    assert_eq!(template_for("{vn}-{arch2}-{arch3}", "v1.2.3", true, "aarch64").unwrap(), "1.2.3-aarch64-arm");
    assert_eq!(template_for("{v7}", "v1.2.3", false, "x86_64").unwrap(), "123");
    assert_eq!(template_for("{libc_triple}", "v1", true, "x86_64").unwrap(), "musl");
    assert_eq!(template_for("{libc_triple}", "v1", false, "x86_64").unwrap(), "gnu");
}

#[test]
fn a_node_template_picks_the_musl_mirror_and_the_arm_word_on_arm() {
    assert_eq!(template_for("{node_dist}/{node_libc}", "v20", true, "x86_64").unwrap(), "unofficial-builds.nodejs.org/download/release/-musl");
    assert_eq!(template_for("{node_dist}", "v20", false, "x86_64").unwrap(), "nodejs.org/dist");
    assert_eq!(template_for("{cplatform}", "v1", false, "aarch64").unwrap(), "linux-arm64");
    assert_eq!(template_for("{cplatform}", "v1", true, "aarch64").unwrap(), "linux-arm64-musl");
    assert_eq!(template_for("{arduino}", "1", false, "aarch64").unwrap(), "Linux_ARM64");
    assert_eq!(template_for("{arduino}", "1", false, "x86_64").unwrap(), "Linux_64bit");
}

#[test]
fn a_version_in_a_template_is_percent_encoded_where_it_needs_to_be() {
    assert_eq!(template_for("{ve}", "v1.2 beta", false, "x86_64").unwrap(), "v1.2%20beta");
    assert_eq!(template_for("{ve}", "a+b_c-d.e", false, "x86_64").unwrap(), "a%2Bb_c-d.e");
    assert_eq!(pct_encode_version("1.2-3_a"), "1.2-3_a");
}

#[test]
fn a_machine_other_than_x86_64_or_aarch64_is_refused_by_name() {
    assert_eq!(arch_of("x86_64"), Ok(("amd64", "x86_64", "x86_64")));
    assert_eq!(arch_of("aarch64"), Ok(("arm64", "aarch64", "arm")));
    assert_eq!(template_for("x", "v", false, "riscv64"), Err("these tools are not offered for this machine's processor (riscv64)".to_string()));
}

#[test]
fn a_download_must_be_https_and_on_one_of_the_tools_hosts() {
    let hosts = ["example.com"];
    assert_eq!(host_ok("https://cdn.example.com/x", &hosts), Ok(()));
    assert_eq!(host_ok("https://example.com:443/x", &hosts), Ok(()));
    assert_eq!(host_ok("https://EXAMPLE.com/x", &hosts), Ok(()), "the host is read in lower case");
    assert_eq!(host_ok("http://example.com/x", &hosts), Err("only https downloads are allowed (http://example.com/x)".to_string()));
    assert_eq!(host_ok("https://evil.com/x", &hosts), Err("the download tried to go to evil.com, which is not one of this tool's sources".to_string()));
    assert!(host_ok("https://notexample.com/x", &hosts).is_err(), "a name that only ends the same is another host");
}

#[test]
fn a_job_line_shows_the_percentage_and_megabytes_while_it_runs() {
    let j = Job { id: "ollama".into(), phase: "downloading".into(), done: 50 << 20, total: 100 << 20, finished: false, error: None, started: 0, updated: 0 };
    assert_eq!(j.describe(), "ollama: downloading (50%, 50 of 100 MB)");
}

#[test]
fn a_job_line_says_failed_installed_or_just_the_phase_when_it_has_no_size() {
    let failed = Job { id: "x".into(), phase: "p".into(), done: 0, total: 0, finished: false, error: Some("boom".into()), started: 0, updated: 0 };
    assert_eq!(failed.describe(), "x: failed: boom");
    let done = Job { finished: true, error: None, ..failed.clone() };
    assert_eq!(done.describe(), "x: installed");
    let sized = Job { error: None, done: 5 << 20, ..failed.clone() };
    assert_eq!(sized.describe(), "x: p (5 MB)");
    let bare = Job { error: None, done: 0, ..failed };
    assert_eq!(bare.describe(), "x: p");
}

#[test]
fn an_installed_tool_record_keeps_its_previous_version_and_reads_old_files() {
    let prev = Previous { version: "1.0".into(), dir: "pkgs/x/1.0".into(), reported: "x 1.0".into(), bins: vec!["x".into()], verified: true, at: 5 };
    let rec = Installed { id: "x".into(), version: "1.1".into(), reported: "x 1.1".into(), at: 9, bins: vec!["x".into()], verified: true, by: "pat".into(), dir: "pkgs/x/1.1".into(), previous: Some(prev.clone()) };
    let back: Installed = serde_json::from_str(&serde_json::to_string(&rec).unwrap()).unwrap();
    assert_eq!(back, rec);
    assert_eq!(back.previous, Some(prev));
    let old: Installed = serde_json::from_str(r#"{"id":"x","version":"1.0","at":1,"bins":[],"verified":false,"by":"pat"}"#).unwrap();
    assert_eq!((old.reported.as_str(), old.dir.as_str(), old.previous.is_none()), ("", "", true));
}

#[test]
fn a_system_status_round_trips_through_json() {
    let s = SystemStatus { found: true, label: "OpenSSH 9.6p1".into(), path: "/usr/bin/ssh".into(), commands: vec!["ssh".into()], how_to: "apt install openssh-client".into() };
    let back: SystemStatus = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
    assert_eq!(back, s);
}

// ---- KI-25000: a job that makes no progress is shown as stopped, with the elapsed time ----

fn run_job(phase: &str, started: u64, updated: u64) -> Job {
    Job { id: "github-copilot".into(), phase: phase.into(), done: 0, total: 0, finished: false, error: None, started, updated }
}

#[test]
fn a_running_job_with_no_progress_for_two_minutes_while_downloading_is_stalled() {
    assert!(!run_job("downloading", 1000, 1100).stalled(1100 + 119));
    assert!(run_job("downloading", 1000, 1100).stalled(1100 + 121));
    assert!(run_job("starting", 1000, 1000).stalled(1000 + 200), "the first steps stall by the same rule");
}

#[test]
fn a_long_quiet_step_of_the_installer_is_given_the_longer_limit() {
    let j = run_job("installing @github/copilot with npm (a minute or two)", 1000, 1000);
    assert!(!j.stalled(1000 + 600), "npm may be quiet for ten minutes");
    assert!(j.stalled(1000 + 1100));
}

#[test]
fn a_finished_failed_or_unstamped_job_is_never_stalled_and_the_elapsed_time_counts_from_the_start() {
    assert!(!Job { finished: true, ..run_job("installed", 1, 1) }.stalled(1_000_000));
    assert!(!Job { error: Some("x".into()), ..run_job("p", 1, 1) }.stalled(1_000_000));
    assert!(!run_job("downloading", 0, 0).stalled(1_000_000), "a job without a stamp (an older core) is not judged");
    assert_eq!(run_job("downloading", 1000, 1050).elapsed(1075), 75);
    assert_eq!(run_job("downloading", 0, 0).elapsed(1075), 0);
}
