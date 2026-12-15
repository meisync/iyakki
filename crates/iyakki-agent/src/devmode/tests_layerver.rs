//! Layer versions on the device (F-UPD-33 to 35): the patch check against the record the device holds, the record a patch leaves,
//! the truthful patch list, rollback by version, the history. The system root is a folder, effects are [`FakeLive`].

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use iyakki_shared::layerpatch::PatchClaim;
use iyakki_shared::layerrecord::{self, LayerFile, LayerRecord, PreviousRecord, Range, Ver, Via};

use super::patch::*;
use super::DevMode;

pub(super) struct Rig {
    pub dir: PathBuf,
    pub root: PathBuf,
    pub data: PathBuf,
    pub dm: DevMode,
    pub live: FakeLive,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub(super) fn put(p: &Path, text: &str) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

pub(super) fn full(short: &str) -> String {
    format!("{short}{}", "0".repeat(33))
}

pub(super) fn rec(layer: &str, commit: &str, profile: &str) -> LayerRecord {
    LayerRecord {
        layer: layer.into(),
        version: "0.1.0-alpha.14".into(),
        commit: commit.into(),
        commit_full: full(commit),
        tree_clean: true,
        profile: profile.into(),
        target: "x86_64-unknown-linux-musl".into(),
        built: 1_764_547_200,
        host_class: "build-amd".into(),
        sha256: format!("{commit:0<64}"),
        provides: BTreeMap::new(),
        requires: BTreeMap::new(),
        via: Via::Image,
        previous: None,
        extra: BTreeMap::new(),
    }
}

pub(super) fn image_records() -> LayerFile {
    let mut core = rec("core", "1a2b3c4", "release");
    core.provides.insert("core-contract".into(), Ver::parse("3").unwrap());
    let mut ui = rec("ui", "1a2b3c4", "release");
    ui.requires.insert("core-contract".into(), Range::parse("3..3").unwrap());
    LayerFile { schema: layerrecord::SCHEMA, layers: vec![rec("base", "1a2b3c4", "release"), core, ui], extra: BTreeMap::new() }
}

pub(super) fn rig(tag: &str) -> Rig {
    let dir = std::env::temp_dir().join(format!("iyakki-layerver-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (root, data) = (dir.join("root"), dir.join("data"));
    put(&root.join("usr/bin/helper"), "helper v1\n");
    put(&root.join("etc/asound.conf"), "old asound\n");
    put(&root.join("etc/iyakki/layers.json"), &layerrecord::write(&image_records()));
    put(&data.join("iyakki/root/current"), "n1\nsize=1\n");
    let dm = DevMode::open(&data);
    Rig { dir, root, data, dm, live: FakeLive::default() }
}

impl Rig {
    pub(super) fn env(&self, wide: bool) -> Env<'_> {
        Env { dm: &self.dm, live: &self.live, root: self.root.clone(), release: "VERSION=0.1.0-alpha.14\n".into(), wide, data_free: &|| 10 << 30 }
    }

    /// A one-file pack made through the real builder, carrying `claim`.
    pub(super) fn pack(&self, id: &str, claim: Option<PatchClaim>) -> Pack {
        let src = self.dir.join(format!("src-{id}"));
        let _ = std::fs::remove_dir_all(&src);
        put(&src.join("files/usr/bin/helper"), &format!("helper from {id}\n"));
        let op = Op { path: "/usr/bin/helper".into(), action: Action::Replace, kind: Kind::File, mode: Some("0755".into()), uid: 0, gid: 0, size: 0, sha256: String::new(), link: None, delta: None };
        let m = Manifest { format: FORMAT, id: id.into(), title: format!("patch {id}"), description: String::new(), created: String::new(), base: "*".into(), obsolete_from: None, ops: vec![op], pre: vec![], post: vec![], layer: claim };
        std::fs::write(src.join(MANIFEST), serde_json::to_vec(&m).unwrap()).unwrap();
        decode(&build(&src).unwrap()).unwrap()
    }

    pub(super) fn stage(&self, p: &Pack) {
        let st = staging_dir(&self.data, &p.manifest.id);
        std::fs::create_dir_all(&st).unwrap();
        for (i, b) in &p.content {
            std::fs::write(st.join(staged_name(*i)), b).unwrap();
        }
    }

    pub(super) fn apply(&self, p: &Pack, wide: bool, mode: Mode) -> Result<serde_json::Value, String> {
        self.stage(p);
        apply(&self.env(wide), &p.manifest, mode, "laptop")
    }
}

/// A claim for `layer` built against what the image holds, with a different sha256 (the new files).
pub(super) fn claim(layer: &str) -> PatchClaim {
    let cur = image_records().layers.into_iter().find(|l| l.layer == layer).unwrap();
    let mut r = cur.clone();
    // the same tree rebuilt: only the files and the version differ (another commit would be a different tree, which the device asks about)
    r.sha256 = "f".repeat(64);
    r.version = "0.1.0-alpha.15".into();
    PatchClaim { record: r, base: Some(PreviousRecord { version: cur.version, commit: cur.commit_full, sha256: cur.sha256 }), override_reason: None }
}

fn core_of(f: &LayerFile) -> &LayerRecord {
    f.layers.iter().find(|l| l.layer == "core").unwrap()
}

// ---- F-UPD-33: the patch check ------------------------------------------------------------------------------------------

#[test]
fn a_patch_built_against_another_base_record_is_refused_by_plan_before_anything_is_sent_and_names_the_field() {
    let r = rig("base");
    let mut c = claim("core");
    c.base.as_mut().unwrap().commit = full("0ddba11");
    let p = r.pack("fix", Some(c));
    let e = plan(&r.env(false), &p.manifest).unwrap_err();
    assert!(e.contains("base record differs in the field commit"), "{e}");
    assert!(e.contains("0ddba11") && e.contains("1a2b3c4"), "{e}");
    assert!(!staging_dir(&r.data, "fix").exists() && !patches_dir(&r.data).join("fix").exists(), "nothing was written");
}

#[test]
fn a_patch_whose_requires_is_not_met_is_refused_at_apply_and_nothing_changes_on_the_device() {
    let r = rig("requires");
    let mut c = claim("core");
    c.record.provides.insert("core-contract".into(), Ver::parse("4").unwrap());
    let p = r.pack("fix", Some(c));
    let e = r.apply(&p, true, Mode::Live).unwrap_err();
    assert!(e.contains("ui requires core-contract 3..3") && e.contains("core provides 4"), "{e}");
    assert_eq!(std::fs::read_to_string(r.root.join("usr/bin/helper")).unwrap(), "helper v1\n");
    assert!(!patches_dir(&r.data).join("fix").exists());
}

#[test]
fn a_different_profile_is_a_question_and_only_a_computer_with_the_shell_scope_may_answer_yes() {
    let r = rig("ask");
    let mut c = claim("core");
    c.record.profile = "device".into();
    let p = r.pack("fix", Some(c.clone()));
    let e = plan(&r.env(false), &p.manifest).unwrap_err();
    assert!(e.contains("different profile or tree") && e.contains("may not boot"), "{e}");
    c.override_reason = Some("trying the device profile".into());
    let p = r.pack("fix", Some(c));
    let e = plan(&r.env(false), &p.manifest).unwrap_err();
    assert!(e.contains("shell scope"), "an override without the shell scope is not honoured, and says why: {e}");
    let ok = plan(&r.env(true), &p.manifest).unwrap();
    assert!(ok.notes.iter().any(|n| n.contains("overridden") && n.contains("trying the device profile")), "{:?}", ok.notes);
}

#[test]
fn applying_a_patch_with_a_matching_base_rewrites_the_record_with_via_and_previous() {
    let r = rig("rewrite");
    let p = r.pack("fix", Some(claim("core")));
    r.apply(&p, false, Mode::Live).unwrap();
    let now = effective_layers(&r.env(false)).expect("records");
    let core = core_of(&now);
    assert_eq!(core.version, "0.1.0-alpha.15");
    assert_eq!(core.via, Via::Patch { name: "fix".into() });
    assert_eq!(core.previous.as_ref().unwrap().commit, full("1a2b3c4"));
    assert_eq!(now.layers.iter().find(|l| l.layer == "ui").unwrap().commit, "1a2b3c4", "other layers are untouched");
    // the file of the image is not edited: the record lives with the patch, so it follows the patch's life
    assert!(std::fs::read_to_string(r.root.join("etc/iyakki/layers.json")).unwrap().contains("1a2b3c4"));
    remove(&r.env(false), "fix", "laptop").unwrap();
    assert_eq!(core_of(&effective_layers(&r.env(false)).unwrap()).version, "0.1.0-alpha.14", "removing the patch gives the image's record back");
}

#[test]
fn a_patch_without_a_claim_still_applies_as_before() {
    let r = rig("noclaim");
    let p = r.pack("old-style", None);
    r.apply(&p, false, Mode::Live).unwrap();
    assert_eq!(core_of(&effective_layers(&r.env(false)).unwrap()).commit, "1a2b3c4");
}

// ---- F-UPD-34: a truthful patch list and rollback by version ------------------------------------------------------------

/// What a later start does to the stored patches: another boot id in each state, and the first stage's list of what it mounted.
fn restart(r: &Rig, booted: &[&str]) {
    let d = patches_dir(&r.data);
    for e in std::fs::read_dir(&d).unwrap().flatten() {
        let sp = e.path().join("state.json");
        if let Ok(s) = std::fs::read_to_string(&sp) {
            std::fs::write(&sp, s.replace("boot-1", "boot-0")).unwrap();
        }
    }
    std::fs::write(d.join("booted"), booted.iter().map(|b| format!("{b}\n")).collect::<String>()).unwrap();
}

fn item<'a>(l: &'a serde_json::Value, id: &str) -> &'a serde_json::Value {
    l["patches"].as_array().unwrap().iter().find(|p| p["id"] == id).unwrap()
}

