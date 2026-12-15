//! The ports of the `netservices` Settings area (plan `docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md`, 2.2 and 2.4): what the SSH tunnels, VPN,
//! Domains and Remote access pages (with Connect a client, Machines for flows and the SFTP server) ask of the machine, and an in-memory fake of each.
//! The crate never touches the machine: the real implementation of each trait is the shell adapter's (over the tunnel manager, the VPN manager, the
//! domains listener, the web-access switch, the client link store, the SFTP service and the flow machines file), written by the merge owner.
//!
//! The ports carry plain values: every sentence the old page composed from engine types (`ago`, `describe`, `line`) is made by the real port and arrives
//! here as text. Slow work (a tunnel test, the cluster look) is started with a call and read back with a poll: the old pages' threads and channels are
//! the port's, the panels never wait. Every change returns the sentence to show or the reason it was refused; the real port enforces the policy too.

use std::sync::{Arc, Mutex};

/// A password or a key on its way to the machine: the stars in `Debug`, overwritten when dropped, read once by the call that stores it (F-SDK-522).
pub struct Secret(String);

impl Secret {
    pub fn new(s: &str) -> Secret {
        Secret(s.to_string())
    }
    /// The words, for the one call that needs them.
    pub fn expose(&self) -> &str {
        &self.0
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn chars(&self) -> usize {
        self.0.chars().count()
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(****)")
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        let mut b = std::mem::take(&mut self.0).into_bytes();
        for x in b.iter_mut() {
            *x = 0;
        }
    }
}

/// What every page of the area asks: who the person is, the audit log, the clipboard.
pub trait AreaPort {
    /// The person is an administrator (every page of this area changes nothing for anyone else).
    fn is_admin(&self) -> bool;
    /// One line of the audit log (the action name and what was done; never a secret).
    fn audit(&self, action: &str, detail: &str);
    /// Put text on the clipboard.
    fn copy(&self, text: &str);
}

/// The bits every fake shares: the role, the audit lines, the clipboard, a refusal that makes the next change fail and a busy line.
#[derive(Default)]
struct Base {
    not_admin: bool,
    audit: Vec<(String, String)>,
    clip: Vec<String>,
    refuse: Option<String>,
    busy: Option<String>,
}

#[derive(Clone, Default)]
struct Shared(Arc<Mutex<Base>>);

impl Shared {
    fn with<R>(&self, f: impl FnOnce(&mut Base) -> R) -> R {
        f(&mut self.0.lock().unwrap_or_else(|e| e.into_inner()))
    }
    /// An audit line the engine behind the real port writes by itself (the fakes write it so a test can see a change was recorded).
    fn log(&self, action: &str, detail: &str) {
        self.with(|b| b.audit.push((action.to_string(), detail.to_string())));
    }
    /// `Err(why)` when a refusal was set (it is used up) or the engine is busy.
    fn gate(&self) -> Result<(), String> {
        self.with(|b| match (b.refuse.take(), &b.busy) {
            (Some(r), _) => Err(r),
            (None, Some(t)) => Err(t.clone()),
            _ => Ok(()),
        })
    }
}

macro_rules! fake_area {
    ($t:ident) => {
        impl AreaPort for $t {
            fn is_admin(&self) -> bool {
                self.base.with(|b| !b.not_admin)
            }
            fn audit(&self, action: &str, detail: &str) {
                self.base.with(|b| b.audit.push((action.to_string(), detail.to_string())));
            }
            fn copy(&self, text: &str) {
                self.base.with(|b| b.clip.push(text.to_string()));
            }
        }
        impl $t {
            /// The person is not an administrator.
            pub fn set_admin(&self, admin: bool) {
                self.base.with(|b| b.not_admin = !admin);
            }
            /// The next change is refused with this reason.
            pub fn refuse_next(&self, why: &str) {
                self.base.with(|b| b.refuse = Some(why.to_string()));
            }
            /// The engine is busy: every change is refused with these words until `None`.
            pub fn set_busy(&self, text: Option<&str>) {
                self.base.with(|b| b.busy = text.map(str::to_string));
            }
            /// The audit lines `(action, detail)`.
            pub fn audit_log(&self) -> Vec<(String, String)> {
                self.base.with(|b| b.audit.clone())
            }
            /// What was put on the clipboard.
            pub fn clipboard(&self) -> Vec<String> {
                self.base.with(|b| b.clip.clone())
            }
        }
    };
}

// ---- SSH tunnels ------------------------------------------------------------------------------------------------------------------------

/// How a tunnel is doing (the chip of its row).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkState {
    /// Up, for this long ("5 min").
    Connected(String),
    Connecting,
    Disabled,
    NeedsYou,
    Retrying,
    Starting,
}

impl LinkState {
    pub fn word(&self) -> String {
        match self {
            LinkState::Connected(ago) => format!("connected {ago}"),
            LinkState::Connecting => "connecting".into(),
            LinkState::Disabled => "disabled".into(),
            LinkState::NeedsYou => "needs you".into(),
            LinkState::Retrying => "retrying".into(),
            LinkState::Starting => "starting".into(),
        }
    }
}

/// One tunnel with its state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TunnelRow {
    pub id: String,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub user: String,
    /// `user@host:port, user@host` (the jump hosts before it).
    pub jump: String,
    pub key: String,
    /// The key was made for this tunnel (deleted with it).
    pub own_key: bool,
    /// A SOCKS proxy for any site; otherwise one page.
    pub socks: bool,
    pub local_port: u16,
    pub target_host: String,
    pub target_port: u16,
    pub enabled: bool,
    /// The address the Browser opens.
    pub address: String,
    /// "bastion.example.org" or "via gate, bastion": how it is reached.
    pub route: String,
    pub state: LinkState,
    /// "connected 5 min", why it is not up.
    pub status_line: String,
    pub error: Option<String>,
    pub needs_you: bool,
}

/// The form of a tunnel: add (no id) or edit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TunnelDraft {
    pub id: Option<String>,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub user: String,
    pub jump: String,
    pub socks: bool,
    pub target_host: String,
    pub target_port: u16,
    /// 0: a free one is chosen.
    pub local_port: u16,
    pub key: KeyChoice,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyChoice {
    /// Keep the key made for this tunnel (edit) .
    KeepOwn,
    /// Make a new key for this tunnel.
    New,
    /// A key of Settings -> Git and SSH keys, by name.
    Named(String),
}

/// What saving a tunnel did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    pub name: String,
    pub address: String,
    pub enabled: bool,
    pub new_key: bool,
    /// The public half of a new key (the page copies it).
    pub public_key: Option<String>,
}

/// The answer of a test.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TestAnswer {
    pub id: String,
    pub name: String,
    pub ok: bool,
    pub lines: Vec<String>,
    /// A host that is not trusted yet: `(host, port, the fingerprint it presents, how its keys are shown)`.
    pub untrusted: Option<(String, u16, String, Vec<String>)>,
}

pub trait SshTunnelsPort: AreaPort {
    fn tunnels(&self) -> Vec<TunnelRow>;
    /// The names of the keys a tunnel may use.
    fn key_ids(&self) -> Vec<String>;
    fn save(&self, draft: &TunnelDraft) -> Result<Saved, String>;
    fn set_enabled(&self, id: &str, on: bool) -> Result<String, String>;
    fn remove(&self, id: &str) -> Result<Vec<String>, String>;
    fn retry(&self, id: &str);
    /// Start a test on the port's own worker; it answers through [`SshTunnelsPort::poll_test`].
    fn start_test(&self, id: &str) -> Result<(), String>;
    /// The test that is running (the tunnel's id), if any.
    fn testing(&self) -> Option<String>;
    fn poll_test(&self) -> Option<TestAnswer>;
    fn trust(&self, host: &str, port: u16, fingerprint: &str) -> Result<String, String>;
    /// The public half of a tunnel's key.
    fn public_key(&self, key: &str) -> Option<String>;
    /// The heartbeat of the page (keeps the clients going when no supervisor does).
    fn tick(&self);
    /// Why the manager cannot answer right now (busy, locked), or `None`.
    fn busy(&self) -> Option<String>;
    /// F-SDK-6301: the tunnel's connection log, oldest line first (the page shows the last lines). `None` means the core did not serve it,
    /// which the page says (F-SDK-7498); `Some(vec![])` means there are no lines yet. The real port must never put a key or a password in a
    /// line; the page masks what looks like one anyway (`connlog::redact_line`). The default is "not served" until the tunnel manager has a
    /// read call for it.
    fn log(&self, _id: &str) -> Option<Vec<String>> {
        None
    }
}

#[derive(Default)]
struct TunState {
    rows: Vec<TunnelRow>,
    keys: Vec<String>,
    next: u32,
    testing: Option<String>,
    answer: Option<TestAnswer>,
    trusted: Vec<(String, u16, String)>,
    ticks: u32,
    retries: Vec<String>,
    /// F-SDK-6301: the log of each tunnel by id; a missing id is an empty log, `None` is "not served".
    logs: std::collections::HashMap<String, Option<Vec<String>>>,
}

