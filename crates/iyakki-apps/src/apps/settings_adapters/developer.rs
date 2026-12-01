//! The real ports of the `developer` Settings area (Developer mode, Git and SSH keys, Connect over USB-C): the area crate's traits over the
//! developer-mode service, the person's git key store and the direct-link engine, through the same old port objects the classic pages use. The
//! panel writes the audit line of what the person did; the adapter writes none of its own. What the connection wizard of the Git page does (adding or
//! changing a connection, testing it over the network) is not here: those calls answer with the classic Settings sentence.

use std::sync::{Arc, Mutex};

use iyakki_app_settings_developer::ports::{self as p, Computer, ConnSpec, DevAction, DevSnapshot, GitRow, PairingInfo, RestartGrant, ScopeInfo, ShellRequest, Trust, TrustLevel, UsbAction, UsbCheck, UsbConfig, UsbJob, UsbReport};
use iyakki_shared::devmode::scopes::Scope;
use iyakki_shared::devmode_types::trusted::{TrustFor, TrustLevel as EngineLevel};
use iyakki_shared::directlink::checks::{self, Action, Speed, State};
use iyakki_shared::directlink::Env as LinkEnv;

use super::{Env, CLASSIC};

/// The three real ports of the area, for this person.
pub(crate) fn ports(env: &Env) -> (Box<dyn p::DeveloperPort>, Box<dyn p::GitKeysPort>, Box<dyn p::UsbcPort>) {
    (Box::new(RealDeveloper { env: env.clone() }), Box::new(RealGitKeys { env: env.clone() }), Box::new(RealUsbc::new(env)))
}

macro_rules! area_port {
    ($t:ty) => {
        impl p::AreaPort for $t {
            fn is_admin(&self) -> bool {
                self.env.admin
            }
            fn audit(&self, action: &str, detail: &str) {
                self.env.audit(action, detail);
            }
            fn copy(&self, text: &str) {
                crate::ui::clipboard::copy(text);
            }
        }
    };
}

// ---- Developer mode -------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealDeveloper {
    env: Env,
}

area_port!(RealDeveloper);

fn hours_text(h: u32) -> String {
    match h {
        0 => "now".to_string(),
        1 => "in 1 hour".to_string(),
        n => format!("in {n} hours"),
    }
}

impl p::DeveloperPort for RealDeveloper {
    fn snapshot(&self) -> DevSnapshot {
        let dev = &self.env.dev;
        let d = dev.devmode();
        let st = d.state();
        let now = d.now();
        let want = d.fw_want();
        let restarts = d.restart_grant_list();
        let trusted = d.trusted_list();
        let computers = d
            .keys()
            .into_iter()
            .map(|k| {
                let paired = d.paired_computer(&k.name);
                Computer {
                    detail: format!("key {} acts as {} paired {} last used {} scopes: {}", k.short(), k.account, iyakki_shared::devmode::stamp(k.added), if k.last_used == 0 { "never".to_string() } else { iyakki_shared::devmode::stamp(k.last_used) }, k.scopes.join(", ")),
                    api: d.api_scopes(&k.name),
                    core: d.core_scopes(&k.name),
                    removal_text: paired.map(|x| x.removal_text()).unwrap_or_default(),
                    may_restart: k.scopes.iter().any(|s| s == "power"),
                    restart: restarts.iter().find(|r| r.computer == k.name).map(|r| RestartGrant { persist: r.persist, text: if r.persist { "may restart without asking until switched off".into() } else { format!("may restart without asking until {}", iyakki_shared::devmode::stamp(r.until)) } }),
                    trust: trusted.iter().find(|t| t.computer == k.name).map(|t| Trust { patches: t.level == EngineLevel::Patches, text: if t.kept() { "until switched off".into() } else { format!("until {}", iyakki_shared::devmode::stamp(t.until)) } }),
                    scopes: k.scopes.clone(),
                    name: k.name,
                }
            })
            .collect();
        DevSnapshot {
            on: d.is_on(),
            status_text: d.status_text(),
            port: st.port(),
            pairing: d.pairing().map(|pc| PairingInfo {
                instructions: format!("On the computer: iyakki dev pair <address> (good until {})", iyakki_shared::devmode::stamp(pc.expires)),
                fingerprint: d.cert_fingerprint().unwrap_or_default(),
                scopes: pc.scopes.clone(),
                code: pc.code,
            }),
            fw_hint: None,
            fw_pair_text: (want.pair_until > now).then(|| format!("the local network may reach the developer port until {}", iyakki_shared::devmode::stamp(want.pair_until))),
            network_wide: d.network_wide(),
            auto_shell: d.shell_auto_list().iter().map(|a| format!("{} until {}", a.computer, iyakki_shared::devmode::stamp(a.until))).collect(),
            pending: d.shell_pending().into_iter().map(|r| ShellRequest { computer: r.computer, account: r.account, as_root: r.as_root, why: r.why }).collect(),
            sessions: d.sessions().iter().map(|s| format!("{} ({}): {}", s.computer, s.scope, s.what)).collect(),
            activity: d.activity(30).iter().map(|a| (a.ok, a.line())).collect(),
            computers,
            scopes: Scope::ALL.iter().map(|s| ScopeInfo { id: s.id().to_string(), describe: s.describe().to_string(), dangerous: s.dangerous() }).collect(),
            api_families: iyakki_shared::devmode::apiscopes::FAMILIES.iter().filter(|(f, _)| *f != "api:admin").map(|(f, w)| (f.to_string(), w.to_string())).collect(),
            core_scopes: iyakki_shared::devmode::contract::GRANTABLE.iter().map(|s| s.to_string()).collect(),
            wasm_tiles: dev.wasm_tiles_enabled(),
            core_contract: d.core_enabled(),
            relay: d.relay_enabled(),
            relay_summary: d.relay_summary(),
            relay_pin: d.relay_pin(),
            ui_socket: dev.ui_socket_enabled(),
            resume: dev.resume_switch_on(),
        }
    }

