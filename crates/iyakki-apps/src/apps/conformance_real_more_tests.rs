//! The conformance harness, the real side, batch 3 (lane T3, 2026-12-03): the Files drives, the own-folder scope, the open-address link, the Mesh connection and the keyless
//! model list, each run over the REAL core services. These tests live in their own `*_tests.rs` file: the UI/agent layering ratchets do not count test files, and these
//! runs must name the agent and the core to build the real rig. To remove: delete this file and its `mod` line.

use std::sync::Arc;

use super::conformance_real::cx;
use super::tests::{cx_with_admin_store, services_in, temp_dir, Offline};


/// The removable drives of the Files view over the REAL drive engine (the core's, over its made-up machine of disks) through `CoreFilesDrives`; the system disk and the internal ones are never offered.
/// Not covered: a real plug or pull, a real unmount of a busy drive (the machine is made up).
#[test]
fn the_drives_contract_holds_for_the_real_drive_engine() {
    use iyakki_core_api::diskmodel::DiskEngine;
    use iyakki_core_local::diskengine::LocalDiskEngine;
    use iyakki_disksx::disks_fake::machine;
    let cx = cx("conform-drives");
    let eng: Arc<dyn DiskEngine> = Arc::new(LocalDiskEngine::over(Arc::new(machine().disks())));
    let mut p = super::files_drives_port::CoreFilesDrives::over(super::disks_sdk::CoreDisksPort::with_engine(&cx, eng, true));
    iyakki_ui_sdk::conformance::drives_contract(&mut p, &["nvme0n1", "nvme1n1", "sdb"]);
}

/// What the scope runs need: the REAL core (over the test services), the person, the data folder (where approvals live) and the person's home folder (a temporary folder).
fn scope_rig(tag: &str) -> (Arc<dyn iyakki_core_api::Core>, String, std::path::PathBuf, std::path::PathBuf) {
    let cx = cx(tag);
    let services = iyakki_agent::services::Services::from_handle(&cx.services);
    let data = services.dir().to_path_buf();
    let user = cx.session.user.clone();
    let home = iyakki_agent::scope::home_root_for_writes(&user, &data);
    let core: Arc<dyn iyakki_core_api::Core> = Arc::new(iyakki_agent::corehandle::AgentCore::new(services));
    (core, user, data, home)
}

/// A file of the person's home, put there from outside the app (as another program would).
fn put_in(home: &std::path::Path, path: &str, text: &str) {
    let f = home.join(path);
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    std::fs::write(f, text).unwrap();
}

/// The person takes every permission of the app back, in Settings (the approvals of the app: reading and changing the home).
fn take_back(data: &std::path::Path, user: &str, app: &str) {
    let inst = format!("sdk/user/{user}/{app}");
    assert_eq!(iyakki_agent::accessbroker_revoke::revoke(data, &inst, "files.read"), Ok(true), "the person held the right to read");
    let _ = iyakki_agent::accessbroker_revoke::revoke(data, &inst, "files.write");
}

/// An SDK app that is not a file app: its own folder, and the home only after a named yes, over the core's real `Files` facet (its real scope, approvals and audit).
/// Not covered: the Settings page that lists the approvals, the approval's text, a home that is a real disk of a person.
#[test]
fn the_own_folder_scope_contract_holds_for_the_real_files_facet() {
    let (core, user, data, home) = scope_rig("conform-scope");
    let mut p = super::app_files_port::CoreScopedFiles::new(core, &user, "notes");
    iyakki_ui_sdk::conformance::scope_contract(&mut p, "notes", &mut |_, path, text| put_in(&home, path, text), &mut |_| take_back(&data, &user, "notes"));
}

/// A built-in file app (the core decides by the app's id): asks once for all the files, then the home is its root; over the real facet.
#[test]
fn the_builtin_scope_contract_holds_for_the_real_files_facet() {
    let (core, user, data, home) = scope_rig("conform-scope-builtin");
    let mut p = super::app_files_port::CoreScopedFiles::new(core, &user, "files");
    iyakki_ui_sdk::conformance::scope_builtin_contract(&mut p, "files", &mut |_, path, text| put_in(&home, path, text), &mut |_| take_back(&data, &user, "files"));
}

/// The Mesh app's connection (Consul address and token) over the real shell port: the address kept in the person's settings, the token in the system vault, the account's right to change it.
/// Not covered: a request to a cluster (needs a network), the account's host policy, an account that is not an administrator.
#[test]
fn the_mesh_contract_holds_for_the_real_mesh_port() {
    let cx = cx("conform-mesh");
    let mut p = super::mesh_sdk::CoreMeshPort::new(&cx);
    iyakki_ui_sdk::conformance::mesh_contract(&mut p);
}