/// The in-memory tunnels.
#[derive(Clone, Default)]
pub struct MemTunnels {
    base: Shared,
    st: Arc<Mutex<TunState>>,
}
fake_area!(MemTunnels);

impl MemTunnels {
    pub fn new() -> MemTunnels {
        let m = MemTunnels::default();
        m.st().keys = vec!["work-key".into(), "home-key".into()];
        m
    }
    fn st(&self) -> std::sync::MutexGuard<'_, TunState> {
        self.st.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// A tunnel as the manager would list it.
    pub fn put(&self, row: TunnelRow) {
        self.st().rows.push(row);
    }
    /// The answer the next test gives.
    pub fn set_answer(&self, a: TestAnswer) {
        self.st().answer = Some(a);
    }
    /// Finish the running test (the worker answered).
    pub fn finish_test(&self) {
        let mut s = self.st();
        if let Some(id) = s.testing.take() {
            if s.answer.is_none() {
                let name = s.rows.iter().find(|r| r.id == id).map(|r| r.name.clone()).unwrap_or_default();
                s.answer = Some(TestAnswer { id, name, ok: true, lines: vec!["Connected, the page answered.".into()], untrusted: None });
            }
        }
    }
    pub fn ticks(&self) -> u32 {
        self.st().ticks
    }
    pub fn retries(&self) -> Vec<String> {
        self.st().retries.clone()
    }
    pub fn trusted(&self) -> Vec<(String, u16, String)> {
        self.st().trusted.clone()
    }
    /// F-SDK-6301: the log the port serves for a tunnel (`None`: the core did not serve it).
    pub fn set_log(&self, id: &str, log: Option<Vec<String>>) {
        self.st().logs.insert(id.to_string(), log);
    }
    /// A typical tunnel for a test.
    pub fn wiki() -> TunnelRow {
        TunnelRow {
            id: "t1".into(),
            name: "Intranet wiki".into(),
            host: "bastion.example.org".into(),
            port: 22,
            user: "admin".into(),
            jump: String::new(),
            key: "work-key".into(),
            own_key: false,
            socks: false,
            local_port: 18080,
            target_host: "wiki.internal.example.org".into(),
            target_port: 443,
            enabled: true,
            address: "http://127.0.0.1:18080".into(),
            route: "bastion.example.org".into(),
            state: LinkState::Connected("5 min".into()),
            status_line: "connected 5 min".into(),
            error: None,
            needs_you: false,
        }
    }
}

impl SshTunnelsPort for MemTunnels {
    fn tunnels(&self) -> Vec<TunnelRow> {
        self.st().rows.clone()
    }
    fn key_ids(&self) -> Vec<String> {
        self.st().keys.clone()
    }
    fn save(&self, d: &TunnelDraft) -> Result<Saved, String> {
        self.base.gate()?;
        if d.name.trim().is_empty() || d.host.trim().is_empty() || d.user.trim().is_empty() {
            return Err("A tunnel needs a name, a host and a user name.".into());
        }
        let mut s = self.st();
        let new_key = matches!(d.key, KeyChoice::New);
        let id = d.id.clone().unwrap_or_else(|| {
            s.next += 1;
            format!("t{}", s.next + 100)
        });
        let old = s.rows.iter().position(|r| r.id == id);
        let enabled = old.map(|i| s.rows[i].enabled).unwrap_or(false);
        let local = if d.local_port == 0 { 18_000 + s.next as u16 } else { d.local_port };
        let key = match &d.key {
            KeyChoice::Named(n) => n.clone(),
            _ => format!("tunnel-{id}"),
        };
        let row = TunnelRow {
            id: id.clone(),
            name: d.name.clone(),
            host: d.host.clone(),
            port: d.port,
            user: d.user.clone(),
            jump: d.jump.clone(),
            key,
            own_key: !matches!(d.key, KeyChoice::Named(_)),
            socks: d.socks,
            local_port: local,
            target_host: d.target_host.clone(),
            target_port: d.target_port,
            enabled,
            address: format!("http://127.0.0.1:{local}"),
            route: d.host.clone(),
            state: if enabled { LinkState::Starting } else { LinkState::Disabled },
            status_line: if enabled { "starting".into() } else { "disabled".into() },
            error: None,
            needs_you: false,
        };
        let saved = Saved { name: row.name.clone(), address: row.address.clone(), enabled, new_key, public_key: new_key.then(|| "ssh-ed25519 AAAAC3Nza-fake tunnel".to_string()) };
        self.base.log("sshtunnel.save", &row.name);
        match old {
            Some(i) => s.rows[i] = row,
            None => s.rows.push(row),
        }
        Ok(saved)
    }
    fn set_enabled(&self, id: &str, on: bool) -> Result<String, String> {
        self.base.gate()?;
        let mut s = self.st();
        let r = s.rows.iter_mut().find(|r| r.id == id).ok_or("That tunnel is gone.")?;
        r.enabled = on;
        self.base.log(if on { "sshtunnel.enable" } else { "sshtunnel.disable" }, &r.name);
        r.state = if on { LinkState::Starting } else { LinkState::Disabled };
        r.status_line = if on { "starting".into() } else { "disabled".into() };
        Ok(r.name.clone())
    }
    fn remove(&self, id: &str) -> Result<Vec<String>, String> {
        self.base.gate()?;
        let mut s = self.st();
        let at = s.rows.iter().position(|r| r.id == id).ok_or("That tunnel is gone.")?;
        let r = s.rows.remove(at);
        self.base.log("sshtunnel.delete", &r.name);
        Ok(if r.own_key { vec![r.name.clone(), format!("its key {}", r.key)] } else { vec![r.name] })
    }
    fn retry(&self, id: &str) {
        self.st().retries.push(id.to_string());
    }
    fn start_test(&self, id: &str) -> Result<(), String> {
        self.base.gate()?;
        let mut s = self.st();
        if s.testing.is_some() {
            return Err("A test is still running.".into());
        }
        s.testing = Some(id.to_string());
        Ok(())
    }
    fn testing(&self) -> Option<String> {
        self.st().testing.clone()
    }
    fn poll_test(&self) -> Option<TestAnswer> {
        let mut s = self.st();
        if s.testing.is_some() {
            return None;
        }
        s.answer.take()
    }
    fn trust(&self, host: &str, port: u16, fingerprint: &str) -> Result<String, String> {
        self.base.gate()?;
        self.st().trusted.push((host.to_string(), port, fingerprint.to_string()));
        self.base.log("sshtunnel.trust", &format!("{host}:{port}"));
        Ok(format!("{host}:{port} is trusted from now on."))
    }
    fn public_key(&self, key: &str) -> Option<String> {
        self.st().keys.iter().any(|k| k == key).then(|| format!("ssh-ed25519 AAAAC3Nza-fake {key}"))
    }
    fn tick(&self) {
        self.st().ticks += 1;
    }
    fn busy(&self) -> Option<String> {
        self.base.with(|b| b.busy.clone())
    }
    fn log(&self, id: &str) -> Option<Vec<String>> {
        self.st().logs.get(id).cloned().unwrap_or(Some(Vec::new()))
    }
}

// ---- VPN --------------------------------------------------------------------------------------------------------------------------------

/// One VPN profile with its state: only its public side, never a key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VpnRow {
    pub id: String,
    pub name: String,
    /// "WireGuard" or "OpenVPN".
    pub kind: String,
    pub hybrid: bool,
    pub enabled: bool,
    pub state: LinkState,
    pub status_line: String,
    pub error: Option<String>,
    pub needs_you: bool,
    pub guard: bool,
    pub endpoint: String,
    pub routes_all: bool,
    /// The one-line description of the profile and its mode.
    pub describe: String,
    pub filters: String,
    pub filter_count: usize,
    /// Filters that match whole addresses (they only apply where IYAKKI sees the address).
    pub ignored_filters: usize,
    pub kill_switch: bool,
    pub fail_closed: bool,
    pub traffic: Option<String>,
    pub warnings: Vec<String>,
    /// An OpenVPN profile that asks for a user name and password.
    pub needs_login: bool,
}

/// What the Mode and filters form sets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VpnSettings {
    pub hybrid: bool,
    pub kill_switch: bool,
    pub fail_closed: bool,
    /// Separated by spaces or commas.
    pub filters: String,
}

/// Where a profile comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VpnSource {
    /// The path of a `.conf` or `.ovpn` file (the port reads it; at most 256 KB).
    File(String),
    /// The text on the clipboard (the port reads it, never shows it, and removes it from the clipboard history afterwards).
    Clipboard,
}

