//! Why Claude Code looked signed out after a restart: a status found before anyone signed in (HOME=/) stayed in the cache, and a
//! failure that was not "signed out" (network, slow start) was read as signed out. A fake `claude` stands in for the real one.

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::*;
use crate::wsexec::{Out, Runner, Sink};

struct Off;
impl iyakki_proxy::Upstream for Off {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
        Err("offline".into())
    }
}

fn tmp(tag: &str) -> PathBuf {
    crate::testdir::short("auth", tag)
}

/// Prints `loggedIn: true` only when it was started with the expected HOME and CLAUDE_CONFIG_DIR (the file `expect` names the
/// home); records what it was started with in `seen.log`. It never touches a real home.
fn fake(dir: &std::path::Path) -> PathBuf {
    let p = dir.join("claude");
    std::fs::write(
        &p,
        format!(
            r#"#!/bin/sh
echo "$1 HOME=$HOME CFG=$CLAUDE_CONFIG_DIR USER=$USER CWD=$(pwd) UID=$(id -u)" >> "{d}/seen.log"
case "$1" in
  --version) echo "2.1.307 (Claude Code)"; exit 0;;
  auth)
    if [ -f "{d}/expect" ] && [ "$HOME" = "$(cat {d}/expect)" ] && [ "$CLAUDE_CONFIG_DIR" = "$HOME/.claude" ]; then
      echo '{{"loggedIn":true,"authMethod":"claude.ai","subscriptionType":"pro"}}'; exit 0
    fi
    echo '{{"loggedIn":false,"authMethod":"none"}}'; exit 1;;
esac
exit 0
"#,
            d = dir.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    p
}

