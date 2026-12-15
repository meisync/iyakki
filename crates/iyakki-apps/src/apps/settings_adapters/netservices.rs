//! The real ports of the `netservices` Settings area (SSH tunnels, VPN, Domains, and the Remote access set: web access, Connect a client, Machines
//! for flows, the SFTP file server): the area crate's traits over the managers the old pages call (`env.net`, the old network port: the tunnel, VPN
//! and domain managers, the SFTP server), the client-link files and the machines file of the person. The panel writes the audit line of what the
//! person did; the adapter writes none of its own. A test of a tunnel or a look at the cluster is one blocking call: it starts on a
//! [`Worker`](super::jobs::Worker) with one call and is read with a polled one.
//!
//! The VPN password arrives from the area crate as plain text (its port has no secret type); the adapter hands it to the manager and never formats,
//! logs or stores it. Not moved: the number keys of the old Remote page (the panel has its own).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use iyakki_agent_api::{DomainsMgr, SftpServer, SshTunnels, VpnManager};
use iyakki_app_settings_netservices::ports::{self as p, CertPick, CertRow, Device, DiscoveryView, Link, Listener, Offer, ListenerChange, LinkState, Machine, Permission, Qr, RouteDraft, RouteRow, Saved, Scheme, SendChoice, SendKind, SftpStatus, TestAnswer, TunnelDraft, TunnelRow, VpnRow, VpnSettings, VpnSource, WebStatus, KeyChoice, StopWeb};
use iyakki_flowsx::machines::{vault_name, Machines, MAX_MACHINES};
use iyakki_shared::cloudroute::{Access, CertRef, Route, Scheme as RScheme, Target};
use iyakki_shared::clientlink as cl;
use iyakki_shared::clientmedia::{DEVICE_PERMISSIONS, DEVICE_ROLES};
use iyakki_shared::domains as dom;
use iyakki_shared::sshtunnel::{self as tun, Hop, Kind as TKind, Tunnel};
use iyakki_shared::sshtunnel_mgr::{State as TState, TestReport};
use iyakki_shared::vpn_mgr as vm;
use iyakki_shared::webaccess as wa;
use iyakki_vpn::filter::FilterSet;
use iyakki_vpn::profile::{Mode, Settings as VSettings};

use super::jobs::Worker;
use super::Env;

/// The four real ports of the area, for this person.
pub(crate) fn ports(env: &Env) -> (Box<dyn p::SshTunnelsPort>, Box<dyn p::VpnPort>, Box<dyn p::DomainsPort>, Rc<dyn p::RemotePort>) {
    (Box::new(RealTunnels::new(env)), Box::new(RealVpn::new(env)), Box::new(RealDomains::new(env)), Rc::new(RealRemote::new(env)))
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

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// The managers are looked at about every two seconds while a page shows (the old pages did it every twenty heartbeats).
struct Beat(RefCell<Option<std::time::Instant>>);

impl Beat {
    fn new() -> Beat {
        Beat(RefCell::new(None))
    }
    fn due(&self) -> bool {
        let mut b = self.0.borrow_mut();
        if b.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(2)) {
            return false;
        }
        *b = Some(std::time::Instant::now());
        true
    }
}

// ---- SSH tunnels ------------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealTunnels {
    env: Env,
    mgr: Arc<dyn SshTunnels>,
    work: Worker<(String, TestReport)>,
    testing: RefCell<Option<String>>,
    beat: Beat,
}

area_port!(RealTunnels);

/// `user@host:port, user@host` into hops; the user of the tunnel stands in for a missing one, 22 for a missing port.
fn parse_jumps(text: &str, default_user: &str) -> Result<Vec<Hop>, String> {
    let mut out = vec![];
    for w in text.split(',').map(str::trim).filter(|w| !w.is_empty()) {
        let (user, rest) = w.split_once('@').map_or((default_user, w), |(u, r)| (u, r));
        let (host, port) = match rest.rsplit_once(':') {
            Some((h, p)) => (h, p.parse::<u16>().map_err(|_| format!("`{p}` is not a port in the jump host `{w}`"))?),
            None => (rest, 22),
        };
        out.push(Hop { host: host.to_string(), port, user: user.to_string() });
    }
    Ok(out)
}

impl RealTunnels {
    pub(crate) fn new(env: &Env) -> RealTunnels {
        RealTunnels::with_manager(env, env.net.ssh_tunnels())
    }

    pub(crate) fn with_manager(env: &Env, mgr: Arc<dyn SshTunnels>) -> RealTunnels {
        RealTunnels { env: env.clone(), mgr, work: Worker::default(), testing: RefCell::new(None), beat: Beat::new() }
    }
}