pub trait VpnPort: AreaPort {
    fn profiles(&self) -> Vec<VpnRow>;
    /// There is text to paste.
    fn can_paste(&self) -> bool;
    /// Import: the sentence to show (with the notes of the import).
    fn import(&self, name: &str, from: &VpnSource) -> Result<String, String>;
    /// Switch a profile: the sentence to show; an enabled profile that cannot connect says why in it.
    fn set_enabled(&self, id: &str, on: bool) -> Result<Result<String, String>, String>;
    fn set_settings(&self, id: &str, s: &VpnSettings) -> Result<String, String>;
    /// The login of an OpenVPN profile; the password goes to the vault only.
    fn set_credentials(&self, id: &str, user: &str, password: &Secret) -> Result<String, String>;
    fn remove(&self, id: &str) -> Result<Vec<String>, String>;
    fn retry(&self, id: &str);
    /// The privileged VPN helper: `None` when this system has none.
    fn helper_on(&self) -> Option<bool>;
    fn set_helper(&self, on: bool) -> Result<String, String>;
    fn tick(&self);
    fn busy(&self) -> Option<String>;
    /// F-SDK-6301: the profile's connection log, oldest line first; `None` is "the core did not serve it", `Some(vec![])` "no lines yet".
    /// Never a key or a password (the page masks what looks like one anyway). The default is "not served" until the VPN manager has a read
    /// call for it.
    fn log(&self, _id: &str) -> Option<Vec<String>> {
        None
    }
}

#[derive(Default)]
struct VpnState {
    rows: Vec<VpnRow>,
    clip: Option<String>,
    helper: Option<bool>,
    next: u32,
    logins: Vec<(String, String)>,
    ticks: u32,
    retries: Vec<String>,
    imported: Vec<(String, VpnSource)>,
    connect_error: Option<String>,
    /// F-SDK-6301: the log of each profile by id; a missing id is an empty log, `None` is "not served".
    logs: std::collections::HashMap<String, Option<Vec<String>>>,
}

/// The in-memory VPN profiles.
#[derive(Clone, Default)]
pub struct MemVpn {
    base: Shared,
    st: Arc<Mutex<VpnState>>,
}
fake_area!(MemVpn);

impl MemVpn {
    pub fn new() -> MemVpn {
        let m = MemVpn::default();
        m.st().helper = Some(false);
        m
    }
    fn st(&self) -> std::sync::MutexGuard<'_, VpnState> {
        self.st.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn put(&self, row: VpnRow) {
        self.st().rows.push(row);
    }
    /// The text on the clipboard.
    pub fn set_clip(&self, text: Option<&str>) {
        self.st().clip = text.map(str::to_string);
    }
    pub fn set_helper_present(&self, h: Option<bool>) {
        self.st().helper = h;
    }
    /// Enabling a profile fails to connect with this reason.
    pub fn set_connect_error(&self, e: Option<&str>) {
        self.st().connect_error = e.map(str::to_string);
    }
    pub fn logins(&self) -> Vec<(String, String)> {
        self.st().logins.clone()
    }
    pub fn ticks(&self) -> u32 {
        self.st().ticks
    }
    pub fn retries(&self) -> Vec<String> {
        self.st().retries.clone()
    }
    pub fn imported(&self) -> Vec<(String, VpnSource)> {
        self.st().imported.clone()
    }
    /// F-SDK-6301: the log the port serves for a profile (`None`: the core did not serve it).
    pub fn set_log(&self, id: &str, log: Option<Vec<String>>) {
        self.st().logs.insert(id.to_string(), log);
    }
    pub fn office() -> VpnRow {
        VpnRow {
            id: "v1".into(),
            name: "Office".into(),
            kind: "WireGuard".into(),
            hybrid: false,
            enabled: false,
            state: LinkState::Disabled,
            status_line: "disabled".into(),
            error: None,
            needs_you: false,
            guard: false,
            endpoint: "vpn.example.org:51820".into(),
            routes_all: true,
            describe: "WireGuard, server vpn.example.org:51820, public key AbCd...".into(),
            filters: String::new(),
            filter_count: 0,
            ignored_filters: 0,
            kill_switch: false,
            fail_closed: false,
            traffic: None,
            warnings: Vec::new(),
            needs_login: false,
        }
    }
}

impl VpnPort for MemVpn {
    fn profiles(&self) -> Vec<VpnRow> {
        self.st().rows.clone()
    }
    fn can_paste(&self) -> bool {
        self.st().clip.is_some()
    }
    fn import(&self, name: &str, from: &VpnSource) -> Result<String, String> {
        self.base.gate()?;
        let mut s = self.st();
        match from {
            VpnSource::File(p) if p.trim().is_empty() => return Err("Choose the profile file.".into()),
            VpnSource::File(p) if !p.ends_with(".conf") && !p.ends_with(".ovpn") => return Err("That is not a profile file (a regular file under 256 KB).".into()),
            VpnSource::Clipboard if s.clip.is_none() => return Err("The clipboard is empty. Copy the profile text first.".into()),
            _ => {}
        }
        if name.trim().is_empty() {
            return Err("Give the profile a name.".into());
        }
        s.next += 1;
        let mut row = MemVpn::office();
        row.id = format!("v{}", s.next + 1);
        row.name = name.trim().to_string();
        s.rows.push(row);
        s.imported.push((name.trim().to_string(), from.clone()));
        self.base.log("vpn.import", name.trim());
        let tail = if matches!(from, VpnSource::Clipboard) {
            s.clip = None;
            " The copied text was removed from the clipboard history; copy something else to replace the clipboard itself."
        } else {
            ""
        };
        Ok(format!("Imported \u{201c}{}\u{201d}. Its keys are in your vault. It is disabled: switch it on to connect.{tail}", name.trim()))
    }
    fn set_enabled(&self, id: &str, on: bool) -> Result<Result<String, String>, String> {
        self.base.gate()?;
        let mut s = self.st();
        let err = s.connect_error.clone();
        let r = s.rows.iter_mut().find(|r| r.id == id).ok_or("That profile is gone.")?;
        r.enabled = on;
        self.base.log(if on { "vpn.enable" } else { "vpn.disable" }, &r.name);
        if !on {
            r.state = LinkState::Disabled;
            r.status_line = "disabled".into();
            r.error = None;
            return Ok(Ok(format!("{} is disabled: it is disconnected, everything it set up is removed, and the profile is kept.", r.name)));
        }
        match err {
            Some(e) => {
                r.state = LinkState::Retrying;
                r.status_line = "retrying".into();
                r.error = Some(e.clone());
                Ok(Err(format!("{} is enabled but not connected: {e}", r.name)))
            }
            None => {
                r.state = LinkState::Connected("now".into());
                r.status_line = "connected now".into();
                Ok(Ok(format!("{} is enabled: it connects now and after every sign-in. The Firewall and your local network keep working.", r.name)))
            }
        }
    }
    fn set_settings(&self, id: &str, v: &VpnSettings) -> Result<String, String> {
        self.base.gate()?;
        let filters: Vec<String> = v.filters.replace(',', " ").split_whitespace().map(str::to_string).collect();
        if !v.hybrid && !filters.is_empty() {
            return Err("Filters belong to HYBRID mode. FULL sends everything through the VPN: choose HYBRID, or clear the filters.".into());
        }
        let mut s = self.st();
        let r = s.rows.iter_mut().find(|r| r.id == id).ok_or("That profile is gone.")?;
        r.hybrid = v.hybrid;
        r.kill_switch = !v.hybrid && v.kill_switch;
        r.fail_closed = v.hybrid && v.fail_closed;
        self.base.log("vpn.settings", &r.name);
        r.filter_count = filters.len();
        r.filters = filters.join(", ");
        Ok(format!("{}: {}. {}", r.name, if v.hybrid { "HYBRID" } else { "FULL" }, if r.enabled { "It was reconnected with the new settings." } else { "It takes effect when you enable it." }))
    }
    fn set_credentials(&self, id: &str, user: &str, password: &Secret) -> Result<String, String> {
        self.base.gate()?;
        if user.trim().is_empty() || password.is_empty() {
            return Err("Give the user name and the password.".into());
        }
        // the fake keeps the name and the LENGTH of the password, never the text: the vault has it in the real port
        self.st().logins.push((id.to_string(), format!("{user}:{} chars", password.chars())));
        Ok("The login is kept in your vault. It is used when the profile connects; enable or retry it now.".into())
    }
    fn remove(&self, id: &str) -> Result<Vec<String>, String> {
        self.base.gate()?;
        let mut s = self.st();
        let at = s.rows.iter().position(|r| r.id == id).ok_or("That profile is gone.")?;
        let name = s.rows.remove(at).name;
        self.base.log("vpn.delete", &name);
        Ok(vec![name])
    }
    fn retry(&self, id: &str) {
        self.st().retries.push(id.to_string());
    }
    fn helper_on(&self) -> Option<bool> {
        self.st().helper
    }
    fn set_helper(&self, on: bool) -> Result<String, String> {
        self.base.gate()?;
        let mut s = self.st();
        if s.helper.is_none() {
            return Err("There is no privileged VPN helper on this system.".into());
        }
        s.helper = Some(on);
        self.base.log("vpn.helper", if on { "on" } else { "off" });
        Ok(if on { "The privileged VPN helper is on: init starts it within a few seconds and the VPN uses it from your next sign-in. On this system the session still runs as the same user, so it adds no protection yet.".into() } else { "The privileged VPN helper is off: init stops it, and the VPN runs without it from your next sign-in.".into() })
    }
    fn tick(&self) {
        self.st().ticks += 1;
    }
    fn busy(&self) -> Option<String> {
        self.base.with(|b| b.busy.clone())
    }
    fn log(&self, id: &str) -> Option<Vec<String>> {
        self.st().logs.get(id).cloned().unwrap_or(Some(Vec::new()))
    }
}

