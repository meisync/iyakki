//! The real ports of the `developer` Settings area (Developer mode, Git and SSH keys, Connect over USB-C): the area crate's traits over the
//! developer-mode service, the person's git key store and the direct-link engine, through the same old port objects the classic pages use. The
//! panel writes the audit line of what the person did; the adapter writes none of its own. A Git connection is saved, edited, made the default, removed and
//! tested here through the person's own connection store (F-SDK-460, lane U2, 2026-12-02); the test asks the host's own API on one worker and is polled. What the
//! old multi-step wizard adds (the certificate look, the Platform services shortcut, the name for commits) is the row F-SDK-7804.

use std::sync::{Arc, Mutex};

use iyakki_app_settings_developer::ports::{self as p, Computer, ConnSpec, DevAction, DevSnapshot, GitRow, PairingInfo, RestartGrant, ScopeInfo, ShellRequest, Trust, TrustLevel, UsbAction, UsbCheck, UsbConfig, UsbJob, UsbReport};
use iyakki_shared::devmode::scopes::Scope;
use iyakki_shared::devmode_types::trusted::{TrustFor, TrustLevel as EngineLevel};
use iyakki_shared::directlink::checks::{self, Action, Speed, State};
use iyakki_shared::directlink::engine::{EnvEngine, LinkEngine};

use super::Env;

/// The three real ports of the area, for this person.
pub(crate) fn ports(env: &Env) -> (Box<dyn p::DeveloperPort>, Box<dyn p::GitKeysPort>, Box<dyn p::UsbcPort>) {
    ports_with_firewall(env, iyakki_fw::service::Handle::Global, iyakki_fw::service::block_log())
}

/// The same over a named firewall engine and block log (the process-wide ones above; a test hands its own). The Developer page's hint is read from them.
pub(crate) fn ports_with_firewall(env: &Env, fw: iyakki_fw::service::Handle, blocks: Arc<iyakki_fw::blocked::BlockLog>) -> (Box<dyn p::DeveloperPort>, Box<dyn p::GitKeysPort>, Box<dyn p::UsbcPort>) {
    (Box::new(RealDeveloper { env: env.clone(), fw, blocks }), Box::new(RealGitKeys { env: env.clone(), test: Default::default(), testing: Default::default(), seen: Default::default() }), Box::new(RealUsbc::new(env)))
}

/// F-IDE-105: the Hands-off page's port for this person (the real one: their workspaces from the core's work facet, the Hands-off port of one from the core's
/// Hands-off facet).
pub(crate) fn handsoff_port(env: &Env) -> Box<dyn p::HandsOffPagePort> {
    Box::new(RealHandsOffPage { env: env.clone() })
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
    /// The firewall engine and the log of what it blocked, for the page's hint "the firewall blocks the developer port ...: Allow" (F-SDK-390).
    fw: iyakki_fw::service::Handle,
    blocks: Arc<iyakki_fw::blocked::BlockLog>,
}

area_port!(RealDeveloper);

/// The sentence under the pairing code, as the old Developer page wrote it: where to pair, that the fingerprint must match, who the new computer acts as and
/// the time left as `m:ss` (never negative). `address` is the first address of this device that is not the loopback (none: a placeholder). F-SDK-390.
pub(crate) fn pairing_line(address: Option<&str>, port: u16, account: &str, left_secs: i64) -> String {
    let left = left_secs.max(0);
    let at = address.map(str::to_string).unwrap_or_else(|| format!("<this device's address>:{port}"));
    format!("On the computer: iyakki dev pair {at} \u{2014} then type this code. The fingerprint above must match what it prints. The computer will act as {account} ({}:{:02} left).", left / 60, left % 60)
}

fn hours_text(h: u32) -> String {
    match h {
        0 => "now".to_string(),
        1 => "in 1 hour".to_string(),
        n => format!("in {n} hours"),
    }
}

/// The update sentence of the Developer page's summary (F-SDK-7503) from versions the core served.
fn update_sentence(v: &iyakki_agent_api::UpdateVersions) -> String {
    let base = if !v.on_disk.is_empty() && v.on_disk != v.running {
        format!("IYAKKI {} is installed; restart to use it (IYAKKI {} runs now).", v.on_disk, v.running)
    } else {
        format!("IYAKKI {} runs; nothing waits for a restart.", v.running)
    };
    match &v.interrupted {
        Some(t) => format!("{base} {t}"),
        None => base,
    }
}

