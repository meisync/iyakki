//! The ports of the `network` Settings area (plan `docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md`, 2.2 and 2.4; row F-SDK-2468): what the Network
//! and Link pages ask of the machine ([`NetworkPort`], [`LinkPort`]) and an in-memory fake of each ([`MemNetwork`], [`MemLink`]). Share internet has its own
//! port in [`crate::shareports`]; the Bluetooth page takes the library's `BtPort`. The crate never touches the machine: the real implementation of each
//! trait is the shell adapter's, over the same hardware handle, Wi-Fi manager and private-address module the classic page used.
//!
//! The ports carry plain values: every sentence the old page composed from engine types arrives here as text. Slow work (a scan, a join, switching an
//! adapter, changing the address of a link) is started with a call and its end is read back with a poll ([`NetworkPort::take_done`]): the old page's
//! background job is the port's, the panel never waits. Every change returns the reason it was refused; the real port enforces the policy too.
//!
//! D-NETWORK-01: a change that can cut the connection in use is the panel's to ask about (it reads [`Adapter::in_use`] and [`Adapter::carries_session`]),
//! and to undo (the `restore_forgotten`, `use_saved` and `set_mac_mode` calls exist for the Revert button).

use std::sync::{Arc, Mutex};

/// What every page of the area asks: who the person is, the audit log.
pub trait AreaPort {
    /// The person is an administrator (every change on these pages is for administrators).
    fn is_admin(&self) -> bool;
    /// One line of the audit log (the action name and what was done; never a secret).
    fn audit(&self, action: &str, detail: &str);
}

/// The kind of a network adapter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Ethernet,
    Wifi,
}

impl Kind {
    pub fn word(self) -> &'static str {
        match self {
            Kind::Ethernet => "Ethernet",
            Kind::Wifi => "Wi-Fi",
        }
    }
}

/// One network adapter with what is known about it now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Adapter {
    pub name: String,
    pub kind: Kind,
    /// The interface is switched on.
    pub up: bool,
    /// A cable is plugged in, or the radio is joined to a network.
    pub carrier: bool,
    pub mac: String,
    /// Link speed in Mb/s, when known.
    pub speed: Option<u32>,
    pub ipv4: Option<String>,
    /// The network a Wi-Fi adapter is joined to.
    pub ssid: Option<String>,
    /// This adapter carries the connection the person is using now (the route to the internet, or the session of the screen they are on).
    pub in_use: bool,
    /// This adapter carries a remote session (SSH or the remote screen): switching it drops that session too.
    pub carries_session: bool,
}

impl Adapter {
    /// "Wi-Fi HomeNet on wlan0" or "Ethernet enp3s0": what to call the connection in a sentence.
    pub fn what(&self) -> String {
        match (&self.ssid, self.kind) {
            (Some(s), Kind::Wifi) => format!("Wi-Fi {s} on {}", self.name),
            _ => format!("{} {}", self.kind.word(), self.name),
        }
    }
}

/// One Wi-Fi network the scan saw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ap {
    pub ssid: String,
    /// Signal, 0 to 4 bars.
    pub bars: u8,
    /// "open", "WPA2", "WPA3", "WEP", "enterprise".
    pub security: String,
    pub band: String,
    /// It needs a password to join.
    pub secured: bool,
    /// The security is one this page can join (an enterprise network or WEP is joined through the chat or the classic Settings).
    pub joinable: bool,
    pub connected: bool,
    pub saved: bool,
}

/// What to join: the typed values (the password is in memory until the call returns and is never audited).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JoinRequest {
    pub ssid: String,
    pub passphrase: String,
    pub hidden: bool,
}

/// What a WPA enterprise join needs (F-SDK-2472): the typed values; the password is in memory until the call returns and is never audited.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnterpriseJoin {
    pub ssid: String,
    pub hidden: bool,
    /// `PEAP`, `TTLS` or `TLS`.
    pub method: String,
    pub identity: String,
    /// The outer (anonymous) name some networks want; empty for none.
    pub outer_name: String,
    /// Not for TLS.
    pub password: String,
    /// The certificate authority file that checks the network's server (a full path).
    pub ca_cert: String,
    pub server_name: String,
    /// TLS only (full paths).
    pub client_cert: String,
    pub private_key: String,
}