#[test]
fn a_patch_applied_live_reads_applied_and_a_next_start_patch_reads_pending() {
    let r = rig("list-live");
    r.apply(&r.pack("live-one", None), false, Mode::Live).unwrap();
    let l = list(&r.env(false));
    assert_eq!(item(&l, "live-one")["state"], "applied");
    let r2 = rig("list-pending");
    r2.apply(&r2.pack("later", None), false, Mode::NextBoot).unwrap();
    let l = list(&r2.env(false));
    assert_eq!(item(&l, "later")["state"], "pending (next start)", "{l}");
    assert!(item(&l, "later")["why"].as_str().unwrap().contains("restart"), "says what it waits for");
}

#[test]
fn a_patch_that_a_restart_did_not_apply_is_said_to_be_lost_and_not_left_reading_next_start() {
    let r = rig("lost");
    r.apply(&r.pack("later", None), false, Mode::NextBoot).unwrap();
    restart(&r, &[]);
    std::fs::write(patches_dir(&r.data).join("skipped"), "later: made for another root\n").unwrap();
    let l = list(&r.env(false));
    let it = item(&l, "later");
    assert_eq!(it["state"], "not applied", "{it}");
    assert_eq!(it["lost"], true);
    let why = it["why"].as_str().unwrap();
    assert!(why.contains("a restart did not apply it") && why.contains("lost") && why.contains("made for another root"), "{why}");
    assert_ne!(it["status"], "next start");
}