impl p::DeveloperPort for RealDeveloper {
    /// F-SDK-7503: the update state and the kept version come from the update centre, read the way System update reads it, so a
    /// centre the core did not serve stays "not served" (F-SDK-7498). The last restart is not served yet: no call of the core gives
    /// it to this program (the last-session note is behind the agent's `last_session_status` tool), so the page says it cannot read it.
    fn glance(&self) -> p::DevGlance {
        let centre = crate::agent().host_probe().update_centre(&self.env.dir);
        match super::data::served_versions(&*centre) {
            Some(v) => p::DevGlance { update: Some(update_sentence(&v)), previous: Some(v.previous.clone()), last_restart: None },
            None => p::DevGlance::default(),
        }
    }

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
                    trust: trusted.iter().find(|t| t.computer == k.name).map(|t| Trust { patches: t.level == EngineLevel::Patches, app: t.level == EngineLevel::App, text: if t.kept() { "until switched off".into() } else { format!("until {}", iyakki_shared::devmode::stamp(t.until)) } }),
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
                instructions: {
                    // the old page's line: the first address of this device that is not the loopback, the account the computer will act as, the time left (F-SDK-390)
                    let first = dev.ipv4_addresses().into_iter().map(|(_, ip)| ip).find(|ip| !ip.starts_with("127.")).map(|ip| format!("{ip}:{}", st.port()));
                    pairing_line(first.as_deref(), st.port(), &pc.account, pc.expires - now)
                },
                fingerprint: d.cert_fingerprint().unwrap_or_default(),
                scopes: pc.scopes.clone(),
                os_dev: pc.os_dev,
                lifetime: pc.lifetime.clone(),
                code: pc.code,
            }),
            fw_hint: iyakki_fw::devrules::hint(&self.fw.lock(), &self.blocks.recent(), st.port(), d.is_on()),
            fw_pair_text: (want.pair_until > now).then(|| format!("the local network may reach the developer port until {}", iyakki_shared::devmode::stamp(want.pair_until))),
            network_wide: d.network_wide(),
            auto_shell: d.shell_auto_list().iter().map(|a| format!("{} until {}", a.computer, iyakki_shared::devmode::stamp(a.until))).collect(),
            pending: d.shell_pending().into_iter().map(|r| ShellRequest { kind: r.kind, computer: r.computer, account: r.account, as_root: r.as_root, why: r.why }).collect(),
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
            dev_image: d.dev_image(),
            secret_class: d.secret_class_on(),
        }
    }

    fn apply(&self, a: &DevAction) -> Result<String, String> {
        self.env.need_admin()?;
        let dev = &self.env.dev;
        let d = dev.devmode();
        let (pol, user) = (dev.policy(), dev.user());
        if let Some(e) = pairing_refusal(a) {
            self.env.audit("devmode.pair.refused", &e);
            return Err(e);
        }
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
            DevAction::StartPairingWith { scopes } => {
                // D-DEVMODE-UX-1: the same checked calls as StartPairing and SetPairingScope, one after the other (administrator check, audit line `devmode.pair.scope` each)
                d.start_pairing(&pol, &user)?;
                set_pairing_exact(&*d, &pol, &user, scopes).map(|l| format!("Type the code on the computer. It will get: {}.", l.join(", ")))
            }
            DevAction::SetPairingOsDev { on } => d.set_pairing_os_dev(&pol, &user, *on).map(|now| if now { "The computer that pairs will never ask for approval and ssh will be opened for it.".to_string() } else { "The computer that pairs will ask for approvals.".to_string() }),
            DevAction::SetPairingLifetime { lifetime } => d.set_pairing_lifetime(&pol, &user, lifetime).map(|l| format!("The computer that pairs will hold full trust {}.", p::lifetime_words(&l))),
            DevAction::SetPairingScopes { scopes } => set_pairing_exact(&*d, &pol, &user, scopes).map(|l| format!("The computer that pairs will get: {}.", l.join(", "))),
            DevAction::SetPairingScope { scope: s, on } => d.set_pairing_scope(&pol, &user, scope(s)?, *on).map(|l| format!("The computer that pairs will get: {}.", l.join(", "))),
            DevAction::SetScope { computer, scope: s, on } => d.set_scope(&pol, &user, computer, scope(s)?, *on).map(|k| format!("{} now holds: {}.", k.name, k.scope_text())),
            DevAction::GrantDiagnostic(c) => d.grant_diagnostic(&pol, &user, c).map(|k| format!("{} may now help diagnose: {}. A shell still needs your approval each time; updates and power stay off.", k.name, k.scope_text())),
            DevAction::SetApiScope { computer, scope: s, on } => d.set_api_scope(&pol, &user, computer, s, *on).map(|now| format!("{computer} may now call in the web service: {}.", if now.is_empty() { "nothing".to_string() } else { now.join(", ") })),
            DevAction::SetCoreScope { computer, scope: s, on } => d.set_core_scope(&pol, &user, computer, s, *on).map(|now| format!("{computer} may now use the core contract: {}.", if now.is_empty() { "nothing".to_string() } else { now.join(", ") })),
            DevAction::ShellApprove { computer, minutes } => d.shell_approve(&pol, &user, computer, *minutes).map(|g| if iyakki_shared::devmode::grants::is_kube_kind(&g.kind) { format!("{} may {} (once).", g.computer, iyakki_shell_words_kube(&g.kind)) } else { format!("{} may run commands{}.", g.computer, if g.as_root { " as root" } else { "" }) }),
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
                let level = match level {
                    TrustLevel::Patches => EngineLevel::Patches,
                    TrustLevel::App => EngineLevel::App,
                    TrustLevel::Everything => EngineLevel::Everything,
                };
                // turning full trust on is the person's own press on the warning card, never a key or tap a paired computer sent
                if let Some(e) = full_trust_refusal(level) {
                    return Err(e);
                }
                let how = hours.map_or(TrustFor::Kept, TrustFor::Hours);
                d.trusted_on(&pol, &user, computer, level, how).map(|v| format!("{computer} {} {}.", match level { EngineLevel::Patches => "may patch this device without asking", EngineLevel::App => "is app-development trusted", EngineLevel::Everything => "has full trust" }, if v.kept() { "until you switch it off".to_string() } else { format!("until {}", iyakki_shared::devmode::stamp(v.until)) }))
            }
            DevAction::TrustOff(c) => d.trusted_off(&pol, &user, c).map(|_| format!("{c} must ask for approval again.")),
            DevAction::RemovePairing(c) => d.remove_pairing(&pol, &user, c),
            DevAction::SetWasmTiles(on) => {
                self.env.settings_update(&mut |s| s.wasm_tiles = *on)?;
                Ok(if *on { "WASM tiles (experimental) are on: tile apps with a .wasm module run in the sandboxed tile host.".into() } else { "WASM tiles are off.".into() })
            }
            DevAction::SetSecretClass(on) => d.set_secret_class(&pol, &user, *on).map(|now| if now { "Secret-class cards are answered by a full-trust computer, each use audited.".to_string() } else { "Secret-class cards ask a person again.".to_string() }),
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
    /// The one connection test in flight: the connection's id, the connection's name and what the host answered (read once by `poll_test`).
    test: super::jobs::Worker<(String, String, iyakki_shared::gitconn::TestReport)>,
    /// The id of the connection the worker is testing (the answer names it, also when the worker stopped without one).
    testing: Mutex<String>,
    /// D-FABLE-10: the certificate the last test of an address showed (looked at by the worker, never trusted by it), kept for the wizard to show and, after a yes, to pin. The
    /// screen's thread never asks the network for it.
    seen: Arc<Mutex<Option<(String, iyakki_shared::gitconn::CertInfo)>>>,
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
    /// The QR code of a key's public text (F-SDK-391, 2026-12-02): the same in-house encoder the Shared folders adapter uses. The text is the public
    /// half only (the page never has the private one); a text too long for a code gives `None` and the page says so.
    fn qr_of(&self, text: &str) -> Option<p::Qr> {
        iyakki_qr::qr::encode(text.as_bytes()).map(|q| p::Qr { size: q.size, bits: (0..q.size).flat_map(|y| (0..q.size).map(move |x| (x, y))).map(|(x, y)| q.get(x, y)).collect() })
    }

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
    fn set_default(&self, id: &str) -> Result<String, String> {
        let g = self.keys();
        let c = g.conns().get(id).ok_or("That connection is gone.")?;
        g.conns().set_default(id)?;
        Ok(format!("{} is now the default for new workspaces.", c.name))
    }
    fn remove_connection(&self, id: &str) -> Result<String, String> {
        let g = self.keys();
        let c = g.conns().get(id).ok_or("That connection is gone.")?;
        g.conns().remove(id)?;
        Ok(format!("Removed the connection {}. Its token is gone from your vault.", c.name))
    }
    /// F-SDK-7804: the Gitea instances of this computer's cluster from the platform-services records (the core's own reading; nothing is asked of the network).
    fn cluster_instances(&self) -> Vec<p::ClusterInstance> {
        crate::agent().host_probe().cluster_gitea(&self.env.dir, &self.env.user).into_iter().map(|g| p::ClusterInstance { instance: g.instance, title: g.title, url: g.url, problem: g.problem }).collect()
    }
    /// F-SDK-7804: connect the cluster's Gitea `instance` under `name`; the connection names the vault entry the platform keeps its token in (the token is not copied
    /// and none is typed), as the older wizard stored it.
    fn save_cluster_connection(&self, instance: &str, name: &str) -> Result<String, String> {
        use iyakki_shared::gitconn::{Connection, Kind, Method};
        let list = crate::agent().host_probe().cluster_gitea(&self.env.dir, &self.env.user);
        let g = list.iter().find(|g| g.instance == instance).ok_or_else(|| format!("There is no Gitea {instance} on this computer's cluster."))?;
        if !g.problem.is_empty() {
            return Err(format!("{} cannot be used yet: {}.", g.title, g.problem));
        }
        let c = Connection { name: name.trim().to_string(), kind: Kind::Gitea, url: g.url.clone(), method: Method::Token, cluster: g.instance.clone(), token_vault: g.token_vault.clone(), ..Default::default() };
        let c = self.keys().conns().add(c, None)?;
        Ok(format!("Connected {} ({}). {}", c.name, c.host(), if c.default { "It is your default for new workspaces." } else { "" }).trim().to_string())
    }
    /// Add (no `id`) or change (`id`) a connection through the store, which checks the name, the address and the token. The token goes to the vault and is
    /// scrubbed out of every sentence; on an edit a blank token keeps the stored one. The sentence of the old wizard is kept.
    fn save_connection(&self, spec: &ConnSpec) -> Result<String, String> {
        use iyakki_shared::gitconn::{scrub, Connection, Kind, Method};
        let kind = match spec.kind {
            0 => Kind::GitHub,
            1 => Kind::GitLab,
            2 => Kind::Gitea,
            3 => Kind::Other,
            _ => return Err("Choose GitHub, GitLab, Gitea or Forgejo, or another git server.".into()),
        };
        let method = match spec.method {
            0 => Method::Token,
            1 => Method::Ssh,
            _ => return Err("Choose a token or an SSH key.".into()),
        };
        let key = if method == Method::Ssh { spec.key.trim().to_string() } else { String::new() };
        let token = Some(spec.token.trim()).filter(|t| !t.is_empty());
        let typed = spec.token.trim().to_string();
        // D-FABLE-10: a pin is kept only for the host and port it was given for and only for the certificate this computer looked at on the test step
        let pinned = match &spec.pin {
            None => None,
            Some(pin) => {
                let seen = lk(&self.seen).clone();
                let Some((url, cert)) = seen.filter(|(u, c)| p::host_and_port(u) == p::host_and_port(spec.url.trim()) && c.fingerprint == pin.fingerprint) else {
                    return Err("The certificate you trusted was not seen on this address. Go back to the test step, test again and trust the certificate shown there.".into());
                };
                let (host, port) = p::host_and_port(&url).unwrap_or_default();
                p::check_pin(spec.url.trim(), pin, &p::CertView { host, port, fingerprint: cert.fingerprint.clone() })?;
                Some(cert)
            }
        };
        let g = self.keys();
        let conns = g.conns();
        let keep_pin = |c: &Connection| -> Result<(), String> {
            match &pinned {
                Some(cert) => conns.trust_cert(&c.id, cert).map_err(|e| format!("{} was saved, but its certificate could not be kept: {e}", c.name)),
                None => Ok(()),
            }
        };
        let said = |c: &Connection, verb: &str| format!("{verb} {} ({}{}). {}", c.name, c.host(), if c.account.is_empty() { String::new() } else { format!(", {}", c.account) }, if c.default { "It is your default for new workspaces." } else { "" });
        match &spec.id {
            None => {
                let c = Connection { name: spec.name.trim().to_string(), kind, url: spec.url.trim().to_string(), account: spec.account.trim().to_string(), method, key, ..Default::default() };
                let c = conns.add(c, token).map_err(|e| scrub(&e, &typed))?;
                keep_pin(&c)?;
                Ok(said(&conns.get(&c.id).unwrap_or(c), "Connected"))
            }
            Some(id) => {
                let mut c = conns.get(id).ok_or("That connection is gone.")?;
                c.name = spec.name.trim().to_string();
                c.kind = kind;
                c.url = spec.url.trim().to_string();
                if !spec.account.trim().is_empty() {
                    c.account = spec.account.trim().to_string();
                }
                c.method = method;
                c.key = key;
                conns.update(&c, token).map_err(|e| scrub(&e, &typed))?;
                keep_pin(&c)?;
                Ok(said(&conns.get(id).unwrap_or(c), "Saved"))
            }
        }
    }
    /// Start the test of a connection on the worker: the host's own API asked with the stored token (the same call the old page made). A host this account may
    /// not reach is refused inside the worker's answer, before any request goes out; the network is never asked from the screen's thread.
    fn start_test(&self, id: &str) -> Result<String, String> {
        use iyakki_shared::gitconn::{self, TestReport};
        let g = self.keys();
        let conns = g.conns();
        let c = conns.get(id).ok_or("That connection is gone.")?;
        let reach = !c.cluster.is_empty() || self.env.git.may_reach(&c.host());
        let token = match conns.token(&c) {
            Ok(t) => t.to_string(),
            Err(e) if c.kind.has_api() => return Err(gitconn::scrub(&e, "")),
            Err(_) => String::new(),
        };
        let http = self.env.git.wizard_env(Arc::new(self.keys()), None).http;
        let cert = conns.pinned_cert(&c);
        let (cid, name) = (c.id.clone(), c.name.clone());
        let job = move || {
            let r = if !reach {
                TestReport { error: Some(format!("Your account may not reach {} (the network policy of this account).", c.host())), ..TestReport::blank(&c) }
            } else if token.is_empty() {
                TestReport { ok: true, notes: vec!["No token to ask the host's API with: the first fetch or push shows if the key works.".into()], ..TestReport::blank(&c) }
            } else {
                gitconn::test_connection(&*http, &c, &token, cert.as_ref())
            };
            (c.id.clone(), c.name.clone(), r)
        };
        self.test.start(&format!("test of {name}"), job)?;
        *self.testing.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = cid;
        Ok(format!("Testing {name}\u{2026}"))
    }
    /// F-SDK-7804: the wizard's test of a connection that is not saved yet. The connection is made from the form only to be asked with: the host's own API with the token the
    /// person typed (a host this account may not reach is refused inside the worker's answer, before any request goes out), nothing is stored and the answer comes under an
    /// empty id. To remove: this method and the `id.is_empty()` arm of `poll_test`.
    fn start_test_spec(&self, spec: &ConnSpec) -> Result<String, String> {
        use iyakki_shared::gitconn::{self, Connection, Kind, Method, TestReport};
        let kind = match spec.kind {
            0 => Kind::GitHub,
            1 => Kind::GitLab,
            2 => Kind::Gitea,
            3 => Kind::Other,
            _ => return Err("Choose GitHub, GitLab, Gitea or Forgejo, or another git server.".into()),
        };
        let method = match spec.method {
            0 => Method::Token,
            1 => Method::Ssh,
            _ => return Err("Choose a token or an SSH key.".into()),
        };
        let key = if method == Method::Ssh { spec.key.trim().to_string() } else { String::new() };
        let c = Connection { name: spec.name.trim().to_string(), kind, url: spec.url.trim().to_string(), account: spec.account.trim().to_string(), method, key, ..Default::default() };
        let reach = self.env.git.may_reach(&c.host());
        let token = spec.token.trim().to_string();
        let http = self.env.git.wizard_env(Arc::new(self.keys()), None).http;
        let name = c.name.clone();
        // D-FABLE-10: with a pin the worker asks the host with ONLY the trusted certificate (a file for the one request), and a different certificate is refused with both fingerprints
        let pin = spec.pin.clone();
        let pem = match &pin {
            Some(pin) => {
                let seen = lk(&self.seen).clone();
                let Some((_, cert)) = seen.filter(|(u, cc)| p::host_and_port(u) == p::host_and_port(&c.url) && cc.fingerprint == pin.fingerprint) else {
                    return Err("The certificate you trusted was not seen on this address. Go back one step, test again and trust the certificate shown.".into());
                };
                let dir = self.keys().conns().certs_dir();
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                let path = dir.join(format!("wizard-test-{}.pem", std::process::id()));
                std::fs::write(&path, &cert.pem).map_err(|e| e.to_string())?;
                Some(path)
            }
            None => None,
        };
        let seen = self.seen.clone();
        let job = move || {
            let r = if !reach {
                TestReport { error: Some(format!("Your account may not reach {} (the network policy of this account).", c.host())), ..TestReport::blank(&c) }
            } else if token.is_empty() {
                TestReport { ok: true, notes: vec!["No token to ask the host's API with: the first fetch or push shows if the key works.".into()], ..TestReport::blank(&c) }
            } else {
                let mut r = gitconn::test_connection(&*http, &c, &token, pem.as_ref());
                // an untrusted certificate: look at what the server shows (looking trusts nothing), so the person can compare it
                if r.tls == gitconn::Tls::Untrusted && r.cert.is_none() {
                    r.cert = http.peer_cert(&c.url).ok();
                }
                if let Some(cert) = &r.cert {
                    *lk(&seen) = Some((c.url.clone(), cert.clone()));
                    // a pinned address that now shows another certificate: both fingerprints, nothing replaced
                    if let (Some(pin), Some((host, port))) = (&pin, p::host_and_port(&c.url)) {
                        if let Err(e) = p::check_pin(&c.url, pin, &p::CertView { host, port, fingerprint: cert.fingerprint.clone() }) {
                            r.ok = false;
                            r.error = Some(e);
                        }
                    }
                }
                r
            };
            if let Some(path) = &pem {
                let _ = std::fs::remove_file(path);
            }
            (String::new(), c.name.clone(), r)
        };
        self.test.start(&format!("test of {name}"), job)?;
        *self.testing.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = String::new();
        Ok(format!("Testing {name}\u{2026}"))
    }
    /// D-FABLE-10: the certificate the last test of this address showed, from the worker's answer (no request is made here).
    fn peer_certificate(&self, url: &str) -> Result<p::CertView, String> {
        match lk(&self.seen).clone() {
            Some((u, c)) if p::host_and_port(&u) == p::host_and_port(url) => {
                let (host, port) = p::host_and_port(url).unwrap_or_default();
                Ok(p::CertView { host, port, fingerprint: c.fingerprint })
            }
            _ => Err("The server did not show a certificate in the test.".into()),
        }
    }
    /// The answer of the test once, as the old page said it; the store keeps the result (the row shows it) as it always did. A test of a connection that is not saved has
    /// no id: nothing is recorded, and a certificate the host showed is named by its fingerprint so the person can compare it.
    fn poll_test(&self) -> Option<(String, Result<String, String>)> {
        let r = self.test.take()?;
        let id = self.testing.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        Some(match r {
            Err(e) => (id, Err(e)),
            Ok((id, name, report)) => {
                let mut said = format!("{name}: {}", report.summary());
                if id.is_empty() {
                    if let Some(c) = &report.cert {
                        said.push_str(&format!(" The certificate the host showed has the fingerprint {}.", c.fingerprint));
                    }
                } else {
                    let _ = self.keys().conns().record_test(&id, &report);
                }
                (id, if report.ok { Ok(format!("{said}.")) } else { Err(said) })
            }
        })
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
    link: Option<Arc<dyn LinkEngine>>,
    shared: Arc<Mutex<Shared>>,
}