// ---- Domains ----------------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scheme {
    Http,
    Https,
    Passthrough,
}

impl Scheme {
    pub fn word(self) -> &'static str {
        match self {
            Scheme::Http => "http",
            Scheme::Https => "https",
            Scheme::Passthrough => "passthrough",
        }
    }
}

/// One route of the table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RouteRow {
    pub host: String,
    pub path: String,
    /// "port 30580 on this device", "SSH tunnel Intranet wiki".
    pub target_text: String,
    pub scheme: Scheme,
    pub websocket: bool,
    pub public: bool,
    /// "people of this device" / "anyone who can reach the port".
    pub access_text: String,
    /// The vault certificate it uses.
    pub cert: Option<String>,
    /// "valid for 80 days", or what is wrong.
    pub cert_state: Option<String>,
    /// The part of the form that says where it goes (see [`SendChoice`]): the key of the choice and the typed port or address.
    pub send: String,
    pub local_port: u16,
    pub peer: String,
}

/// A place a route can send to: this device's own services, those found on the cluster, SSH tunnels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SendChoice {
    pub label: String,
    /// The port's own key for the choice.
    pub key: String,
    pub kind: SendKind,
    /// A choice that forces passthrough.
    pub scheme: Option<Scheme>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendKind {
    /// A port typed on this device.
    TypedPort,
    /// An address over a VPN, typed `addr:port`.
    TypedPeer,
    /// Anything else the port knows by its key.
    Fixed,
}

/// The listener: a service with ports and a firewall opening.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listener {
    pub enabled: bool,
    pub running: bool,
    pub line: String,
    pub http_port: u16,
    pub https_port: u16,
    pub firewall: bool,
    pub firewall_until: bool,
    pub last_errors: Vec<String>,
    /// `(host, why)`: routes that are not served over https.
    pub refused: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CertRow {
    pub name: String,
    pub line: String,
    pub days: i64,
    pub problem: Option<String>,
}

/// A change of the listener; `None` leaves a part as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListenerChange {
    pub enabled: Option<bool>,
    pub http_port: Option<u16>,
    pub https_port: Option<u16>,
    pub standard_ports_approved: bool,
    pub firewall: Option<bool>,
    pub firewall_hours: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CertPick {
    None,
    /// Make a trial self-signed certificate.
    Trial,
    Vault(String),
}

/// The form of a route.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RouteDraft {
    /// The host and path of the route being edited.
    pub old: Option<(String, String)>,
    pub host: String,
    pub path: String,
    /// The key of the [`SendChoice`].
    pub send: String,
    pub local_port: u16,
    pub peer_addr: String,
    pub peer_port: u16,
    pub scheme: Scheme,
    pub cert: CertPick,
    pub websocket: bool,
    pub public: bool,
}

pub trait DomainsPort: AreaPort {
    /// F-SDK-7498: whether the core serves the domains at all. False is "the core did not serve this" (the page says it cannot read the routes and does not call
    /// it "no routes yet"); true with an empty list is "no routes". The default is true.
    fn served(&self) -> bool {
        true
    }
    fn routes(&self) -> Vec<RouteRow>;
    fn listener(&self) -> Listener;
    fn certs(&self) -> Result<Vec<CertRow>, String>;
    /// The choices of the "Send to" list (this device, the cluster's services once found, SSH tunnels).
    fn send_choices(&self) -> Vec<SendChoice>;
    /// Look at the cluster for services on the port's worker.
    fn discover(&self);
    /// The look: `None` while it runs or was not asked; the services found or why not.
    fn discovered(&self) -> Option<Result<usize, String>>;
    fn save_route(&self, d: &RouteDraft) -> Result<String, String>;
    fn remove_route(&self, host: &str, path: &str) -> Result<String, String>;
    fn set_listener(&self, c: &ListenerChange) -> Result<String, String>;
    /// A self-signed trial certificate for the route's host (the route takes it when it is served over https).
    fn trial_cert(&self, host: &str, path: &str) -> Result<String, String>;
    /// Keep a certificate the person has (the port reads both files).
    fn import_cert(&self, name: &str, host: &str, chain_path: &str, key_path: &str) -> Result<String, String>;
    /// The listener's checks; the lines worth telling.
    fn tick(&self) -> Vec<String>;
    fn busy(&self) -> Option<String>;
}

struct DomState {
    routes: Vec<RouteRow>,
    listener: Listener,
    certs: Vec<CertRow>,
    sends: Vec<SendChoice>,
    found: Option<Result<usize, String>>,
    look_asked: u32,
    tick_lines: Vec<String>,
}

impl Default for DomState {
    fn default() -> DomState {
        DomState {
            routes: Vec::new(),
            listener: Listener { enabled: false, running: false, line: "off".into(), http_port: 8080, https_port: 8443, firewall: false, firewall_until: false, last_errors: Vec::new(), refused: Vec::new() },
            certs: Vec::new(),
            sends: vec![
                SendChoice { label: "A port on this device (type it below)".into(), key: "port".into(), kind: SendKind::TypedPort, scheme: None },
                SendChoice { label: "The private store (this device, port 30580)".into(), key: "store".into(), kind: SendKind::Fixed, scheme: None },
                SendChoice { label: "An address over a VPN (type it at the end: 10.8.0.4:8080)".into(), key: "peer".into(), kind: SendKind::TypedPeer, scheme: None },
                SendChoice { label: "SSH tunnel Intranet wiki (one page)".into(), key: "tunnel:t1".into(), kind: SendKind::Fixed, scheme: None },
            ],
            found: None,
            look_asked: 0,
            tick_lines: Vec::new(),
        }
    }
}

/// The in-memory domains.
#[derive(Clone, Default)]
pub struct MemDomains {
    base: Shared,
    st: Arc<Mutex<DomState>>,
    /// F-SDK-7498: the core did not serve the domains (set by `set_served(false)`).
    unserved: Arc<std::sync::atomic::AtomicBool>,
    /// F-SDK-7498: the certificate list call fails (set by `set_certs_fail(true)`): a failed call is not an empty list.
    certs_fail: Arc<std::sync::atomic::AtomicBool>,
}
fake_area!(MemDomains);

impl MemDomains {
    pub fn new() -> MemDomains {
        MemDomains::default()
    }
    fn st(&self) -> std::sync::MutexGuard<'_, DomState> {
        self.st.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn put(&self, r: RouteRow) {
        self.st().routes.push(r);
    }
    /// F-SDK-7498: say whether the core serves the domains (served by default).
    pub fn set_served(&self, on: bool) {
        self.unserved.store(!on, std::sync::atomic::Ordering::SeqCst);
    }
    /// F-SDK-7498: the certificate list call fails (`true`) or answers (`false`).
    pub fn set_certs_fail(&self, on: bool) {
        self.certs_fail.store(on, std::sync::atomic::Ordering::SeqCst);
    }
    pub fn put_cert(&self, c: CertRow) {
        self.st().certs.push(c);
    }
    pub fn set_found(&self, f: Option<Result<usize, String>>) {
        self.st().found = f;
    }
    pub fn add_send(&self, c: SendChoice) {
        self.st().sends.push(c);
    }
    pub fn set_tick_lines(&self, l: Vec<String>) {
        self.st().tick_lines = l;
    }
    pub fn looks(&self) -> u32 {
        self.st().look_asked
    }
    pub fn listener_now(&self) -> Listener {
        self.st().listener.clone()
    }
    pub fn store() -> RouteRow {
        RouteRow {
            host: "store.local".into(),
            path: "/".into(),
            target_text: "port 30580 on this device".into(),
            scheme: Scheme::Http,
            websocket: true,
            public: false,
            access_text: "people of this device".into(),
            cert: None,
            cert_state: None,
            send: "port".into(),
            local_port: 30_580,
            peer: String::new(),
        }
    }
}