/// What is said before a WEP network is joined: it is not safe (the same words as the assistant's card).
pub const WEP_WARNING: &str = "WEP is an old protection that can be broken in minutes: anyone nearby can read what this computer sends over this network. Join only if you must, and do not sign in to anything private over it.";

/// A saved network (never its password).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    pub ssid: String,
    pub hidden: bool,
}

/// The private MAC address mode of an adapter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MacMode {
    Off,
    PerNetwork,
    Random,
}

impl MacMode {
    pub const ALL: [MacMode; 3] = [MacMode::Off, MacMode::PerNetwork, MacMode::Random];

    pub fn label(self) -> &'static str {
        match self {
            MacMode::Off => "Off: the hardware address",
            MacMode::PerNetwork => "A private address that stays the same on each network",
            MacMode::Random => "A new random address every time",
        }
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|m| *m == self).unwrap_or(0)
    }
}

/// The private MAC address facts of one adapter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MacRow {
    pub iface: String,
    pub kind: Kind,
    pub permanent: Option<String>,
    pub current: String,
    pub private: bool,
    pub mode: MacMode,
}

/// The Network page's port.
pub trait NetworkPort: AreaPort {
    /// F-SDK-9976a: whether the core serves the network facts (the adapters, the saved networks, the private addresses) at all. False is "the core did not serve this": the page says so and does not
    /// call it "no network adapter". The default is true.
    fn served(&self) -> bool {
        true
    }
    /// The adapters, Ethernet and Wi-Fi.
    fn adapters(&self) -> Vec<Adapter>;
    /// The sentence naming a Wi-Fi card that is in the machine but has no driver here, when there is one.
    fn no_driver_note(&self) -> Option<String>;
    /// The window on another computer: the host operating system owns the addresses.
    fn host_managed(&self) -> bool;
    /// Switch an adapter on (link up, ask for an address, free the radio) or off. Slow: read the end with [`NetworkPort::take_done`].
    fn set_adapter(&self, name: &str, on: bool) -> Result<(), String>;
    /// Look for Wi-Fi networks. Slow: read the list with [`NetworkPort::take_scan`].
    fn start_scan(&self) -> Result<(), String>;
    /// The end of the last scan, once.
    fn take_scan(&self) -> Option<Result<Vec<Ap>, String>>;
    /// Remember a network and use it (the adapter that scans and joins is the port's). Slow.
    fn join(&self, req: &JoinRequest) -> Result<(), String>;
    /// Join a WPA enterprise network (PEAP, TTLS or TLS with the certificate files named by their paths) and remember it. Slow. A port that cannot says so.
    fn join_enterprise(&self, _req: &EnterpriseJoin) -> Result<(), String> {
        Err("Enterprise networks are joined through the assistant on this computer.".into())
    }
    /// Join a WEP network with its key (the person has read [`WEP_WARNING`]) and remember it. Slow. A port that cannot says so.
    fn join_wep(&self, _ssid: &str, _key: &str, _hidden: bool) -> Result<(), String> {
        Err("WEP networks are joined through the assistant on this computer.".into())
    }
    /// Use a network that is already saved. Slow.
    fn use_saved(&self, ssid: &str) -> Result<(), String>;
    fn saved(&self) -> Vec<Saved>;
    /// Forget a saved network (the port keeps what it needs to put it back until the next forget).
    fn forget(&self, ssid: &str) -> Result<String, String>;
    /// Put back the network the last [`NetworkPort::forget`] removed (Revert).
    fn restore_forgotten(&self, ssid: &str) -> Result<String, String>;
    fn mac_rows(&self) -> Vec<MacRow>;
    /// Choose the private address mode of an adapter. It takes effect the next time the link comes up, or with [`NetworkPort::apply_mac`].
    fn set_mac_mode(&self, iface: &str, mode: MacMode) -> Result<String, String>;
    /// Change the address now: the link goes down for a few seconds and comes back. Slow.
    fn apply_mac(&self, iface: &str) -> Result<(), String>;
    /// The end of the last slow change (a join, a switch, an address change), once: the sentence to show or the reason it failed.
    fn take_done(&self) -> Option<Result<String, String>>;
    /// A slow change is running: what it is.
    fn busy(&self) -> Option<String>;
}