    fn apply(&self, a: &DevAction) -> Result<String, String> {
        self.env.need_admin()?;
        let dev = &self.env.dev;
        let d = dev.devmode();
        let (pol, user) = (dev.policy(), dev.user());
        let scope = |id: &str| Scope::parse(id).ok_or_else(|| format!("`{id}` is not a scope."));
        match a {
            DevAction::Enable { hours } => d.enable(&pol, &user, *hours).map(|s| format!("Developer mode is on (port {}). It switches off {}. Pair a computer with the pairing code.", s.port(), hours_text(*hours))),
            DevAction::Disable => d.disable(&pol, &user).map(|_| "Developer mode is off: the port is closed and every request is refused.".to_string()),
            DevAction::Extend { hours } => d.extend(&pol, &user, *hours).map(|s| format!("Developer mode now switches off at {}.", iyakki_shared::devmode::stamp(s.until))),
            DevAction::StartPairing => d.start_pairing(&pol, &user).map(|_| "Type the code on the computer: iyakki dev pair <address> (good for 5 minutes).".to_string()),
            DevAction::CancelPairing => {
                d.cancel_pairing();
                Ok("The pairing code is cancelled.".into())
            }
            DevAction::AllowPairingThroughFirewall => d.allow_pairing_through_firewall(&pol, &user).map(|_| "The firewall lets the local network reach the developer port for ten minutes, or until a computer has paired.".to_string()),
            DevAction::AllowPeer(addr) => d.allow_peer(&pol, &user, addr).map(|_| format!("The firewall lets {addr} reach the developer port while developer mode is on.")),
            DevAction::NetworkWide(on) => d.set_network_wide(&pol, &user, *on).map(|_| if *on { "The firewall now lets the whole network of each paired computer reach the developer port (only paired keys can act).".to_string() } else { "The firewall lets only the address of each paired computer in.".to_string() }),
            DevAction::SetPairingScope { scope: s, on } => d.set_pairing_scope(&pol, &user, scope(s)?, *on).map(|l| format!("The computer that pairs will get: {}.", l.join(", "))),
            DevAction::SetScope { computer, scope: s, on } => d.set_scope(&pol, &user, computer, scope(s)?, *on).map(|k| format!("{} now holds: {}.", k.name, k.scope_text())),
            DevAction::GrantDiagnostic(c) => d.grant_diagnostic(&pol, &user, c).map(|k| format!("{} may now help diagnose: {}. A shell still needs your approval each time; updates and power stay off.", k.name, k.scope_text())),
            DevAction::SetApiScope { computer, scope: s, on } => d.set_api_scope(&pol, &user, computer, s, *on).map(|now| format!("{computer} may now call in the web service: {}.", if now.is_empty() { "nothing".to_string() } else { now.join(", ") })),
            DevAction::SetCoreScope { computer, scope: s, on } => d.set_core_scope(&pol, &user, computer, s, *on).map(|now| format!("{computer} may now use the core contract: {}.", if now.is_empty() { "nothing".to_string() } else { now.join(", ") })),
            DevAction::ShellApprove { computer, minutes } => d.shell_approve(&pol, &user, computer, *minutes).map(|g| format!("{} may run commands{}.", g.computer, if g.as_root { " as root" } else { "" })),
            DevAction::ShellApproveAndAuto { computer } => {
                let hours = iyakki_shared::devmode::grants::AUTO_DEFAULT_HOURS;
                d.shell_approve(&pol, &user, computer, 10).and_then(|g| d.shell_auto_on(&pol, &user, computer, hours).map(|_| format!("{} may run commands; its next requests are approved by themselves for {hours} hours (never as root).", g.computer)))
            }
            DevAction::ShellDeny(c) => d.shell_deny(&pol, &user, c).map(|_| format!("{c} was refused.")),
            DevAction::ShellAutoOff => {
                let list = d.shell_auto_list();
                if list.is_empty() {
                    return Err("No computer is approved automatically right now.".into());
                }
                for x in &list {
                    d.shell_auto_off(&pol, &user, &x.computer)?;
                }
                Ok(format!("{} must ask for approval again.", list.iter().map(|x| x.computer.clone()).collect::<Vec<_>>().join(", ")))
            }
            DevAction::Disconnect(c) => {
                let _ = d.shell_end(&pol, &user, c);
                let n = d.end_sessions_of(c);
                Ok(format!("{c} was disconnected ({n} session{} ended).", if n == 1 { "" } else { "s" }))
            }
            DevAction::RestartGrant { computer, on } => {
                if *on {
                    d.restart_grant_on(&pol, &user, computer).map(|_| format!("{computer} may restart this computer without asking, until the next start or the end of the grant."))
                } else {
                    d.restart_grant_off(&pol, &user, computer).map(|_| format!("{computer} must ask before a restart again."))
                }
            }
            DevAction::RestartKeep { computer, on } => {
                if *on {
                    d.restart_grant_persist(&pol, &user, computer).map(|_| format!("{computer} may restart this computer without asking until you switch it off."))
                } else {
                    d.restart_grant_on(&pol, &user, computer).map(|_| format!("{computer}'s restart grant ends with the next start again."))
                }
            }
            DevAction::Trust { computer, level, hours } => {
                let level = if *level == TrustLevel::Patches { EngineLevel::Patches } else { EngineLevel::Everything };
                let how = hours.map_or(TrustFor::Kept, TrustFor::Hours);
                d.trusted_on(&pol, &user, computer, level, how).map(|v| format!("{computer} {} {}.", if level == EngineLevel::Patches { "may patch this device without asking" } else { "is a trusted dev computer" }, if v.kept() { "until you switch it off".to_string() } else { format!("until {}", iyakki_shared::devmode::stamp(v.until)) }))
            }
            DevAction::TrustOff(c) => d.trusted_off(&pol, &user, c).map(|_| format!("{c} must ask for approval again.")),
            DevAction::RemovePairing(c) => d.remove_pairing(&pol, &user, c),
            DevAction::SetWasmTiles(on) => {
                self.env.settings_update(&mut |s| s.wasm_tiles = *on)?;
                Ok(if *on { "WASM tiles (experimental) are on: tile apps with a .wasm module run in the sandboxed tile host.".into() } else { "WASM tiles are off.".into() })
            }
            DevAction::SetCoreContract(on) => d.set_core_enabled(&pol, &user, *on).map(|_| format!("The core contract is {}.", if *on { "on" } else { "off" })),
            DevAction::SetRelay(on) => d.set_relay_enabled(&pol, &user, *on).map(|_| format!("The relay is {}.", if *on { "on" } else { "off" })),
            DevAction::SetRelayPin(pin) => d.set_relay_pin(&pol, &user, pin).map(|_| "The relay PIN is set.".to_string()),
            DevAction::SetUiSocket(on) => dev.set_ui_socket(*on),
            DevAction::SetResume(on) => dev.set_resume_switch(*on).map(|_| format!("Resume after restart is {}.", if *on { "on" } else { "off" })),
        }
    }
}