impl DomainsPort for MemDomains {
    fn served(&self) -> bool {
        !self.unserved.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn routes(&self) -> Vec<RouteRow> {
        self.st().routes.clone()
    }
    fn listener(&self) -> Listener {
        self.st().listener.clone()
    }
    fn certs(&self) -> Result<Vec<CertRow>, String> {
        if self.certs_fail.load(std::sync::atomic::Ordering::SeqCst) {
            return Err("the core did not answer".into());
        }
        Ok(self.st().certs.clone())
    }
    fn send_choices(&self) -> Vec<SendChoice> {
        self.st().sends.clone()
    }
    fn discover(&self) {
        let mut s = self.st();
        s.look_asked += 1;
        if s.found.is_none() {
            s.found = Some(Ok(2));
        }
    }
    fn discovered(&self) -> Option<Result<usize, String>> {
        self.st().found.clone()
    }
    fn save_route(&self, d: &RouteDraft) -> Result<String, String> {
        self.base.gate()?;
        let host = d.host.trim().to_ascii_lowercase();
        if host.is_empty() || !host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '*')) {
            return Err(format!("`{host}` is not a name a route can have: letters, digits, dots and dashes."));
        }
        if !d.path.starts_with('/') {
            return Err("The path starts with /.".into());
        }
        if d.scheme == Scheme::Https && d.cert == CertPick::None {
            return Err("An https route needs a certificate: pick a vault one or make a trial one.".into());
        }
        let mut s = self.st();
        let cert = match (&d.cert, d.scheme) {
            (CertPick::Vault(n), Scheme::Https) => Some(n.clone()),
            (CertPick::Trial, Scheme::Https) => Some(format!("trial-{host}")),
            _ => None,
        };
        let row = RouteRow {
            host: host.clone(),
            path: d.path.clone(),
            target_text: if d.send == "peer" { format!("{}:{} over a VPN", d.peer_addr, d.peer_port) } else if d.send == "port" { format!("port {} on this device", d.local_port) } else { d.send.clone() },
            scheme: d.scheme,
            websocket: d.websocket,
            public: d.public,
            access_text: if d.public { "anyone who can reach the port".into() } else { "people of this device".into() },
            cert_state: cert.as_ref().map(|_| "valid for 90 days".to_string()),
            cert,
            send: d.send.clone(),
            local_port: d.local_port,
            peer: if d.send == "peer" { format!("{}:{}", d.peer_addr, d.peer_port) } else { String::new() },
        };
        self.base.log("domains.route", &format!("{host}{}", d.path));
        let at = d.old.as_ref().and_then(|(h, p)| s.routes.iter().position(|r| &r.host == h && &r.path == p));
        match at {
            Some(i) => s.routes[i] = row,
            None => s.routes.push(row),
        }
        let running = s.listener.running;
        Ok(format!("Saved {host}{}. {}", d.path, if running { "The listener serves it now." } else { "The listener is off: switch it on from the page." }))
    }
    fn remove_route(&self, host: &str, path: &str) -> Result<String, String> {
        self.base.gate()?;
        let mut s = self.st();
        let at = s.routes.iter().position(|r| r.host == host && r.path == path).ok_or("That route is gone.")?;
        let r = s.routes.remove(at);
        self.base.log("domains.route_remove", &format!("{}{}", r.host, r.path));
        Ok(format!("{}{}", r.host, r.path))
    }
    fn set_listener(&self, c: &ListenerChange) -> Result<String, String> {
        self.base.gate()?;
        let mut s = self.st();
        for (p, std_port) in [(c.http_port, 80u16), (c.https_port, 443)] {
            if let Some(p) = p {
                if p < 1024 && !(p == std_port && c.standard_ports_approved) {
                    return Err(format!("Port {p} needs the right to bind low ports: approve the standard ports 80 and 443 to use them."));
                }
            }
        }
        self.base.log("domains.listener", &format!("{c:?}"));
        if let Some(e) = c.enabled {
            s.listener.enabled = e;
            s.listener.running = e;
            s.listener.line = if e { "on".into() } else { "off".into() };
            if !e {
                s.listener.firewall = false;
            }
        }
        if let Some(p) = c.http_port {
            s.listener.http_port = p;
        }
        if let Some(p) = c.https_port {
            s.listener.https_port = p;
        }
        if let Some(f) = c.firewall {
            s.listener.firewall = f;
            s.listener.firewall_until = f && c.firewall_hours.is_some();
        }
        Ok(format!("Listener is {}: ports {} and {}", if s.listener.enabled { "on" } else { "off" }, s.listener.http_port, s.listener.https_port))
    }
    fn trial_cert(&self, host: &str, path: &str) -> Result<String, String> {
        self.base.gate()?;
        let mut s = self.st();
        let name = format!("trial-{host}");
        s.certs.push(CertRow { name: name.clone(), line: format!("{name}: self-signed, valid for 90 days"), days: 90, problem: None });
        if let Some(r) = s.routes.iter_mut().find(|r| r.host == host && r.path == path && r.scheme == Scheme::Https) {
            r.cert = Some(name.clone());
        }
        Ok(name)
    }
    fn import_cert(&self, name: &str, host: &str, chain_path: &str, key_path: &str) -> Result<String, String> {
        self.base.gate()?;
        if name.trim().is_empty() || host.trim().is_empty() || chain_path.trim().is_empty() || key_path.trim().is_empty() {
            return Err("Give the name, the host and both files.".into());
        }
        self.st().certs.push(CertRow { name: name.trim().to_string(), line: format!("{}: valid for 60 days", name.trim()), days: 60, problem: None });
        Ok(format!("valid for 60 days, for {}", host.trim()))
    }
    fn tick(&self) -> Vec<String> {
        std::mem::take(&mut self.st().tick_lines)
    }
    fn busy(&self) -> Option<String> {
        self.base.with(|b| b.busy.clone())
    }
}

// ---- Remote access, Connect a client, Machines for flows, SFTP ---------------------------------------------------------------------------

/// The web-access service as the page shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WebStatus {
    pub on: bool,
    pub listening: bool,
    pub port: u16,
    /// "Off: nothing listens ...", "Listening ..."
    pub line: String,
    pub error: String,
    /// The addresses to open in the browser of the other computer.
    pub urls: Vec<String>,
    /// SHA-256 fingerprint, `AA:BB:..` (none while the certificate is being made).
    pub fingerprint: Option<String>,
    /// There is an administrator account with a password (without one it cannot be switched on).
    pub has_admin_password: bool,
    /// What it exposes (a fixed sentence).
    pub exposes: String,
    /// A front end started at boot (or by the first-run adopt page) listens: Stop closes it too (KI-3964).
    pub boot: bool,
}

/// How a Stop of the web service ended (D-RA-STOP).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StopWeb {
    /// Closed: the sentence for the person and the detail of the audit line `webaccess.stopped` (counts and ports only).
    Done { say: String, detail: String },
    /// A computer with no screen: nothing was changed; the card's question comes first.
    NeedsCard(String),
}

/// A QR code: `size` modules a side, row by row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Qr {
    pub size: usize,
    pub bits: Vec<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub url: String,
    pub qr: Option<Qr>,
    pub minutes_left: u32,
}

/// F-MOB-07: a signed pairing offer (experimental): the link and code like the plain one-time link, and the first digits of the signing key and of the
/// certificate, which the person compares on the phone before accepting. Never the token on its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub link: Link,
    /// The first digits of the instance's signing key, in groups of four (`3fa9 c1d2`).
    pub key_start: String,
    /// The first digits of the certificate's fingerprint, in groups of four (empty: the offer carries none).
    pub fingerprint_start: String,
}

/// F-CLIENT-14: the choices of how long a kept sign-in lasts, in days (0 is off).
pub const KEEP_DAYS: [i64; 5] = [0, 1, 7, 14, 30];

/// What a choice says in words.
pub fn keep_days_words(days: i64) -> String {
    match days {
        0 => "Staying signed in is off: every device asks for the password, and kept sign-ins stop working.".into(),
        1 => "A kept sign-in lasts 1 day from its last use.".into(),
        n => format!("A kept sign-in lasts {n} days from its last use."),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub by: String,
    pub last_seen: String,
    pub active: bool,
    /// A session of this device is open now (the core says so; a core that cannot says `false`).
    pub online: bool,
}

/// What the discovery answer (`GET /.well-known/iyakki`) tells a phone, and whether this computer gives it (F-SET-140).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveryView {
    pub on: bool,
    pub product: String,
    pub version: String,
    pub name: String,
    /// The SHA-256 of the certificate, 64 lower-case hex digits (empty while the certificate is made).
    pub fingerprint: String,
}

/// One switch of a device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Permission {
    pub name: String,
    pub on: bool,
    pub what: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Machine {
    pub name: String,
    pub url: String,
    /// The NAME of the vault entry that holds the token (never the token).
    pub token: String,
    pub private_ca: bool,
}

