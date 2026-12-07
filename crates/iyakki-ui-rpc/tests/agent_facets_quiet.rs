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
    ("startup_disk", NoPageUses, "no page calls this facade accessor (read 2026-11-30): the Settings page, This computer, Startup disk, goes through the Core API handle `Os::startup_disk()`, which the core serves behind the administrator gate (`ui_os`, `GuardedStartupDisk`); seen on the Mac mini 2018 on 2026-11-30: the status line and the four buttons are there. This accessor takes a backup folder from the caller and has no page", "KI-1097"),
    ("tool_wraps_b3", NoPageUses, "no page, shell, SDK or program file calls it (read 2026-11-29): the wrappers of the device, restart and wizard tools belong to the core's own tool chain", "KI-1097"),
    ("computer_hooks", NoPageUses, "no page, shell, SDK or program file calls it (read 2026-11-29): the display size hooks belong to the core's own computer-use tool", "KI-1097"),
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
    // Read 2026-12-01 (KI-1097): none of the five is dead code. AgentFacetsB8 held `direct_link_b8`, now served (no empty impl left). AgentChat, AgentSound and
    // AgentVault are the generated traits of `generated.rs` (35 plain methods: 17, 12 and 6; AgentSettings, 11 methods, is served in part since 2026-12-01: see `every_agent_settings_method_is_served_or_named_quiet_with_its_reason`) and most are called by pages (see the next test); they stay at
    // their defaults because nothing serves them YET, not because nothing needs them. AgentFacetsB4, B6 and B7 are NOT empty impls: each is overridden.
    let known: BTreeSet<String> = ["AgentChat", "AgentSound", "AgentVault"].iter().map(|s| s.to_string()).collect();
    assert_eq!(empty, known, "the empty impls of RemoteAgentApi changed: say why in KI-1097 and here");
}

/// KI-1097: the four generated traits left at their defaults are not empty: their methods are counted here, and the ones a page, shell, SDK or program file
/// calls are counted too, so the claim in the test above is checked. Both numbers may only shrink (a served method leaves the trait's default).
#[test]
fn the_generated_traits_left_at_their_defaults_are_counted_and_most_are_used() {
    let g = read(&root().join("iyakki-agent-api/src/generated.rs"));
    // (trait, methods, methods a page calls) read 2026-12-01
    let want: [(&str, usize, usize); 3] = [("AgentChat", 17, 14), ("AgentSound", 12, 9), ("AgentVault", 6, 6)];
    for (name, methods, used) in want {
        let head = format!("pub trait {name}: Send + Sync {{");
        let start = g.find(&head).unwrap_or_else(|| panic!("{name} is gone from generated.rs: delete its empty impl in agent_api.rs and this row"));
        let body = &g[start..];
        let body = &body[..body.find("\n}\n").unwrap()];
        let names: Vec<String> = body.lines().filter_map(|l| l.strip_prefix("    fn ")).map(|r| r.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect()).collect();
        assert!(names.len() <= methods, "{name} has {} methods now, the record says {methods}: record the new number", names.len());
        let called = names.iter().filter(|n| !callers(n).is_empty()).count();
        assert!(called <= used, "{name}: {called} methods are called by pages, the record says {used}: serve the new one or record it");
    }
}