/// The model list of the assistant over the real core's embedded assistant (the same wiring the device gives its apps): the keyless rows are read from the person's consent file, no service is called.
/// Not covered: picking a keyless model before the yes (the consent card), a running turn, the chooser's drawing, a free-model run field (no port carries one).
#[test]
fn the_keyless_models_contract_holds_for_the_real_core_assistant() {
    let cx = super::model_picker::keyless_tests::with_keyless_core(cx("conform-keyless"));
    let mut p = super::assistant_port::CoreAssistantPort::new(cx.core.clone(), &cx.session.user, "chat");
    iyakki_ui_sdk::conformance::keyless_models_contract(&mut p);
}

/// A link of a dialog over the REAL core's `open_address` facet (its address checks, cards, one-use answers and the per-app limit) through the shell's `CoreOpenPort`; the address the core gives
/// back after a yes is queued for the Browser, and nothing is queued by an ask or a no. Not covered: a card of another account, the two-minute expiry, the Browser actually showing the page.
#[test]
fn the_open_address_contract_holds_for_the_real_core_facet() {
    let (core, user, _data, _home) = scope_rig("conform-open");
    let mut p = super::widgets_sdk::CoreOpenPort::new(core, &user);
    iyakki_ui_sdk::conformance::open_address_contract(&mut p, "widgets");
    // only the one yes that was opened queued the Browser: exactly the address the core gave back
    let queued = iyakki_shared::appopen::take(&user);
    assert_eq!(queued, Some(("browser".to_string(), "https://example.org/guide?x=1#top".to_string())), "the Browser is queued with the address of the yes");
    assert_eq!(iyakki_shared::appopen::take(&user), None, "nothing else was queued");
}

/// The documents search over the REAL knowledge base (the services' own, over the temporary data folder), the real documents folders and the real audit log of a person who does NOT manage the system.
/// Not covered: the ask mode and the research loop (they need a model), an external RAG backend, the embedding model (the search is by words only here).
#[test]
fn the_rag_contract_holds_for_the_real_knowledge_base() {
    let (mut cx, d) = super::tests::cx_with_backend("conform-rag", iyakki_shared::chat::Unconfigured);
    cx.session.policy.manage_settings = false;
    let docs = d.join("docs");
    cx.cfg.rag_docs = docs.display().to_string();
    let dir = |shared: bool| docs.join(if shared { "shared".to_string() } else { cx.session.user.clone() });
    let (mut seed, mut exists) = (
        |shared: bool, name: &str, text: &str| {
            std::fs::create_dir_all(dir(shared)).unwrap();
            std::fs::write(dir(shared).join(name), text).unwrap();
        },
        |shared: bool, name: &str| dir(shared).join(name).exists(),
    );
    let log = cx.audit.path_buf();
    let mut p = super::rag_sdk::CoreRagPort::new(&cx);
    iyakki_ui_sdk::conformance::rag_contract(&mut p, false, &mut seed, &mut exists, &mut || std::fs::read_to_string(&log).unwrap_or_default());
}

/// The Firewall tile's port over a REAL firewall engine (the real rule model, the 60-second Keep window, the status words) on its recording fake of the kernel's table, the real block log and the real audit log.
/// The rules are changed from outside the port the way Settings does (`propose`, then `keep`). Not covered: the kernel's own table (the backend is a recording fake), a real packet, the Undo when the
/// time runs out (the clock is fixed), the remote engine of a paired machine.
#[test]
fn the_firewall_contract_holds_for_the_real_firewall_engine() {
    use iyakki_fw::model::{Kind, Rule};
    let cx = cx("conform-firewall");
    let asked: super::sdk_apps::Asked = Default::default();
    let h = super::firewall_sdk::tests::handle();
    let mut p = super::firewall_sdk::CoreFirewallPort::new(h.clone(), iyakki_fw::blocked::BlockLog::new(), cx.audit.clone(), &cx.session.user, asked.clone());
    let log = cx.audit.path_buf();
    let mut put = |n: usize, waiting: bool| {
        let mut e = h.lock();
        // a change that is waiting is kept as it is (Keep on the Settings page); anything else is proposed
        if !waiting && matches!(e.status(), iyakki_fw::engine::Status::Pending { .. }) {
            e.keep("settings").unwrap();
            return;
        }
        let mut c = e.config().clone();
        c.rules.clear();
        for i in 0..n {
            c.add(Rule::new(Kind::Ip, &format!("192.168.50.{}", 10 + i)));
        }
        e.propose(c, "settings").unwrap();
        if !waiting {
            e.keep("settings").unwrap();
        }
    };
    iyakki_ui_sdk::conformance::firewall_contract(&mut p, &mut put, &mut || asked.lock().unwrap().take().is_some_and(|s| s == "settings\ttab:firewall"), &mut || std::fs::read_to_string(&log).unwrap_or_default());
}