/// The SFTP server as the page shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SftpStatus {
    pub running: bool,
    pub port: u16,
    pub lines: Vec<String>,
    pub expiry_words: String,
    pub addresses: Vec<String>,
    pub users: Vec<String>,
    pub password_login: bool,
    /// `(account, fingerprints)`.
    pub keys: Vec<(String, Vec<String>)>,
    /// Why it cannot start now.
    pub problem: Option<String>,
    pub host_fingerprint: String,
    pub host_fingerprint_rsa: String,
    pub host_fingerprint_ec: String,
    /// The words of the question before it starts, or before password login is allowed.
    pub start_card: String,
    pub password_card: String,
}

/// One remote client mode as the page shows it (F-SDK-1424).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModeLine {
    /// `frame`, `pixel` or `browser`.
    pub name: String,
    pub label: String,
    pub cost: String,
    pub ready: bool,
    /// The stable code of why it is not ready (empty when ready).
    pub code: String,
    pub reason: String,
}

/// The remote client mode picker as the page shows it: the machine default, the person's own choice and the three modes with their readiness.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModesStatus {
    pub experimental: String,
    /// The name of the machine's default mode.
    pub machine_default: String,
    /// The name of the person's own choice (`None`: they follow the machine default).
    pub person: Option<String>,
    /// The name of the mode served now (`None`: nothing can be served).
    pub serving: Option<String>,
    pub rows: Vec<ModeLine>,
    /// The words of the last fallback of this person, empty when there was none.
    pub last_fallback: String,
}

pub trait RemotePort: AreaPort {
    // the remote client modes (experimental): the core keeps the choices and audits every change itself
    /// The picker's state; `Err(why)` when this core serves no picker (an older core).
    fn modes(&self) -> Result<ModesStatus, String>;
    /// Choose a mode: `machine` is the machine's default (administrators), else the person's own (`default` goes back to the machine's).
    fn set_mode(&self, machine: bool, name: &str) -> Result<String, String>;
    // web access
    fn web(&self) -> WebStatus;
    fn set_web(&self, on: bool) -> Result<String, String>;
    /// Stop: the switch off and every listener of the front end closed (the one of the boot too). `confirmed`: the person said yes to the card.
    fn stop_web(&self, confirmed: bool) -> Result<StopWeb, String>;
    /// The port for browsers, as typed.
    fn set_web_port(&self, text: &str) -> Result<String, String>;
    // connect a client (experimental)
    fn connect_on(&self) -> bool;
    fn set_connect(&self, on: bool) -> Result<String, String>;
    fn make_link(&self) -> Result<Link, String>;
    /// F-MOB-07: whether this core can make a signed pairing offer (an older core cannot: the page shows no row for it).
    fn offers_available(&self) -> bool {
        false
    }
    /// F-MOB-07: make a signed pairing offer. The core signs it with the instance's own key and spends one one-time token; the port refuses in words.
    fn make_offer(&self) -> Result<Offer, String> {
        Err("This computer does not offer that yet.".into())
    }
    fn devices(&self) -> Vec<Device>;
    fn revoke(&self, id: &str) -> Result<String, String>;
    /// D-CONN-1 "Keep this device signed in": until when this device is kept signed in, in words (`20 Dec 2026`); none when it is not. Never the ticket.
    fn signed_in_until(&self, _id: &str) -> Option<String> {
        None
    }
    /// Sign one device out: its kept sign-in ends and an open session of it closes within a second; the device stays added. `Ok` says what happened.
    fn sign_out_device(&self, _id: &str) -> Result<String, String> {
        Err("This computer does not offer that yet.".into())
    }
    /// F-CLIENT-14: how many days a kept sign-in lasts (0: staying signed in is off); none where this core has no such setting.
    fn keep_days(&self) -> Option<i64> {
        None
    }
    /// Choose how many days (0, 1, 7, 14 or 30); an administrator only.
    fn set_keep_days(&self, _days: i64) -> Result<String, String> {
        Err("This computer does not offer that yet.".into())
    }
    /// Sign every device out ("Sign out everywhere").
    fn sign_out_all(&self) -> Result<String, String> {
        Err("This computer does not offer that yet.".into())
    }
    fn permissions(&self, id: &str) -> Vec<Permission>;
    /// `(role, what the role does)`.
    fn role(&self, id: &str) -> (String, String);
    fn set_permission(&self, id: &str, index: usize, on: bool) -> Result<String, String>;
    fn next_role(&self, id: &str) -> Result<String, String>;
    /// The discovery answer as it is now; `None` where this core has no such answer to show (an older core).
    fn discovery(&self) -> Option<DiscoveryView> {
        None
    }
    /// Switch the discovery answer on or off.
    fn set_discovery(&self, _on: bool) -> Result<String, String> {
        Err("This computer does not offer that yet.".into())
    }
    // machines for flows
    fn machines(&self) -> Vec<Machine>;
    fn max_machines(&self) -> usize;
    /// `ca` is the text as pasted (the port cuts the PEM blocks out and refuses a key).
    fn add_machine(&self, name: &str, url: &str, token_name: &str, ca: &str) -> Result<String, String>;
    fn forget_machine(&self, name: &str) -> Result<String, String>;
    // the SFTP file server
    fn sftp(&self) -> SftpStatus;
    fn sftp_start(&self) -> Result<String, String>;
    fn sftp_stop(&self) -> Result<String, String>;
    fn sftp_password_login(&self, on: bool) -> Result<String, String>;
    fn sftp_users(&self, users: &[String]) -> Result<String, String>;
    fn sftp_add_key(&self, user: &str, line: &str) -> Result<String, String>;
    fn sftp_remove_key(&self, user: &str, fingerprint: &str) -> Result<String, String>;
    /// Move to the next time limit; the words of the new one.
    fn sftp_next_expiry(&self) -> Result<String, String>;
    fn busy(&self) -> Option<String>;
}

struct RemoteState {
    web: WebStatus,
    connect: bool,
    link: Option<Link>,
    devices: Vec<Device>,
    perms: Vec<(String, Vec<Permission>, String)>,
    machines: Vec<Machine>,
    sftp: SftpStatus,
    expiries: usize,
    modes: ModesStatus,
    modes_error: Option<String>,
    screen: bool,
    discovery_on: bool,
    /// D-CONN-1: devices kept signed in, `(id, until in words)`.
    kept: Vec<(String, String)>,
    /// F-CLIENT-14: days a kept sign-in lasts (0: off).
    keep_days: i64,
    /// F-MOB-07: the fake makes signed offers (`enable_offers`), or refuses with these words.
    offers: bool,
    offers_refused: Option<String>,
}

impl Default for RemoteState {
    fn default() -> RemoteState {
        RemoteState {
            web: WebStatus { on: false, listening: false, port: 8443, line: "Off: nothing listens, no browser can reach this desktop".into(), error: String::new(), urls: vec!["https://iyakki-30ed15.local:8443".into(), "https://192.168.1.20:8443".into()], fingerprint: Some("AA:BB:CC:DD:EE:FF:00:11:22:33:44:55:66:77:88:99:AA:BB:CC:DD:EE:FF:00:11:22:33:44:55:66:77:88:99".into()), has_admin_password: true, exposes: "A person who signs in here sees and controls everything this account can.".into(), boot: false },
            connect: false,
            link: None,
            devices: Vec::new(),
            perms: Vec::new(),
            machines: Vec::new(),
            sftp: SftpStatus {
                running: false,
                port: 2222,
                lines: vec!["SFTP file server: off".into(), "Nobody is connected.".into()],
                expiry_words: "for 1 hour".into(),
                addresses: Vec::new(),
                users: vec!["admin".into()],
                password_login: false,
                keys: vec![("admin".into(), Vec::new())],
                problem: Some("nobody could log in: add a key (K) or allow password login (W)".into()),
                host_fingerprint: String::new(),
                host_fingerprint_rsa: String::new(),
                host_fingerprint_ec: String::new(),
                start_card: "Start the SFTP file server? It opens port 2222 to the local network only. Accounts allowed: admin. They log in with a key. It stops by itself for 1 hour.".into(),
                password_card: "Let the accounts (admin) log in to SFTP with their account password as well as keys? Anyone on the local network could then try to guess a password.".into(),
            },
            expiries: 0,
            modes_error: None,
            screen: true,
            discovery_on: true,
            kept: Vec::new(),
            keep_days: 14,
            offers: false,
            offers_refused: None,
            modes: ModesStatus {
                experimental: "Experimental, off by default".into(),
                machine_default: "pixel".into(),
                person: None,
                serving: Some("pixel".into()),
                rows: [("frame", "Frame", "Lowest bandwidth: plain pages, no scripts."), ("pixel", "Screen picture", "Works for every app; the most bandwidth."), ("browser", "My browser", "Your own browser through the IYAKKI connect program.")]
                    .iter()
                    .map(|(n, l, c)| ModeLine { name: n.to_string(), label: l.to_string(), cost: c.to_string(), ready: true, code: String::new(), reason: String::new() })
                    .collect(),
                last_fallback: String::new(),
            },
        }
    }
}

