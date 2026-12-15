//! KI-8024, F-CHAT-98: the assistant of EVERY app is given the account's tools by the core's assistant host (the Chat tile, the AI IDE chat and an SDK
//! app alike), not the Chat app only. Real accounts, real services, real tool chain. Linux only: the real host facts read `/proc`.
#![cfg(target_os = "linux")]

use std::sync::Arc;

use iyakki_shell::shell::{ShellEnv, ShellPaths};

struct Host;
impl iyakki_agent::HostApi for Host {
    fn detect_env(&self) -> String {
        "test".into()
    }
    fn net_status(&self) -> String {
        "none".into()
    }
    fn run_wasm(&self, _: &str, _: &iyakki_sec::policy::Policy, _: &[u8], _: &str) -> Result<String, String> {
        Ok(String::new())
    }
    fn power_off(&self) {}
    fn reboot(&self) {}
}

#[test]
fn every_apps_assistant_gets_the_same_account_tools_and_a_tool_list() {
    let d = iyakki_agent::testdir::short("iyakki-everyapp", "a");
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("data")).unwrap();
    iyakki_compose::wire();
    let paths = ShellPaths { users: d.join("users.json").display().to_string(), audit: d.join("audit.log").display().to_string(), ai_conf: d.join("ai.conf").display().to_string(), data: d.join("data").display().to_string(), hwcheck: false, headless: true };
    let env: ShellEnv = ShellEnv::from_paths(&paths, Arc::new(Host)).expect("the environment");
    env.store.lock().unwrap().create_first_admin("admin", "test-password-1").unwrap();
    let accounts = env.store.clone();
    let policy_of: Arc<dyn Fn(&str) -> Option<iyakki_sec::policy::Policy> + Send + Sync> = Arc::new(move |u: &str| accounts.lock().ok().and_then(|s| s.get(u).map(|r| r.policy())));
    let audit: Arc<dyn iyakki_core_api::AuditSink> = Arc::new(iyakki_chatrun::apps::AuditLogSink(env.audit.clone()));
    let (_core, host) = iyakki_compose::embedded_assistant_core(&env, policy_of, audit);
    let mut lists = Vec::new();
    for app in ["chat", "ide", "sample"] {
        let t = host.account_tools("admin", app, "", "what is the AAPL share price").unwrap_or_else(|| panic!("the assistant of the app {app} got no account tools"));
        let mut names: Vec<String> = t.tools.defs().into_iter().map(|d| d.spec.name).collect();
        names.sort();
        for must in ["stock_quote", "web_search", "web_fetch", "tools_list", "skills_list", "list_clis"] {
            assert!(names.iter().any(|n| n == must), "{app}: {must} missing from {names:?}");
        }
        lists.push(names);
    }
    assert!(lists[0] == lists[1] && lists[1] == lists[2], "the apps were given different lists");
    let _ = std::fs::remove_dir_all(&d);
}