impl p::SshTunnelsPort for RealTunnels {
    fn tunnels(&self) -> Vec<TunnelRow> {
        let at = now();
        self.mgr
            .rows()
            .into_iter()
            .map(|r| {
                let t = &r.tunnel;
                let state = match (r.status.state, t.enabled) {
                    (TState::Connected { since }, _) => LinkState::Connected(tun::ago(at.saturating_sub(since))),
                    (TState::Connecting, _) => LinkState::Connecting,
                    (TState::Stopped, false) => LinkState::Disabled,
                    (TState::Stopped, true) if r.status.needs_you => LinkState::NeedsYou,
                    (TState::Stopped, true) if r.status.error.is_some() => LinkState::Retrying,
                    (TState::Stopped, true) => LinkState::Starting,
                };
                TunnelRow {
                    id: t.id.clone(),
                    name: t.name.clone(),
                    host: t.host.clone(),
                    port: t.port,
                    user: t.user.clone(),
                    jump: t.jump.iter().map(|h| format!("{}@{}:{}", h.user, h.host, h.port)).collect::<Vec<_>>().join(", "),
                    key: t.key.clone(),
                    own_key: t.own_key,
                    socks: t.kind == TKind::DynamicSocks,
                    local_port: t.local_port,
                    target_host: t.target_host.clone(),
                    target_port: t.target_port,
                    enabled: t.enabled,
                    address: t.address(),
                    route: t.route_text(),
                    state,
                    status_line: r.status.line(t.enabled, at),
                    error: r.status.error.clone(),
                    needs_you: r.status.needs_you,
                }
            })
            .collect()
    }
    fn key_ids(&self) -> Vec<String> {
        self.mgr.key_ids()
    }
    fn save(&self, d: &TunnelDraft) -> Result<Saved, String> {
        self.env.need_admin()?;
        let old = d.id.as_ref().and_then(|i| self.mgr.get(i));
        if d.id.is_some() && old.is_none() {
            return Err("That tunnel is gone.".into());
        }
        let own_kept = old.as_ref().is_some_and(|t| t.own_key);
        let (key, new_key) = match (&d.key, &old) {
            (KeyChoice::KeepOwn, Some(t)) if own_kept => (t.key.clone(), false),
            (KeyChoice::KeepOwn, _) | (KeyChoice::New, _) => (String::new(), true),
            (KeyChoice::Named(n), _) => (n.clone(), false),
        };
        let user = d.user.trim().to_string();
        let t = Tunnel {
            id: old.as_ref().map(|t| t.id.clone()).unwrap_or_default(),
            name: d.name.trim().to_string(),
            host: d.host.trim().to_string(),
            port: d.port,
            jump: parse_jumps(&d.jump, &user)?,
            user,
            key,
            own_key: own_kept && !new_key,
            kind: if d.socks { TKind::DynamicSocks } else { TKind::LocalForward },
            local_port: d.local_port,
            target_host: if d.socks { String::new() } else { d.target_host.trim().to_string() },
            target_port: if d.socks { 0 } else { d.target_port },
            enabled: old.as_ref().is_some_and(|t| t.enabled),
        };
        let saved = self.mgr.save(t, new_key)?;
        let public_key = if new_key { self.mgr.key_info(&saved.key).map(|i| i.public) } else { None };
        if saved.enabled {
            self.mgr.ensure_supervised();
        }
        Ok(Saved { name: saved.name.clone(), address: saved.address(), enabled: saved.enabled, new_key, public_key })
    }
    fn set_enabled(&self, id: &str, on: bool) -> Result<String, String> {
        self.env.need_admin()?;
        let t = self.mgr.set_enabled(id, on)?;
        if on {
            self.mgr.ensure_supervised();
            self.mgr.tick(now());
            Ok(format!("{} is enabled: it starts with this device and reconnects by itself.", t.name))
        } else {
            Ok(format!("{} is disabled: it is stopped and kept, and will not start until you enable it.", t.name))
        }
    }
    fn remove(&self, id: &str) -> Result<Vec<String>, String> {
        self.env.need_admin()?;
        self.mgr.remove(id)
    }
    fn retry(&self, id: &str) {
        if self.env.admin {
            self.mgr.retry(id);
            self.mgr.tick(now());
        }
    }
    fn start_test(&self, id: &str) -> Result<(), String> {
        self.env.need_admin()?;
        if self.mgr.get(id).is_none() {
            return Err("That tunnel is gone.".into());
        }
        let (m, id2, at) = (self.mgr.clone(), id.to_string(), now());
        self.work.start("Testing the tunnel", move || {
            let r = m.test(&id2, at);
            (id2, r)
        })?;
        *self.testing.borrow_mut() = Some(id.to_string());
        Ok(())
    }
    fn testing(&self) -> Option<String> {
        self.testing.borrow().clone().filter(|_| self.work.busy().is_some())
    }
    fn poll_test(&self) -> Option<TestAnswer> {
        let r = self.work.take()?;
        *self.testing.borrow_mut() = None;
        let (id, rep) = match r {
            Ok(x) => x,
            Err(e) => return Some(TestAnswer { id: String::new(), name: String::new(), ok: false, lines: vec![e], untrusted: None }),
        };
        let name = self.mgr.get(&id).map(|t| t.name).unwrap_or_default();
        let untrusted = if rep.ok { None } else { rep.untrusted.first().map(|(host, port, keys)| (host.clone(), *port, keys.first().map(|k| k.fingerprint()).unwrap_or_default(), iyakki_shared::ssh::describe_keys(keys))) };
        Some(TestAnswer { id, name, ok: rep.ok, lines: rep.lines, untrusted })
    }
    fn trust(&self, host: &str, port: u16, fingerprint: &str) -> Result<String, String> {
        self.env.need_admin()?;
        self.mgr.trust(host, port, fingerprint.trim())
    }
    fn public_key(&self, key: &str) -> Option<String> {
        self.mgr.key_info(key).map(|i| i.public)
    }
    fn tick(&self) {
        if self.env.admin && self.beat.due() {
            self.mgr.tick(now());
        }
    }
    fn busy(&self) -> Option<String> {
        None
    }
    /// F-SDK-6301: the manager's own log of this SSH tunnel (the page masks anything that looks like a secret as well).
    fn log(&self, id: &str) -> Option<Vec<String>> {
        Some(self.mgr.log(id))
    }
}

// ---- VPN --------------------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealVpn {
    env: Env,
    mgr: Arc<dyn VpnManager>,
    beat: Beat,
}

area_port!(RealVpn);


fn bytes(n: u64) -> String {
    match n {
        0..=1023 => format!("{n} B"),
        1024..=1_048_575 => format!("{} KB", n / 1024),
        _ => format!("{} MB", n / 1_048_576),
    }
}

impl RealVpn {
    pub(crate) fn new(env: &Env) -> RealVpn {
        RealVpn::with_manager(env, env.net.vpn_manager())
    }

    pub(crate) fn with_manager(env: &Env, mgr: Arc<dyn VpnManager>) -> RealVpn {
        RealVpn { env: env.clone(), mgr, beat: Beat::new() }
    }

    fn imported(&self, name: &str, data: &[u8]) -> Result<String, String> {
        Ok(said_imported(self.mgr.import(name, data)?))
    }
}

/// The words after an import: where the keys went and that the profile is off (never a value from the file).
fn said_imported(imp: iyakki_shared::vpn_mgr::Imported) -> String {
    let mut said = format!("Imported \u{201C}{}\u{201D}. Its keys are in your vault. It is disabled: switch it on to connect.", imp.profile.name);
    for w in &imp.warnings {
        said.push_str(&format!(" Note: {w}."));
    }
    said
}