/// What the Link page reads about the connection in use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkFacts {
    /// The adapter in use, when there is one.
    pub adapter: Option<String>,
    pub kind: Option<Kind>,
    pub ssid: Option<String>,
    /// The live line of a Wi-Fi link ("signal 80%, 72 Mb/s").
    pub line: Option<String>,
    pub ipv4: Option<String>,
    pub gateway: Option<String>,
    pub speed: Option<u32>,
    /// What the sign-in check found.
    pub check: Check,
    /// The address of the sign-in page the network asked for (a hotel or cafe), an http or https address.
    pub sign_in_url: Option<String>,
}

/// The result of the check that looks for a sign-in page (a hotel or cafe network).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    Unknown,
    Online,
    NeedsSignIn,
    Offline,
}

impl Check {
    pub fn words(self) -> &'static str {
        match self {
            Check::Unknown => "Not checked yet.",
            Check::Online => "The internet answers: nothing to sign in to.",
            Check::NeedsSignIn => "This network asks for a sign-in before it gives the internet.",
            Check::Offline => "The network answers, but the internet does not.",
        }
    }
}

/// The Link page's port: the live look at the connection in use, the sign-in check and the choice of the Wi-Fi adapter.
pub trait LinkPort: AreaPort {
    fn facts(&self) -> LinkFacts;
    /// The heartbeat, with seconds since the page opened: the port reads the signal and runs the sign-in check on its own timers.
    fn tick(&self, secs: u64);
    fn wifi_adapters(&self) -> Vec<String>;
    /// The Wi-Fi adapter that scans and joins.
    fn wifi_adapter(&self) -> Option<String>;
    /// Use this adapter for scanning and joining (remembered). Does not change the connection in use.
    fn use_wifi_adapter(&self, name: &str) -> Result<String, String>;
    /// Ask the shell to open the sign-in page in the Browser (an http or https address only).
    fn open_sign_in(&self, url: &str) -> Result<String, String>;
}

// ---- the in-memory fakes ----------------------------------------------------------------------------------------------------------------

#[derive(Default)]
pub(crate) struct Base {
    pub(crate) not_admin: bool,
    pub(crate) audit: Vec<(String, String)>,
    pub(crate) refuse: Option<String>,
}

#[derive(Clone, Default)]
pub(crate) struct Shared(Arc<Mutex<Base>>);

impl Shared {
    pub(crate) fn with<R>(&self, f: impl FnOnce(&mut Base) -> R) -> R {
        f(&mut self.0.lock().unwrap_or_else(|e| e.into_inner()))
    }
    pub(crate) fn admin(&self) -> Result<(), String> {
        if self.with(|b| b.not_admin) {
            Err("Only an administrator can change the network.".into())
        } else {
            Ok(())
        }
    }
    /// `Err(why)` when a refusal was set (it is used up).
    pub(crate) fn gate(&self) -> Result<(), String> {
        self.admin()?;
        match self.with(|b| b.refuse.take()) {
            Some(r) => Err(r),
            None => Ok(()),
        }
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
            /// The audit lines `(action, detail)`.
            pub fn audit_log(&self) -> Vec<(String, String)> {
                self.base.with(|b| b.audit.clone())
            }
        }
    };
}
pub(crate) use fake_area;
pub(crate) use Shared as FakeBase;

pub(crate) fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Default)]
struct NetState {
    unserved: bool,
    adapters: Vec<Adapter>,
    aps: Vec<Ap>,
    saved: Vec<Saved>,
    forgotten: Option<Saved>,
    macs: Vec<MacRow>,
    done: Vec<Result<String, String>>,
    scan: Option<Result<Vec<Ap>, String>>,
    busy: Option<String>,
    host: bool,
    nodriver: Option<String>,
    calls: Vec<String>,
}

/// The in-memory Network page: two adapters (a wired one in use, a Wi-Fi one joined to a network), a scan list, saved networks and the address modes.
/// Every change is applied at once and its end waits to be read with `take_done`, as the real port's job would.
#[derive(Clone, Default)]
pub struct MemNetwork {
    base: Shared,
    st: Arc<Mutex<NetState>>,
}
fake_area!(MemNetwork);