// ---- Git and SSH keys -----------------------------------------------------------------------------------------------------------------

pub(crate) struct RealGitKeys {
    env: Env,
}

area_port!(RealGitKeys);

fn split_pattern(pattern: &str) -> (String, u16) {
    if let Some(rest) = pattern.strip_prefix('[') {
        if let Some((h, p)) = rest.split_once("]:") {
            return (h.to_string(), p.parse().unwrap_or(22));
        }
    }
    (pattern.to_string(), 22)
}

impl RealGitKeys {
    fn keys(&self) -> iyakki_shared::gitkeys::GitKeys {
        self.env.git.git_keys()
    }
}

impl p::GitKeysPort for RealGitKeys {
    fn rows(&self) -> Vec<GitRow> {
        let g = self.keys();
        let mut rows: Vec<GitRow> = g
            .conns()
            .list()
            .into_iter()
            .map(|c| GitRow::Conn { detail: format!("{} · {} · {}", c.url, c.auth_label(), c.placement().label()), tested: c.last_test.as_ref().map(|t| t.ok), default: c.default, notes: c.last_test.iter().map(|t| t.text.clone()).collect(), id: c.id, name: c.name })
            .collect();
        let table = g.table();
        rows.extend(g.keys().into_iter().map(|k| GitRow::Key {
            short: k.public.split_whitespace().nth(1).map(|b| format!("{}…", b.chars().take(24).collect::<String>())).unwrap_or_default(),
            used_by: table.hosts.iter().filter(|(_, h)| h.key == k.id).map(|(h, _)| h.clone()).collect(),
            id: k.id,
            fingerprint: k.fingerprint,
            public: k.public,
            passphrase: k.passphrase,
            remembered: k.remembered,
        }));
        rows.extend(table.hosts.into_iter().map(|(host, r)| GitRow::Host { what: if r.key.is_empty() { "token".to_string() } else { format!("key {}", r.key) }, has_key: !r.key.is_empty(), has_token: r.token, host }));
        let mut seen = Vec::new();
        for k in g.known_hosts().read() {
            let (host, port) = split_pattern(&k.pattern);
            if !seen.contains(&(host.clone(), port, k.kind.clone())) {
                seen.push((host.clone(), port, k.kind.clone()));
                rows.push(GitRow::Known { fingerprint: k.fingerprint(), kind: k.kind.clone(), host, port });
            }
        }
        rows
    }
    fn key_ids(&self) -> Vec<String> {
        self.keys().keys().into_iter().map(|k| k.id).collect()
    }
    fn generate(&self, name: &str, comment: &str) -> Result<String, String> {
        self.keys().generate(name.trim(), comment.trim()).map(|k| format!("Made the key {}. Copy its public half and add it to GitHub, Gitea or GitLab, then choose where it is used.", k.id))
    }
    fn import(&self, name: &str, key: &str, passphrase: &str, remember: bool) -> Result<String, String> {
        let text = if key.trim_start().starts_with('/') {
            let path = key.trim();
            if !self.env.git.may_read(path) {
                return Err("That file is outside the folders your account may read.".into());
            }
            let bytes = std::fs::read(path).map_err(|e| format!("could not read {path}: {e}"))?;
            if bytes.len() > 16 * 1024 {
                return Err("That file is too large to be a key.".into());
            }
            String::from_utf8(bytes).map_err(|_| "That file is not text.".to_string())?
        } else {
            key.to_string()
        };
        self.keys().import(name.trim(), &text, if passphrase.is_empty() { None } else { Some(passphrase) }, remember).map(|k| format!("Imported the key {} ({}).", k.id, k.fingerprint))
    }
    fn unlock(&self, id: &str, passphrase: &str, remember: bool) -> Result<String, String> {
        self.keys().unlock_key(id, passphrase, remember)?;
        Ok(format!("The key {id} is unlocked{}.", if remember { " and its passphrase is kept in your vault" } else { " for this session" }))
    }
    fn delete_key(&self, id: &str) -> Result<String, String> {
        self.keys().delete_key(id)?;
        Ok(format!("Deleted the key {id} from your vault. Anything that used it has no key now."))
    }
    fn set_host_key(&self, host: &str, key: &str) -> Result<String, String> {
        self.keys().set_host_key(host.trim(), key)?;
        Ok(if key.is_empty() { format!("{} uses no key now.", host.trim()) } else { format!("{} uses the key {key}.", host.trim()) })
    }
    fn set_token(&self, host: &str, user: &str, token: &str) -> Result<String, String> {
        self.keys().set_token(host.trim(), user.trim(), token)?;
        Ok(format!("The token for {} is in your vault; https addresses of that host use it.", host.trim()))
    }
    fn remove_host_rule(&self, host: &str) -> Result<String, String> {
        let g = self.keys();
        let rule = g.table().hosts.get(host).cloned().ok_or("That host rule is gone.")?;
        let mut done = Vec::new();
        if !rule.key.is_empty() && g.set_host_key(host, "").is_ok() {
            done.push("key rule");
        }
        if rule.token && g.clear_token(host).is_ok() {
            done.push("token");
        }
        Ok(format!("Removed the {} of {host}.", done.join(" and ")))
    }
    fn forget_known(&self, host: &str, port: u16) -> Result<String, String> {
        self.keys().known_hosts().forget(host, port).map(|n| format!("Forgot {n} key(s) of {host}. The next connection shows its fingerprint again and asks."))
    }
    fn set_default(&self, _id: &str) -> Result<String, String> {
        Err(CLASSIC.into())
    }
    fn remove_connection(&self, id: &str) -> Result<String, String> {
        let g = self.keys();
        let c = g.conns().get(id).ok_or("That connection is gone.")?;
        g.conns().remove(id)?;
        Ok(format!("Removed the connection {}. Its token is gone from your vault.", c.name))
    }
    fn save_connection(&self, _spec: &ConnSpec) -> Result<String, String> {
        Err(CLASSIC.into())
    }
    fn start_test(&self, _id: &str) -> Result<String, String> {
        Err(CLASSIC.into())
    }
    fn poll_test(&self) -> Option<(String, Result<String, String>)> {
        None
    }
}

