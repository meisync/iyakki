//! The real implementation of the hand-written facets of `iyakki-agent-api` (F-SPLIT-03): `AgentApiImpl` answers them from this crate.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use iyakki_agent_api::{AgentFacets, DevModeFacet, ExecFacet, WorkspaceLocks};
use iyakki_sec::policy::Policy;
use iyakki_shared::devmode::grants::ShellRequest;
use iyakki_shared::devmode::input::InputEv;
use iyakki_shared::workspace::{LockInfo, LockState};
use iyakki_shared::wsexec::{Out, Runner};

use crate::agentapi_gen::AgentApiImpl;

pub struct RealExec;

impl ExecFacet for RealExec {
    fn system(&self) -> Arc<dyn Runner> {
        Arc::new(crate::wsexec::System)
    }
    fn run_argv(&self, cwd: &Path, argv: &[String], env: &[(String, String)], timeout: Duration, cap: usize) -> Out {
        crate::wsexec::run_argv(cwd, argv, env, timeout, cap)
    }
    fn on_path(&self, name: &str) -> bool {
        crate::wsexec::on_path(name)
    }
    fn git_init(&self, dir: &Path) -> Result<(), String> {
        crate::wsexec::git_init(dir)
    }
    fn cluster_guard(&self, program: &str, args: &[String]) -> Result<(), String> {
        crate::devcluster::guard(program, args)
    }
}

pub struct RealLocks;

impl WorkspaceLocks for RealLocks {
    fn acquire(&self, root: &Path, user: &str, session: &str, now: u64) -> LockState {
        crate::workspace::acquire_lock(root, user, session, now)
    }
    fn refresh(&self, root: &Path, user: &str, session: &str, now: u64) -> bool {
        crate::workspace::refresh_lock(root, user, session, now)
    }
    fn take_over(&self, root: &Path, user: &str, session: &str, now: u64) {
        crate::workspace::take_over_lock(root, user, session, now)
    }
    fn live(&self, root: &Path, now: u64) -> Option<LockInfo> {
        crate::workspace::lock_live(root, now)
    }
    fn release(&self, root: &Path, session: &str) {
        crate::workspace::release_lock(root, session)
    }
}

/// F-MOB-07a: the signed offer as the Settings page shows it: the link, the first digits of the key and of the certificate (groups of four) and the minutes.
pub(crate) fn offer_parts(data: &Path, user: &str, now: i64, urls: &[String], pin: Option<&str>) -> Result<(String, String, String, u32), String> {
    if !crate::clientlink::enabled(data) {
        return Err("Client connections are off: switch them on in Settings, Remote access, first.".into());
    }
    let m = crate::clientmedia::mobile_offer::make(data, user, now, &iyakki_shared::devname::label(data), urls, pin, &[])?;
    let group = |s: &str| s.chars().collect::<Vec<_>>().chunks(4).map(|c| c.iter().collect::<String>()).collect::<Vec<_>>().join(" ");
    let fp: String = pin.unwrap_or("").chars().filter(|c| c.is_ascii_hexdigit()).take(8).collect::<String>().to_lowercase();
    Ok((m.link, group(&m.key_start), group(&fp), (iyakki_shared::clientlink::TOKEN_TTL_SECS / 60).max(1) as u32))
}

pub struct RealDevMode;