area_port!(RealUsbc);

fn lk<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn lock(m: &Mutex<Shared>) -> std::sync::MutexGuard<'_, Shared> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn run_job(engine: &dyn LinkEngine, sh: &Mutex<Shared>, job: &UsbJob) {
    let words = |r: Result<String, String>| lock(sh).note = Some(match r {
        Ok(m) => (true, m),
        Err(e) => (false, e),
    });
    match job {
        UsbJob::Check => {}
        UsbJob::Authorize => words(engine.authorize()),
        UsbJob::Pair(code) => words(engine.pair(code)),
        UsbJob::Watch => {
            let (found, text) = engine.watch(WATCH_SECS);
            lock(sh).note = Some((found, text));
        }
        UsbJob::Speed => match engine.speed() {
            Ok(s) => {
                let mut g = lock(sh);
                g.speed = Some(s);
                g.note = Some((true, format!("{:.2} Gbit/s", s.sample.gbit_per_s())));
            }
            Err(e) => lock(sh).note = Some((false, e)),
        },
    }
    let fresh = engine.check();
    let mut g = lock(sh);
    g.report = Some(fresh);
    g.running = None;
}

impl RealUsbc {
    fn new(env: &Env) -> RealUsbc {
        RealUsbc { env: env.clone(), link: env.usbc.direct_link_engine(), shared: Arc::default() }
    }