/// The feature ledger of the person over the REAL ledger facet of the core (`RealFeatureLedger`: the person's own folder of event files in a temporary data folder, the real fold, card and
/// choice rules). Features are started and a restart is detected the way the task manager does it (`record_start`, `detect_restart`).
/// Not covered: merge and import (the core does not serve them yet, it says so in words), `groups` (the real port serves none: Unavailable), retrying one task, the AI IDE's own wiring to the task manager.
#[test]
fn the_features_contract_holds_for_the_real_feature_ledger() {
    use iyakki_shared::featureledger_auto::{detect_restart, record_start, StartInfo};
    // the agent crate is not compiled as a test here: say "no host home" with the variable (as the shell test kit does), or the ledger goes to the real $HOME of the machine
    let _env = iyakki_testkit::EnvGuard::set(&[("IYAKKI_NO_HOST_HOME", Some("1"))]);
    let d = temp_dir("conform-features");
    // a folder left by an earlier run would already hold the features of that run
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let user = "ann";
    let mut p = super::features_port::CoreFeaturesPort::new(Arc::new(iyakki_agent::featuresledger_facet::RealFeatureLedger::new(&d)), user);
    let store = iyakki_agent::featuretools::open_person_ledger(&d, user).unwrap();
    iyakki_ui_sdk::conformance::features_contract(
        &mut p,
        &mut |_, id, title| {
            let info = StartInfo { feature: id.into(), title: title.into(), summary: "s".into(), branch: format!("b/{id}"), base: None, agent_kind: "claude-code".into(), model: None, session: Some("sess".into()), boot: "boot-1".into() };
            record_start(&*store, &info, 10).unwrap();
        },
        &mut |_| {
            detect_restart(&*store, "boot-2", Some("power cut"), 20).unwrap();
        },
    );
}

/// The Radio port over the REAL player (the core's radio, its station files in the temporary data folder, its policy and audit log, its directory search with no internet so the built-in lists answer).
/// The stream is a made-up streamer that hands the real player silent MP3 frames, and the sound goes to a sink (`tee /dev/null`), and nobody else holds the speaker (a registry of its own).
/// Not covered: a real station over a real network, a real speaker, a stream that fails or needs a certificate decision (`trust`), the audio add-on, the stop of another player.
#[test]
fn the_radio_contract_holds_for_the_real_player() {
    let (cx, _streamer) = super::radio_testkit_tests::cx("conform-radio");
    let reg = Arc::new(iyakki_agent::soundhold::Registry::default());
    let mut p = super::radio_sdk::CoreRadioPort::new(&cx).with_gate(Arc::new(super::radio_port::RegistrySound::new(reg, || false)));
    let audit_cx = cx.clone();
    iyakki_ui_sdk::conformance::radio_contract(&mut p, &mut || {}, &mut || audit_cx.audit.recent(200).join("\n"));
    cx.radio().stop();
}

/// The person's study plans and quizzes over the REAL study store (the one the chat's `study_*` and `quiz_*` tools use, in the temporary data folder) and the real calendar store the plans go to.
/// A quiz and a plan are made through the store's own checks, as the chat does it. Not covered: the PDF export, the written lessons, the chat tools themselves.
#[test]
fn the_learn_contract_holds_for_the_real_study_store() {
    let cx = cx("conform-learn");
    let user = cx.session.user.clone();
    let mut p = super::learn_sdk::CoreLearnPort::new(&cx);
    let study = cx.study();
    let q = |t: &str, o: &[&str], a: usize| serde_json::json!({"question": t, "options": o, "answer": a, "explanation": "because it is"});
    iyakki_ui_sdk::conformance::learn_contract(
        &mut p,
        &mut |_, topic| {
            let qs = serde_json::json!([q("Which one?", &["Alpha", "Bravo", "Charlie"], 1), q("Which other?", &["Delta", "Echo"], 0), q("And which last?", &["Foxtrot", "Golf", "Hotel"], 2)]);
            study.create_quiz(&user, topic, 3, &qs, 1_000).unwrap().id
        },
        &mut |_, topic, n| {
            let spec = iyakki_shared::study::PlanSpec { topic: topic.into(), unit: "days".into(), count: n as u64, start: Some("2030-01-07".into()), time: Some("18:00".into()), minutes: Some(30), every: Some("daily".into()), sessions: (1..=n).map(|i| (format!("Lesson {i}"), format!("Read part {i}."))).collect() };
            study.create_plan(&user, &spec, 1_000, &iyakki_clock::Zone::utc()).unwrap().id
        },
    );
}

/// THE DISKS PORT over the REAL drive engine (the core's, over its made-up machine of disks) and the shell's real audit log, signed in as an administrator.
/// Not covered: a real plug or pull, a real mount of a real file system (the machine is made up), a busy drive, the unlock and the partition manager (other contracts).
#[test]
fn the_disks_contract_holds_for_the_real_disks_port() {
    use iyakki_core_api::diskmodel::DiskEngine;
    use iyakki_core_local::diskengine::LocalDiskEngine;
    use iyakki_disksx::disks_fake::machine;
    let cx = cx("conform-disks");
    let eng: Arc<dyn DiskEngine> = Arc::new(LocalDiskEngine::over(Arc::new(machine().disks())));
    let mut p = super::disks_sdk::CoreDisksPort::with_engine(&cx, eng, true);
    let log = cx.audit.path_buf();
    iyakki_ui_sdk::conformance::disks_contract(&mut p, &mut || std::fs::read_to_string(&log).unwrap_or_default());
}