/// The in-memory remote access, client link, machines and SFTP server.
#[derive(Clone, Default)]
pub struct MemRemote {
    base: Shared,
    st: Arc<Mutex<RemoteState>>,
}
fake_area!(MemRemote);

const EXPIRY_WORDS: [&str; 3] = ["for 1 hour", "for 8 hours", "until you stop it"];

impl MemRemote {
    pub fn new() -> MemRemote {
        MemRemote::default()
    }
    fn st(&self) -> std::sync::MutexGuard<'_, RemoteState> {
        self.st.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn set_has_admin_password(&self, v: bool) {
        self.st().web.has_admin_password = v;
    }
    pub fn put_device(&self, d: Device, perms: &[(&str, bool)]) {
        let mut s = self.st();
        s.perms.push((d.id.clone(), perms.iter().map(|(n, on)| Permission { name: n.to_string(), on: *on, what: format!("use {n}") }).collect(), "viewer".into()));
        s.devices.push(d);
    }
    /// A device kept signed in until `until` (words).
    /// F-MOB-07: the fake core can make signed pairing offers.
    pub fn enable_offers(&self) {
        self.st().offers = true;
    }
    /// F-MOB-07: the next offers are refused with these words.
    pub fn refuse_offers(&self, why: &str) {
        self.st().offers_refused = Some(why.to_string());
    }
    pub fn put_kept(&self, id: &str, until: &str) {
        let mut s = self.st();
        s.kept.retain(|k| k.0 != id);
        s.kept.push((id.into(), until.into()));
    }
    /// The days a kept sign-in lasts now.
    pub fn keep_days(&self) -> Option<i64> {
        RemotePort::keep_days(self)
    }
    pub fn put_machine(&self, m: Machine) {
        self.st().machines.push(m);
    }
    pub fn put_sftp_key(&self, user: &str, fp: &str) {
        let mut s = self.st();
        s.sftp.problem = None;
        match s.sftp.keys.iter_mut().find(|k| k.0 == user) {
            Some(k) => k.1.push(fp.to_string()),
            None => s.sftp.keys.push((user.to_string(), vec![fp.to_string()])),
        }
    }
    /// A mode is (not) ready, with the stable code and the reason.
    pub fn put_mode_ready(&self, name: &str, ready: bool, code: &str, reason: &str) {
        let mut s = self.st();
        if let Some(r) = s.modes.rows.iter_mut().find(|r| r.name == name) {
            r.ready = ready;
            r.code = code.to_string();
            r.reason = reason.to_string();
        }
    }
    /// The core serves no picker (an older core): the page says so.
    pub fn set_modes_unavailable(&self, why: Option<&str>) {
        self.st().modes_error = why.map(str::to_string);
    }
    pub fn modes_now(&self) -> ModesStatus {
        self.st().modes.clone()
    }
    pub fn web_now(&self) -> WebStatus {
        self.st().web.clone()
    }
    /// A front end started at boot listens on `port`; `screen`: this computer has one (Stop closes at once) or not (Stop asks first).
    pub fn open_boot_door(&self, port: u16, screen: bool) {
        let mut s = self.st();
        s.web.boot = true;
        s.web.listening = true;
        s.web.port = port;
        s.web.line = format!("on (set at boot), port {port}");
        s.screen = screen;
    }
    pub fn sftp_now(&self) -> SftpStatus {
        self.st().sftp.clone()
    }
}