/// KI-1097, the sound probe: the methods of `SoundProbeFacet` that the UI program still answers with the trait's default (each with its reason).
/// The five that the pages use and that cross as plain data are served (`served_soundprobe.rs`). The list may only shrink: serving one is a line deleted here.
const SOUND_PROBE_QUIET: &[(&str, &str)] = &[
    ("system_audio_route", "a live object of the core (the route over the kernel's sound facts), not a value: the one reason it cannot cross; its two users, the sound doctor's scan and engine check, are served as named calls that look through the core's own route (sounddoctor_scan_via, sounddoctor_is_engine_via), so the program needs no route of its own"),
    ("player_system_config", "a decoder config object of the core (a downcast handle, no wire form); the MEDIA tile plays through the core's CorePlayer (served_player.rs); the only page caller left (grep 2026-12-01) is the app's own native view, mediaplay.rs, started by media.rs start_native"),
    ("player_start", "a live player object (frames and sound handles): the MEDIA tile uses the core's CorePlayer (served_player.rs); the only page caller left (grep 2026-12-01) is the app's own native view, mediaplay.rs, started by media.rs start_native"),
    ("system_players", "a live object of the core's players (the one reason it cannot cross, and raw sound never crosses the socket); the replacement is BUILT (lane K4, 2026-12-02, served_audio.rs): the object CorePlayback (words in, sound out on the core's speaker, one speaker machine-wide, audited by names) and CoreStoryReader; the program holds none and asks the core for words"),
    ("system_recorders", "a live object of the core's recorders (the one reason it cannot cross, and a recording never crosses the socket); the replacement is BUILT (lane K4, 2026-12-02, served_audio.rs): the object CoreRecording (the person's card first, the core's own microphone and mute, a transcript back as words, one microphone machine-wide, audited by names); the program holds none"),
];

/// The sound probe methods the socket serves (`served_soundprobe.rs`).
const SOUND_PROBE_SERVED: &[&str] = &["audio_mixing", "bluetooth_sound_view", "bluetooth_sound_start", "bluetooth_sound_stop", "web_mix_status_text",
    // lane CA2 (2026-12-02, D-1202-9, F-SDK-6731)
    "voice_peak", "t2_mic", "audio_outputs_at", "audio_card_starting", "sounddoctor_scan_via", "sounddoctor_is_engine_via", "bluetooth_audio_install", "bluetooth_audio_route"];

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
    ("git_http", "a live HTTP client of the Git connections (certificate pin, token in memory): it cannot cross the socket; the Git jobs use the core's CoreGit instead; pages that still call it (grep 2026-12-01): git_port.rs, git_wizard.rs, git_sdk.rs build the Git rig from it, so serving it means moving those three rigs onto CoreGit first"),
    ("camera_feed", "takes the camera hub and a closure of the core, neither of which can cross the socket; the client-media feed stays on the core (one page caller, cameras.rs line 26, grep 2026-12-01); EXPERIMENTAL (the client family); design from the AI IDE: a core-side CameraFeed object (list, label, state, jpeg) with the core building the hub and the rights from the acting account, parked 2026-11-30"),
    ("deploy_kit", "a live object with many calls (deploy, registry, cluster steps), not a value: it needs its own served object and is not part of the plain calls (K8S panel, Dev cluster page); design from the AI IDE: one served object per feature (registry, cloud launch), the pages that call it (grep 2026-12-01: ide.rs, settings_devcluster.rs, settings_adapters/cluster.rs, k8s_port.rs, platform_services.rs) take it as a trait object and hand it a Runner and closures, so they need rework, parked 2026-11-30"),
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

/// The methods of `HelpersB4` the socket serves (`served_helpers_b4.rs`).
const HELPERS_B4_SERVED: &[&str] = &[
    "provider_plain_error", "locality_label", "speech_server_of", "data_tab_context", "camera_sign_names",
    "touch_panel_names", "touch_probe", "touch_reset_now", "vault_pending_list", "voicepack_delete_local_model", "camera_stop_all_signs", "uptime_secs", "upnp_start_for", "cast_find", "cast_items",
    "cast_play", "cast_stop", "cast_move", "cast_progress", "datasci_state", "datasci_verify", "upnp_subscribers",
    "autopilot_saved", "pf_preflight", "pf_header_hint", "tile_run_tests", "workspace_prompt", "project_pinned_skills",
    // lane CA2 (2026-12-02, D-1202-9): the last four, each as a named call of the core (no closure, no live object, no program name from the screen)
    "calendar_ring", "sound_outputs", "doctor_slow_probe", "radio_languages",
];