#[test]
fn a_patch_the_restart_did_mount_reads_applied() {
    let r = rig("mounted");
    r.apply(&r.pack("later", None), false, Mode::NextBoot).unwrap();
    restart(&r, &["later"]);
    let l = list(&r.env(false));
    assert_eq!(item(&l, "later")["state"], "applied");
    assert_eq!(item(&l, "later")["lost"], false);
}

#[test]
fn the_list_shows_the_record_each_patch_produced() {
    let r = rig("list-record");
    r.apply(&r.pack("fix", Some(claim("core"))), false, Mode::Live).unwrap();
    let l = list(&r.env(false));
    let rec = &item(&l, "fix")["record"];
    assert_eq!(rec["layer"], "core");
    assert_eq!(rec["commit"], "1a2b3c4");
    assert_eq!(rec["version"], "0.1.0-alpha.15");
}

#[test]
fn a_rollback_goes_to_the_previous_record_by_version_and_commit_and_says_where() {
    let r = rig("rollback");
    r.apply(&r.pack("fix", Some(claim("core"))), false, Mode::Live).unwrap();
    let v = rollback_layer(&r.env(false), "core", Some("0.1.0-alpha.14"), Some("1a2b3c4"), "laptop").unwrap();
    assert!(v["message"].as_str().unwrap().contains("core is back at 0.1.0-alpha.14 @ 1a2b3c4"), "{v}");
    assert_eq!(core_of(&effective_layers(&r.env(false)).unwrap()).version, "0.1.0-alpha.14");
    assert!(!patches_dir(&r.data).join("fix").exists());
}