impl p::VpnPort for RealVpn {
    fn profiles(&self) -> Vec<VpnRow> {
        let at = now();
        self.mgr
            .rows()
            .into_iter()
            .map(|r| {
                let pr = &r.profile;
                let state = match (r.status.state, r.enabled) {
                    (vm::State::Connected { since }, _) => LinkState::Connected(vm::ago(at.saturating_sub(since))),
                    (vm::State::Connecting, _) => LinkState::Connecting,
                    (vm::State::Stopped, false) => LinkState::Disabled,
                    (vm::State::Stopped, true) if r.status.needs_you => LinkState::NeedsYou,
                    (vm::State::Stopped, true) if r.status.error.is_some() => LinkState::Retrying,
                    (vm::State::Stopped, true) => LinkState::Starting,
                };
                let fs = &pr.settings.filters;
                let hybrid = pr.settings.mode == Mode::Hybrid;
                VpnRow {
                    id: pr.id.clone(),
                    name: pr.name.clone(),
                    kind: pr.kind().as_str().to_string(),
                    hybrid,
                    enabled: r.enabled,
                    traffic: matches!(r.status.state, vm::State::Connected { .. }).then(|| format!("Received {} · sent {}{}.", bytes(r.status.rx), bytes(r.status.tx), r.status.last_handshake.map(|h| format!(" · last handshake {} ago", vm::ago(at.saturating_sub(h.max(0) as u64)))).unwrap_or_default())),
                    state,
                    status_line: r.status.line(r.enabled, at),
                    error: r.status.error.clone(),
                    needs_you: r.status.needs_you,
                    guard: r.status.guard,
                    endpoint: pr.endpoint_label().unwrap_or_else(|| "no server".into()),
                    routes_all: pr.full_tunnel(),
                    describe: vm::describe(pr),
                    filters: fs.entries().join(", "),
                    filter_count: fs.len(),
                    ignored_filters: fs.dns_ignored_url_rules(),
                    kill_switch: pr.settings.kill_switch,
                    fail_closed: pr.settings.fail_closed,
                    warnings: r.status.warnings.clone(),
                    needs_login: matches!(&pr.body, iyakki_vpn::profile::Body::Openvpn(o) if o.needs_credentials),
                }
            })
            .collect()
    }
    fn can_paste(&self) -> bool {
        crate::ui::clipboard::can_paste()
    }
    fn import(&self, name: &str, from: &VpnSource) -> Result<String, String> {
        self.env.need_admin()?;
        match from {
            VpnSource::File(path) => {
                if path.trim().is_empty() {
                    return Err("Choose the profile file (Browse, or drop it here).".into());
                }
                // the CORE opens the file (inside the person's own folder, a regular file of at most 256 KB): the program only names it (KI-3971)
                Ok(said_imported(self.mgr.import_file(name, path.trim())?))
            }
            VpnSource::Clipboard => {
                let text = crate::ui::clipboard::paste().ok_or("The clipboard is empty. Copy the profile text first.")?;
                let said = self.imported(name, text.as_bytes())?;
                // the keys must not stay in the clipboard history
                crate::ui::clipboard::forget(&text);
                Ok(format!("{said} The copied text was removed from the clipboard history; copy something else to replace the clipboard itself."))
            }
        }
    }
    fn set_enabled(&self, id: &str, on: bool) -> Result<Result<String, String>, String> {
        self.env.need_admin()?;
        let pr = self.mgr.set_enabled(id, on, now())?;
        if !on {
            return Ok(Ok(format!("{} is disabled: it is disconnected, everything it set up is removed, and the profile is kept.", pr.name)));
        }
        self.mgr.ensure_supervised();
        let st = self.mgr.status(&pr.id);
        Ok(match st.error {
            Some(e) => Err(format!("{} is enabled but not connected: {e}", pr.name)),
            None => Ok(format!("{} is enabled: it connects now and after every sign-in. The Firewall and your local network keep working.", pr.name)),
        })
    }
    fn set_settings(&self, id: &str, s: &VpnSettings) -> Result<String, String> {
        self.env.need_admin()?;
        let filters = FilterSet::parse(&s.filters.replace(',', "\n").split_whitespace().collect::<Vec<_>>().join("\n")).map_err(|e| e.to_string())?;
        let settings = if s.hybrid {
            VSettings { mode: Mode::Hybrid, kill_switch: false, fail_closed: s.fail_closed, filters, public_ip_lookup: false, policy_uids: Vec::new() }
        } else {
            if !filters.is_empty() {
                return Err("Filters belong to HYBRID mode. FULL sends everything through the VPN: choose HYBRID, or clear the filters.".into());
            }
            VSettings { mode: Mode::Full, kill_switch: s.kill_switch, fail_closed: false, filters, public_ip_lookup: false, policy_uids: Vec::new() }
        };
        let pr = self.mgr.set_settings(id, settings, now())?;
        Ok(format!("{}: {}. {}", pr.name, vm::describe(&pr), if self.mgr.is_enabled(id) { "It was reconnected with the new settings." } else { "It takes effect when you enable it." }))
    }
    fn set_credentials(&self, id: &str, user: &str, password: &p::Secret) -> Result<String, String> {
        self.env.need_admin()?;
        self.mgr.set_credentials(id, user.trim(), password.expose())?;
        Ok("The login is kept in your vault. It is used when the profile connects; enable or retry it now.".into())
    }
    fn remove(&self, id: &str) -> Result<Vec<String>, String> {
        self.env.need_admin()?;
        self.mgr.remove(id)
    }
    fn retry(&self, id: &str) {
        if self.env.admin {
            self.mgr.retry(id, now());
        }
    }
    fn helper_on(&self) -> Option<bool> {
        self.mgr.helper_on()
    }
    fn set_helper(&self, on: bool) -> Result<String, String> {
        self.env.need_admin()?;
        if self.mgr.helper_on().is_none() {
            return Err("There is no privileged VPN helper on this system.".into());
        }
        self.mgr.set_helper(on)?;
        Ok(if on { "The privileged VPN helper is on: init starts it within a few seconds and the VPN uses it from your next sign-in. On this system the session still runs as the same user, so it adds no protection yet." } else { "The privileged VPN helper is off: init stops it, and the VPN runs without it from your next sign-in." }.into())
    }
    fn tick(&self) {
        if self.env.admin && self.beat.due() {
            self.mgr.tick(now());
        }
    }
    fn busy(&self) -> Option<String> {
        None
    }
    /// F-SDK-6301: the manager's own log of this VPN profile (the page masks anything that looks like a secret as well).
    fn log(&self, id: &str) -> Option<Vec<String>> {
        Some(self.mgr.log(id))
    }
}

// ---- Domains ----------------------------------------------------------------------------------------------------------------------------

type Found = Result<Vec<dom::Found>, String>;

/// One entry of the "Send to" list, with what it means to the route table.
struct Choice {
    key: String,
    label: String,
    target: Target,
    scheme: Option<RScheme>,
    namespace: Option<String>,
    kind: SendKind,
}

pub(crate) struct RealDomains {
    env: Env,
    mgr: Arc<dyn DomainsMgr>,
    work: Worker<Found>,
    found: RefCell<Option<Found>>,
    asked: RefCell<bool>,
    beat: Beat,
}

area_port!(RealDomains);

fn scheme_from(s: RScheme) -> Scheme {
    match s {
        RScheme::Http => Scheme::Http,
        RScheme::Https => Scheme::Https,
        RScheme::Passthrough => Scheme::Passthrough,
    }
}

fn scheme_to(s: Scheme) -> RScheme {
    match s {
        Scheme::Http => RScheme::Http,
        Scheme::Https => RScheme::Https,
        Scheme::Passthrough => RScheme::Passthrough,
    }
}

impl RealDomains {
    pub(crate) fn new(env: &Env) -> RealDomains {
        RealDomains::with_manager(env, env.net.domains())
    }

    pub(crate) fn with_manager(env: &Env, mgr: Arc<dyn DomainsMgr>) -> RealDomains {
        RealDomains { env: env.clone(), mgr, work: Worker::default(), found: RefCell::new(None), asked: RefCell::new(false), beat: Beat::new() }
    }

    fn choices(&self) -> Vec<Choice> {
        let mut v = vec![Choice { key: "local".into(), label: "A port on this device (type it below)".into(), target: Target::Local { port: 0 }, scheme: None, namespace: None, kind: SendKind::TypedPort }];
        for (i, o) in self.mgr.own().into_iter().enumerate() {
            v.push(Choice { key: format!("own:{i}"), label: o.label, target: o.target, scheme: Some(o.scheme), namespace: None, kind: SendKind::Fixed });
        }
        if let Some(Ok(found)) = &*self.found.borrow() {
            for (i, f) in found.iter().enumerate().filter(|(_, f)| f.namespace != "kube-system") {
                for (j, fp) in f.ports.iter().enumerate() {
                    v.push(Choice { key: format!("found:{i}:{j}"), label: f.label(fp), target: f.target(fp), scheme: None, namespace: Some(f.namespace.clone()), kind: SendKind::Fixed });
                }
            }
        }
        v.push(Choice { key: "peer".into(), label: "An address over a VPN (type it at the end: 10.8.0.4:8080)".into(), target: Target::Peer { addr: String::new(), port: 0 }, scheme: None, namespace: None, kind: SendKind::TypedPeer });
        for (id, name) in self.mgr.tunnel_choices() {
            v.push(Choice { key: format!("tunnel:{id}"), label: format!("SSH tunnel {name} (one page)"), target: Target::Tunnel { id }, scheme: None, namespace: None, kind: SendKind::Fixed });
        }
        v
    }