/// KI-1097: the methods of `HelpersB4` that the UI program still answers with the trait's default (each with its reason). The list may only shrink.
/// Empty since lane CA2 (2026-12-02): every method of `HelpersB4` is served.
const HELPERS_B4_QUIET: &[(&str, &str)] = &[];

/// KI-1097: every method of `HelpersB4` is served (listed in `HELPERS_B4_SERVED`, and the core's served file has its call) or named quiet with its reason.
#[test]
fn every_helpers_b4_method_is_served_or_named_quiet_with_its_reason() {
    let text = read(&root().join("iyakki-agent-api/src/facets_b4.rs"));
    let mut in_trait = false;
    let mut methods = BTreeSet::new();
    for line in text.lines() {
        if line.starts_with("pub trait HelpersB4") {
            in_trait = true;
        } else if in_trait && line == "}" {
            in_trait = false;
        } else if in_trait {
            if let Some(rest) = line.strip_prefix("    fn ") {
                methods.insert(rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect::<String>());
            }
        }
    }
    assert_eq!(methods.len(), HELPERS_B4_SERVED.len() + HELPERS_B4_QUIET.len(), "the parser found {methods:?}");
    let served_src = read(&root().join("iyakki-ui-rpc/src/served_helpers_b4.rs"));
    let quiet: BTreeSet<&str> = HELPERS_B4_QUIET.iter().map(|(n, _)| *n).collect();
    let mut problems = Vec::new();
    for m in &methods {
        match (HELPERS_B4_SERVED.contains(&m.as_str()), quiet.contains(m.as_str())) {
            (true, false) => {
                if !served_src.contains(&format!("\"{m}\" =>")) {
                    problems.push(format!("HelpersB4::{m} is listed as served but served_helpers_b4.rs has no call for it"));
                }
            }
            (false, true) => {}
            (true, true) => problems.push(format!("HelpersB4::{m} is served now: delete its line from HELPERS_B4_QUIET")),
            (false, false) => problems.push(format!("HelpersB4::{m} answers the trait default in the UI program and is not served or named quiet")),
        }
    }
    for (name, reason) in HELPERS_B4_QUIET {
        if !methods.contains(*name) {
            problems.push(format!("HELPERS_B4_QUIET names {name}, which is no method of HelpersB4"));
        }
        if reason.len() < 30 {
            problems.push(format!("{name}: a reason is a sentence"));
        }
    }
    assert!(problems.is_empty(), "the helpers of the UI program:\n{}", problems.join("\n"));
}

/// The methods of `HelpersB7` the socket serves (`served_helpers_b7.rs`).
const HELPERS_B7_SERVED: &[&str] = &["tts_status", "tts_status_text", "quick_engines"];

/// KI-1097: the methods of `HelpersB7` that the UI program still answers with the trait's default (each with its reason). The list may only shrink.
/// The three are quiet until the core owns audio for a connection (docs/development/CORE-OWNED-AUDIO.md).
const HELPERS_B7_QUIET: &[(&str, &str)] = &[
    ("system_recorders", "a live microphone: the screen never gets a Recorders object and a recording never crosses the socket; the replacement is BUILT (lane K4, 2026-12-02): CoreRecording in served_audio.rs, root call core_recording, with the person's card, the mute, one microphone machine-wide and a transcript back as words"),
    ("system_players", "a live speaker: the screen never gets a Players object and raw sound never crosses the socket; the replacement is BUILT (lane K4, 2026-12-02): CorePlayback in served_audio.rs, root call core_playback, words in and sound out on the core's speaker"),
    ("command_sink", "takes a program (the play command) from the screen and runs it on the audio device: the screen must not name a program; the replacement is BUILT (lane K4, 2026-12-02): the reader of the page is CoreStoryReader (served_audio.rs, root call core_story_reader), which builds its own sink from the core's saved play command, so the sink the page makes is dropped; the page callers story_port.rs, learn_port.rs and chat.rs keep calling it and get a sink that plays nothing"),
];