impl MemNetwork {
    /// A laptop: Ethernet `enp3s0` (cable in, the connection in use) and Wi-Fi `wlan0` (switched on, not joined), nothing saved.
    pub fn new() -> MemNetwork {
        let m = MemNetwork::default();
        {
            let mut s = m.st();
            s.adapters = vec![
                Adapter { name: "enp3s0".into(), kind: Kind::Ethernet, up: true, carrier: true, mac: "aa:aa:aa:00:00:01".into(), speed: Some(1000), ipv4: Some("192.168.1.20".into()), ssid: None, in_use: true, carries_session: false },
                Adapter { name: "wlan0".into(), kind: Kind::Wifi, up: true, carrier: false, mac: "aa:aa:aa:00:00:02".into(), speed: None, ipv4: None, ssid: None, in_use: false, carries_session: false },
            ];
            s.macs = vec![
                MacRow { iface: "enp3s0".into(), kind: Kind::Ethernet, permanent: Some("aa:aa:aa:00:00:01".into()), current: "aa:aa:aa:00:00:01".into(), private: false, mode: MacMode::Off },
                MacRow { iface: "wlan0".into(), kind: Kind::Wifi, permanent: Some("aa:aa:aa:00:00:02".into()), current: "aa:aa:aa:00:00:02".into(), private: false, mode: MacMode::Off },
            ];
            s.aps = vec![
                Ap { ssid: "HomeNet".into(), bars: 4, security: "WPA2".into(), band: "5 GHz".into(), secured: true, joinable: true, connected: false, saved: false },
                Ap { ssid: "CafeOpen".into(), bars: 2, security: "open".into(), band: "2.4 GHz".into(), secured: false, joinable: true, connected: false, saved: false },
                Ap { ssid: "CorpAuth".into(), bars: 3, security: "enterprise".into(), band: "5 GHz".into(), secured: true, joinable: false, connected: false, saved: false },
                Ap { ssid: "OldWep".into(), bars: 2, security: "WEP".into(), band: "2.4 GHz".into(), secured: true, joinable: false, connected: false, saved: false },
            ];
        }
        m
    }

    fn st(&self) -> std::sync::MutexGuard<'_, NetState> {
        lock(&self.st)
    }

    /// The calls the page made, in order (`join HomeNet`, `adapter wlan0 off`, ...), never a password.
    pub fn calls(&self) -> Vec<String> {
        self.st().calls.clone()
    }

    /// Replace the adapters.
    pub fn set_adapters(&self, a: Vec<Adapter>) {
        self.st().adapters = a;
    }

    /// Change one adapter.
    pub fn edit_adapter(&self, name: &str, f: impl FnOnce(&mut Adapter)) {
        if let Some(a) = self.st().adapters.iter_mut().find(|a| a.name == name) {
            f(a);
        }
    }

    pub fn set_aps(&self, aps: Vec<Ap>) {
        self.st().aps = aps;
    }

    pub fn put_saved(&self, ssid: &str) {
        self.st().saved.push(Saved { ssid: ssid.into(), hidden: false });
    }

    /// Wi-Fi `wlan0` is joined to `ssid`, saved, and is the connection in use (the wired one is not).
    pub fn join_in_use(&self, ssid: &str) {
        let mut s = self.st();
        for a in &mut s.adapters {
            a.in_use = a.name == "wlan0";
            if a.name == "wlan0" {
                a.ssid = Some(ssid.into());
                a.carrier = true;
                a.ipv4 = Some("192.168.1.30".into());
            }
        }
        if !s.saved.iter().any(|k| k.ssid == ssid) {
            s.saved.push(Saved { ssid: ssid.into(), hidden: false });
        }
    }

    pub fn set_host_managed(&self, on: bool) {
        self.st().host = on;
    }

    pub fn set_no_driver(&self, text: Option<&str>) {
        self.st().nodriver = text.map(str::to_string);
    }

    /// A slow change is running: what it is (until `None`).
    pub fn set_busy(&self, text: Option<&str>) {
        self.st().busy = text.map(str::to_string);
    }

    /// The saved networks, by name.
    pub fn saved_names(&self) -> Vec<String> {
        self.st().saved.iter().map(|k| k.ssid.clone()).collect()
    }

    pub fn adapter(&self, name: &str) -> Option<Adapter> {
        self.st().adapters.iter().find(|a| a.name == name).cloned()
    }

    pub fn mac_of(&self, iface: &str) -> Option<MacRow> {
        self.st().macs.iter().find(|a| a.iface == iface).cloned()
    }

    /// The next join or use fails with this reason (the end is read with `take_done`).
    pub fn fail_next_join(&self, why: &str) {
        self.base.with(|b| b.refuse = Some(format!("job:{why}")));
    }

    fn gate(&self) -> Result<Option<String>, String> {
        self.base.admin()?;
        match self.base.with(|b| b.refuse.take()) {
            Some(r) => match r.strip_prefix("job:") {
                Some(j) => Ok(Some(j.to_string())),
                None => Err(r),
            },
            None => Ok(None),
        }
    }

    fn bring(s: &mut NetState, ssid: &str) {
        for a in &mut s.adapters {
            if a.kind == Kind::Wifi {
                a.ssid = Some(ssid.to_string());
                a.carrier = true;
                a.up = true;
                a.ipv4 = Some("192.168.1.30".into());
                a.in_use = true;
            } else {
                a.in_use = false;
            }
        }
        for p in &mut s.aps {
            p.connected = p.ssid == ssid;
        }
    }
}