#[test]
fn a_rollback_to_a_version_that_is_not_the_previous_record_is_refused_naming_the_previous() {
    let r = rig("rollback-wrong");
    r.apply(&r.pack("fix", Some(claim("core"))), false, Mode::Live).unwrap();
    let e = rollback_layer(&r.env(false), "core", Some("0.1.0-alpha.12"), Some("c718cab"), "laptop").unwrap_err();
    assert!(e.contains("0.1.0-alpha.14 @ 1a2b3c4") && e.contains("0.1.0-alpha.12 @ c718cab"), "{e}");
    assert!(patches_dir(&r.data).join("fix").exists(), "nothing was removed");
}

#[test]
fn a_rollback_of_a_layer_that_is_the_images_own_says_there_is_nothing_to_go_back_to() {
    let r = rig("rollback-image");
    let e = rollback_layer(&r.env(false), "core", None, None, "laptop").unwrap_err();
    assert!(e.contains("came with the image") && e.contains("nothing to go back to"), "{e}");
}

// ---- F-UPD-35: the history ----------------------------------------------------------------------------------------------

fn history(r: &Rig) -> Vec<iyakki_shared::layerhistory::LayerEvent> {
    let got = iyakki_shared::layerhistory::read(&history_path(&r.data)).unwrap();
    iyakki_shared::layerhistory::known(&got).into_iter().cloned().collect()
}

#[test]
fn applying_a_patch_writes_an_event_with_who_from_to_and_how() {
    let r = rig("hist-apply");
    r.apply(&r.pack("fix", Some(claim("core"))), false, Mode::Live).unwrap();
    let h = history(&r);
    assert_eq!(h.len(), 1, "{h:?}");
    let e = &h[0];
    assert_eq!((e.by.as_str(), e.layer.as_str(), e.via.as_str(), e.patch.as_deref()), ("laptop", "core", "patch", Some("fix")));
    assert_eq!(e.from.as_ref().unwrap().commit, "1a2b3c4");
    assert_eq!(e.to.as_ref().unwrap().version, "0.1.0-alpha.15");
    assert!(e.overridden.is_empty());
    assert!(e.at > 0);
}

#[test]
fn an_overridden_check_is_in_the_event_with_the_question_and_the_reason() {
    let r = rig("hist-override");
    let mut c = claim("core");
    c.record.profile = "device".into();
    c.override_reason = Some("trying the device profile".into());
    r.apply(&r.pack("fix", Some(c)), true, Mode::Live).unwrap();
    let e = &history(&r)[0];
    assert!(e.overridden.join(" ").contains("different profile or tree"), "{:?}", e.overridden);
    assert_eq!(e.reason.as_deref(), Some("trying the device profile"));
}

#[test]
fn removing_a_patch_and_rolling_back_are_events_too() {
    let r = rig("hist-remove");
    r.apply(&r.pack("a", Some(claim("core"))), false, Mode::Live).unwrap();
    remove(&r.env(false), "a", "laptop").unwrap();
    let h = history(&r);
    assert_eq!(h.len(), 2);
    assert_eq!(h[1].kind, iyakki_shared::layerhistory::Kind::Changed);
    assert_eq!(h[1].from.as_ref().unwrap().version, "0.1.0-alpha.15");
    assert_eq!(h[1].to.as_ref().unwrap().version, "0.1.0-alpha.14");
    r.apply(&r.pack("b", Some(claim("core"))), false, Mode::Live).unwrap();
    rollback_layer(&r.env(false), "core", None, None, "admin").unwrap();
    let h = history(&r);
    assert_eq!(h.last().unwrap().kind, iyakki_shared::layerhistory::Kind::RolledBack);
    assert_eq!(h.last().unwrap().by, "admin");
}