fn wait_idle(c: &Arc<StatusCache>) {
    std::thread::sleep(Duration::from_millis(50));
    let __wall = std::time::Instant::now();
    while __wall.elapsed() < std::time::Duration::from_secs(90) {
        if !c.busy() {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("the lookup never ended");
}

fn wait_for(c: &Arc<StatusCache>, f: impl Fn(&Status) -> bool) -> Status {
    let __wall = std::time::Instant::now();
    while __wall.elapsed() < std::time::Duration::from_secs(90) {
        if let Some(s) = c.get(CLAUDE_CODE).filter(|s| f(s)) {
            return s;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("no matching status: {:?}", c.get(CLAUDE_CODE));
}

#[test]
fn status_follows_the_sign_in_in_the_order_of_a_real_boot() {
    let dir = tmp("boot");
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let claude = fake(&bin);
    let svc = crate::services::Services::open(&dir.join("svc"), Arc::new(Off), Arc::new(Off)).unwrap();
    svc.settings.lock().unwrap().update(|s| s.agents.claude.command = claude.display().to_string()).unwrap();

    // (a) boot: nobody signed in yet, no home of the person's: the lookup looks in the process's own home and finds "sign in"
    // (this is what used to stay in the cache after the sign-in)
    let cfg = svc.agents_cfg();
    assert!(cfg.env.is_empty());
    svc.ext_status.refresh(cfg);
    wait_idle(&svc.ext_status);
    let s = svc.ext_status.get(CLAUDE_CODE).unwrap();
    assert!(s.installed && s.auth == Auth::SignedOut && s.chip == "sign in", "{s:?}");

    // (b) the person signs in: what was found is void and the lookup runs again with their home
    let user = "tester9x";
    // the answer of (a) is marked, so "void" is told from a NEW lookup that already ended: with the person's home and no `expect`
    // file yet that lookup also finds "sign in", and on a busy host it can end before the next line (KI-31300)
    svc.ext_status.set(CLAUDE_CODE, Status { installed: true, version: "old-answer".into(), auth: Auth::SignedOut, mode: Mode::Bridged, chip: "sign in".into(), fix: "f".into() });
    svc.on_login(user, "pw", false);
    assert!(svc.ext_status.get(CLAUDE_CODE).is_none_or(|s| s.version != "old-answer"), "the old answer is void");
    wait_idle(&svc.ext_status);
    let cfg = svc.agents_cfg();
    let home = cfg.env.iter().find(|(k, _)| k == "HOME").unwrap().1.clone();
    assert_eq!(cfg.env.iter().find(|(k, _)| k == "CLAUDE_CONFIG_DIR").unwrap().1, format!("{home}/.claude"));
    std::fs::write(bin.join("expect"), &home).unwrap();
    svc.ext_status.refresh(svc.agents_cfg());
    wait_idle(&svc.ext_status);
    let s = wait_for(&svc.ext_status, |s| s.auth != Auth::Unknown);
    assert!(matches!(s.auth, Auth::SignedIn(_)) && s.ready() && s.chip == "ready", "{s:?}");
    let seen = std::fs::read_to_string(bin.join("seen.log")).unwrap();
    assert!(seen.lines().any(|l| l.starts_with("auth ") && l.contains(&format!("HOME={home} CFG={home}/.claude"))), "{seen}");

    // (c) a status found while signed out (an old one) mends itself when a screen asks again
    let before = seen.lines().count();
    svc.ext_status.set(CLAUDE_CODE, Status { installed: true, version: "x".into(), auth: Auth::SignedOut, mode: Mode::Bridged, chip: "sign in".into(), fix: "f".into() });
    svc.ext_status.recheck_after(svc.agents_cfg(), CLAUDE_CODE, Duration::ZERO);
    wait_for(&svc.ext_status, |s| s.ready());
    assert!(std::fs::read_to_string(bin.join("seen.log")).unwrap().lines().count() > before);

    // a stale lookup that started for the old home is dropped, never stored after a sign-out
    svc.on_logout(user, false);
    assert!(svc.ext_status.get(CLAUDE_CODE).is_none() || svc.agents_cfg().env.is_empty());
    assert!(svc.agents_cfg().env.is_empty(), "nobody is signed in any more");
    wait_idle(&svc.ext_status);

    // (d) a chat run is started with the same home, in the same process user
    svc.on_login(user, "pw", false);
    wait_idle(&svc.ext_status);
    let cfg = svc.agents_cfg();
    let a = cfg.agent(CLAUDE_CODE).unwrap();
    let ws = dir.join("ws");
    std::fs::create_dir_all(&ws).unwrap();
    let inv = a.invocation(&Plan { workspace: &ws, prompt: "hi", system: "", model: "sonnet", resume: None, mcp_config: None, key: None, max_turns: 3, no_tools: false });
    assert!(inv.env.contains(&("HOME".into(), home.clone())) && inv.env.contains(&("CLAUDE_CONFIG_DIR".into(), format!("{home}/.claude"))), "{:?}", inv.env);
    let mut sp = proc::spawn(&["/bin/sh".into(), "-c".into(), format!("{} auth status", claude.display())], &ws, &inv.env, None, None).unwrap();
    let _ = sp.child.wait();
    let seen = std::fs::read_to_string(bin.join("seen.log")).unwrap();
    let last = seen.lines().last().unwrap();
    assert!(last.contains(&format!("HOME={home} CFG={home}/.claude")) && last.contains(&format!("CWD={}", ws.display())), "{last}");
    assert!(last.contains(&format!("UID={}", unsafe { libc::getuid() })), "a run is the same user as the lookup: {last}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_failure_that_is_not_signed_out_is_never_shown_as_sign_in() {
    let a = claude_code::ClaudeCode::new(AgentCfg::default());
    let out = |code: Option<i32>, stdout: &str, stderr: &str, timed_out: bool| Out { code, stdout: stdout.into(), stderr: stderr.into(), timed_out, ..Default::default() };
    assert_eq!(a.parse_auth(&out(Some(1), r#"{"loggedIn":false,"authMethod":"none"}"#, "", false)), Auth::SignedOut);
    assert_eq!(a.parse_auth(&out(Some(1), "", "Error: getaddrinfo ENOTFOUND api.example.test", false)), Auth::Unknown);
    assert_eq!(a.parse_auth(&out(Some(1), "", "fetch failed: network unreachable", false)), Auth::Unknown);
    assert_eq!(a.parse_auth(&out(None, "", "", true)), Auth::Unknown, "a timeout says nothing");
    assert_eq!(a.parse_auth(&out(Some(1), "", "Not logged in", false)), Auth::SignedOut);
    assert!(matches!(a.parse_auth(&out(Some(0), r#"{"loggedIn":true,"authMethod":"claude.ai"}"#, "", false)), Auth::SignedIn(_)));
}

struct Slow {
    calls: Mutex<Vec<Duration>>,
}
impl Runner for Slow {
    fn run(&self, _cwd: &std::path::Path, argv: &[String], _env: &[(String, String)], timeout: Duration, _cap: usize, _s: Option<Sink>) -> Out {
        self.calls.lock().unwrap().push(timeout);
        // the first try at each command times out (a cold start); the second answers
        let n = self.calls.lock().unwrap().len();
        if n % 2 == 1 {
            return Out { timed_out: true, ..Default::default() };
        }
        if argv.iter().any(|a| a == "--version") {
            Out { code: Some(0), stdout: "2.1.307".into(), ..Default::default() }
        } else {
            Out { code: Some(0), stdout: r#"{"loggedIn":true,"authMethod":"claude.ai"}"#.into(), ..Default::default() }
        }
    }
    fn has(&self, _: &str) -> bool {
        true
    }
}

#[test]
fn a_slow_first_start_gets_a_longer_second_try_instead_of_not_installed_or_sign_in() {
    let r = Slow { calls: Mutex::new(vec![]) };
    let a = claude_code::ClaudeCode::new(AgentCfg::default());
    let s = detect(&a, &r, &std::env::temp_dir());
    assert!(s.installed && s.ready() && matches!(s.auth, Auth::SignedIn(_)), "{s:?}");
    let c = r.calls.lock().unwrap().clone();
    assert_eq!(c.len(), 4);
    assert!(c[1] > c[0] && c[3] > c[2], "{c:?}");
}

#[test]
fn the_log_line_says_why_and_never_holds_a_token_or_an_address() {
    let r = redact(r#"{"accessToken":"sk-ant-oat01-abcdefghijklmnopqrstuvwxyz0123456789","email":"someone@example.test","loggedIn":false}"#);
    assert!(!r.contains("abcdefghijkl") && !r.contains("someone@") && r.contains("loggedIn"), "{r}");
    assert!(!redact("ghp_abcdefghijklmnop").contains("abcdefgh"));
    assert_eq!(redact("Not logged in"), "Not logged in");
    let dir = tmp("line");
    let home = dir.join("home");
    std::fs::create_dir_all(home.join(".claude")).unwrap();
    std::fs::write(home.join(".claude/.credentials.json"), "{}").unwrap();
    let env = vec![("HOME".to_string(), home.display().to_string()), ("CLAUDE_CONFIG_DIR".to_string(), home.join(".claude").display().to_string())];
    let a = claude_code::ClaudeCode::new(AgentCfg { env: env.clone(), ..Default::default() });
    let o = Out { code: Some(1), stdout: r#"{"loggedIn":false,"token":"eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9"}"#.into(), ..Default::default() };
    let l = signed_out_line(&a, &env, Some(&o));
    assert!(l.contains("claude-code") && l.contains("exit 1") && l.contains(&format!("{}/.claude/.credentials.json exists", home.display())), "{l}");
    assert!(l.contains(&format!("HOME={}", home.display())) && !l.contains("eyJhbGci"), "{l}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn copilot_with_no_home_yet_cannot_say_instead_of_signed_out() {
    let c = copilot::Copilot::new(AgentCfg { env: vec![], ..Default::default() });
    // the process's own home is `/` on the system: no answer, not "sign in" (checked through the same path the cache uses)
    if std::env::var("HOME").map_or(true, |h| h == "/" || h.is_empty()) { // home-ok: read only
        assert_eq!(c.auth_offline(), Auth::Unknown);
    }
    let dir = tmp("copilot");
    let withhome = copilot::Copilot::new(AgentCfg { env: vec![("HOME".into(), dir.display().to_string())], ..Default::default() });
    assert_eq!(withhome.auth_offline(), Auth::SignedOut, "a real home with no ~/.copilot is signed out");
    std::fs::create_dir_all(dir.join(".copilot")).unwrap();
    std::fs::write(dir.join(".copilot/config.json"), r#"{"last_logged_in_user":{"login":"octo"}}"#).unwrap();
    assert!(matches!(withhome.auth_offline(), Auth::SignedIn(_)));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn settings_cache_drops_a_lookup_that_began_for_the_old_home() {
    let c = Arc::new(StatusCache::default());
    c.set(CLAUDE_CODE, Status { installed: true, version: String::new(), auth: Auth::SignedOut, mode: Mode::Bridged, chip: "sign in".into(), fix: String::new() });
    c.invalidate();
    assert!(c.get(CLAUDE_CODE).is_none(), "after a sign-in the screens show checking…");
}

/// F-SDK-7409 (KI-3905): after the core is restarted in place nobody signs in again, so nothing looked at the agents and the cache
/// stayed empty for good. The first time a screen asks for the agent list the core looks by itself (and `recheck` also looks when
/// nothing was found yet), without the person pressing "Look again".
#[test]
fn an_empty_cache_after_an_in_place_restart_is_filled_when_a_screen_asks() {
    let dir = tmp("restart");
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let claude = fake(&bin);
    let svc = crate::services::Services::open(&dir.join("svc"), Arc::new(Off), Arc::new(Off)).unwrap();
    svc.settings.lock().unwrap().update(|s| {
        s.agents.claude.command = claude.display().to_string();
        s.agents.claude.enabled = true;
    })
    .unwrap();
    assert!(svc.ext_status.get(CLAUDE_CODE).is_none(), "a fresh core knows nothing about the agents");
    let facet = svc.extagent_facet();
    let first = facet.entries();
    assert!(first.iter().any(|e| e.chip == "checking…"), "the first answer says it is checking: {first:?}");
    let wall = std::time::Instant::now();
    while svc.ext_status.get(CLAUDE_CODE).is_none() && wall.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(20));
    }
    let s = svc.ext_status.get(CLAUDE_CODE).expect("the core looked by itself when the list was asked for");
    assert!(s.installed, "the program on disk is found: {s:?}");
    // a screen's recheck also looks when nothing was found yet (a lookup that was lost)
    let svc2 = crate::services::Services::open(&dir.join("svc2"), Arc::new(Off), Arc::new(Off)).unwrap();
    svc2.settings.lock().unwrap().update(|s| s.agents.claude.command = claude.display().to_string()).unwrap();
    svc2.ext_status.recheck_after(svc2.agents_cfg(), CLAUDE_CODE, Duration::ZERO);
    let wall = std::time::Instant::now();
    while svc2.ext_status.get(CLAUDE_CODE).is_none() && wall.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(svc2.ext_status.get(CLAUDE_CODE).is_some_and(|s| s.installed), "recheck with an empty cache looks too");
}

// ---- the status check's log lines (lane alpha.17/signin-picker-logs, KI-9060) -------------------------------------------------------------------

const FAKE_SECRET: &str = "sk-ant-oat01-FAKE-SECRET-DO-NOT-LOG-0123456789";

fn check_lines(home: &std::path::Path) -> Vec<String> {
    iyakki_shared::extagent::signlog::recent().into_iter().filter(|l| l.contains("auth check") && l.contains(&format!("HOME={}", home.display()))).collect()
}

#[test]
fn a_signed_out_check_repeated_many_times_logs_once_and_again_only_when_the_result_changes() {
    let dir = tmp("logonce");
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let claude = fake(&bin);
    let home = dir.join("home");
    std::fs::create_dir_all(home.join(".claude")).unwrap();
    std::fs::write(home.join(".claude/.claude.json"), "{}").unwrap();
    let env = vec![("HOME".to_string(), home.display().to_string()), ("CLAUDE_CONFIG_DIR".to_string(), home.join(".claude").display().to_string())];
    let a = claude_code::ClaudeCode::new(AgentCfg { command: claude.display().to_string(), env, ..Default::default() });
    for _ in 0..30 {
        let s = detect(&a, &crate::wsexec::System, &dir);
        assert!(s.installed && s.auth == Auth::SignedOut);
    }
    let l = check_lines(&home);
    assert_eq!(l.len(), 1, "thirty identical checks are one line: {l:?}");
    assert!(l[0].contains("state=sign_in_needed decided_by=program_status exit=1"), "{}", l[0]);
    assert!(l[0].contains(&format!("{}/.claude/.credentials.json missing (not counted)", home.display())), "{}", l[0]);
    assert!(l[0].contains("config_dir_files=[.claude.json size=2 mode="), "{}", l[0]);
    assert!(l[0].contains("env_from=person's home"), "{}", l[0]);
    // the login file appears (a fake token in it): the picture changed, so one more line, naming the file's size and mode and never its contents
    std::fs::write(home.join(".claude/.credentials.json"), FAKE_SECRET).unwrap();
    std::fs::set_permissions(home.join(".claude/.credentials.json"), std::fs::Permissions::from_mode(0o600)).unwrap();
    for _ in 0..10 {
        detect(&a, &crate::wsexec::System, &dir);
    }
    let l = check_lines(&home);
    assert_eq!(l.len(), 2, "{l:?}");
    assert!(l[1].contains(&format!(".credentials.json size={} mode=0600", FAKE_SECRET.len())) && l[1].contains("(counted: "), "{}", l[1]);
    for line in &l {
        for bad in ["sk-", "eyJ", "Bearer", "FAKE-SECRET", "ghp_"] {
            assert!(!line.contains(bad), "`{bad}` in {line}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_check_with_no_home_handed_over_says_so_which_is_the_ki_9060_shape() {
    let dir = tmp("logprocess");
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let claude = fake(&bin);
    // the core had no person bound: no HOME in the environment, so the process's own home is used
    let a = claude_code::ClaudeCode::new(AgentCfg { command: claude.display().to_string(), env: vec![], ..Default::default() });
    let s = detect(&a, &crate::wsexec::System, &dir);
    assert!(s.installed);
    let l: Vec<String> = iyakki_shared::extagent::signlog::recent().into_iter().filter(|l| l.contains("auth check") && l.contains("env_from=process")).collect();
    assert!(!l.is_empty(), "{:?}", iyakki_shared::extagent::signlog::recent());
    assert!(l.last().unwrap().contains("HOME=(process: ") && l.last().unwrap().contains("nobody is bound to the core yet"), "{l:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- KI-37000 (HP, pack 1216m, 2026-12-17): signed in, yet Chat said `Claude Code: sign in` with `HOME=/` in every check -------------------------------

/// A status look asked from a screen program crosses the connection as JSON, and the fields the person's home and vault login travel in are never
/// serialised (they are not saved settings). The core looked with the process's own environment (`HOME=/`) and recorded "signed out".
fn as_the_screen_program_sends_it(cfg: &AgentsCfg) -> AgentsCfg {
    serde_json::from_value(serde_json::to_value(cfg).unwrap()).unwrap()
}

fn done_in(cache: &Arc<StatusCache>, cfg: AgentsCfg) -> Status {
    let (tx, rx) = std::sync::mpsc::channel();
    cache.refresh_one(cfg, CLAUDE_CODE, Some(Box::new(move |s: &Status| drop(tx.send(s.clone())))));
    rx.recv_timeout(Duration::from_secs(60)).expect("the look ended")
}

#[test]
fn a_look_asked_from_the_screen_program_is_made_in_the_signed_in_persons_home_not_the_cores() {
    use iyakki_agent_api::ServicesHandle;
    let dir = tmp("wire");
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let claude = fake(&bin);
    let svc = crate::services::Services::open(&dir.join("svc"), Arc::new(Off), Arc::new(Off)).unwrap();
    svc.settings.lock().unwrap().update(|s| s.agents.claude.command = claude.display().to_string()).unwrap();
    svc.on_login("tester9w", "pw", false);
    wait_idle(&svc.ext_status);
    let home = svc.agents_cfg().env.iter().find(|(k, _)| k == "HOME").unwrap().1.clone();
    std::fs::write(bin.join("expect"), &home).unwrap();
    // what the screen program holds and sends back after "agent.login.finish": the cfg without the skipped fields
    let sent = as_the_screen_program_sends_it(&svc.agents_cfg());
    assert!(sent.env.is_empty(), "the wire drops the home (the fault's precondition)");
    let handle: &dyn ServicesHandle = &*svc;
    // the answer found at sign-in (before the login file existed) is the old one: forget it, as the finish of a login does
    handle.ext_status().invalidate();
    handle.ext_status().refresh_one(sent.clone(), CLAUDE_CODE);
    let s = wait_for(&svc.ext_status, |s| s.auth != Auth::Unknown);
    assert!(s.ready() && matches!(s.auth, Auth::SignedIn(_)), "looked in the person's home: {s:?}");
    // the chooser's recheck and a full refresh from the screen program give the same answer
    handle.ext_status().invalidate();
    handle.ext_status().recheck_after(sent.clone(), CLAUDE_CODE, Duration::ZERO);
    let s = wait_for(&svc.ext_status, |s| s.auth != Auth::Unknown);
    assert!(s.ready(), "{s:?}");
    handle.ext_status().refresh(sent);
    wait_idle(&svc.ext_status);
    assert!(svc.ext_status.get(CLAUDE_CODE).unwrap().ready());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_look_made_while_nobody_is_bound_never_replaces_the_answer_found_for_a_person() {
    let dir = tmp("unbound");
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let claude = fake(&bin);
    let home = dir.join("person");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(bin.join("expect"), home.display().to_string()).unwrap();
    let mut cfg = AgentsCfg::default();
    cfg.claude.command = claude.display().to_string();
    cfg.claude.enabled = true;
    cfg.env = vec![("HOME".into(), home.display().to_string()), ("CLAUDE_CONFIG_DIR".into(), format!("{}/.claude", home.display()))];
    let cache = Arc::new(StatusCache::default());
    assert!(done_in(&cache, cfg.clone()).ready(), "found for the person");
    // the core's own look (no home handed over, process environment): says nothing about the person
    let mut nobody = cfg.clone();
    nobody.env.clear();
    nobody.unbound = true;
    let _ = done_in(&cache, nobody.clone());
    assert!(matches!(cache.get(CLAUDE_CODE).unwrap().auth, Auth::SignedIn(_)), "the person's answer stays: {:?}", cache.get(CLAUDE_CODE));
    // with nothing known yet the unbound look is stored (nobody is signed in: that is the truth)
    let fresh = Arc::new(StatusCache::default());
    let _ = done_in(&fresh, nobody);
    assert_eq!(fresh.get(CLAUDE_CODE).unwrap().auth, Auth::SignedOut, "{:?}", fresh.get(CLAUDE_CODE));
    // signing in or out forgets the mark: the next look may replace the answer
    cache.invalidate();
    assert!(cache.get(CLAUDE_CODE).is_none());
    let _ = std::fs::remove_dir_all(&dir);
}