impl MemNetwork {
    /// F-SDK-9976a: the made-up core does not serve the network facts (the lists then answer empty, as a core that did not answer does).
    pub fn set_unserved(&self, on: bool) {
        self.st().unserved = on;
    }
}

impl NetworkPort for MemNetwork {
    fn served(&self) -> bool {
        !self.st().unserved
    }
    fn adapters(&self) -> Vec<Adapter> {
        self.st().adapters.clone()
    }
    fn no_driver_note(&self) -> Option<String> {
        self.st().nodriver.clone()
    }
    fn host_managed(&self) -> bool {
        self.st().host
    }
    fn set_adapter(&self, name: &str, on: bool) -> Result<(), String> {
        let job = self.gate()?;
        let mut s = self.st();
        s.calls.push(format!("adapter {name} {}", if on { "on" } else { "off" }));
        let Some(a) = s.adapters.iter_mut().find(|a| a.name == name) else { return Err(format!("There is no adapter {name}.")) };
        if let Some(j) = job {
            s.done.push(Err(j));
            return Ok(());
        }
        a.up = on;
        a.carrier = on && a.kind == Kind::Ethernet;
        if !on {
            a.in_use = false;
            a.ssid = None;
            a.ipv4 = None;
        } else if a.kind == Kind::Ethernet {
            a.in_use = true;
            a.ipv4 = Some("192.168.1.20".into());
        }
        let word = if on { "on" } else { "off" };
        s.done.push(Ok(format!("{name} turned {word}.")));
        Ok(())
    }
    fn start_scan(&self) -> Result<(), String> {
        self.gate()?;
        let mut s = self.st();
        s.calls.push("scan".into());
        let saved: Vec<String> = s.saved.iter().map(|k| k.ssid.clone()).collect();
        let list: Vec<Ap> = s.aps.iter().cloned().map(|mut p| {
            p.saved = saved.contains(&p.ssid);
            p
        }).collect();
        s.scan = Some(Ok(list));
        Ok(())
    }
    fn take_scan(&self) -> Option<Result<Vec<Ap>, String>> {
        self.st().scan.take()
    }
    fn join_enterprise(&self, req: &EnterpriseJoin) -> Result<(), String> {
        let job = self.gate()?;
        if req.identity.trim().is_empty() {
            return Err("the user name must be 1 to 128 characters on one line".into());
        }
        if req.ca_cert.trim().is_empty() {
            return Err("a certificate authority file is needed: without it anyone can pose as the network".into());
        }
        let mut s = self.st();
        s.calls.push(format!("join_enterprise {} {}", req.ssid, req.method));
        if let Some(j) = job {
            s.done.push(Err(j));
            return Ok(());
        }
        if !s.saved.iter().any(|k| k.ssid == req.ssid) {
            s.saved.push(Saved { ssid: req.ssid.clone(), hidden: req.hidden });
        }
        Self::bring(&mut s, &req.ssid);
        s.done.push(Ok(format!("Joined {}.", req.ssid)));
        Ok(())
    }
    fn join_wep(&self, ssid: &str, key: &str, hidden: bool) -> Result<(), String> {
        let job = self.gate()?;
        let hex = matches!(key.len(), 10 | 26) && key.chars().all(|c| c.is_ascii_hexdigit());
        if !(hex || matches!(key.len(), 5 | 13)) {
            return Err("a WEP key is 5 or 13 characters, or 10 or 26 hexadecimal digits".into());
        }
        let mut s = self.st();
        s.calls.push(format!("join_wep {ssid}"));
        if let Some(j) = job {
            s.done.push(Err(j));
            return Ok(());
        }
        if !s.saved.iter().any(|k| k.ssid == ssid) {
            s.saved.push(Saved { ssid: ssid.into(), hidden });
        }
        Self::bring(&mut s, ssid);
        s.done.push(Ok(format!("Joined {ssid}.")));
        Ok(())
    }
    fn join(&self, req: &JoinRequest) -> Result<(), String> {
        let job = self.gate()?;
        let mut s = self.st();
        s.calls.push(format!("join {}", req.ssid));
        if let Some(j) = job {
            s.done.push(Err(j));
            return Ok(());
        }
        if !s.saved.iter().any(|k| k.ssid == req.ssid) {
            s.saved.push(Saved { ssid: req.ssid.clone(), hidden: req.hidden });
        }
        Self::bring(&mut s, &req.ssid);
        s.done.push(Ok(format!("Joined {}.", req.ssid)));
        Ok(())
    }
    fn use_saved(&self, ssid: &str) -> Result<(), String> {
        let job = self.gate()?;
        let mut s = self.st();
        s.calls.push(format!("use {ssid}"));
        if !s.saved.iter().any(|k| k.ssid == ssid) {
            return Err(format!("{ssid} is not saved."));
        }
        if let Some(j) = job {
            s.done.push(Err(j));
            return Ok(());
        }
        Self::bring(&mut s, ssid);
        s.done.push(Ok(format!("Using {ssid} again.")));
        Ok(())
    }
    fn saved(&self) -> Vec<Saved> {
        self.st().saved.clone()
    }
    fn forget(&self, ssid: &str) -> Result<String, String> {
        self.gate()?;
        let mut s = self.st();
        s.calls.push(format!("forget {ssid}"));
        let Some(i) = s.saved.iter().position(|k| k.ssid == ssid) else { return Err(format!("{ssid} is not saved.")) };
        let k = s.saved.remove(i);
        s.forgotten = Some(k);
        for a in &mut s.adapters {
            if a.ssid.as_deref() == Some(ssid) {
                a.ssid = None;
                a.carrier = false;
                a.ipv4 = None;
                a.in_use = false;
            }
        }
        Ok(format!("Forgot {ssid}."))
    }
    fn restore_forgotten(&self, ssid: &str) -> Result<String, String> {
        self.base.admin()?;
        let mut s = self.st();
        s.calls.push(format!("restore {ssid}"));
        match s.forgotten.take() {
            Some(k) if k.ssid == ssid => {
                s.saved.push(k);
                Ok(format!("{ssid} is saved again."))
            }
            other => {
                s.forgotten = other;
                Err(format!("{ssid} cannot be put back any more."))
            }
        }
    }
    fn mac_rows(&self) -> Vec<MacRow> {
        self.st().macs.clone()
    }
    fn set_mac_mode(&self, iface: &str, mode: MacMode) -> Result<String, String> {
        self.gate()?;
        let mut s = self.st();
        s.calls.push(format!("macmode {iface} {}", mode.index()));
        let Some(m) = s.macs.iter_mut().find(|m| m.iface == iface) else { return Err(format!("There is no adapter {iface}.")) };
        m.mode = mode;
        Ok(format!("{iface}: {}. It applies the next time the link comes up.", mode.label()))
    }
    fn apply_mac(&self, iface: &str) -> Result<(), String> {
        let job = self.gate()?;
        let mut s = self.st();
        s.calls.push(format!("macapply {iface}"));
        if let Some(j) = job {
            s.done.push(Err(j));
            return Ok(());
        }
        let Some(m) = s.macs.iter_mut().find(|m| m.iface == iface) else { return Err(format!("There is no adapter {iface}.")) };
        match m.mode {
            MacMode::Off => {
                m.current = m.permanent.clone().unwrap_or_default();
                m.private = false;
            }
            MacMode::PerNetwork => {
                m.current = "02:11:22:33:44:55".into();
                m.private = true;
            }
            MacMode::Random => {
                m.current = "02:99:88:77:66:55".into();
                m.private = true;
            }
        }
        s.done.push(Ok(format!("The address of {iface} changed. Reconnecting.")));
        Ok(())
    }
    fn take_done(&self) -> Option<Result<String, String>> {
        let mut s = self.st();
        if s.done.is_empty() {
            None
        } else {
            Some(s.done.remove(0))
        }
    }
    fn busy(&self) -> Option<String> {
        self.st().busy.clone()
    }
}