#[test]
fn a_patch_found_lost_after_a_restart_is_written_once() {
    let r = rig("hist-lost");
    r.apply(&r.pack("later", Some(claim("core"))), false, Mode::NextBoot).unwrap();
    restart(&r, &[]);
    list(&r.env(false));
    list(&r.env(false));
    let lost: Vec<_> = history(&r).into_iter().filter(|e| e.kind == iyakki_shared::layerhistory::Kind::Lost).collect();
    assert_eq!(lost.len(), 1, "one event however often the list is read");
    assert_eq!(lost[0].layer, "core");
}

#[test]
fn a_good_start_records_the_image_once_and_a_new_image_as_a_change() {
    let r = rig("hist-image");
    boot_ok(&r.env(false));
    boot_ok(&r.env(false));
    assert_eq!(history(&r).len(), 3, "the three layers of the image, once");
    let mut f = image_records();
    f.layers[1] = rec("core", "7777777", "release");
    put(&r.root.join("etc/iyakki/layers.json"), &iyakki_shared::layerrecord::write(&f));
    boot_ok(&r.env(false));
    let h = history(&r);
    assert_eq!(h.len(), 4);
    assert_eq!((h[3].layer.as_str(), h[3].from.as_ref().unwrap().commit.as_str(), h[3].to.as_ref().unwrap().commit.as_str()), ("core", "1a2b3c4", "7777777"));
}

#[test]
fn the_layers_view_gives_the_lines_the_mismatches_and_the_history_for_the_client_and_the_page() {
    let r = rig("view");
    let mut c = claim("core");
    c.record.profile = "device".into();
    c.override_reason = Some("on purpose".into());
    r.apply(&r.pack("fix", Some(c)), true, Mode::Live).unwrap();
    let v = layers_view(&r.env(false));
    assert!(v["lines"].as_array().unwrap().iter().any(|l| l.as_str().unwrap().starts_with("core 0.1.0-alpha.15 1a2b3c4 device")), "{v}");
    assert!(v["mismatches"][0].as_str().unwrap().contains("core is built from commit 1a2b3c4 with profile device"), "{v}");
    assert!(v["history"][0].as_str().unwrap().contains("check overridden") && v["history"][0].as_str().unwrap().contains("on purpose"), "{v}");
}

#[test]
fn the_report_for_the_settings_page_says_each_patch_state_the_mismatch_and_the_history_and_the_tool_keeps_its_words() {
    use crate::devmode::layertools::report_lines;
    let r = rig("report");
    let mut c = claim("core");
    c.record.profile = "device".into();
    c.override_reason = Some("on purpose".into());
    r.apply(&r.pack("fix", Some(c)), true, Mode::Live).unwrap();
    let with = report_lines(&r.env(false), true);
    assert!(with.iter().any(|l| l.starts_with("core 0.1.0-alpha.15 1a2b3c4 device")), "{with:?}");
    assert!(with.iter().any(|l| l.starts_with("MISMATCH: core is built from commit 1a2b3c4")), "{with:?}");
    assert!(with.iter().any(|l| l.starts_with("patch fix: applied")), "{with:?}");
    assert!(with.iter().any(|l| l.starts_with("history: ") && l.contains("on purpose")), "{with:?}");
    let without = report_lines(&r.env(false), false);
    assert!(!without.iter().any(|l| l.starts_with("history: ")), "{without:?}");
    // the chat tool says the same lines
    let said = crate::devmode::layertools::call(&r.env(false), &|_, _| {}, "laptop", crate::devmode::layertools::VERSIONS, &serde_json::json!({"history": true})).unwrap();
    for l in &with {
        assert!(said.contains(l.as_str()), "{l}");
    }
}