    fn link(&self) -> Arc<dyn LinkEngine> {
        self.link.clone().unwrap_or_else(|| Arc::new(EnvEngine::new(Arc::new(iyakki_shared::directlink::fake::FakeEnv::new()))))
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
        lock(&self.shared).report.as_ref()?;
        self.link().diagnostic()
    }
}

fn iyakki_shell_words_kube(kind: &str) -> &'static str {
    match kind {
        "kube.reveal" => "read that Secret",
        "kube.delete" => "have its namespace deleted",
        "kube.share" => "share that folder",
        _ => "make its namespace",
    }
}

// ---- Hands-off (F-IDE-105) ------------------------------------------------------------------------------------------------------------

/// The Hands-off page over the core: the person's workspaces are the ones the core keeps a task manager for (`WorkApi::workspaces`), and the Hands-off port of
/// one is the AI IDE's own (`CoreHandsOffPort`, over `HandsOffFacet`: the core asks the question, checks who may change it and writes the audit line). A folder
/// the core did not list just now is never opened, whatever the screen sends.
pub(crate) struct RealHandsOffPage {
    env: Env,
}

area_port!(RealHandsOffPage);

impl p::HandsOffPagePort for RealHandsOffPage {
    fn workspaces(&mut self) -> Result<Vec<p::WorkspaceChoice>, String> {
        let work = crate::agent().host_probe().work(&self.env.dir);
        match work.workspaces(&self.env.user) {
            Ok(all) => Ok(all.into_iter().filter(|w| !w.folder.is_empty()).map(|w| p::WorkspaceChoice { name: w.session, folder: w.folder }).collect()),
            Err(e) if e == iyakki_agent_api::WORK_UNAVAILABLE => Err("This core keeps no list of your workspaces: use the chat tool handsoff_set.".to_string()),
            Err(e) => Err(e),
        }
    }