// ---- USB-C direct link ----------------------------------------------------------------------------------------------------------------

#[derive(Default)]
struct Shared {
    report: Option<checks::Report>,
    speed: Option<Speed>,
    running: Option<&'static str>,
    note: Option<(bool, String)>,
}

/// Seconds the replug test watches the port.
const WATCH_SECS: u64 = 30;

pub(crate) struct RealUsbc {
    env: Env,
    link: Option<Arc<dyn LinkEnv>>,
    shared: Arc<Mutex<Shared>>,
}

area_port!(RealUsbc);

fn lock(m: &Mutex<Shared>) -> std::sync::MutexGuard<'_, Shared> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn run_job(env: &dyn LinkEnv, sh: &Mutex<Shared>, job: &UsbJob) {
    let (speed, report) = {
        let g = lock(sh);
        (g.speed, g.report.clone())
    };
    let words = |r: Result<String, String>| lock(sh).note = Some(match r {
        Ok(m) => (true, m),
        Err(e) => (false, e),
    });
    match job {
        UsbJob::Check => {}
        UsbJob::Authorize => words(report.map(|r| checks::authorize_pending(env, &r)).unwrap_or(Err("check first".into()))),
        UsbJob::Pair(code) => words(report.map(|r| checks::pair(env, &r, code)).unwrap_or(Err("check first".into()))),
        UsbJob::Watch => {
            let w = checks::watch(env, WATCH_SECS, &mut |_| {});
            lock(sh).note = Some((w.peer.is_some(), w.words()));
        }
        UsbJob::Speed => match report.map(|r| checks::speed_test(env, &r)).unwrap_or(Err("check first".into())) {
            Ok(s) => {
                let mut g = lock(sh);
                g.speed = Some(s);
                g.note = Some((true, format!("{:.2} Gbit/s", s.sample.gbit_per_s())));
            }
            Err(e) => lock(sh).note = Some((false, e)),
        },
    }
    let speed = lock(sh).speed.or(speed);
    let fresh = checks::run(env, speed.as_ref());
    let mut g = lock(sh);
    g.report = Some(fresh);
    g.running = None;
}

