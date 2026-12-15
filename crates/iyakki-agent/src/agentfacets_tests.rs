//! The real implementation of the hand-written facets (F-SPLIT-03): `AgentApiImpl` answers from this crate.

use std::path::{Path, PathBuf};
use std::time::Duration;

use iyakki_agent_api::AgentFacets;
use iyakki_shared::workspace::LockState;

use crate::agentapi_gen::AgentApiImpl;

fn tmp(tag: &str) -> PathBuf {
    let d = std::fs::canonicalize(std::env::temp_dir()).unwrap().join(format!("iyakki-facets-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn the_real_exec_facet_starts_programs_with_the_agents_runner() {
    let a = AgentApiImpl;
    assert!(a.exec().on_path("sh"));
    assert!(!a.exec().on_path("no-such-program-xyz"));
    let o = a.exec().run_argv(&std::env::temp_dir(), &["echo".into(), "hi".into()], &[], Duration::from_secs(5), 1000);
    assert!(o.ok() && o.stdout == "hi\n", "{o:?}");
    let r = a.exec().system();
    assert!(r.has("sh"));
}

#[test]
fn the_real_lock_facet_keeps_a_workspace_to_one_window() {
    let a = AgentApiImpl;
    let root = tmp("lock");
    let now = 1_000_000u64;
    assert_eq!(a.workspace_locks().acquire(&root, "ann", "s1", now), LockState::Mine);
    assert!(a.workspace_locks().live(&root, now).is_some());
    match a.workspace_locks().acquire(&root, "bob", "s2", now + 5) {
        LockState::Held(l) => assert_eq!(l.session, "s1"),
        s => panic!("{s:?}"),
    }
    assert!(!a.workspace_locks().refresh(&root, "bob", "s2", now + 6), "s1 holds it");
    a.workspace_locks().take_over(&root, "bob", "s2", now + 7);
    assert!(a.workspace_locks().refresh(&root, "bob", "s2", now + 8));
    assert!(!a.workspace_locks().refresh(&root, "ann", "s1", now + 9), "s2 took it over");
}

#[test]
fn the_real_developer_mode_facet_is_quiet_on_a_machine_that_never_used_it() {
    let a = AgentApiImpl;
    let data = tmp("dev");
    let d = a.devmode();
    assert!(!d.is_on(&data));
    assert_eq!(d.top_sign(&data), None);
    assert!(!d.update_interrupted(&data) && !d.update_fell_back(&data));
    assert!(d.shell_pending(&data).is_empty() && d.take_open(&data).is_empty() && d.take_input(&data).is_empty());
    assert_eq!(d.update_interrupted_text(&data), None);
    let _ = Path::new("");
}

/// Owner 2026-12-08: the top sign says what the paired computers may do (APP DEV, OS DEV, or custom), through the real facet and engine.
#[test]
fn the_top_sign_and_the_status_say_what_access_the_paired_computers_hold() {
    use crate::devmode::DevMode;
    use iyakki_sec::policy::Role;
    let a = AgentApiImpl;
    let data = tmp("devsign");
    let d = a.devmode();
    let adm = Role::Admin.template();
    let dm = DevMode::open(&data);
    dm.enable(&adm, "root", 0).unwrap();
    assert_eq!(d.top_sign(&data).as_deref(), Some("DEV"), "nobody paired");
    let pair = |name: &str| {
        let p = dm.start_pairing(&adm, "root").unwrap();
        let k = crate::pkg::new_signing_key().unwrap();
        let hex = crate::pkg::public_key_hex(&k);
        let fp = "AB:CD";
        let proof = crate::devmode::auth::pair_proof(&crate::devmode::auth::pair_key(&p.code, fp).unwrap(), fp, &hex, name);
        dm.complete_pairing(fp, name, &hex, &proof).unwrap();
    };
    pair("laptop");
    assert_eq!(d.top_sign(&data).as_deref(), Some("APP DEV"), "a new pairing holds install only");
    for s in ["debug", "files", "input"] {
        dm.set_scope(&adm, "root", "laptop", crate::devmode::scopes::Scope::parse(s).unwrap(), true).unwrap();
    }
    assert_eq!(d.top_sign(&data).as_deref(), Some("APP DEV"));
    dm.start_pairing(&adm, "root").unwrap();
    assert_eq!(d.top_sign(&data).as_deref(), Some("APP DEV \u{00b7} pairing"));
    dm.set_scope(&adm, "root", "laptop", crate::devmode::scopes::Scope::Update, true).unwrap();
    assert_eq!(d.top_sign(&data).as_deref(), Some("OS DEV \u{00b7} pairing"));
    assert_eq!(crate::devmode::indicator(&data).as_deref(), Some("OS DEV \u{00b7} pairing"));
    assert!(dm.status_text().contains("OS DEV"), "the chat status says the same: {}", dm.status_text());
    dm.set_scope(&adm, "root", "laptop", crate::devmode::scopes::Scope::Update, false).unwrap();
    dm.set_scope(&adm, "root", "laptop", crate::devmode::scopes::Scope::Config, true).unwrap();
    assert_eq!(d.top_sign(&data).as_deref(), Some("DEV \u{00b7} custom \u{00b7} pairing"));
    let _ = std::fs::remove_dir_all(&data);
}