    fn open(&mut self, folder: &str) -> Result<Box<dyn iyakki_ui_sdk::handsoff::HandsOffPort>, String> {
        if !self.workspaces()?.iter().any(|w| w.folder == folder) {
            return Err("that workspace is not in your list".to_string());
        }
        let facet = crate::agent().host_probe().handsoff(&self.env.dir);
        Ok(Box::new(crate::apps::handsoff_port::CoreHandsOffPort::new(facet, self.env.policy.clone(), &self.env.user, folder)))
    }
}

/// Turning full trust on is the person's own press on the warning card, never a key or tap a paired computer sent (D-DEV-TRUST-1).
fn full_trust_refusal(level: EngineLevel) -> Option<String> {
    (level.needs_warning() && iyakki_core_api::broker::is_paired_computer_input()).then(|| "Full trust can only be turned on by a person at this computer: a key or tap sent from a paired computer cannot answer the warning.".to_string())
}

/// Opening the pairing window, or the firewall for it, is the person's own press at the device, never a key or tap a paired computer sent,
/// not even one that holds the "Trusted dev computer" switch (D-FABLE-04, KI-9701). The sentence names the computer.
fn pairing_refusal(a: &DevAction) -> Option<String> {
    if !matches!(a, DevAction::StartPairing | DevAction::StartPairingWith { .. } | DevAction::AllowPairingThroughFirewall) || !iyakki_core_api::broker::is_paired_computer_input() {
        return None;
    }
    let by = iyakki_core_api::guarded::press_in_dispatch().flatten().unwrap_or_else(|| "a paired computer".to_string());
    Some(format!("Pairing another computer can only be started by a person at this computer: a key or tap sent from {by} cannot open the pairing window or its firewall rule."))
}

