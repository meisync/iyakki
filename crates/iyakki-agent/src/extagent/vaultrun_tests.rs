//! KI-3938 through the real core services: a Claude Code login that lives in the person's vault is the status, every run gets a private config
//! folder with the credential (never the home folder), a refreshed credential goes back to the vault, the folder is gone after the run, a locked
//! vault stops the start in words, and no token reaches an audit line or a failure. A fake `claude` script stands in for the program; every
//! token here is a recognisable fake.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_agent_api::ExtRunSpec;
use iyakki_extagentx::vaultlogin::{CLAUDE_VAULT, CRED_FILE};
use serde_json::Value;

use super::*;
use crate::agent::{RunEvent, RunLimits, ToolDef, Tools};

const FAKE_CRED: &str = r#"{"claudeAiOauth":{"accessToken":"FAKE-ACCESS-TOKEN-0123456789","refreshToken":"FAKE-REFRESH-TOKEN-9876543210"}}"#;
const FAKE_NEW: &str = r#"{"claudeAiOauth":{"accessToken":"FAKE-ACCESS-TOKEN-REFRESHED-zz","refreshToken":"FAKE-REFRESH-TOKEN-9876543210"}}"#;

struct Off;
impl iyakki_proxy::Upstream for Off {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
        Err("offline".into())
    }
}

struct NoTools;
impl Tools for NoTools {
    fn defs(&self) -> Vec<ToolDef> {
        vec![]
    }
    fn call(&self, _name: &str, _args: &Value) -> Result<String, String> {
        Err("none".into())
    }
    fn describe(&self, _name: &str, _args: &Value) -> String {
        String::new()
    }
}

fn tmp(tag: &str) -> PathBuf {
    super::fake::tmp(tag)
}

/// A `claude` that records the folder it was given as its config folder, what it found in it and the modes, then refreshes the credential.
fn claude_script(dir: &Path) -> PathBuf {
    super::fake::script(
        dir,
        "claude",
        r#"#!/bin/sh
D="__DIR__"
case "$1" in
  --version) echo "2.1.999 (Claude Code)"; exit 0;;
  auth) echo '{"loggedIn":false,"authMethod":"none"}'; exit 1;;
esac
echo "$CLAUDE_CONFIG_DIR" > "$D/cfg.txt"
echo "$HOME" > "$D/home.txt"
cat "$CLAUDE_CONFIG_DIR/.credentials.json" > "$D/cred-seen.txt" 2>/dev/null
(stat -c %a "$CLAUDE_CONFIG_DIR" "$CLAUDE_CONFIG_DIR/.credentials.json" 2>/dev/null || stat -f %Lp "$CLAUDE_CONFIG_DIR" "$CLAUDE_CONFIG_DIR/.credentials.json" 2>/dev/null) > "$D/modes.txt"
cat "$CLAUDE_CONFIG_DIR/settings.json" > "$D/settings-seen.txt" 2>/dev/null
if [ -f "$D/refresh" ]; then cat "$D/refresh" > "$CLAUDE_CONFIG_DIR/.credentials.json"; fi
echo '{"type":"system","subtype":"init","session_id":"s1","model":"m"}'
echo '{"type":"result","subtype":"success","is_error":false,"result":"ok","session_id":"s1","total_cost_usd":0,"usage":{"input_tokens":1,"output_tokens":1}}'
"#,
    )
}

struct Rig {
    dir: PathBuf,
    bin: PathBuf,
    svc: Arc<crate::services::Services>,
    user: &'static str,
    home: PathBuf,
    audit: Arc<Mutex<Vec<String>>>,
}

fn open(dir: &Path, bin: &Path) -> Arc<crate::services::Services> {
    let svc = crate::services::Services::open(&dir.join("svc"), Arc::new(Off), Arc::new(Off)).unwrap();
    svc.settings.lock().unwrap().update(|s| {
        s.agents.claude.command = bin.join("claude").display().to_string();
        s.agents.claude.enabled = true;
    })
    .unwrap();
    svc
}

fn rig(tag: &str) -> Rig {
    let dir = tmp(tag);
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    claude_script(&bin);
    let svc = open(&dir, &bin);
    let user = "tester9v";
    svc.on_login(user, "pw", false);
    let home = PathBuf::from(&svc.agents_cfg().env.iter().find(|(k, _)| k == "HOME").unwrap().1);
    // never the real home of whoever runs the tests: every file written here is a fake in the test's own folder
    assert!(home.starts_with(&dir), "the test home must be inside the test folder: {home:?}");
    Rig { dir, bin, svc, user, home, audit: Default::default() }
}