impl RemotePort for MemRemote {
    fn discovery(&self) -> Option<DiscoveryView> {
        Some(DiscoveryView { on: self.st().discovery_on, product: "IYAKKI".into(), version: "0.1.0-test".into(), name: "Desk".into(), fingerprint: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".into() })
    }
    fn set_discovery(&self, on: bool) -> Result<String, String> {
        self.base.gate()?;
        self.st().discovery_on = on;
        Ok(if on { "This computer answers a phone that looks for it on the network.".into() } else { "This computer no longer answers a phone that looks for it: it is found only by its address.".into() })
    }
    fn modes(&self) -> Result<ModesStatus, String> {
        let s = self.st();
        match &s.modes_error {
            Some(e) => Err(e.clone()),
            None => Ok(s.modes.clone()),
        }
    }
    fn set_mode(&self, machine: bool, name: &str) -> Result<String, String> {
        self.base.gate()?;
        let broken = self.st().modes_error.clone();
        if let Some(e) = broken {
            return Err(e);
        }
        if machine && self.base.with(|b| b.not_admin) {
            return Err("Only administrators change the machine's default remote mode.".into());
        }
        if !machine && name != "default" && !["frame", "pixel", "browser"].contains(&name) {
            return Err(format!("{name} is not a remote client mode"));
        }
        if machine && name == "default" {
            return Err("The machine default is one of the three modes.".into());
        }
        let mut s = self.st();
        let old = if machine { s.modes.machine_default.clone() } else { s.modes.person.clone().unwrap_or_else(|| "machine default".into()) };
        if machine {
            s.modes.machine_default = name.to_string();
        } else {
            s.modes.person = if name == "default" { None } else { Some(name.to_string()) };
        }
        drop(s);
        // the core writes this line itself (a fake writes it so a test can see it was recorded)
        self.base.log("remote.mode.set", &format!("{} {old} -> {name}", if machine { "machine default" } else { "own choice" }));
        Ok(format!("Done: {}.", if machine { format!("the machine's default is now {name}") } else { format!("your own choice is now {name}") }))
    }
    fn web(&self) -> WebStatus {
        self.st().web.clone()
    }
    fn set_web(&self, on: bool) -> Result<String, String> {
        self.base.gate()?;
        let mut s = self.st();
        if on && !s.web.has_admin_password {
            return Err("Not switched on: this machine has no administrator account with a password, so nobody could sign in safely. Make one in Settings, Account first.".into());
        }
        s.web.on = on;
        s.web.listening = on;
        s.web.line = if on { format!("On, listening on port {}", s.web.port) } else { "Off: nothing listens, no browser can reach this desktop".into() };
        Ok(if on { format!("Serving this desktop to browsers: open {}.", s.web.urls[0]) } else { "No longer serving this desktop to browsers: the port is closed within a few seconds and open sessions end.".into() })
    }
    fn stop_web(&self, confirmed: bool) -> Result<StopWeb, String> {
        self.base.gate()?;
        let mut s = self.st();
        if !s.screen && !confirmed && (s.web.boot || s.web.on) {
            return Ok(StopWeb::NeedsCard("This is the only way to reach this computer. Closing it locks you out unless you have another way in (a screen, SSH or the dev client). Close it?".into()));
        }
        let port = s.web.port;
        let closed = s.web.boot;
        s.web.on = false;
        s.web.listening = false;
        s.web.boot = false;
        s.web.line = if closed { "off: nothing listens (the boot front end stays closed until the next start)".into() } else { "Off: nothing listens, no browser can reach this desktop".into() };
        Ok(StopWeb::Done {
            say: "No longer serving this desktop to browsers: the port is closed and open sessions end.".into(),
            detail: if closed { format!("the switch is off; closed 1 boot listener: port {port}") } else { "the switch is off; no boot listener was open".into() },
        })
    }
    fn set_web_port(&self, text: &str) -> Result<String, String> {
        self.base.gate()?;
        let p: u16 = text.trim().parse().map_err(|_| "The port is a number from 1024 to 65535.".to_string())?;
        if p < 1024 {
            return Err("The port is a number from 1024 to 65535.".into());
        }
        let mut s = self.st();
        s.web.port = p;
        Ok(format!("The port for browsers is {p}.{}", if s.web.on { " It follows within a few seconds (the listener is opened again)." } else { " It is used when you switch the service on." }))
    }
    fn connect_on(&self) -> bool {
        self.st().connect
    }
    fn set_connect(&self, on: bool) -> Result<String, String> {
        self.base.gate()?;
        let mut s = self.st();
        s.connect = on;
        if !on {
            s.link = None;
        }
        Ok(if on { "Client connections (experimental) are on. Make a one-time link with l. Web access above must be on too, because clients come in through it.".into() } else { "Client connections are off: the endpoint answers nothing and open client sessions end within a second.".into() })
    }
    fn make_link(&self) -> Result<Link, String> {
        self.base.gate()?;
        let mut s = self.st();
        if !s.connect {
            return Err("Switch client connections on first (k).".into());
        }
        let l = Link { url: "https://iyakki-30ed15.local:8443/c#one-time-token".into(), qr: Some(Qr { size: 3, bits: vec![true, false, true, false, true, false, true, false, true] }), minutes_left: 10 };
        s.link = Some(l.clone());
        Ok(l)
    }
    fn offers_available(&self) -> bool {
        self.st().offers
    }
    fn make_offer(&self) -> Result<Offer, String> {
        self.base.gate()?;
        let s = self.st();
        if !s.offers {
            return Err("This computer does not offer that yet.".into());
        }
        if let Some(why) = &s.offers_refused {
            return Err(why.clone());
        }
        let link = Link { url: "iyakki://offer#AbCdEf".into(), qr: Some(Qr { size: 3, bits: vec![true, false, true, false, true, false, true, false, true] }), minutes_left: 15 };
        Ok(Offer { link, key_start: "3fa9 c1d2".into(), fingerprint_start: "9b2e 44aa".into() })
    }
    fn devices(&self) -> Vec<Device> {
        self.st().devices.clone()
    }
    fn revoke(&self, id: &str) -> Result<String, String> {
        self.base.gate()?;
        let mut s = self.st();
        let d = s.devices.iter_mut().find(|d| d.id == id).ok_or("There is no device with that number.")?;
        if !d.active {
            return Err("That device is revoked already.".into());
        }
        d.active = false;
        Ok(format!("{} is revoked: it cannot connect again and its open session ends within a second.", d.name))
    }
    fn signed_in_until(&self, id: &str) -> Option<String> {
        self.st().kept.iter().find(|k| k.0 == id).map(|k| k.1.clone())
    }
    fn sign_out_device(&self, id: &str) -> Result<String, String> {
        self.base.gate()?;
        let mut s = self.st();
        let name = s.devices.iter().find(|d| d.id == id && d.active).map(|d| d.name.clone()).ok_or("There is no device with that number.")?;
        let had = s.kept.iter().any(|k| k.0 == id);
        s.kept.retain(|k| k.0 != id);
        Ok(if had { format!("{name} is signed out: it asks for the password the next time. It stays added.") } else { format!("{name} was not kept signed in.") })
    }
    fn keep_days(&self) -> Option<i64> {
        Some(self.st().keep_days)
    }
    fn set_keep_days(&self, days: i64) -> Result<String, String> {
        self.base.gate()?;
        if !KEEP_DAYS.contains(&days) {
            return Err("Choose 0, 1, 7, 14 or 30 days.".into());
        }
        self.st().keep_days = days;
        Ok(keep_days_words(days))
    }
    fn sign_out_all(&self) -> Result<String, String> {
        self.base.gate()?;
        self.st().kept.clear();
        Ok("Every device is signed out: each asks for the password the next time. They stay added.".into())
    }
    fn permissions(&self, id: &str) -> Vec<Permission> {
        self.st().perms.iter().find(|p| p.0 == id).map(|p| p.1.clone()).unwrap_or_default()
    }
    fn role(&self, id: &str) -> (String, String) {
        let s = self.st();
        let r = s.perms.iter().find(|p| p.0 == id).map(|p| p.2.clone()).unwrap_or_default();
        let what = match r.as_str() {
            "viewer" => "only watches",
            "listener" => "watches and hears",
            "presenter" => "shows its own screen",
            _ => "may ask for everything",
        };
        (r, what.to_string())
    }
    fn set_permission(&self, id: &str, index: usize, on: bool) -> Result<String, String> {
        self.base.gate()?;
        let mut s = self.st();
        let name = s.devices.iter().find(|d| d.id == id).map(|d| d.name.clone()).unwrap_or_default();
        let p = s.perms.iter_mut().find(|p| p.0 == id).and_then(|p| p.1.get_mut(index)).ok_or("There is no such switch.")?;
        p.on = on;
        Ok(if on { format!("{name} may now ask to {}. Where it says asked every use, a card still comes up on the machine each time.", p.what) } else { format!("{name} may no longer {}. It is refused from its next request.", p.what) })
    }
    fn next_role(&self, id: &str) -> Result<String, String> {
        self.base.gate()?;
        let mut s = self.st();
        let name = s.devices.iter().find(|d| d.id == id).map(|d| d.name.clone()).unwrap_or_default();
        let p = s.perms.iter_mut().find(|p| p.0 == id).ok_or("There is no such device.")?;
        const ROLES: [&str; 4] = ["viewer", "listener", "presenter", "full"];
        let i = ROLES.iter().position(|r| *r == p.2).map_or(0, |i| (i + 1) % ROLES.len());
        p.2 = ROLES[i].to_string();
        Ok(format!("{name} is on the role {}.", ROLES[i]))
    }
    fn machines(&self) -> Vec<Machine> {
        self.st().machines.clone()
    }
    fn max_machines(&self) -> usize {
        16
    }
    fn add_machine(&self, name: &str, url: &str, token_name: &str, ca: &str) -> Result<String, String> {
        self.base.gate()?;
        if token_name.trim().is_empty() || token_name.contains(' ') {
            return Err("give the NAME of the vault entry that holds the token (never the token itself)".into());
        }
        if !url.starts_with("https://") {
            return Err("The address is https, host and port only.".into());
        }
        if ca.contains("PRIVATE KEY") {
            return Err("That is a private key: paste the public certificate only.".into());
        }
        let mut s = self.st();
        if s.machines.len() >= 16 && !s.machines.iter().any(|m| m.name == name) {
            return Err("Up to 16 machines.".into());
        }
        let m = Machine { name: name.trim().to_string(), url: url.trim().to_string(), token: token_name.trim().to_string(), private_ca: !ca.trim().is_empty() };
        match s.machines.iter().position(|x| x.name == m.name) {
            Some(i) => s.machines[i] = m.clone(),
            None => s.machines.push(m.clone()),
        }
        Ok(format!("Saved the machine {} at {}{}.", m.name, m.url, if m.private_ca { " with its private authority's certificate" } else { "" }))
    }
    fn forget_machine(&self, name: &str) -> Result<String, String> {
        self.base.gate()?;
        let mut s = self.st();
        let at = s.machines.iter().position(|m| m.name == name).ok_or("No machine has that name.")?;
        s.machines.remove(at);
        Ok(format!("Forgot the machine {name}."))
    }
    fn sftp(&self) -> SftpStatus {
        self.st().sftp.clone()
    }
    fn sftp_start(&self) -> Result<String, String> {
        self.base.gate()?;
        let mut s = self.st();
        if let Some(p) = s.sftp.problem.clone() {
            return Err(format!("Not started: {p}."));
        }
        s.sftp.running = true;
        s.sftp.host_fingerprint = "SHA256:hostkeyfingerprint".into();
        s.sftp.addresses = vec!["192.168.1.20".into()];
        Ok(format!("The SFTP server is on at port {}.", s.sftp.port))
    }
    fn sftp_stop(&self) -> Result<String, String> {
        self.base.gate()?;
        self.st().sftp.running = false;
        Ok("The SFTP server is stopped and its firewall opening is closed.".into())
    }
    fn sftp_password_login(&self, on: bool) -> Result<String, String> {
        self.base.gate()?;
        let mut s = self.st();
        if on && s.sftp.users.is_empty() {
            return Err("Allow an account first (U).".into());
        }
        s.sftp.password_login = on;
        if on {
            s.sftp.problem = None;
        }
        Ok(if on { "SFTP logins with an account password are allowed, besides keys.".into() } else { "SFTP logins with an account password are off: keys only.".into() })
    }
    fn sftp_users(&self, users: &[String]) -> Result<String, String> {
        self.base.gate()?;
        let mut s = self.st();
        s.sftp.users = users.to_vec();
        Ok(if users.is_empty() { "Nobody may log in to SFTP now.".into() } else { format!("SFTP accounts allowed: {}.", users.join(", ")) })
    }
    fn sftp_add_key(&self, user: &str, line: &str) -> Result<String, String> {
        self.base.gate()?;
        if line.contains("PRIVATE KEY") || line.contains("-----BEGIN") || !line.starts_with("ssh-") {
            return Err("That is not a public key line. Never paste a private key.".into());
        }
        let fp = format!("SHA256:{}", line.split_whitespace().nth(1).unwrap_or("key").chars().take(10).collect::<String>());
        self.put_sftp_key(user, &fp);
        Ok(format!("Key {fp} added for {user}."))
    }
    fn sftp_remove_key(&self, user: &str, fingerprint: &str) -> Result<String, String> {
        self.base.gate()?;
        let mut s = self.st();
        let k = s.sftp.keys.iter_mut().find(|k| k.0 == user).ok_or("No key of that account.")?;
        let at = k.1.iter().position(|f| f == fingerprint.trim()).ok_or("No such key.")?;
        k.1.remove(at);
        Ok(format!("Key removed for {user}."))
    }
    fn sftp_next_expiry(&self) -> Result<String, String> {
        self.base.gate()?;
        let mut s = self.st();
        s.expiries = (s.expiries + 1) % EXPIRY_WORDS.len();
        s.sftp.expiry_words = EXPIRY_WORDS[s.expiries].into();
        Ok(format!("The SFTP server will stop by itself {} (counted from the next start).", EXPIRY_WORDS[s.expiries]))
    }
    fn busy(&self) -> Option<String> {
        self.base.with(|b| b.busy.clone())
    }
}