    fn route_of(&self, host: &str, path: &str) -> Option<Route> {
        self.mgr.routes().into_iter().find(|r| r.host == host && r.path_prefix == path)
    }
}

impl p::DomainsPort for RealDomains {
    /// F-SDK-7498 (D-1202-9): whether the core serves the domains facet at all; a core that did not is not the same as no routes.
    fn served(&self) -> bool {
        self.mgr.served()
    }
    fn routes(&self) -> Vec<RouteRow> {
        let choices = self.choices();
        self.mgr
            .routes()
            .iter()
            .map(|r| {
                let (send, local_port, peer) = match &r.target {
                    Target::Local { port } if choices.iter().any(|c| c.target == r.target && c.key != "local") => (choices.iter().find(|c| c.target == r.target && c.key != "local").map(|c| c.key.clone()).unwrap_or_default(), 0, String::new()),
                    Target::Local { port } => ("local".to_string(), *port, String::new()),
                    Target::Peer { addr, port } => ("peer".to_string(), 0, format!("{addr}:{port}")),
                    other => (choices.iter().find(|c| c.target == *other).map(|c| c.key.clone()).unwrap_or_default(), 0, String::new()),
                };
                RouteRow {
                    host: r.host.clone(),
                    path: r.path_prefix.clone(),
                    target_text: dom::target_text(&r.target),
                    scheme: scheme_from(r.scheme),
                    websocket: r.websocket,
                    public: r.access == Access::Public,
                    access_text: dom::access_text(r.access).to_string(),
                    cert: match &r.cert {
                        Some(CertRef::Vault(n)) => Some(n.clone()),
                        _ => None,
                    },
                    cert_state: self.mgr.cert_state(r),
                    send,
                    local_port,
                    peer,
                }
            })
            .collect()
    }
    fn listener(&self) -> Listener {
        let c = self.mgr.settings();
        let st = self.mgr.status();
        Listener { enabled: c.enabled, running: st.running, line: st.line(), http_port: c.http_port, https_port: c.https_port, firewall: c.firewall, firewall_until: c.firewall_until != 0, last_errors: st.last_errors.clone(), refused: st.refused.clone() }
    }
    fn certs(&self) -> Result<Vec<CertRow>, String> {
        self.mgr.certs().map(|v| v.into_iter().map(|c| CertRow { line: c.line(), name: c.name, days: c.days, problem: c.problem }).collect())
    }
    fn send_choices(&self) -> Vec<SendChoice> {
        self.choices().into_iter().map(|c| SendChoice { label: c.label, key: c.key, kind: c.kind, scheme: c.scheme.map(scheme_from) }).collect()
    }
    fn discover(&self) {
        let m = self.mgr.clone();
        *self.asked.borrow_mut() = true;
        let _ = self.work.start("Looking at the cluster", move || m.discover());
    }
    fn discovered(&self) -> Option<Result<usize, String>> {
        let r = self.work.take()?;
        let r = match r {
            Ok(x) => x,
            Err(e) => Err(e),
        };
        let out = r.as_ref().map(Vec::len).map_err(Clone::clone);
        *self.found.borrow_mut() = Some(r);
        Some(out)
    }
    fn save_route(&self, d: &RouteDraft) -> Result<String, String> {
        self.env.need_admin()?;
        let choices = self.choices();
        let c = choices.iter().find(|c| c.key == d.send).ok_or("Choose where it goes.")?;
        let target = match c.kind {
            SendKind::TypedPort => Target::Local { port: if d.local_port == 0 { return Err("Type the port on this device (a number from 1 to 65535), or pick a service in the list.".into()) } else { d.local_port } },
            SendKind::TypedPeer => {
                if d.peer_addr.trim().is_empty() || d.peer_port == 0 {
                    return Err("Type the VPN address and its port at the end of the form, like 10.8.0.4:8080.".into());
                }
                Target::Peer { addr: d.peer_addr.trim().to_string(), port: d.peer_port }
            }
            SendKind::Fixed => c.target.clone(),
        };
        let mut scheme = scheme_to(d.scheme);
        if let Some(s @ RScheme::Passthrough) = c.scheme {
            scheme = s;
        }
        let host = d.host.trim().to_ascii_lowercase();
        let cert = match (scheme, &d.cert) {
            (RScheme::Https, CertPick::None) => return Err("An https route needs a certificate: pick a vault one or make a trial one.".into()),
            (RScheme::Https, CertPick::Trial) => Some(CertRef::Vault(dom::cert_name_for(&host))),
            (RScheme::Https, CertPick::Vault(n)) => Some(CertRef::Vault(n.clone())),
            _ => None,
        };
        let route = Route { host, path_prefix: d.path.trim().to_string(), target, scheme, listen: None, websocket: d.websocket, redirect_http: false, cert, access: if d.public { Access::Public } else { Access::Members }, client_ca: None };
        if matches!(d.cert, CertPick::Trial) && scheme == RScheme::Https {
            // the engine's checker first, so a refused route leaves no certificate behind
            iyakki_shared::cloudroute::RouteTable { routes: vec![route.clone()], ingress_class: None }.check(&[])?;
            self.mgr.make_trial_cert(&route.host)?;
        }
        self.mgr.save_route(d.old.as_ref().map(|(h, p)| (h.as_str(), p.as_str())), route.clone(), c.namespace.as_deref())?;
        let st = self.mgr.status();
        Ok(format!(
            "Saved {}{}. {}{}",
            route.host,
            route.path_prefix,
            if st.running { "The listener serves it now." } else { "The listener is off: switch it on." },
            if route.host.ends_with(".local") { " The name ends in .local, so it is announced on the local network while the listener runs (Settings, Network: Announce this device must be on)." } else { "" }
        ))
    }
    fn remove_route(&self, host: &str, path: &str) -> Result<String, String> {
        self.env.need_admin()?;
        // the route only (`scn.local/`): the panel says `Removed ...` itself (KI-3970: the page said `Removed Removed scn.local/..`)
        self.mgr.remove_route(host, path).map(|r| format!("{}{}", r.host, r.path_prefix))
    }
    fn set_listener(&self, c: &ListenerChange) -> Result<String, String> {
        self.env.need_admin()?;
        let line = self.mgr.set_listener(dom::ListenerChange { enabled: c.enabled, http_port: c.http_port, https_port: c.https_port, standard_ports_approved: c.standard_ports_approved, firewall: c.firewall, firewall_hours: c.firewall_hours })?;
        Ok(match (c.enabled, c.firewall) {
            (Some(true), _) => format!("{line}. It listens on this device only until you open the firewall."),
            (Some(false), _) => "The listener is off: the ports are closed and the firewall opening is removed.".to_string(),
            (_, Some(true)) => format!("{line}. Other computers on the local network can reach the routes now. Switching the listener off closes it again."),
            (None, None) if c.http_port.is_some() || c.https_port.is_some() => format!("Saved. {line}"),
            _ => line,
        })
    }
    fn trial_cert(&self, host: &str, path: &str) -> Result<String, String> {
        self.env.need_admin()?;
        let r = self.route_of(host, path).ok_or("Choose a route first.")?;
        let name = self.mgr.make_trial_cert(&r.host)?;
        // the NAME only: the panel says `A self-signed trial certificate "<name>" for <host> is in your vault ...` and ` The route uses it now.` itself (KI-3970)
        if r.scheme == RScheme::Https {
            let mut r2 = r.clone();
            r2.cert = Some(CertRef::Vault(name.clone()));
            let ns = self.mgr.namespace_of(&r);
            self.mgr.save_route(Some((&r.host, &r.path_prefix)), r2, ns.as_deref()).map_err(|e| format!("The certificate \"{name}\" was made, but the route could not take it: {e}"))?;
        }
        Ok(name)
    }
    fn import_cert(&self, name: &str, host: &str, chain_path: &str, key_path: &str) -> Result<String, String> {
        self.env.need_admin()?;
        let read = |p: &str| std::fs::read_to_string(p.trim()).map_err(|e| format!("{}: {e}", p.trim()));
        let (chain, key) = (read(chain_path)?, read(key_path)?);
        let line = self.mgr.import_cert(name.trim(), host.trim(), &chain, &key)?;
        Ok(format!("Kept in your vault as \"{}\": {line}. The key file you picked is still on disk: delete it when you no longer need it there.", name.trim()))
    }
    fn tick(&self) -> Vec<String> {
        if self.env.admin && self.beat.due() {
            return self.mgr.tick();
        }
        Vec::new()
    }
    fn busy(&self) -> Option<String> {
        None
    }
}