impl Rig {
    fn run(&self, svc: &Arc<crate::services::Services>) -> Vec<RunEvent> {
        self.run_as(svc, CLAUDE_CODE)
    }
    fn run_as(&self, svc: &Arc<crate::services::Services>, agent: &str) -> Vec<RunEvent> {
        let ws = self.dir.join("ws");
        std::fs::create_dir_all(&ws).unwrap();
        let audit = self.audit.clone();
        let spec = ExtRunSpec {
            agent: agent.into(),
            workspace: ws,
            prompt: "hello".into(),
            system: Arc::new(String::new),
            model: String::new(),
            resume: None,
            tools: Arc::new(NoTools),
            limits: RunLimits { approval_timeout: Duration::from_secs(5), max_seconds: 30, ..Default::default() },
            allow_auto: false,
            key: None,
            audit: Arc::new(move |k, d| audit.lock().unwrap().push(format!("{k} {d}"))),
            exe: PathBuf::from("/nonexistent/iyakki"),
            on_session: Arc::new(|_| {}),
            on_usage: Arc::new(|_, _, _, _| {}),
            no_tools: false,
            fresh_prompt: None,
        };
        let h = svc.extagent_facet().start(spec);
        let mut v = vec![];
        while let Ok(e) = h.events.recv_timeout(Duration::from_secs(20)) {
            let end = matches!(e, RunEvent::Final { .. } | RunEvent::Failed { .. } | RunEvent::Stopped { .. });
            v.push(e);
            if end {
                return v;
            }
        }
        panic!("the run never ended: {v:?}");
    }
    fn seen(&self, f: &str) -> String {
        std::fs::read_to_string(self.bin.join(f)).unwrap_or_default()
    }
    fn plain_file(&self) -> PathBuf {
        self.home.join(".claude").join(CRED_FILE)
    }
}

fn wait_gone(p: &Path) {
    iyakki_testkit::wait_until(iyakki_testkit::BUDGET, || !p.exists());
}

#[test]
fn a_claude_login_in_the_vault_is_the_status_and_a_run_gets_a_private_folder_and_a_refresh_goes_back() {
    let r = rig("vrun");
    r.svc.user_set(r.user, CLAUDE_VAULT, FAKE_CRED).unwrap();
    std::fs::write(r.bin.join("refresh"), FAKE_NEW).unwrap();
    std::fs::create_dir_all(r.home.join(".claude")).unwrap();
    std::fs::write(r.home.join(".claude/settings.json"), "{\"theme\":\"dark\"}").unwrap();
    // the status: the fake program says "signed out", the vault says signed in
    r.svc.ext_status.refresh(r.svc.agents_cfg());
    iyakki_testkit::wait_until(iyakki_testkit::BUDGET, || r.svc.ext_status.get(CLAUDE_CODE).is_some_and(|s| matches!(s.auth, Auth::SignedIn(_))));
    let s = r.svc.ext_status.get(CLAUDE_CODE).unwrap();
    assert!(s.ready(), "{s:?}");
    // a run
    let ev = r.run(&r.svc);
    assert!(matches!(ev.last(), Some(RunEvent::Final { .. })), "{ev:?}");
    let cfg_dir = PathBuf::from(r.seen("cfg.txt").trim());
    assert!(cfg_dir.starts_with(crate::extagent::vaultcred::run_root()), "{cfg_dir:?}");
    assert_ne!(cfg_dir, r.home.join(".claude"), "not the home folder");
    assert_eq!(r.seen("cred-seen.txt"), FAKE_CRED, "the program saw the vault's credential");
    assert_eq!(r.seen("modes.txt").split_whitespace().collect::<Vec<_>>(), ["700", "600"]);
    assert_eq!(r.seen("settings-seen.txt"), "{\"theme\":\"dark\"}", "the person's other Claude Code files are reached");
    wait_gone(&cfg_dir);
    // the refreshed credential is in the vault, and there is no plain file in the home
    iyakki_testkit::wait_until(iyakki_testkit::BUDGET, || &*r.svc.user_get(r.user, CLAUDE_VAULT).unwrap() == FAKE_NEW);
    assert_eq!(&*r.svc.user_get(r.user, CLAUDE_VAULT).unwrap(), FAKE_NEW);
    assert!(!r.plain_file().exists());
    // no token in any audit line or event text
    let everything = format!("{:?} {:?}", r.audit.lock().unwrap(), ev);
    assert!(!everything.contains("FAKE-"), "{everything}");
}