#[derive(Default)]
struct LinkState {
    facts: Option<LinkFacts>,
    adapters: Vec<String>,
    chosen: Option<String>,
    ticks: Vec<u64>,
    opened: Vec<String>,
}

/// The in-memory Link page: a Wi-Fi link with a signal line, two Wi-Fi adapters and a sign-in check that can be set.
#[derive(Clone, Default)]
pub struct MemLink {
    base: Shared,
    st: Arc<Mutex<LinkState>>,
}
fake_area!(MemLink);

impl MemLink {
    pub fn new() -> MemLink {
        let m = MemLink::default();
        {
            let mut s = lock(&m.st);
            s.adapters = vec!["wlan0".into(), "wlan1".into()];
            s.chosen = Some("wlan0".into());
            s.facts = Some(LinkFacts {
                adapter: Some("wlan0".into()),
                kind: Some(Kind::Wifi),
                ssid: Some("HomeNet".into()),
                line: Some("signal 80%, 72 Mb/s".into()),
                ipv4: Some("192.168.1.30".into()),
                gateway: Some("192.168.1.1".into()),
                speed: Some(72),
                check: Check::Online,
                sign_in_url: None,
            });
        }
        m
    }

    pub fn set_facts(&self, f: LinkFacts) {
        lock(&self.st).facts = Some(f);
    }