// ---- Remote access ----------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealRemote {
    env: Env,
    sftp: Arc<dyn SftpServer>,
}

area_port!(RealRemote);

/// A certificate pasted into a one-line field comes back as the PEM the machines file wants: the lines of a pasted block run together (new lines
/// become spaces), so each block is cut out between its markers and its body is wrapped again at 64 characters. Anything else (a key, other text)
/// is left as it is for the checker to refuse without echoing it.
fn pem_from_pasted(text: &str) -> String {
    const B: &str = "-----BEGIN CERTIFICATE-----";
    const E: &str = "-----END CERTIFICATE-----";
    let t = text.trim();
    if t.is_empty() || t.contains("PRIVATE KEY") {
        return t.to_string();
    }
    let mut out = String::new();
    let mut rest = t;
    while let Some(i) = rest.find(B) {
        let after = &rest[i + B.len()..];
        let Some(j) = after.find(E) else { return t.to_string() };
        let body: String = after[..j].chars().filter(|c| !c.is_whitespace()).collect();
        out.push_str(B);
        out.push('\n');
        for chunk in body.as_bytes().chunks(64) {
            out.push_str(&String::from_utf8_lossy(chunk));
            out.push('\n');
        }
        out.push_str(E);
        out.push('\n');
        rest = &after[j + E.len()..];
    }
    if out.is_empty() { t.to_string() } else { out }
}

/// A core that lacks the call says so in a raw line (`DevModeFacet has no call mobile_offer`, or the default's `unavailable: ...`): the page says it in words.
fn offer_refusal(e: String) -> String {
    if e.contains("has no call") || e.starts_with("unavailable") {
        "This computer's core is older and cannot make a signed offer yet; update it.".into()
    } else {
        e
    }
}

impl RealRemote {
    pub(crate) fn new(env: &Env) -> RealRemote {
        RealRemote::with_sftp(env, env.net.sftp_server())
    }

    pub(crate) fn with_sftp(env: &Env, sftp: Arc<dyn SftpServer>) -> RealRemote {
        RealRemote { env: env.clone(), sftp }
    }

    fn root(&self) -> std::path::PathBuf {
        self.env.net.data_root().to_path_buf()
    }

    fn machines(&self) -> Machines {
        let user = self.env.user.as_str();
        Machines::new(&self.root().join("flows").join(if iyakki_sec::policy::valid_username(user) { user } else { "user" }))
    }

    fn active_device(&self, id: &str) -> Option<cl::Device> {
        cl::list_devices(&self.root()).into_iter().find(|d| d.id == id && d.active())
    }
}

/// The device and the Mobile view switch (1: control, 2: approve) that was touched once and waits for the second touch.
static MOBILE_ARMED: std::sync::Mutex<Option<(String, usize)>> = std::sync::Mutex::new(None);

/// The three Mobile view switches of a device as the page shows them, from the scope words it holds (F-MOB-53).
pub(crate) fn mobile_switches(held: &[String]) -> Vec<Permission> {
    let has = |w: &str| held.iter().any(|h| h == w);
    vec![
        Permission { name: "mobile.view".into(), on: has("work.read"), what: "show your work on the device in the Mobile view (apps drawn on the device that ask this computer): read your runs, workspaces and what an agent said, and write to your agents".into() },
        Permission { name: "mobile.control".into(), on: has("work.control"), what: "pause, resume and stop your agents' work from the device (the Mobile view must be on; touch twice to switch on)".into() },
        Permission { name: "mobile.approve".into(), on: has("work.approve"), what: "answer an agent's approval card from the device: whoever holds it can allow what an agent asks to do on this computer (the Mobile view must be on; touch twice to switch on)".into() },
    ]
}

/// The fourth Mobile view switch (F-MOB-124, "Watching"): may this phone be told, in the background, when an agent waits for the person? On when the
/// Mobile view is on for the device and nobody muted its watching on this computer. The phone switches its own watching on; this is the computer's veto.
pub(crate) fn notify_switch(held: &[String], muted: bool) -> Permission {
    Permission { name: "mobile.watch".into(), on: held.iter().any(|h| h == "work.read") && !muted, what: "let the device be told, in the background, when an agent waits for you (a notice names the workspace and the title only; the device switches watching on itself, and this is your veto)".into() }
}

/// What touching the Watching switch comes to: whether the device is muted afterwards and the sentence, or the sentence that says why not.
pub(crate) fn notify_change(held: &[String], on: bool, name: &str) -> Result<(bool, String), String> {
    if on && !held.iter().any(|h| h == "work.read") {
        return Err(format!("The Mobile view is off for {name}, so it cannot be told anything. Switch the Mobile view on first."));
    }
    Ok((!on, if on { format!("{name} may be told when an agent waits again, if it has watching switched on itself.") } else { format!("Watching is off for {name}: it is told nothing from its next look. The Mobile view works as before.") }))
}