#[test]
fn a_locked_vault_stops_the_start_in_words_and_the_program_is_never_started() {
    let r = rig("vlock");
    r.svc.user_set(r.user, CLAUDE_VAULT, FAKE_CRED).unwrap();
    // a second core over the same data folder: the vault is locked (a resume without the password)
    let again = open(&r.dir, &r.bin);
    again.on_resume(r.user, false);
    let ev = r.run(&again);
    let said = ev.iter().find_map(|e| if let RunEvent::Failed { error } = e { Some(error.clone()) } else { None }).expect("a failure");
    assert!(said.contains("unlock the vault: sign in with your password"), "{said}");
    assert!(!said.contains("FAKE-"));
    assert!(r.seen("cfg.txt").is_empty(), "the program was not started with a half login");
    let st = again.agents_cfg();
    assert!(st.vault_locked);
}

#[test]
fn a_plain_login_not_yet_moved_still_runs_the_old_way() {
    let r = rig("vplain");
    std::fs::create_dir_all(r.home.join(".claude")).unwrap();
    std::fs::write(r.plain_file(), FAKE_CRED).unwrap();
    std::fs::set_permissions(r.plain_file(), std::fs::Permissions::from_mode(0o600)).unwrap();
    let ev = r.run(&r.svc);
    assert!(matches!(ev.last(), Some(RunEvent::Final { .. })), "{ev:?}");
    assert_eq!(PathBuf::from(r.seen("cfg.txt").trim()), r.home.join(".claude"));
    assert!(r.plain_file().exists(), "nothing moved without the person's yes");
}

// Seen on the real Lenovo: the person was bound to the screen program by a resume after the core had started again, so the core's person was
// empty, the status check ran with HOME=/ and said "not signed in" while the login file sat in the person's home folder.
#[test]
fn a_person_bound_to_the_screen_program_gives_the_agents_their_home_when_the_core_knows_nobody() {
    let dir = tmp("bound");
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    claude_script(&bin);
    let svc = open(&dir, &bin);
    assert!(svc.agents_cfg().env.is_empty(), "nobody known: no home for the agents");
    svc.note_person_bound("tester9b");
    let home_of = |s: &Arc<crate::services::Services>| s.agents_cfg().env.iter().find(|(k, _)| k == "HOME").map(|(_, v)| v.clone());
    let home = home_of(&svc).expect("the bound person's home");
    assert!(home.starts_with(&dir.display().to_string()), "inside the test folder: {home}");
    assert!(home.contains("tester9b"), "the person's own home: {home}");
    // a person already known is never replaced by another bind (two people at once: the first stays)
    svc.note_person_bound("someone-else");
    assert_eq!(home_of(&svc), Some(home), "the known person stays");
}

// F-SDK-9573b: the terminal tile path. `claude` typed in the full terminal is the installed program of the tool manager (`Services::clis`); the
// terminal gives it the private run folder of the vaulted login (never the person's `.claude`), and the folder is gone and the refreshed
// credential is in the vault when the command ends.
fn typed_in_the_terminal(r: &Rig, line: &str) -> String {
    let (admin, host) = (iyakki_sec::policy::Role::Admin.template(), Arc::new(crate::cli::tests::MockHost::default()));
    let mut cli = crate::cli::Cli::new(r.user, admin, host).with_services(r.svc.clone());
    let _ = cli.exec(&format!("cd {}", r.dir.display()));
    cli.exec(line).text
}

fn install_the_fake_claude(r: &Rig) {
    let script = std::fs::read_to_string(r.bin.join("claude")).unwrap().replace("__DIR__", &r.bin.display().to_string());
    crate::clis::write_fake_installed_as(&r.svc.clis, "claude-code", "claude", &script);
    assert!(r.svc.clis.extras().iter().any(|x| x.name == "claude"), "the tool manager lists claude");
}