impl DevModeFacet for RealDevMode {
    fn is_on(&self, data: &Path) -> bool {
        crate::devmode::is_on(data)
    }
    fn top_sign(&self, data: &Path) -> Option<String> {
        if crate::devmode::update::interrupted(data).is_some() {
            return Some("UPDATE INTERRUPTED \u{00b7} choose \"previous version\" at boot".to_string());
        }
        let d = crate::devmode::DevMode::open(data);
        d.is_on().then(|| match d.shell_banner() {
            Some(b) => format!("DEV \u{00b7} {b}"),
            None => d.access_sign(),
        })
    }
    fn extend(&self, data: &Path, policy: &Policy, user: &str, hours: u32) -> Result<i64, String> {
        crate::devmode::DevMode::open(data).extend(policy, user, hours).map(|s| s.until)
    }
    fn cert_fingerprint(&self, data: &Path) -> Option<String> {
        crate::devmode::cert_fingerprint(data)
    }
    fn serves_mobile_offer(&self, _data: &Path) -> bool {
        true
    }
    fn mobile_offer(&self, data: &Path, policy: &Policy, user: &str, urls: &[String]) -> Result<(String, String, String, u32), String> {
        if !policy.manage_settings {
            return Err("Only an administrator can make a pairing offer.".into());
        }
        offer_parts(data, user, crate::clock::now_unix(), urls, crate::devmode::cert_fingerprint(data).as_deref())
    }
    fn reload_stamp(&self, data: &Path, app: &str) -> u64 {
        crate::devmode::reload_stamp(data, app)
    }
    fn app_log(&self, data: &Path, app: &str, line: &str) {
        crate::devmode::DevMode::open(data).app_log(app, line)
    }
    fn shell_pending(&self, data: &Path) -> Vec<ShellRequest> {
        let d = crate::devmode::DevMode::open(data);
        if d.is_on() { d.shell_pending() } else { Vec::new() }
    }
    fn shell_approve(&self, data: &Path, policy: &Policy, user: &str, computer: &str, minutes: u32) -> Result<(String, String), String> {
        crate::devmode::DevMode::open(data).shell_approve(policy, user, computer, minutes).map(|g| (g.computer, g.kind))
    }
    fn shell_auto_on(&self, data: &Path, policy: &Policy, user: &str, computer: &str, hours: u32) -> Result<(), String> {
        crate::devmode::DevMode::open(data).shell_auto_on(policy, user, computer, hours).map(|_| ())
    }
    fn shell_deny(&self, data: &Path, policy: &Policy, user: &str, computer: &str) -> Result<(), String> {
        crate::devmode::DevMode::open(data).shell_deny(policy, user, computer)
    }
    fn take_open(&self, data: &Path) -> Vec<String> {
        crate::devmode::take_open(data)
    }
    fn set_secret_focus(&self, data: &Path, on: bool) {
        crate::devmode::input::set_secret_focus(data, on)
    }
    fn set_approval_card(&self, data: &Path, on: bool) {
        crate::devmode::input::set_approval_card(data, on)
    }
    fn take_input(&self, data: &Path) -> Vec<InputEv> {
        crate::devmode::input::take(data)
    }
    fn take_input_from(&self, data: &Path) -> Vec<(InputEv, String)> {
        crate::devmode::input::take_from(data)
    }
    fn trusted_end_at_sign_out(&self, data: &Path, user: &str) -> usize {
        crate::devmode::DevMode::open(data).trusted_end_at_sign_out(user)
    }
    fn update_interrupted(&self, data: &Path) -> bool {
        crate::devmode::update::interrupted(data).is_some()
    }
    fn update_interrupted_text(&self, data: &Path) -> Option<String> {
        crate::devmode::update::interrupted_text(data)
    }
    fn update_fell_back(&self, data: &Path) -> bool {
        crate::devmode::centre::read_trial(data).is_some_and(|t| t.state == "fell-back")
    }
    fn boot_confirmed(&self, data: &Path) -> Option<String> {
        crate::devmode::DevMode::open(data).restart_started();
        crate::devmode::centre::Centre::real(data).confirm_boot(&crate::devmode::centre::boot_id_now())
    }
    fn compat_lines(&self, data: &Path, admin: bool) -> Vec<String> {
        let dm = crate::devmode::DevMode::open(data);
        let peers = if admin { crate::compatreport::peers(data, &dm.keys(), dm.now()) } else { vec![] };
        crate::compatreport::report(peers).lines(admin)
    }
    fn scrub(&self, line: &str) -> String {
        crate::devmode::debug::scrub(line)
    }
}

impl AgentFacets for AgentApiImpl {
    fn is_real(&self) -> bool {
        true
    }
    fn devmode(&self) -> &dyn DevModeFacet {
        &RealDevMode
    }
    fn exec(&self) -> &dyn ExecFacet {
        &RealExec
    }
    fn workspace_locks(&self) -> &dyn WorkspaceLocks {
        &RealLocks
    }
    fn b0(&self) -> &dyn iyakki_agent_api::B0Facets {
        &crate::facets_b0::RealB0
    }
}

#[cfg(test)]
#[path = "agentfacets_offer_tests.rs"]
mod offer_tests;