/// What touching Mobile view switch `k` (0: the view, 1: control, 2: approve) comes to for a device that holds `held`: the scope words it
/// holds afterwards and the sentence, or the sentence that is shown instead and whether the same touch again goes through (`armed`: it was
/// touched once just before). Off is never asked; control and approve are asked once, each time.
pub(crate) fn mobile_change(held: &[String], k: usize, on: bool, armed: bool, name: &str) -> Result<(Vec<String>, String), (String, bool)> {
    use iyakki_shared::clientmedia::{MOBILE_DEFAULT, MOBILE_SCOPES};
    let has = |w: &str| held.iter().any(|h| h == w);
    let keep = |want: &dyn Fn(&str) -> bool| MOBILE_SCOPES.iter().map(|s| s.0).filter(|w| want(w)).map(str::to_string).collect::<Vec<_>>();
    match (k, on) {
        (0, true) => Ok((keep(&|w| MOBILE_DEFAULT.contains(&w) || has(w)), format!("The Mobile view is on for {name}: it may read your work and write to your agents. It may not pause or stop work or answer approval cards unless you switch those on too."))),
        (0, false) => Ok((Vec::new(), format!("The Mobile view is off for {name}. Its calls are refused from the next one; it can still be shown the Remote screen."))),
        (1 | 2, _) if !has("work.read") => Err((format!("The Mobile view is off for {name}. Switch the Mobile view on first."), false)),
        (1 | 2, true) if !armed => Err((
            if k == 1 { format!("Let {name} pause, resume and stop your agents' work? Touch the switch again to allow it.") } else { format!("Let {name} answer approval cards? Whoever holds it can then allow what an agent asks to do on this computer (run a command, change files), from anywhere it reaches this computer. Touch the switch again to allow it.") },
            true,
        )),
        (1 | 2, _) => {
            let word = if k == 1 { "work.control" } else { "work.approve" };
            let what = if k == 1 { "pause, resume and stop your agents' work" } else { "answer approval cards" };
            Ok((keep(&|w| if w == word { on } else { has(w) }), if on { format!("{name} may now {what} in the Mobile view. It counts from its next call.") } else { format!("{name} may no longer {what} in the Mobile view.") }))
        }
        _ => Err(("There is no such permission.".to_string(), false)),
    }
}

impl RealRemote {
    fn modes_book(&self) -> crate::apps::settings_modes::Modes {
        let (log, who) = (self.env.audit_log.clone(), self.env.user.clone());
        let sink = who.clone();
        crate::apps::settings_modes::Modes::new(&who, self.env.admin, &self.root(), Arc::new(move |action: &str, detail: &str| log.record(&sink, action, detail)))
    }
}