#[test]
fn claude_typed_in_the_terminal_gets_the_private_run_folder_of_the_vaulted_login_and_the_refresh_goes_back() {
    let r = rig("vterm");
    r.svc.user_set(r.user, CLAUDE_VAULT, FAKE_CRED).unwrap();
    std::fs::write(r.bin.join("refresh"), FAKE_NEW).unwrap();
    install_the_fake_claude(&r);
    let said = typed_in_the_terminal(&r, "claude hello");
    assert!(said.contains("\"type\":\"result\""), "the program ran: {said}");
    let cfg_dir = PathBuf::from(r.seen("cfg.txt").trim());
    assert!(cfg_dir.starts_with(crate::extagent::vaultcred::run_root()), "{cfg_dir:?}");
    assert_ne!(cfg_dir, r.home.join(".claude"), "not the home folder");
    assert_eq!(r.seen("cred-seen.txt"), FAKE_CRED);
    assert_eq!(r.seen("modes.txt").split_whitespace().collect::<Vec<_>>(), ["700", "600"]);
    wait_gone(&cfg_dir);
    iyakki_testkit::wait_until(iyakki_testkit::BUDGET, || &*r.svc.user_get(r.user, CLAUDE_VAULT).unwrap() == FAKE_NEW);
    assert!(!r.plain_file().exists(), "no plain credential file appears in the home");
    assert!(!said.contains("FAKE-"), "no token in what the terminal shows");
}

#[test]
fn claude_typed_in_the_terminal_with_a_locked_vault_says_so_and_never_starts() {
    let r = rig("vtermlock");
    r.svc.user_set(r.user, CLAUDE_VAULT, FAKE_CRED).unwrap();
    install_the_fake_claude(&r);
    let again = open(&r.dir, &r.bin);
    again.on_resume(r.user, false);
    crate::clis::write_fake_installed_as(&again.clis, "claude-code", "claude", &std::fs::read_to_string(r.bin.join("claude")).unwrap().replace("__DIR__", &r.bin.display().to_string()));
    let (admin, host) = (iyakki_sec::policy::Role::Admin.template(), Arc::new(crate::cli::tests::MockHost::default()));
    let mut cli = crate::cli::Cli::new(r.user, admin, host).with_services(again);
    let _ = cli.exec(&format!("cd {}", r.dir.display()));
    let said = cli.exec("claude hello").text;
    assert!(said.contains("unlock the vault"), "{said}");
    assert!(r.seen("cfg.txt").is_empty(), "the program was not started");
}

#[test]
fn claude_typed_in_the_terminal_with_no_vaulted_login_runs_as_before() {
    let r = rig("vtermplain");
    install_the_fake_claude(&r);
    let said = typed_in_the_terminal(&r, "claude hello");
    assert!(said.contains("\"type\":\"result\""), "{said}");
    assert_eq!(r.seen("cfg.txt").trim(), "", "the old way: no private folder is set (the program uses HOME/.claude of the person)");
}

const ACCOUNT_CRED: &str = r#"{"claudeAiOauth":{"accessToken":"FAKE-WORK-ACCESS-0123456789","refreshToken":"FAKE-WORK-REFRESH-9876543210"}}"#;
const ACCOUNT_NEW: &str = r#"{"claudeAiOauth":{"accessToken":"FAKE-WORK-ACCESS-REFRESHED-zz","refreshToken":"FAKE-WORK-REFRESH-9876543210"}}"#;