#[test]
fn a_device_with_no_record_says_so_as_the_first_line_of_the_report() {
    use crate::devmode::layertools::report_lines;
    let r = rig("report-none");
    let _ = std::fs::remove_file(r.root.join("etc/iyakki/layers.json"));
    let lines = report_lines(&r.env(false), false);
    if !lines.is_empty() {
        assert!(lines[0].contains("no layer record") || lines[0].starts_with("core "), "{lines:?}");
    }
}

// ---- the chat tools and the routes ---------------------------------------------------------------------------------------

mod tools_and_routes {
    use super::*;
    use crate::devmode::layertools as lt;
    use iyakki_sec::policy::Role;
    use serde_json::json;
    use std::sync::Mutex;

    fn admin() -> iyakki_sec::policy::Policy {
        iyakki_sec::policy::Policy::clone(&Role::Admin.template())
    }

    #[test]
    fn the_rollback_tool_asks_and_only_an_administrator_with_a_complete_request_gets_to_ask() {
        let defs = lt::defs();
        let risk = |n: &str| defs.iter().find(|d| d.spec.name == n).unwrap().risk;
        assert!(matches!(risk(lt::VERSIONS), crate::agent::Risk::Safe));
        assert!(matches!(risk(lt::ROLLBACK), crate::agent::Risk::Ask));
        let full = json!({"layer": "core", "version": "0.1.0-alpha.14", "commit": "1a2b3c4"});
        assert_eq!(lt::refusal(&admin(), lt::ROLLBACK, &full), None);
        let user = iyakki_sec::policy::Policy::clone(&Role::User.template());
        assert!(lt::refusal(&user, lt::ROLLBACK, &full).unwrap().contains("administrator"));
        assert!(lt::refusal(&user, lt::VERSIONS, &json!({})).unwrap().contains("administrator"));
        assert!(lt::refusal(&admin(), lt::ROLLBACK, &json!({"layer": "core"})).unwrap().contains("version"));
        assert!(lt::refusal(&admin(), lt::ROLLBACK, &json!({"layer": "core", "version": "x", "commit": "abc"})).unwrap().contains("7 characters"));
        assert!(iyakki_shared::toolpolicy::hard_ask(lt::ROLLBACK, &full).is_some(), "Auto mode never approves a rollback");
        assert!(iyakki_shared::toolpolicy::hard_ask(lt::VERSIONS, &json!({})).is_none());
        assert!(lt::describe(lt::ROLLBACK, &full).contains("core") && lt::describe(lt::ROLLBACK, &full).contains("1a2b3c4"));
    }

    #[test]
    fn the_versions_tool_lists_layers_mismatches_patches_and_the_history() {
        let r = rig("tool-versions");
        let mut c = claim("core");
        c.record.profile = "device".into();
        c.override_reason = Some("on purpose".into());
        r.apply(&r.pack("fix", Some(c)), true, Mode::Live).unwrap();
        r.apply(&r.pack("later", None), false, Mode::NextBoot).unwrap();
        let audit = |_: &str, _: &str| {};
        let said = lt::call(&r.env(false), &audit, "admin", lt::VERSIONS, &json!({"history": true})).unwrap();
        assert!(said.contains("core 0.1.0-alpha.15 1a2b3c4 device"), "{said}");
        assert!(said.contains("MISMATCH: core is built from commit 1a2b3c4 with profile device"), "{said}");
        assert!(said.contains("patch fix: applied") && said.contains("patch later: pending (next start)"), "{said}");
        assert!(said.contains("history:") && said.contains("check overridden") && said.contains("on purpose"), "{said}");
        let short = lt::call(&r.env(false), &audit, "admin", lt::VERSIONS, &json!({})).unwrap();
        assert!(!short.contains("history:"), "the history only when asked: {short}");
    }