impl p::RemotePort for RealRemote {
    fn modes(&self) -> Result<p::ModesStatus, String> {
        let st = self.modes_book().status()?;
        Ok(p::ModesStatus {
            experimental: st.experimental.clone(),
            machine_default: st.machine_default.name().into(),
            person: st.person.map(|m| m.name().to_string()),
            serving: st.serving.map(|m| m.name().to_string()),
            rows: st.rows.iter().map(|r| p::ModeLine { name: r.name.clone(), label: r.label.clone(), cost: r.cost.clone(), ready: r.ready, code: r.code.map(|c| c.as_str().to_string()).unwrap_or_default(), reason: r.reason.clone() }).collect(),
            last_fallback: st.last_fallback.map(|f| f.banner.text).unwrap_or_default(),
        })
    }
    fn set_mode(&self, machine: bool, name: &str) -> Result<String, String> {
        if machine {
            self.env.need_admin()?;
        }
        self.modes_book().set(machine, name)?;
        Ok(if machine { format!("The machine's default remote mode is now {name}.") } else { format!("Your own remote mode is now {name}.") })
    }
    fn web(&self) -> WebStatus {
        let on = self.env.net.web_access_on();
        let port = self.env.net.web_access_port();
        let st = wa::read_status(&self.root());
        let shown = if st.port != 0 { st.port } else { port };
        let urls = if on || st.listening { wa::urls(&iyakki_shared::devname::label(&self.root()), &wa::local_ips(), shown) } else { Vec::new() };
        let fingerprint = if on || st.listening { self.env.net.agent().devmode().cert_fingerprint(&self.root()) } else { None };
        WebStatus { on, listening: st.listening, boot: st.listening && st.boot, port, line: st.line(on), error: st.error.clone(), urls, fingerprint, has_admin_password: self.env.net.has_admin_password(), exposes: wa::EXPOSES.to_string() }
    }
    fn set_web(&self, on: bool) -> Result<String, String> {
        self.env.need_admin()?;
        if on && !self.env.net.has_admin_password() {
            return Err("Not switched on: this machine has no administrator account with a password, so nobody could sign in safely. Make one in Settings, Account first.".into());
        }
        self.env.net.set_web_access(on)?;
        if on {
            let port = self.env.net.web_access_port();
            let first = wa::urls(&iyakki_shared::devname::label(&self.root()), &wa::local_ips(), port).into_iter().next().unwrap_or_default();
            Ok(format!("Serving this desktop to browsers: open {first}. {} Switch it off when you are done.", wa::EXPOSES))
        } else {
            Ok("No longer serving this desktop to browsers: the port is closed within a few seconds and open sessions end.".into())
        }
    }
    fn stop_web(&self, confirmed: bool) -> Result<StopWeb, String> {
        self.env.need_admin()?;
        match self.env.net.stop_web_access(confirmed) {
            Ok(closed) => Ok(StopWeb::Done { say: "No longer serving this desktop to browsers: the port is closed and open sessions end.".into(), detail: wa::stopped_detail(&closed) }),
            Err(e) if e == wa::STOP_NEEDS_CARD => Ok(StopWeb::NeedsCard(wa::STOP_CARD.to_string())),
            Err(e) => Err(e),
        }
    }
    fn set_web_port(&self, text: &str) -> Result<String, String> {
        self.env.need_admin()?;
        let port = wa::parse_port(text)?;
        self.env.net.set_web_access_port(port)?;
        Ok(format!("The port for browsers is {}.{}", wa::effective_port(port), if self.env.net.web_access_on() { " It follows within a few seconds (the listener is opened again)." } else { " It is used when you switch the service on." }))
    }
    fn connect_on(&self) -> bool {
        cl::enabled(&self.root())
    }
    fn set_connect(&self, on: bool) -> Result<String, String> {
        self.env.need_admin()?;
        cl::set_enabled(&self.root(), on)?;
        Ok(if on { "Client connections (experimental) are on. Make a one-time link. Web access must be on too, because clients come in through it.".into() } else { "Client connections are off: the endpoint answers nothing and open client sessions end within a second.".into() })
    }
    fn make_link(&self) -> Result<Link, String> {
        self.env.need_admin()?;
        if !cl::enabled(&self.root()) {
            return Err("Switch client connections on first.".into());
        }
        let at = iyakki_clock::now_unix();
        let token = cl::create_token(&self.root(), &self.env.user, at, cl::TOKEN_TTL_SECS)?;
        let urls = wa::urls(&iyakki_shared::devname::label(&self.root()), &wa::local_ips(), self.env.net.web_access_port());
        // the machine's own certificate is in the link, so the window program pins it without a question (a browser still shows its warning);
        // its other addresses follow the pin, so the phone app connects where the name cannot be looked up (F-MOB-22)
        let url = cl::link_url_all(&urls, &token, self.env.net.agent().devmode().cert_fingerprint(&self.root()).as_deref());
        let qr = iyakki_qr::qr::encode(url.as_bytes()).map(|q| Qr { size: q.size, bits: (0..q.size).flat_map(|y| (0..q.size).map(move |x| (x, y))).map(|(x, y)| q.get(x, y)).collect() });
        Ok(Link { url, qr, minutes_left: (cl::TOKEN_TTL_SECS / 60).max(1) as u32 })
    }
    fn offers_available(&self) -> bool {
        // listed only when the running core serves the call (KI-18401: a UI program newer than its core would list a row that cannot work)
        self.env.admin && self.env.net.core_serves_offers()
    }
    fn make_offer(&self) -> Result<Offer, String> {
        self.env.need_admin()?;
        if !cl::enabled(&self.root()) {
            return Err("Switch client connections on first.".into());
        }
        let urls = wa::urls(&iyakki_shared::devname::label(&self.root()), &wa::local_ips(), self.env.net.web_access_port());
        // the core makes and signs the offer (it holds the keys); this side only draws it
        let (url, key_start, fingerprint_start, minutes) = self.env.net.core_make_offer(&self.root(), &self.env.policy, &self.env.user, &urls).map_err(offer_refusal)?;
        let qr = iyakki_qr::qr::encode(url.as_bytes()).map(|q| Qr { size: q.size, bits: (0..q.size).flat_map(|y| (0..q.size).map(move |x| (x, y))).map(|(x, y)| q.get(x, y)).collect() });
        Ok(Offer { link: Link { url, qr, minutes_left: minutes.max(1) }, key_start, fingerprint_start })
    }
    fn devices(&self) -> Vec<Device> {
        let at = iyakki_clock::now_unix();
        cl::list_devices(&self.root()).into_iter().map(|d| Device { active: d.active(), online: d.active() && cl::is_online(&d.id), last_seen: ago(at, d.last_seen), id: d.id, name: d.name, by: d.by }).collect()
    }
    fn revoke(&self, id: &str) -> Result<String, String> {
        self.env.need_admin()?;
        let d = self.active_device(id).ok_or("There is no device with that number.")?;
        match cl::revoke_device(&self.root(), &d.id, iyakki_clock::now_unix())? {
            true => Ok(format!("{} is revoked: it cannot connect again and its open session ends within a second.", d.name)),
            false => Err("That device is revoked already.".into()),
        }
    }
    fn signed_in_until(&self, id: &str) -> Option<String> {
        cl::resume::info(&self.root(), id, iyakki_clock::now_unix()).map(|i| cl::resume::date_words(i.until))
    }
    fn keep_days(&self) -> Option<i64> {
        Some(cl::resume::days(&self.root()))
    }
    fn set_keep_days(&self, days: i64) -> Result<String, String> {
        self.env.need_admin()?;
        if !p::KEEP_DAYS.contains(&days) {
            return Err("Choose 0, 1, 7, 14 or 30 days.".into());
        }
        cl::resume::set_days(&self.root(), days)?;
        Ok(p::keep_days_words(days))
    }
    fn sign_out_device(&self, id: &str) -> Result<String, String> {
        self.env.need_admin()?;
        let d = self.active_device(id).ok_or("There is no device with that number.")?;
        let had = cl::resume::sign_out_device(&self.root(), &d.id);
        Ok(if had { format!("{} is signed out: it asks for the password the next time and its open session ends within a second. It stays added.", d.name) } else { format!("{} was not kept signed in; an open session of it ends within a second.", d.name) })
    }
    fn sign_out_all(&self) -> Result<String, String> {
        self.env.need_admin()?;
        let n = cl::resume::sign_out_all(&self.root());
        Ok(format!("Every device is signed out ({n} kept sign-in{} ended): each asks for the password the next time and open sessions end within a second. They stay added.", if n == 1 { "" } else { "s" }))
    }
    fn permissions(&self, id: &str) -> Vec<Permission> {
        let held = self.env.net.agent().client_media().device_holds(&self.root(), id);
        let mut all: Vec<Permission> = DEVICE_PERMISSIONS.iter().map(|(perm, cap, what)| Permission { name: perm.to_string(), on: held.iter().any(|c| c == cap), what: what.to_string() }).collect();
        // the Mobile view's switches of this device come after its permissions (F-MOB-53); no role sets them
        let held = self.env.net.agent().client_media().mobile_scopes(&self.root(), id);
        all.extend(mobile_switches(&held));
        all.push(notify_switch(&held, cl::notify::muted(&self.root(), id)));
        all
    }
    fn discovery(&self) -> Option<DiscoveryView> {
        let root = self.root();
        let fingerprint = self.env.net.agent().devmode().cert_fingerprint(&root).unwrap_or_default().replace(':', "").to_ascii_lowercase();
        Some(DiscoveryView { on: cl::discovery_on(&root), product: "IYAKKI".into(), version: env!("CARGO_PKG_VERSION").into(), name: crate::hostname::current("iyakki"), fingerprint })
    }
    fn set_discovery(&self, on: bool) -> Result<String, String> {
        self.env.need_admin()?;
        cl::set_discovery(&self.root(), on)?;
        Ok(if on { "This computer answers a phone that looks for it on the network.".into() } else { "This computer no longer answers a phone that looks for it: it is found only by its address.".into() })
    }
    fn role(&self, id: &str) -> (String, String) {
        let role = self.env.net.agent().client_media().device_role(&self.root(), id);
        let what = DEVICE_ROLES.iter().find(|r| r.0 == role).map_or("has its switches set one by one", |r| r.1);
        (role, what.to_string())
    }
    fn set_permission(&self, id: &str, index: usize, on: bool) -> Result<String, String> {
        self.env.need_admin()?;
        let d = self.active_device(id).ok_or("There is no device with that number.")?;
        if index >= DEVICE_PERMISSIONS.len() {
            // the Mobile view: the switch itself, then the two that are only given after a second touch (the question is the first answer)
            let media = self.env.net.agent();
            let held = media.client_media().mobile_scopes(&self.root(), id);
            let k = index - DEVICE_PERMISSIONS.len();
            if k == 3 {
                // Watching (F-MOB-124): the computer's veto, asked of no card (off is always allowed, on gives nothing the Mobile view did not)
                let (muted, said) = notify_change(&held, on, &d.name)?;
                cl::notify::set_muted(&self.root(), id, muted)?;
                self.env.audit_log.record(&self.env.user, "settings.client_mobile_notify", &format!("{} {} {}", if on { "on" } else { "off" }, d.name, d.id));
                return Ok(said);
            }
            let mut armed = MOBILE_ARMED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let was = armed.take().is_some_and(|(dev, which)| dev == id && which == k);
            let (scopes, said) = match mobile_change(&held, k, on, was, &d.name) {
                Ok(done) => done,
                Err((ask, arm)) => {
                    if arm {
                        *armed = Some((id.to_string(), k));
                    }
                    return Err(ask);
                }
            };
            drop(armed);
            media.client_media().set_mobile_scopes(&self.root(), id, &scopes, &self.env.user, iyakki_clock::now_unix())?;
            return Ok(said);
        }
        let (perm, _, what) = DEVICE_PERMISSIONS.get(index).copied().ok_or("There is no such permission.")?;
        self.env.net.agent().client_media().set_permission(&self.root(), id, perm, on, &self.env.user, iyakki_clock::now_unix())?;
        Ok(if on { format!("{} may now ask to {what}. Where it says asked every use, a card still comes up on the machine each time.", d.name) } else { format!("{} may no longer {what}. It is refused from its next request.", d.name) })
    }
    fn next_role(&self, id: &str) -> Result<String, String> {
        self.env.need_admin()?;
        let d = self.active_device(id).ok_or("There is no device with that number.")?;
        let media = self.env.net.agent();
        let now_role = media.client_media().device_role(&self.root(), id);
        let next = match DEVICE_ROLES.iter().position(|r| r.0 == now_role) {
            Some(i) => DEVICE_ROLES[(i + 1) % DEVICE_ROLES.len()],
            None => DEVICE_ROLES[0],
        };
        media.client_media().set_device_role(&self.root(), id, next.0, &self.env.user, iyakki_clock::now_unix())?;
        Ok(format!("{} is on the role {}: it {}. It counts from the device's next request; a card still comes up on the machine at every hard ask.", d.name, next.0, next.1))
    }
    fn machines(&self) -> Vec<Machine> {
        self.machines().list().into_iter().map(|m| Machine { private_ca: !m.ca.is_empty(), name: m.name, url: m.url, token: m.token }).collect()
    }
    fn max_machines(&self) -> usize {
        MAX_MACHINES
    }
    fn add_machine(&self, name: &str, url: &str, token_name: &str, ca: &str) -> Result<String, String> {
        self.env.need_admin()?;
        if vault_name(token_name).is_none() {
            return Err("give the NAME of the vault entry that holds the token (never the token itself)".into());
        }
        let m = self.machines().add_with_ca(name.trim(), url.trim(), token_name, &pem_from_pasted(ca))?;
        Ok(format!("Saved the machine {} at {}{}.", m.name, m.url, if m.ca.is_empty() { "" } else { " with its private authority's certificate" }))
    }
    fn forget_machine(&self, name: &str) -> Result<String, String> {
        self.env.need_admin()?;
        let name = name.trim();
        if self.machines().remove(name)? {
            Ok(format!("Forgot the machine {name}."))
        } else {
            Err("No machine has that name.".into())
        }
    }
    fn sftp(&self) -> SftpStatus {
        let st = self.sftp.status();
        let cfg = &st.config;
        let problem = if st.running {
            None
        } else if cfg.users.is_empty() {
            Some("no account is allowed yet".to_string())
        } else if !cfg.password_login && st.keys.iter().all(|(_, k)| k.is_empty()) {
            Some("nobody could log in: add a key or allow password login".to_string())
        } else {
            None
        };
        SftpStatus {
            running: st.running,
            port: st.port,
            lines: self.env.net.sftp_status_lines(),
            expiry_words: expiry_words(cfg.expiry_secs),
            addresses: st.addresses.clone(),
            users: cfg.users.clone(),
            password_login: cfg.password_login,
            keys: st.keys.clone(),
            problem,
            host_fingerprint: st.host_fingerprint.clone(),
            host_fingerprint_rsa: st.host_fingerprint_rsa.clone(),
            host_fingerprint_ec: st.host_fingerprint_ec.clone(),
            start_card: start_card(cfg),
            password_card: password_card(cfg),
        }
    }
    fn sftp_start(&self) -> Result<String, String> {
        self.env.need_admin()?;
        if let Some(p) = self.sftp.problem() {
            return Err(format!("Not started: {p}."));
        }
        let st = self.sftp.enable(&self.env.user)?;
        Ok(format!("The SFTP server is on at port {}{}.", st.port, if st.until == 0 { String::new() } else { " and stops by itself".into() }))
    }
    fn sftp_stop(&self) -> Result<String, String> {
        self.env.need_admin()?;
        self.sftp.disable(&self.env.user);
        Ok("The SFTP server is stopped and its firewall opening is closed.".into())
    }
    fn sftp_password_login(&self, on: bool) -> Result<String, String> {
        self.env.need_admin()?;
        if on && self.sftp.config().users.is_empty() {
            return Err("Allow an account first.".into());
        }
        self.sftp.configure(|c| {
            c.password_login = on;
            Ok(())
        })?;
        Ok(if on { "SFTP logins with an account password are allowed, besides keys." } else { "SFTP logins with an account password are off: keys only." }.into())
    }
    fn sftp_users(&self, users: &[String]) -> Result<String, String> {
        self.env.need_admin()?;
        let users: Vec<String> = users.iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
        let c = self.sftp.configure(|c| {
            c.users = users.clone();
            Ok(())
        })?;
        Ok(if c.users.is_empty() { "Nobody may log in to SFTP now.".into() } else { format!("SFTP accounts allowed: {}.", c.users.join(", ")) })
    }
    fn sftp_add_key(&self, user: &str, line: &str) -> Result<String, String> {
        self.env.need_admin()?;
        if line.contains("PRIVATE KEY") || line.contains("-----BEGIN") || line.len() > 700 {
            return Err("That is not a public key line. Never paste a private key.".into());
        }
        if !iyakki_sec::policy::valid_username(user.trim()) {
            return Err("The account must be a name: lower-case letters, digits, - and _.".into());
        }
        self.sftp.add_key(user.trim(), line)
    }
    fn sftp_remove_key(&self, user: &str, fingerprint: &str) -> Result<String, String> {
        self.env.need_admin()?;
        if !iyakki_sec::policy::valid_username(user.trim()) {
            return Err("The account must be a name: lower-case letters, digits, - and _.".into());
        }
        self.sftp.remove_key(user.trim(), fingerprint)?;
        Ok(format!("Key removed for {}.", user.trim()))
    }
    fn sftp_next_expiry(&self) -> Result<String, String> {
        use iyakki_shared::sftp::EXPIRIES;
        self.env.need_admin()?;
        let cfg = self.sftp.config();
        let i = EXPIRIES.iter().position(|(_, s)| *s == cfg.expiry_secs).map_or(0, |i| (i + 1) % EXPIRIES.len());
        let secs = EXPIRIES[i].1;
        self.sftp.configure(|c| {
            c.expiry_secs = secs;
            Ok(())
        })?;
        Ok(format!("The SFTP server will stop by itself {} (counted from the next start).", expiry_words(secs)))
    }
    fn busy(&self) -> Option<String> {
        None
    }
}