/// F-SDK-9955a (test first): a chat run of the account `claude-code@work` uses THAT account's login (its own vault entry), its own home and Claude Code folder (settings linked in), and a refreshed
/// credential goes back to the account's entry and never to the default account's. An account that was never added is refused in words and the program is not started.
#[test]
fn a_run_of_an_account_uses_the_accounts_own_login_home_and_vault_entry() {
    let r = rig("vacct");
    r.svc.user_set(r.user, CLAUDE_VAULT, FAKE_CRED).unwrap();
    r.svc.user_set(r.user, "cloud/agents/claude-code/work", ACCOUNT_CRED).unwrap();
    r.svc.user_set(r.user, iyakki_extagentx::agentaccounts::INDEX_ENTRY, r#"{"accounts":[["claude-code","work"]],"default":"claude-code"}"#).unwrap();
    let acc_home = r.home.join(".iyakki/agents/claude-code/work");
    std::fs::create_dir_all(acc_home.join(".claude")).unwrap();
    std::fs::write(acc_home.join(".claude/settings.json"), "{\"theme\":\"work\"}").unwrap();
    std::fs::write(r.bin.join("refresh"), ACCOUNT_NEW).unwrap();
    let ev = r.run_as(&r.svc, "claude-code@work");
    assert!(matches!(ev.last(), Some(RunEvent::Final { .. })), "{ev:?}");
    assert_eq!(r.seen("cred-seen.txt"), ACCOUNT_CRED, "the account's login, not the default's");
    assert_eq!(r.seen("settings-seen.txt"), "{\"theme\":\"work\"}", "the account's own Claude Code files");
    assert_eq!(r.seen("home.txt").trim(), acc_home.display().to_string(), "the account's own home");
    let cfg_dir = PathBuf::from(r.seen("cfg.txt").trim());
    assert!(cfg_dir.starts_with(crate::extagent::vaultcred::run_root()), "{cfg_dir:?}");
    wait_gone(&cfg_dir);
    iyakki_testkit::wait_until(iyakki_testkit::BUDGET, || &*r.svc.user_get(r.user, "cloud/agents/claude-code/work").unwrap() == ACCOUNT_NEW);
    assert_eq!(&*r.svc.user_get(r.user, CLAUDE_VAULT).unwrap(), FAKE_CRED, "the default account's login is untouched");
    let everything = format!("{:?} {:?}", r.audit.lock().unwrap(), ev);
    assert!(!everything.contains("FAKE-"), "{everything}");
    assert!(everything.contains("claude-code@work") || everything.contains("Claude Code"), "{everything}");
}

#[test]
fn a_run_of_an_account_that_was_never_added_is_refused_in_words_and_starts_nothing() {
    let r = rig("vnoacct");
    r.svc.user_set(r.user, CLAUDE_VAULT, FAKE_CRED).unwrap();
    let ev = r.run_as(&r.svc, "claude-code@nobody");
    let said = ev.iter().find_map(|e| if let RunEvent::Failed { error } = e { Some(error.clone()) } else { None }).expect("a failure");
    assert!(said.contains("no account nobody"), "{said}");
    assert!(r.seen("cfg.txt").is_empty(), "the program was not started");
}

fn last_event(h: &iyakki_shared::agent::RunHandle) -> Option<iyakki_shared::agent::RunEvent> {
    let mut last = None;
    while let Ok(e) = h.events.recv_timeout(std::time::Duration::from_secs(20)) {
        let end = matches!(e, iyakki_shared::agent::RunEvent::Final { .. } | iyakki_shared::agent::RunEvent::Failed { .. } | iyakki_shared::agent::RunEvent::Stopped { .. });
        last = Some(e);
        if end {
            break;
        }
    }
    last
}

/// KI-8027 (test first): the core starts a run without tools from plain data (what the UI program sends for a story): the agent is started and its
/// answer comes back; a key named in the agent's settings that the vault cannot give is said in words and the program is not started.
#[test]
fn a_story_run_from_plain_data_starts_the_agent_in_the_core_and_a_missing_key_is_said_in_words() {
    use iyakki_agent_api::{ExtAgentFacet, PlainRunReq};
    use iyakki_shared::agent::RunEvent;
    let r = rig("plainstory");
    let req = PlainRunReq { agent: "claude-code".into(), workspace: r.dir.clone(), prompt: "a fox".into(), system: "write a story".into(), model: String::new(), resume: None, max_steps: 1, max_seconds: 60 };
    let f = r.svc.extagent_facet();
    assert_eq!(last_event(&f.start_plain(req.clone())), Some(RunEvent::Final { text: "ok".into() }), "the fake program ran and answered");
    r.svc.settings.lock().unwrap().update(|s| s.agents.claude.key_ref = "vault:no-such-key".into()).unwrap();
    let _ = std::fs::remove_file(r.bin.join("cfg.txt"));
    match last_event(&f.start_plain(req)) {
        Some(RunEvent::Failed { error }) => assert!(error.contains("API key of this agent") && error.contains("vault"), "{error}"),
        other => panic!("a key the vault cannot give must fail the run in words: {other:?}"),
    }
    assert!(r.seen("cfg.txt").is_empty(), "the program was not started");
}
