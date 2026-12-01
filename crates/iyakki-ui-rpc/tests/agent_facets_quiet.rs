//! The golden of the agent facade of the UI program (F-SDK-6700, KI-1096, KI-1097): `RemoteAgentApi` answers the QUIET default of every `AgentFacets*`
//! accessor it does not override, and a page that uses such an accessor is silently dead (the Settings > Agents Login button started nothing for a day
//! because `ext_login()` was one of them). The golden test of the `Core` trait did not see it: this is the AGENT facade, not the `Core` trait.
//!
//! This test reads the sources: every accessor of every `AgentFacets*` trait of `iyakki-agent-api`, every accessor `RemoteAgentApi` overrides, and the
//! places the pages (the apps, the shell, the SDK, the program) call it. It FAILS when
//! * an accessor is neither overridden (served) nor in the table below with its reason: a new facet cannot fall back to the quiet default unseen;
//! * an accessor in the table has been served since (the entry must go: the list only shrinks);
//! * an entry says "no page uses it" and a page now does, or says "dead" and no page uses it any more (the claim is checked, not believed);
//! * a "dead" entry does not cite an open known issue that exists in `KNOWN-ISSUES.md`.
//!
//! The ratchet: the table of DEAD entries (`KI-1097`) may only shrink; serving one is one object over the socket (see `served_extlogin.rs` for the
//! pattern) and a deleted line here.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Quiet {
    /// No page, shell or program calls the accessor: the default cannot hurt anybody (checked below by reading the sources).
    NoPageUses,
    /// A page calls it and the program's answer is the quiet default: dead in the program until served (a known issue).
    Dead,
}

use Quiet::{Dead, NoPageUses};

/// Every `AgentFacets*` accessor `RemoteAgentApi` leaves at the quiet default: (accessor, kind, reason, known issue).
const LEFT_QUIET: &[(&str, Quiet, &str, &str)] = &[
    ("browser_headers", Dead, "the Browser's per-site headers page (open, active_here, provider) (PARKED 2026-11-30: the header values come from the vault and the per-request header provider must run inside the core's own fetch for the connection's account; serving only the rules page would let people save secret headers that never apply)", "KI-1097"),
    ("kube_feed", Dead, "the IDE's Kubernetes feed (start returns a live object) (PARKED 2026-11-30: the screen passes its own kubectl client; the core needs its own client and a rule for which namespaces each person may read before a live polling object can be served)", "KI-1097"),
    ("story", Dead, "the story reader (new_reader returns a live object) (PARKED 2026-11-30: the reader takes a speech engine and an audio sink from the screen, which cannot cross the socket; the core must own speech and playback for the connection first)", "KI-1097"),
    ("startup_disk", NoPageUses, "no page calls this facade accessor (read 2026-11-30): the Settings page, This computer, Startup disk, goes through the Core API handle `Os::startup_disk()`, which the core serves behind the administrator gate (`ui_os`, `GuardedStartupDisk`); seen on the Mac mini 2018 on 2026-11-30: the status line and the four buttons are there. This accessor takes a backup folder from the caller and has no page", "KI-1097"),
    ("tool_wraps", Dead, "the shell's Linux app-image tool wrapping (PARKED 2026-11-30: it wraps the screen's own Tools object with the services handle; the tool list must be served first)", "KI-1097"),
    ("tool_wraps_b3", NoPageUses, "no page, shell, SDK or program file calls it (read 2026-11-29): the wrappers of the device, restart and wizard tools belong to the core's own tool chain", "KI-1097"),
    ("computer_hooks", NoPageUses, "no page, shell, SDK or program file calls it (read 2026-11-29): the display size hooks belong to the core's own computer-use tool", "KI-1097"),
    ("helpers_b4", Dead, "32 helpers of the camera, radio, touch, voice, vault and tile pages (touch probe and reset, vault pending list, preflight, camera stop-all and others) (PARKED 2026-11-30: about 50 helpers of ten pages (tool wrappers, ssh tunnels, casting, chat runs, camera, touch, voice): to be split into one row per page and served page by page)", "KI-1097"),
    ("helpers_b7", Dead, "6 helpers of the voice, story and learning pages (recorders, players, tts status, quick engines) (PARKED 2026-11-30: command_sink(play_cmd) lets the screen name a program to run, and the recorders and players are live audio devices; the core must own audio first)", "KI-1097"),
    ("direct_link_b8", Dead, "the Developer page's direct link environment (PARKED 2026-11-30: real_env(data, home) has the screen name a path and returns a hardware object (sysfs, a raw ARP socket); the core must build it from its own folders)", "KI-1097"),
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn read(p: &Path) -> String {
    std::fs::read_to_string(p).unwrap_or_else(|e| panic!("cannot read {}: {e}", p.display()))
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if p.is_dir() {
            if name != "tests" && name != "target" {
                rust_files(&p, out);
            }
        } else if name.ends_with(".rs") && !name.contains("tests") && !name.contains("fakes") {
            out.push(p);
        }
    }
}