fn expiry_words(secs: u64) -> String {
    use iyakki_shared::sftp::EXPIRIES;
    if secs == 0 { "until you stop it".into() } else { format!("for {}", EXPIRIES.iter().find(|(_, s)| *s == secs).map_or(format!("{secs} s"), |(l, _)| l.to_string())) }
}

/// What starting the server makes reachable, in plain words (the card).
fn start_card(c: &iyakki_shared::sftp::Config) -> String {
    format!(
        "Start the SFTP file server? It opens port {} to the local network only. Accounts allowed: {}. They log in with {}. Each account sees only what its own file rules allow. It stops by itself {}.",
        c.port,
        c.users.join(", "),
        if c.password_login { "a key or the account password" } else { "a key" },
        expiry_words(c.expiry_secs)
    )
}

fn password_card(c: &iyakki_shared::sftp::Config) -> String {
    format!("Let the accounts ({}) log in to SFTP with their account password as well as keys? Anyone on the local network could then try to guess a password (four wrong tries end a connection, and too many from one address are blocked for a while). Keys are safer.", c.users.join(", "))
}

/// "never", "just now", "5 min ago", "3 h ago", "2 days ago".
fn ago(now: i64, at: i64) -> String {
    if at <= 0 {
        return "never".into();
    }
    let d = (now - at).max(0);
    match d {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", d / 60),
        3600..=86399 => format!("{} h ago", d / 3600),
        _ => format!("{} days ago", d / 86400),
    }
}