#[cfg(test)]
mod devtrust_tests {
    use super::*;
    use iyakki_shared::devmode_types::trusted as t;

    #[test]
    fn a_paired_computer_cannot_answer_the_full_trust_warning_but_a_person_and_the_app_level_pass() {
        assert!(full_trust_refusal(EngineLevel::Everything).is_none(), "a person at the screen");
        let e = iyakki_core_api::broker::synthetic_input(|| (full_trust_refusal(EngineLevel::Everything), full_trust_refusal(EngineLevel::App), full_trust_refusal(EngineLevel::Patches)));
        assert!(e.0.is_some_and(|m| m.contains("person at this computer")));
        assert!(e.1.is_none() && e.2.is_none(), "the app level has no card and stays as before");
    }

    /// KI-9701 (D-FABLE-04 b): opening the pairing window or the firewall for it is a person's own press at the device; a key or tap that a
    /// paired computer sent (even a trusted one) is refused with a sentence naming it, and the refusal is audited by the caller.
    #[test]
    fn a_paired_computers_key_cannot_open_the_pairing_window_or_its_firewall_rule() {
        use iyakki_core_api::guarded::GestureCard;
        let card = GestureCard::new(std::time::Duration::from_secs(1));
        for a in [DevAction::StartPairing, DevAction::StartPairingWith { scopes: vec!["input".into()] }, DevAction::AllowPairingThroughFirewall] {
            assert!(pairing_refusal(&a).is_none(), "a person at the screen: {a:?}");
            let e = iyakki_core_api::broker::synthetic_input(|| card.dispatch_trusted("laptop", || pairing_refusal(&a)));
            let e = e.unwrap_or_else(|| panic!("{a:?} was not refused"));
            assert!(e.contains("laptop") && e.contains("person at this computer"), "{e}");
        }
        let other = DevAction::CancelPairing;
        assert!(iyakki_core_api::broker::synthetic_input(|| pairing_refusal(&other)).is_none(), "closing a window is not opening one");
        let e = iyakki_core_api::broker::synthetic_input(|| pairing_refusal(&DevAction::StartPairing)).unwrap();
        assert!(e.contains("a paired computer"), "no press to name: {e}");
    }