/// KI-1097: every method of `HelpersB7` is served (listed in `HELPERS_B7_SERVED`, and the core's served file has its call) or named quiet with its reason.
#[test]
fn every_helpers_b7_method_is_served_or_named_quiet_with_its_reason() {
    let text = read(&root().join("iyakki-agent-api/src/facets_b7.rs"));
    let mut in_trait = false;
    let mut methods = BTreeSet::new();
    for line in text.lines() {
        if line.starts_with("pub trait HelpersB7") {
            in_trait = true;
        } else if in_trait && line == "}" {
            in_trait = false;
        } else if in_trait {
            if let Some(rest) = line.strip_prefix("    fn ") {
                methods.insert(rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect::<String>());
            }
        }
    }
    assert_eq!(methods.len(), HELPERS_B7_SERVED.len() + HELPERS_B7_QUIET.len(), "the parser found {methods:?}");
    let served_src = read(&root().join("iyakki-ui-rpc/src/served_helpers_b7.rs"));
    let quiet: BTreeSet<&str> = HELPERS_B7_QUIET.iter().map(|(n, _)| *n).collect();
    let mut problems = Vec::new();
    for m in &methods {
        match (HELPERS_B7_SERVED.contains(&m.as_str()), quiet.contains(m.as_str())) {
            (true, false) => {
                if !served_src.contains(&format!("\"{m}\" =>")) {
                    problems.push(format!("HelpersB7::{m} is listed as served but served_helpers_b7.rs has no call for it"));
                }
            }
            (false, true) => {}
            (true, true) => problems.push(format!("HelpersB7::{m} is served now: delete its line from HELPERS_B7_QUIET")),
            (false, false) => problems.push(format!("HelpersB7::{m} answers the trait default in the UI program and is not served or named quiet")),
        }
    }
    for (name, reason) in HELPERS_B7_QUIET {
        if !methods.contains(*name) {
            problems.push(format!("HELPERS_B7_QUIET names {name}, which is no method of HelpersB7"));
        }
        if reason.len() < 30 {
            problems.push(format!("{name}: a reason is a sentence"));
        }
    }
    assert!(problems.is_empty(), "the helpers of the UI program:\n{}", problems.join("\n"));
}

/// How many page, shell, SDK or program files call `.name(` with any arguments (`callers` only sees calls without arguments).
fn method_callers(name: &str) -> usize {
    let call = format!(".{name}(");
    let mut files = Vec::new();
    for dir in ["iyakki-apps/src", "iyakki-shell/src", "iyakki-ui-sdk/src", "iyakki-ui-bin/src"] {
        rust_files(&root().join(dir), &mut files);
    }
    files.iter().filter(|f| read(f).contains(&call)).count()
}

/// The methods of `AgentSettings` the socket serves (`served_settings.rs`).
const SETTINGS_SERVED: &[&str] = &["ntp_servers_for", "ntp_valid_server", "profilepolicy_timer_reset", "scope_home_root", "scope_resolve_for_write", "scope_ensure_parent", "scope_explain_io", "installstartup_report", "profilepolicy_clean_site", "profilepolicy_reader_data_path", "profilestore_holder_id"];

/// KI-1097: the methods of `AgentSettings` that the UI program still answers with the trait's default (each with its reason). The list may only shrink.
/// `installstartup_report` left this list on 2026-12-02 (lane CA2, D-1202-9): a named call over the account's own installer jobs.
const SETTINGS_QUIET: &[(&str, &str)] = &[];