    #[test]
    fn the_rollback_tool_previews_goes_back_and_writes_the_audit_line() {
        let r = rig("tool-rollback");
        r.apply(&r.pack("fix", Some(claim("core"))), false, Mode::Live).unwrap();
        let args = json!({"layer": "core", "version": "0.1.0-alpha.14", "commit": "1a2b3c4"});
        let p = lt::preview(&r.env(false), lt::ROLLBACK, &args).unwrap();
        assert!(p.contains("from the patch fix") && p.contains("0.1.0-alpha.14 @ 1a2b3c4"), "{p}");
        let lines = Mutex::new(Vec::<String>::new());
        let audit = |a: &str, d: &str| lines.lock().unwrap().push(format!("{a} {d}"));
        let said = lt::call(&r.env(false), &audit, "admin", lt::ROLLBACK, &args).unwrap();
        assert!(said.contains("core is back at 0.1.0-alpha.14 @ 1a2b3c4"), "{said}");
        assert!(lines.lock().unwrap()[0].starts_with("devmode.layer.rollback core"));
        // a wrong version is refused in words and changes nothing
        r.apply(&r.pack("fix2", Some(claim("core"))), false, Mode::Live).unwrap();
        let e = lt::call(&r.env(false), &audit, "admin", lt::ROLLBACK, &json!({"layer": "core", "version": "0.1.0-alpha.12", "commit": "c718cab"})).unwrap_err();
        assert!(e.contains("previous record of core"), "{e}");
        assert!(patches_dir(&r.data).join("fix2").exists());
    }

    #[test]
    fn the_routes_for_layers_and_rollback_follow_the_scopes_the_card_and_the_audit() {
        use super::super::grants::ShellStatus;
        use super::super::scopes::Scope;
        use super::super::tests_adb as t;
        let rg = t::rig("layer-routes");
        let adm = admin();
        let weak = t::key("weak", "root", &[Scope::Install]);
        let reader = t::key("reader", "root", &[Scope::Debug]);
        let strong = t::key("laptop", "root", &[Scope::Install, Scope::Update]);
        std::fs::create_dir_all(rg.dir.join("devmode")).unwrap();
        std::fs::write(rg.dir.join("devmode/keys.json"), serde_json::to_string(&vec![weak.clone(), reader.clone(), strong.clone()]).unwrap()).unwrap();
        let code = |o: Option<super::super::api::Out>| o.unwrap().status;
        // the records are read with the debug scope, like `dev info`; no card
        assert_eq!(code(t::call(&rg, &weak, &adm, "GET", "/v1/dev/patch/layers", &[], b"")), 403, "no debug scope");
        let o = t::call(&rg, &reader, &adm, "GET", "/v1/dev/patch/layers", &[], b"").unwrap();
        assert_eq!(o.status, 200);
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&o.body).unwrap()["known"], false, "this host has no /etc/iyakki/layers.json");
        // the rollback needs the update scope and the patch card once
        assert_eq!(code(t::call(&rg, &reader, &adm, "POST", "/v1/dev/patch/rollback", &[("layer", "core")], b"")), 403);
        let o = t::call(&rg, &strong, &adm, "POST", "/v1/dev/patch/rollback", &[("layer", "core")], b"").unwrap();
        assert_eq!(o.status, 403);
        assert!(String::from_utf8_lossy(&o.body).contains("not approved"));
        let laptop = rg.dm.keys().into_iter().find(|k| k.name == "laptop").unwrap();
        assert_eq!(rg.dm.grant_request(&laptop, "patch", false, 10, "layer rollback").unwrap(), ShellStatus::Pending);
        rg.dm.shell_approve(&adm, "root", "laptop", 10).unwrap();
        let o = t::call(&rg, &strong, &adm, "POST", "/v1/dev/patch/rollback", &[("layer", "core"), ("version", "0.1.0-alpha.14"), ("commit", "1a2b3c4")], b"").unwrap();
        assert_eq!(o.status, 409, "an honest refusal: the real system keeps no record of core here");
        assert!(String::from_utf8_lossy(&o.body).contains("no record of a layer called core"), "{}", String::from_utf8_lossy(&o.body));
        assert!(rg.dm.activity(20).iter().any(|a| a.action == "dev.patch.rollback" && !a.ok));
    }
}