/// Every accessor of every `AgentFacets*` trait of the trait crate: `fn name(&self) -> &dyn Type`.
fn accessors() -> BTreeMap<String, String> {
    let mut files = Vec::new();
    rust_files(&root().join("iyakki-agent-api/src"), &mut files);
    let mut found = BTreeMap::new();
    for f in files {
        let text = read(&f);
        let mut in_trait: Option<String> = None;
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("pub trait AgentFacets") {
                let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
                in_trait = Some(format!("AgentFacets{name}"));
            } else if line == "}" {
                in_trait = None;
            } else if let (Some(t), Some(rest)) = (&in_trait, line.strip_prefix("    fn ")) {
                if let Some((name, tail)) = rest.split_once("(&self) -> &dyn ") {
                    if name.chars().all(|c| c.is_alphanumeric() || c == '_') && tail.contains('{') {
                        found.insert(name.to_string(), t.clone());
                    }
                }
            }
        }
    }
    found
}

/// The accessors `RemoteAgentApi` overrides (an `fn name(&self) -> &dyn` in its own source).
fn overridden() -> BTreeSet<String> {
    let text = read(&root().join("iyakki-ui-rpc/src/agent_api.rs"));
    let mut out = BTreeSet::new();
    for line in text.lines() {
        if let Some(rest) = line.trim_start().strip_prefix("fn ") {
            if let Some((name, tail)) = rest.split_once("(&self) -> &dyn ") {
                let _ = tail;
                out.insert(name.to_string());
            }
        }
    }
    out
}

/// The files of the pages, the shell, the SDK and the program that call `.name()`.
fn callers(name: &str) -> Vec<String> {
    let call = format!(".{name}()");
    let mut files = Vec::new();
    for dir in ["iyakki-apps/src", "iyakki-shell/src", "iyakki-ui-sdk/src", "iyakki-ui-bin/src"] {
        rust_files(&root().join(dir), &mut files);
    }
    // a call through `os.` is the Core API's own handle of that name (`Os::startup_disk()`), not this facade's accessor
    let through_os = format!(".os{call}");
    files.into_iter().filter(|f| { let t = read(f); t.matches(&call).count() > t.matches(&through_os).count() }).map(|f| f.strip_prefix(root()).unwrap_or(&f).display().to_string()).collect()
}