/// KI-1097: every method of `AgentSettings` is served (listed in `SETTINGS_SERVED`, the core's served file has its call and the facade forwards it) or named
/// quiet with its reason; a quiet one that says no page calls it is checked against the pages, and the parked one must have a page caller.
#[test]
fn every_agent_settings_method_is_served_or_named_quiet_with_its_reason() {
    let g = read(&root().join("iyakki-agent-api/src/generated.rs"));
    let start = g.find("pub trait AgentSettings: Send + Sync {").expect("AgentSettings is gone from generated.rs");
    let body = &g[start..];
    let body = &body[..body.find("\n}\n").unwrap()];
    let methods: BTreeSet<String> = body.lines().filter_map(|l| l.strip_prefix("    fn ")).map(|r| r.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect()).collect();
    assert_eq!(methods.len(), 11, "the parser found {methods:?}");
    let served_src = read(&root().join("iyakki-ui-rpc/src/served_settings.rs"));
    let facade = read(&root().join("iyakki-ui-rpc/src/agent_api.rs"));
    let quiet: BTreeMap<&str, &str> = SETTINGS_QUIET.iter().copied().collect();
    let mut problems = Vec::new();
    for m in &methods {
        match (SETTINGS_SERVED.contains(&m.as_str()), quiet.contains_key(m.as_str())) {
            (true, false) => {
                if !served_src.contains(&format!("\"{m}\" =>")) {
                    problems.push(format!("AgentSettings::{m} is listed as served but served_settings.rs has no call for it"));
                }
                if !facade.contains(&format!("self.settings.{m}(")) {
                    problems.push(format!("AgentSettings::{m} is listed as served but RemoteAgentApi does not forward it"));
                }
            }
            (false, true) => {
                if facade.contains(&format!("self.settings.{m}(")) {
                    problems.push(format!("AgentSettings::{m} is forwarded to the core now: delete its line from SETTINGS_QUIET"));
                }
            }
            (true, true) => problems.push(format!("AgentSettings::{m} is served now: delete its line from SETTINGS_QUIET")),
            (false, false) => problems.push(format!("AgentSettings::{m} answers the trait default in the UI program and is not served or named quiet")),
        }
    }
    for (name, reason) in SETTINGS_QUIET {
        if !methods.contains(*name) {
            problems.push(format!("SETTINGS_QUIET names {name}, which is no method of AgentSettings"));
        }
        if reason.len() < 30 {
            problems.push(format!("{name}: a reason is a sentence"));
        }
        let used = method_callers(name) > 0;
        if reason.contains("no page, shell, SDK or program file calls it") && used {
            problems.push(format!("{name}: said to be called by no page, but a page calls it"));
        }
        if reason.contains("PARKED") && !used {
            problems.push(format!("{name}: said to be parked for a page, but no page calls it"));
        }
    }
    assert!(problems.is_empty(), "the settings helpers of the UI program:\n{}", problems.join("\n"));
}

/// The settings calls take no data folder from the screen: the program's end drops the one it is passed, and the core uses its own.
#[test]
fn the_settings_calls_take_no_data_folder_from_the_screen() {
    let src = read(&root().join("iyakki-ui-rpc/src/served_settings.rs"));
    let src = &src[..src.find("#[cfg(test)]").unwrap()];
    assert!(src.contains("fn profilepolicy_timer_reset(&self, _data: &Path"), "the data folder of the timer reset must be dropped");
    assert!(src.contains("fn scope_home_root(&self, user: &str, _data_dir: &Path"), "the data folder of the home root must be dropped");
    assert!(src.contains("self.svc.dir()"), "the core uses its own data folder");
}

// ---------------------------------------------------------------------------------------------------------------- the plain methods of B0Services (F-SDK-7492)

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum QuietB0 {
    /// Only code that runs in the core calls it (chat run, agent): the program never does, the default cannot hurt anybody.
    InCore,
    /// A page, the shell or the program calls it and the program's answer is the trait default: dead in the program until served (a planned row).
    Dead,
}