    #[test]
    fn the_words_of_the_panel_are_the_words_of_the_shared_crate() {
        use iyakki_app_settings_developer::ports as p;
        assert_eq!((p::FULL_TRUST_TITLE, p::FULL_TRUST_WARNING, p::FULL_TRUST_ON, p::FULL_TRUST_OFF, p::FULL_TRUST_LINE, p::APP_TRUST_LINE), (t::FULL_TRUST_TITLE, t::FULL_TRUST_WARNING, t::FULL_TRUST_ON, t::FULL_TRUST_OFF, t::FULL_TRUST_LINE, t::APP_TRUST_LINE));
        assert_eq!(p::os_dev_pair_note(), iyakki_shared::devmode_types::os_dev_pair_note(), "the Pair panel's OS DEV words are the shared ones");
    }
}

/// Make the scopes of the open pairing exactly `want`: switch off what is not wanted (the end of the list first, so what depends on a scope goes first), then switch on
/// what is, in the engine's order. Each step is `set_pairing_scope`: administrator only, one audit line.
fn set_pairing_exact(d: &dyn iyakki_agent_api::DevModeApi, pol: &iyakki_sec::policy::Policy, user: &str, want: &[String]) -> Result<Vec<String>, String> {
    let mut now = Vec::new();
    for s in Scope::ALL.iter().rev().filter(|s| !want.iter().any(|w| w == s.id())) {
        now = d.set_pairing_scope(pol, user, *s, false)?;
    }
    for s in Scope::ALL.iter().filter(|s| want.iter().any(|w| w == s.id())) {
        now = d.set_pairing_scope(pol, user, *s, true)?;
    }
    for w in want {
        if Scope::parse(w).is_none() {
            return Err(format!("`{w}` is not a scope."));
        }
    }
    Ok(now)
}