#[test]
fn every_accessor_of_the_agent_facade_is_served_or_named_quiet_with_its_reason() {
    let all = accessors();
    assert!(all.len() >= 30, "the parser found only {} accessors: {all:?}", all.len());
    let served = overridden();
    let table: BTreeMap<&str, (Quiet, &str, &str)> = LEFT_QUIET.iter().map(|(n, k, r, ki)| (*n, (*k, *r, *ki))).collect();
    assert_eq!(table.len(), LEFT_QUIET.len(), "an accessor is listed twice");
    let mut problems = Vec::new();
    for (name, tr) in &all {
        match (served.contains(name), table.get(name.as_str())) {
            (true, None) => {}
            (true, Some(_)) => problems.push(format!("{tr}::{name} is served now: delete its line from LEFT_QUIET")),
            (false, None) => problems.push(format!("{tr}::{name} answers the quiet default in the UI program and is not named: serve it (see served_extlogin.rs) or add it to LEFT_QUIET with the reason")),
            (false, Some(_)) => {}
        }
    }
    for (name, (_, reason, _)) in &table {
        if !all.contains_key(*name) {
            problems.push(format!("LEFT_QUIET names {name}, which is no accessor of an AgentFacets trait (renamed or removed)"));
        }
        if reason.len() < 30 {
            problems.push(format!("{name}: a reason is a sentence"));
        }
    }
    assert!(problems.is_empty(), "the agent facade of the UI program:\n{}", problems.join("\n"));
}