impl RealUsbc {
    fn new(env: &Env) -> RealUsbc {
        RealUsbc { env: env.clone(), link: env.usbc.direct_link_env(), shared: Arc::default() }
    }

    fn link(&self) -> Arc<dyn LinkEnv> {
        self.link.clone().unwrap_or_else(|| Arc::new(iyakki_shared::directlink::fake::FakeEnv::new()))
    }
}

impl p::UsbcPort for RealUsbc {
    fn report(&self) -> Option<UsbReport> {
        let r = lock(&self.shared).report.clone()?;
        Some(UsbReport {
            last: r.last.clone(),
            checks: r
                .checks
                .iter()
                .map(|c| UsbCheck {
                    title: c.title.to_string(),
                    text: c.text.clone(),
                    state: match c.state {
                        State::Pass => p::CheckState::Pass,
                        State::Fail => p::CheckState::Fail,
                        State::Wait => p::CheckState::Wait,
                    },
                    action: c.action.as_ref().map(|a| match a {
                        Action::Authorize(_) => UsbAction::Authorize,
                        Action::Pair => UsbAction::Pair,
                        Action::Speed => UsbAction::Speed,
                        Action::Watch => UsbAction::Watch,
                    }),
                })
                .collect(),
            link: r.link.as_ref().map(|n| {
                let addrs: Vec<String> = n.ipv4.iter().map(|a| a.to_string()).collect();
                format!("{} · {} · {}{}", n.name, addrs.join(", "), n.speed_mbps.map_or("speed unknown".to_string(), |s| format!("{s} Mbit/s")), r.peer.as_ref().map_or(String::new(), |p| format!(" · other computer: {p:?}")))
            }),
            speed_note: lock(&self.shared).speed.map(|s| format!("{:.2} Gbit/s", s.sample.gbit_per_s())).unwrap_or_default(),
        })
    }
    fn config(&self) -> UsbConfig {
        let c = self.link().config();
        UsbConfig { fixed_pair: c.fixed_pair, allow_more: c.allow_more }
    }
    fn save_config(&self, c: &UsbConfig) -> Result<(), String> {
        self.env.need_admin()?;
        let env = self.link();
        let mut now = env.config();
        now.fixed_pair = c.fixed_pair;
        now.allow_more = c.allow_more;
        env.save_config(&now)
    }
    fn start(&self, job: &UsbJob) {
        if lock(&self.shared).running.is_some() {
            return;
        }
        if matches!(job, UsbJob::Authorize) && !self.env.admin {
            lock(&self.shared).note = Some((false, "Only administrators authorize a device.".into()));
            return;
        }
        lock(&self.shared).running = Some(match job {
            UsbJob::Check => "Looking at the cable...",
            UsbJob::Authorize => "Authorizing the device...",
            UsbJob::Pair(_) => "Pairing...",
            UsbJob::Speed => "Measuring the speed...",
            UsbJob::Watch => "Watching the port: plug the cable out and in...",
        });
        let (env, shared, job) = (self.link(), self.shared.clone(), job.clone());
        if crate::tab::spawn_named("iyakki-usbcheck", None, {
            let shared = shared.clone();
            move || run_job(env.as_ref(), &shared, &job)
        }).is_err() {
            lock(&shared).running = None;
        }
    }
    fn running(&self) -> Option<String> {
        lock(&self.shared).running.map(str::to_string)
    }
    fn note(&self) -> Option<(bool, String)> {
        lock(&self.shared).note.clone()
    }
    fn diagnostic(&self) -> Option<String> {
        let r = lock(&self.shared).report.clone()?;
        Some(r.diagnostic(self.link().as_ref()))
    }
}