    pub fn set_adapters(&self, a: &[&str]) {
        lock(&self.st).adapters = a.iter().map(|x| x.to_string()).collect();
    }

    /// The heartbeats the port was given.
    pub fn ticks(&self) -> Vec<u64> {
        lock(&self.st).ticks.clone()
    }

    /// The sign-in pages the port was asked to open.
    pub fn opened(&self) -> Vec<String> {
        lock(&self.st).opened.clone()
    }
}

impl LinkPort for MemLink {
    fn facts(&self) -> LinkFacts {
        lock(&self.st).facts.clone().unwrap_or(LinkFacts { adapter: None, kind: None, ssid: None, line: None, ipv4: None, gateway: None, speed: None, check: Check::Unknown, sign_in_url: None })
    }
    fn tick(&self, secs: u64) {
        lock(&self.st).ticks.push(secs);
    }
    fn wifi_adapters(&self) -> Vec<String> {
        lock(&self.st).adapters.clone()
    }
    fn wifi_adapter(&self) -> Option<String> {
        lock(&self.st).chosen.clone()
    }
    fn use_wifi_adapter(&self, name: &str) -> Result<String, String> {
        self.base.gate()?;
        let mut s = lock(&self.st);
        if !s.adapters.iter().any(|a| a == name) {
            return Err(format!("There is no Wi-Fi adapter {name}."));
        }
        s.chosen = Some(name.to_string());
        Ok(format!("Wi-Fi adapter {name} is in use now."))
    }
    fn open_sign_in(&self, url: &str) -> Result<String, String> {
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            return Err("Only an http or https address is opened.".into());
        }
        lock(&self.st).opened.push(url.to_string());
        Ok("Opening the network's sign-in page in the Browser.".into())
    }
}