#[test]
fn a_quiet_entry_is_checked_against_the_pages_not_believed() {
    let mut problems = Vec::new();
    for (name, kind, _, _) in LEFT_QUIET {
        let used = callers(name);
        match kind {
            NoPageUses if !used.is_empty() => problems.push(format!("{name}: said to be used by no page, but it is called in {used:?}: make it Dead (and serve it) or serve it now")),
            Dead if used.is_empty() => problems.push(format!("{name}: said to be dead for a page, but no page, shell, SDK or program file calls it: make it NoPageUses")),
            _ => {}
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn every_dead_entry_cites_an_open_known_issue_that_exists() {
    let issues = read(&root().join("../KNOWN-ISSUES.md"));
    let mut cited = BTreeSet::new();
    for (name, _, _, ki) in LEFT_QUIET {
        assert!(ki.starts_with("KI-"), "{name}: no known issue");
        cited.insert(*ki);
    }
    for ki in cited {
        assert!(issues.lines().any(|l| l.starts_with(&format!("* {ki} [BUG]"))), "{ki} is not an open BUG entry of KNOWN-ISSUES.md");
    }
}

#[test]
fn the_sign_in_of_the_external_agents_is_served_and_not_in_the_quiet_list() {
    assert!(overridden().contains("ext_login"), "RemoteAgentApi must override ext_login (KI-1096)");
    assert!(!LEFT_QUIET.iter().any(|e| e.0 == "ext_login"));
    // and what the page calls is the call that carries only the agent and the method
    let page = read(&root().join("iyakki-apps/src/agent_login.rs"));
    assert!(page.contains("ext_login().start_named("), "the page must start the sign-in with start_named");
}

#[test]
fn the_traits_of_the_facade_left_empty_are_the_known_ones() {
    // `impl Trait for RemoteAgentApi {}` leaves every METHOD of the trait at its quiet default. The list may shrink; a new empty impl must be added here
    // on purpose, with the same reading as above (the methods are not accessors, so they are listed by trait).
    let text = read(&root().join("iyakki-ui-rpc/src/agent_api.rs"));
    let empty: BTreeSet<String> = text.lines().filter_map(|l| l.strip_prefix("impl ")?.strip_suffix(" for RemoteAgentApi {}")).map(str::to_string).collect();
    let known: BTreeSet<String> = ["AgentChat", "AgentSettings", "AgentSound", "AgentVault", "AgentFacetsB4", "AgentFacetsB7", "AgentFacetsB8"].iter().map(|s| s.to_string()).collect();
    assert_eq!(empty, known, "the empty impls of RemoteAgentApi changed: say why in KI-1097 and here");
}

/// KI-1097, the sound probe: the methods of `SoundProbeFacet` that the UI program still answers with the trait's default (each with its reason).
/// The four that the pages use and that cross as plain data are served (`served_soundprobe.rs`). The list may only shrink: serving one is a line deleted here.
const SOUND_PROBE_QUIET: &[(&str, &str)] = &[
    ("voice_peak", "no page calls it through sound_probe() (grep 2026-11-29): a pure peak of samples, nothing a screen needs served yet"),
    ("t2_mic", "no page calls it through sound_probe() (grep 2026-11-29): the Devices page reads the T2 microphone another way"),
    ("audio_outputs_at", "no page calls it through sound_probe() (grep 2026-11-29): it takes a folder path, which the screen may not name"),
    ("audio_card_starting", "no page calls it through sound_probe() (grep 2026-11-29): it takes a folder path, which the screen may not name"),
    ("sounddoctor_scan_via", "the Sound doctor takes the program's own audio route object, which cannot cross the socket (browser_sound.rs)"),
    ("sounddoctor_is_engine_via", "the Sound doctor takes the program's own audio route object, which cannot cross the socket (browser_sound.rs)"),
    ("system_audio_route", "the browser's audio route is a live object of the core, not a value: the browser's sound stays on the program's default route (browser_full.rs)"),
    ("web_mix_status_text", "the Browser sound status line takes the tap state the program reads from its own agent, a call not served yet (settings_adapters/devices.rs)"),
    ("player_system_config", "the in-house player's decoder config is read on the core; the program's MEDIA tile uses the core's CorePlayer instead (mediaplay.rs)"),
    ("player_start", "a live player object: the MEDIA tile uses the core's CorePlayer (served_player.rs), this direct start is not served"),
    ("system_players", "a live object of the core's players, handed to the core's own shell wiring; the program holds none (shell wiring.rs)"),
    ("system_recorders", "a live object of the core's recorders, handed to the core's own shell wiring; the program holds none (shell wiring.rs)"),
    ("bluetooth_audio_install", "teaches the Bluetooth speaker output which command plays sound, through a closure that cannot cross the socket (devices.rs)"),
];

/// The sound probe methods the socket serves (`served_soundprobe.rs`).
const SOUND_PROBE_SERVED: &[&str] = &["audio_mixing", "bluetooth_sound_view", "bluetooth_sound_start", "bluetooth_sound_stop"];

/// KI-1097: every method of `SoundProbeFacet` is served (listed in `SOUND_PROBE_SERVED`, and the core's dispatcher has it) or named quiet with its reason.
#[test]
fn every_sound_probe_method_is_served_or_named_quiet_with_its_reason() {
    let text = read(&root().join("iyakki-agent-api/src/facets_s6b.rs"));
    let mut in_trait = false;
    let mut methods = BTreeSet::new();
    for line in text.lines() {
        if line.starts_with("pub trait SoundProbeFacet") {
            in_trait = true;
        } else if in_trait && line == "}" {
            in_trait = false;
        } else if in_trait {
            if let Some(rest) = line.strip_prefix("    fn ") {
                methods.insert(rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect::<String>());
            }
        }
    }
    assert!(methods.len() >= 17, "the parser found only {} methods", methods.len());
    let served_src = read(&root().join("iyakki-ui-rpc/src/served_soundprobe.rs"));
    let quiet: BTreeSet<&str> = SOUND_PROBE_QUIET.iter().map(|(n, _)| *n).collect();
    let mut problems = Vec::new();
    for m in &methods {
        let served = SOUND_PROBE_SERVED.contains(&m.as_str());
        match (served, quiet.contains(m.as_str())) {
            (true, false) => {
                if !served_src.contains(&format!("\"{m}\" =>")) {
                    problems.push(format!("SoundProbeFacet::{m} is listed as served but served_soundprobe.rs has no call for it"));
                }
            }
            (false, true) => {}
            (true, true) => problems.push(format!("SoundProbeFacet::{m} is served now: delete its line from SOUND_PROBE_QUIET")),
            (false, false) => problems.push(format!("SoundProbeFacet::{m} answers the trait default in the UI program and is not served or named quiet")),
        }
    }
    for (name, reason) in SOUND_PROBE_QUIET {
        if !methods.contains(*name) {
            problems.push(format!("SOUND_PROBE_QUIET names {name}, which is no method of SoundProbeFacet"));
        }
        if reason.len() < 30 {
            problems.push(format!("{name}: a reason is a sentence"));
        }
    }
    assert!(problems.is_empty(), "the sound probe of the UI program:\n{}", problems.join("\n"));
}

/// The `qi_*` methods of `B0Services` that the core does NOT serve (each with its reason). Empty: every install call is served (KI-1098,
/// `served_quickinstall.rs`). A new entry needs a reason; a served one must leave this list.
const QUIET_QI: &[(&str, &str)] = &[];

/// The `qi_*` methods of the `B0Services` trait (`iyakki-agent-api/src/facets_b0.rs`): the names only.
fn b0_qi_methods() -> BTreeSet<String> {
    let text = read(&root().join("iyakki-agent-api/src/facets_b0.rs"));
    let mut in_trait = false;
    let mut out = BTreeSet::new();
    for line in text.lines() {
        if line.starts_with("pub trait B0Services") {
            in_trait = true;
        } else if in_trait && line == "}" {
            in_trait = false;
        } else if in_trait {
            if let Some(rest) = line.strip_prefix("    fn qi_") {
                let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
                out.insert(format!("qi_{name}"));
            }
        }
    }
    out
}

/// KI-1098: every `qi_*` method of `B0Services` is either SERVED (the core's dispatcher `gen_serve.rs` sends it to a hand-written function of
/// `served_quickinstall.rs`, and the program's proxy calls the matching client function) or listed in `QUIET_QI` with its reason. The old golden counted
/// `b0` as served as a whole; this checks the methods one by one.
#[test]
fn every_qi_method_of_b0_services_is_served_or_named_quiet_with_its_reason() {
    let methods = b0_qi_methods();
    assert!(methods.len() >= 13, "the parser found only {} qi methods: {methods:?}", methods.len());
    let dispatch = read(&root().join("iyakki-ui-rpc/src/gen_serve.rs"));
    let proxy = read(&root().join("iyakki-ui-rpc/src/gen_remote.rs"));
    let served_src = read(&root().join("iyakki-ui-rpc/src/served_quickinstall.rs"));
    let quiet: BTreeSet<&str> = QUIET_QI.iter().map(|(n, _)| *n).collect();
    let mut problems = Vec::new();
    for m in &methods {
        let served = dispatch.contains(&format!("\"{m}\" => crate::served_apps::s_B0Services_{m}(")) && served_src.contains(&format!("pub(crate) fn s_B0Services_{m}(")) && served_src.contains(&format!("pub(crate) fn c_B0Services_{m}(")) && proxy.contains(&format!("crate::served_apps::c_B0Services_{m}(self"));
        match (served, quiet.contains(m.as_str())) {
            (true, false) => {}
            (true, true) => problems.push(format!("B0Services::{m} is served now: delete its line from QUIET_QI")),
            (false, true) => {}
            (false, false) => problems.push(format!("B0Services::{m} answers the trait default in the UI program and is not served or named quiet: serve it (rpc-manual.txt, served_quickinstall.rs) or add it to QUIET_QI with the reason")),
        }
    }
    for (name, reason) in QUIET_QI {
        if !methods.contains(*name) {
            problems.push(format!("QUIET_QI names {name}, which is no qi method of B0Services"));
        }
        if reason.len() < 30 {
            problems.push(format!("{name}: a reason is a sentence"));
        }
    }
    assert!(problems.is_empty(), "the install calls of the UI program:\n{}", problems.join("\n"));
}

/// The install calls that take a folder, an image or a cable never take a path from the screen: the server refuses the choice in words.
#[test]
fn the_install_calls_take_no_path_from_the_screen() {
    let src = read(&root().join("iyakki-ui-rpc/src/served_quickinstall.rs"));
    // the client functions send item words, counts and yes/no choices only; no `json!` names a path, a launch or an owner
    for line in src.lines().filter(|l| l.contains("s.rpc.call") || l.contains("rpc.call")) {
        for bad in ["launch", "exe", "data", "owner", "user", "path", "present"] {
            assert!(!line.contains(&format!("json!([{bad}")) && !line.contains(&format!(", {bad}])")), "a client call sends {bad}: {line}");
        }
    }
    assert!(src.contains("NO_PATH.into()"), "the path refusal is missing");
}

/// The methods of `HelpersB6` the socket serves (`served_helpers_b6.rs`).
const HELPERS_B6_SERVED: &[&str] = &["router_zone", "access_revoke", "access_limit", "dl_fetch_start", "dl_fetch_take_audit", "dl_fetch_status", "avaddon_plan"];

/// KI-1097: the methods of `HelpersB6` that the UI program still answers with the trait's default (each with its reason). The list may only shrink.
const HELPERS_B6_QUIET: &[(&str, &str)] = &[
    ("git_http", "a live HTTP client of the Git connections (certificate pin, token in memory): it cannot cross the socket; the Git jobs use the core's CoreGit instead (git_port.rs, git_wizard.rs, git_sdk.rs)"),
    ("camera_feed", "takes the camera hub and a closure of the core, neither of which can cross the socket; the client-media feed stays on the core (cameras.rs)"),
    ("deploy_kit", "a live object with many calls (deploy, registry, cluster steps), not a value: it needs its own served object and is not part of the plain calls (K8S panel, Dev cluster page)"),
];

/// KI-1097: every method of `HelpersB6` is served (listed in `HELPERS_B6_SERVED`, and the core's served file has its call) or named quiet with its reason.
#[test]
fn every_helpers_b6_method_is_served_or_named_quiet_with_its_reason() {
    let text = read(&root().join("iyakki-agent-api/src/facets_b6.rs"));
    let mut in_trait = false;
    let mut methods = BTreeSet::new();
    for line in text.lines() {
        if line.starts_with("pub trait HelpersB6") {
            in_trait = true;
        } else if in_trait && line == "}" {
            in_trait = false;
        } else if in_trait {
            if let Some(rest) = line.strip_prefix("    fn ") {
                methods.insert(rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect::<String>());
            }
        }
    }
    assert_eq!(methods.len(), 10, "the parser found {methods:?}");
    let served_src = read(&root().join("iyakki-ui-rpc/src/served_helpers_b6.rs"));
    let quiet: BTreeSet<&str> = HELPERS_B6_QUIET.iter().map(|(n, _)| *n).collect();
    let mut problems = Vec::new();
    for m in &methods {
        match (HELPERS_B6_SERVED.contains(&m.as_str()), quiet.contains(m.as_str())) {
            (true, false) => {
                if !served_src.contains(&format!("\"{m}\" =>")) {
                    problems.push(format!("HelpersB6::{m} is listed as served but served_helpers_b6.rs has no call for it"));
                }
            }
            (false, true) => {}
            (true, true) => problems.push(format!("HelpersB6::{m} is served now: delete its line from HELPERS_B6_QUIET")),
            (false, false) => problems.push(format!("HelpersB6::{m} answers the trait default in the UI program and is not served or named quiet")),
        }
    }
    for (name, reason) in HELPERS_B6_QUIET {
        if !methods.contains(*name) {
            problems.push(format!("HELPERS_B6_QUIET names {name}, which is no method of HelpersB6"));
        }
        if reason.len() < 30 {
            problems.push(format!("{name}: a reason is a sentence"));
        }
    }
    assert!(problems.is_empty(), "the helpers of the UI program:\n{}", problems.join("\n"));
}