/// The plain (not `qi_*`) methods of `B0Services` that the core does NOT serve to the UI program: (name, kind, reason, row that serves it). The list may only
/// shrink. A `Dead` entry names the planned or partial row in `FEATURES.md` that will serve it, so none is forgotten.
const QUIET_B0: &[(&str, QuietB0, &str, &str)] = &[
    ("ide_browser_tools", QuietB0::InCore, "called only by the chat run (iyakki-chatrun core_run.rs), which the core runs for the program over the socket; the program never calls it and it takes the live tool chain as an argument, which cannot cross", ""),
    ("share_tools", QuietB0::InCore, "called only by the chat tool chain (iyakki-chatrun tool_chain.rs), which runs in the core; it wraps the live tool chain, which cannot cross the socket, and no page or shell file calls it", ""),
    ("disks_format_tools", QuietB0::InCore, "called only by the agent's own disk tools (iyakki-agent facets_b4.rs) in the core; it wraps the live tool chain, which cannot cross the socket, and no page or shell file calls it", ""),
];

/// The plain method names of the `B0Services` trait: every `fn` that does not start with `qi_`.
fn b0_plain_methods() -> BTreeSet<String> {
    let text = read(&root().join("iyakki-agent-api/src/facets_b0.rs"));
    let mut in_trait = false;
    let mut out = BTreeSet::new();
    for line in text.lines() {
        if line.starts_with("pub trait B0Services") {
            in_trait = true;
        } else if in_trait && line == "}" {
            in_trait = false;
        } else if in_trait {
            if let Some(rest) = line.strip_prefix("    fn ") {
                let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
                if !name.starts_with("qi_") {
                    out.insert(name);
                }
            }
        }
    }
    out
}

/// Is `name` of `B0Services` served: the core's dispatcher sends it to a hand-written function of a served file, and the program's proxy calls the client function.
fn b0_method_served(name: &str, dispatch: &str, proxy: &str) -> bool {
    dispatch.contains(&format!("\"{name}\" => crate::served_apps::s_B0Services_{name}(")) && proxy.contains(&format!("crate::served_apps::c_B0Services_{name}(self"))
}

/// The pure check of the table: the problems for these methods, this dispatcher, this proxy, this feature matrix and this table (a test feeds it a wrong one).
fn b0_plain_problems(methods: &BTreeSet<String>, dispatch: &str, proxy: &str, features: &str, table: &[(&str, QuietB0, &str, &str)], ui_callers: &dyn Fn(&str) -> usize) -> Vec<String> {
    let quiet: BTreeSet<&str> = table.iter().map(|e| e.0).collect();
    let mut problems = Vec::new();
    if quiet.len() != table.len() {
        problems.push("a method is listed twice in QUIET_B0".to_string());
    }
    for m in methods {
        match (b0_method_served(m, dispatch, proxy), quiet.contains(m.as_str())) {
            (true, false) | (false, true) => {}
            (true, true) => problems.push(format!("B0Services::{m} is served now: delete its line from QUIET_B0")),
            (false, false) => problems.push(format!("B0Services::{m} answers the trait default in the UI program and is not served or named quiet: serve it (rpc-manual.txt, a served_*.rs file) or add it to QUIET_B0 with the reason")),
        }
    }
    for (name, kind, reason, row) in table {
        if !methods.contains(*name) {
            problems.push(format!("QUIET_B0 names {name}, which is no plain method of B0Services"));
        }
        if reason.len() < 30 {
            problems.push(format!("{name}: a reason is a sentence of at least 30 characters"));
        }
        let used = ui_callers(name);
        match kind {
            QuietB0::InCore if used > 0 => problems.push(format!("{name}: said to be called only in the core, but {used} page, shell, SDK or program file(s) call it: make it Dead with a row, or serve it")),
            QuietB0::Dead if used == 0 => problems.push(format!("{name}: said to be dead for a page, but no page, shell, SDK or program file calls it: make it InCore")),
            QuietB0::Dead if !features.lines().any(|l| l.starts_with(&format!("| {row} |")) && (l.contains("| planned |") || l.contains("| partial |"))) => problems.push(format!("{name}: its row {row} is not a planned or partial row of FEATURES.md")),
            _ => {}
        }
    }
    problems
}

/// F-SDK-7492: every plain method of `B0Services` is either SERVED or listed in `QUIET_B0` with its reason (the `qi_*` ones have their own golden above).
#[test]
fn every_plain_method_of_b0_services_is_served_or_named_quiet_with_its_reason() {
    let methods = b0_plain_methods();
    assert!(methods.len() >= 5, "the parser found only {} plain methods: {methods:?}", methods.len());
    let dispatch = read(&root().join("iyakki-ui-rpc/src/gen_serve.rs"));
    let proxy = read(&root().join("iyakki-ui-rpc/src/gen_remote.rs"));
    let features = read(&root().join("../FEATURES.md"));
    let problems = b0_plain_problems(&methods, &dispatch, &proxy, &features, QUIET_B0, &method_callers);
    assert!(problems.is_empty(), "the plain calls of B0Services in the UI program:\n{}", problems.join("\n"));
}

/// The golden catches what it must: a method that is neither served nor named, a served one still named, a short reason, a dead one without a row.
#[test]
fn the_b0_plain_golden_catches_an_unnamed_a_stale_and_a_short_entry() {
    let methods: BTreeSet<String> = ["alpha", "beta", "gamma"].iter().map(|s| s.to_string()).collect();
    let dispatch = "\"alpha\" => crate::served_apps::s_B0Services_alpha(t, reg, a),";
    let proxy = "crate::served_apps::c_B0Services_alpha(self, x)";
    let features = "| F-SDK-1 | x | P5 | planned |\n";
    let none = |_: &str| 0usize;
    // beta is unnamed, alpha is served and named, gamma has a short reason
    let table: &[(&str, QuietB0, &str, &str)] = &[("alpha", QuietB0::InCore, "a long enough reason for the table here", ""), ("gamma", QuietB0::InCore, "short", "")];
    let p = b0_plain_problems(&methods, dispatch, proxy, features, table, &none).join("\n");
    assert!(p.contains("B0Services::beta answers the trait default"), "{p}");
    assert!(p.contains("alpha is served now"), "{p}");
    assert!(p.contains("gamma: a reason is a sentence"), "{p}");
    // a dead entry needs a page that calls it and a planned row
    let dead: &[(&str, QuietB0, &str, &str)] = &[("beta", QuietB0::Dead, "a long enough reason for the table here", "F-SDK-9"), ("gamma", QuietB0::Dead, "a long enough reason for the table here", "F-SDK-1")];
    let one = |n: &str| usize::from(n == "gamma");
    let p = b0_plain_problems(&methods, dispatch, proxy, features, dead, &one).join("\n");
    assert!(p.contains("beta: said to be dead for a page, but no page"), "{p}");
    assert!(!p.contains("gamma: its row"), "{p}");
    let features_without = "| F-SDK-1 | x | P5 | done |\n";
    let p = b0_plain_problems(&methods, dispatch, proxy, features_without, dead, &one).join("\n");
    assert!(p.contains("gamma: its row F-SDK-1 is not a planned or partial row"), "{p}");
}

/// F-SDK-6710: the three core-owned audio objects are served (root calls in `served_audio.rs`, chained in `served_person.rs`) and the program asks for them;
/// the quiet audio calls above name them as their replacement, so a rename of one here would leave a reason that points at nothing.
#[test]
fn the_core_owned_audio_objects_the_quiet_reasons_name_are_served_and_chained() {
    let served = read(&root().join("iyakki-ui-rpc/src/served_audio.rs"));
    let chain = read(&root().join("iyakki-ui-rpc/src/served_person.rs"));
    let agent = read(&root().join("iyakki-ui-rpc/src/agent_api.rs"));
    for root_call in ["core_playback", "core_story_reader", "core_recording"] {
        assert!(served.contains(&format!("\"{root_call}\" =>")), "served_audio.rs has no root call {root_call}");
    }
    assert!(chain.contains("serve_audio_root"), "served_person.rs does not chain the audio roots");
    assert!(agent.contains("RemoteStoryFacet"), "the program does not use the core's story reader");
}
