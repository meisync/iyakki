//! The port of the Share internet page (row F-SDK-2468) and its in-memory fake [`MemShare`]. The page gives the internet this computer has to other devices
//! through a cable, a Wi-Fi hotspot or a phone over Bluetooth. The real port is the shell adapter's, over the sharing service that runs inside the system;
//! this crate only asks. Plain values: the labels, the reasons something cannot be used and every sentence arrive as text.

use std::sync::{Arc, Mutex};

use crate::ports::{fake_area, lock, AreaPort, FakeBase};

/// One link the page lists: an internet source or a way to share through.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub name: String,
    /// `Ethernet enp3s0 - cable connected`
    pub label: String,
    pub usable: bool,
    /// Why it cannot be chosen (empty when it can).
    pub why: String,
}

/// What sharing is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShareState {
    Off,
    On,
    Failed,
}

impl ShareState {
    pub fn word(self) -> &'static str {
        match self {
            ShareState::Off => "off",
            ShareState::On => "on",
            ShareState::Failed => "failed",
        }
    }
}

/// The state of sharing now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShareStatus {
    pub state: ShareState,
    pub uplink: String,
    pub downstream: String,
    pub subnet: String,
    pub gateway: String,
    /// One line per connected device ("Phone 192.168.50.12").
    pub clients: Vec<String>,
    /// Bytes received from the devices and sent to them.
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    /// Time until the idle switch-off ("2 h 10 min"), when nobody is using it.
    pub off_in: Option<String>,
    /// One plain line: why it failed, or why it switched itself off.
    pub note: String,
}

impl ShareStatus {
    pub fn off() -> ShareStatus {
        ShareStatus { state: ShareState::Off, uplink: String::new(), downstream: String::new(), subnet: String::new(), gateway: String::new(), clients: Vec::new(), rx_bytes: 0, tx_bytes: 0, off_in: None, note: String::new() }
    }
}

/// What to start (also what Revert of a stop starts again).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShareRequest {
    pub uplink: String,
    pub via: String,
    pub hours: u8,
    /// The devices cannot reach each other.
    pub isolate: bool,
    /// The devices may reach this computer's local network.
    pub allow_lan: bool,
}

/// The hotspot's settings (the password is never read back).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hotspot {
    pub ssid: String,
    pub country: String,
    /// "auto", "2.4" or "5".
    pub band: String,
    /// "wpa2", "transition" or "wpa3".
    pub security: String,
}

/// The Share internet page's port.
pub trait SharePort: AreaPort {
    /// The policy lets this person start sharing.
    fn can_start(&self) -> bool;
    /// This person may stop it (an administrator, or the person who started it).
    fn may_stop(&self) -> bool;
    /// Links that have a route to the internet.
    fn uplinks(&self) -> Vec<Choice>;
    /// Links that could carry the shared internet.
    fn downs(&self) -> Vec<Choice>;
    /// Shown under the lists when no Wi-Fi card can be an access point on this build.
    fn wifi_line(&self) -> Option<String>;
    fn status(&self) -> ShareStatus;
    /// The request in force (or the last one), to put it back.
    fn current(&self) -> Option<ShareRequest>;
    /// The warnings the person reads before starting.
    fn warnings(&self, isolate: bool, hours: u8) -> Vec<String>;
    /// Start sharing; the sentence to show, or the reason it cannot.
    fn start(&self, r: &ShareRequest) -> Result<String, String>;
    fn stop(&self) -> Result<String, String>;
    /// The hotspot settings, when this computer can host one.
    fn hotspot(&self) -> Option<Hotspot>;
    /// A new hotspot name and, when typed, a new password (empty: keep it). Applies the next time sharing starts.
    fn set_hotspot(&self, ssid: &str, password: &str) -> Result<String, String>;
    fn set_country(&self, code: &str) -> Result<String, String>;
    fn set_band(&self, band: &str) -> Result<String, String>;
    fn set_security(&self, security: &str) -> Result<String, String>;
    /// Who may start sharing through a cable ("administrators", "everyone", "nobody") and the next word the cycle gives.
    fn wired_policy(&self) -> String;
    fn cycle_wired_policy(&self) -> Result<String, String>;
}

#[derive(Default)]
struct Inner {
    ups: Vec<Choice>,
    downs: Vec<Choice>,
    status: Option<ShareStatus>,
    request: Option<ShareRequest>,
    can_start: Option<bool>,
    may_stop: Option<bool>,
    hotspot: Option<Hotspot>,
    wired: u8,
    calls: Vec<String>,
}

/// The in-memory Share internet page: the wired uplink `enp3s0`, a cable `usb0` to share through, a hotspot that may or may not be there.
#[derive(Clone, Default)]
pub struct MemShare {
    base: FakeBase,
    st: Arc<Mutex<Inner>>,
}
fake_area!(MemShare);

impl MemShare {
    pub fn new() -> MemShare {
        let m = MemShare::default();
        {
            let mut s = lock(&m.st);
            s.ups = vec![Choice { name: "enp3s0".into(), label: "Ethernet enp3s0 - cable connected".into(), usable: true, why: String::new() }, Choice { name: "wlan0".into(), label: "Wi-Fi wlan0 - not joined".into(), usable: false, why: "it has no internet".into() }];
            s.downs = vec![Choice { name: "usb0".into(), label: "USB usb0 - cable connected".into(), usable: true, why: String::new() }, Choice { name: "enp4s0".into(), label: "Ethernet enp4s0 - no cable".into(), usable: false, why: "no cable is plugged in".into() }];
            s.status = Some(ShareStatus::off());
            s.hotspot = Some(Hotspot { ssid: "IYAKKI-share".into(), country: String::new(), band: "auto".into(), security: "wpa2".into() });
        }
        m
    }

    fn st(&self) -> std::sync::MutexGuard<'_, Inner> {
        lock(&self.st)
    }

    /// The calls the page made, in order, never a password.
    pub fn calls(&self) -> Vec<String> {
        self.st().calls.clone()
    }

    /// Sharing is on with these devices connected, as if it had been started earlier by `uplink` through `via`.
    pub fn is_on(&self, clients: &[&str]) {
        let mut s = self.st();
        let r = ShareRequest { uplink: "enp3s0".into(), via: "usb0".into(), hours: 4, isolate: true, allow_lan: false };
        s.status = Some(ShareStatus { state: ShareState::On, uplink: r.uplink.clone(), downstream: r.via.clone(), subnet: "192.168.50.0/24".into(), gateway: "192.168.50.1".into(), clients: clients.iter().map(|c| c.to_string()).collect(), rx_bytes: 1024, tx_bytes: 2048, off_in: None, note: String::new() });
        s.request = Some(r);
    }

    pub fn status_now(&self) -> ShareStatus {
        self.st().status.clone().unwrap_or_else(ShareStatus::off)
    }

    pub fn set_can_start(&self, v: bool) {
        self.st().can_start = Some(v);
    }

    pub fn set_may_stop(&self, v: bool) {
        self.st().may_stop = Some(v);
    }

    pub fn set_hotspot_present(&self, on: bool) {
        let mut s = self.st();
        if !on {
            s.hotspot = None;
        }
    }

    pub fn hotspot_now(&self) -> Option<Hotspot> {
        self.st().hotspot.clone()
    }
}

impl SharePort for MemShare {
    fn can_start(&self) -> bool {
        self.st().can_start.unwrap_or(true)
    }
    fn may_stop(&self) -> bool {
        self.st().may_stop.unwrap_or(true)
    }
    fn uplinks(&self) -> Vec<Choice> {
        self.st().ups.clone()
    }
    fn downs(&self) -> Vec<Choice> {
        self.st().downs.clone()
    }
    fn wifi_line(&self) -> Option<String> {
        self.st().hotspot.is_none().then(|| "A Wi-Fi hotspot is not available: no card here can be an access point.".to_string())
    }
    fn status(&self) -> ShareStatus {
        self.status_now()
    }
    fn current(&self) -> Option<ShareRequest> {
        self.st().request.clone()
    }
    fn warnings(&self, isolate: bool, hours: u8) -> Vec<String> {
        vec![
            "This computer will give other computers access to your internet connection. Everything they download counts as yours.".into(),
            if isolate { "Client isolation is on: the devices cannot reach each other.".to_string() } else { "Client isolation is OFF: the devices on the cable can reach each other.".to_string() },
            format!("It switches itself off after {hours} h with nobody using it."),
        ]
    }
    fn start(&self, r: &ShareRequest) -> Result<String, String> {
        self.base.gate()?;
        let mut s = self.st();
        s.calls.push(format!("start {} -> {}", r.uplink, r.via));
        if s.can_start == Some(false) {
            return Err("The policy does not let you start sharing.".into());
        }
        let up = s.ups.iter().find(|c| c.name == r.uplink).cloned();
        let down = s.downs.iter().find(|c| c.name == r.via).cloned();
        match (up, down) {
            (Some(u), _) if !u.usable => Err(format!("{} cannot be used: {}", u.name, u.why)),
            (_, Some(d)) if !d.usable => Err(format!("{} cannot be used: {}.", d.name, d.why)),
            (Some(u), Some(d)) => {
                s.status = Some(ShareStatus { state: ShareState::On, uplink: u.name, downstream: d.name, subnet: "192.168.50.0/24".into(), gateway: "192.168.50.1".into(), clients: Vec::new(), rx_bytes: 0, tx_bytes: 0, off_in: None, note: String::new() });
                s.request = Some(r.clone());
                Ok(format!("Starting to share {} through {}.", r.uplink, r.via))
            }
            _ => Err("That link is not there any more.".into()),
        }
    }
    fn stop(&self) -> Result<String, String> {
        self.base.gate()?;
        let mut s = self.st();
        s.calls.push("stop".into());
        if s.may_stop == Some(false) {
            return Err("Only an administrator or the person who started sharing can stop it.".into());
        }
        s.status = Some(ShareStatus::off());
        Ok("Sharing is being switched off.".into())
    }
    fn hotspot(&self) -> Option<Hotspot> {
        self.st().hotspot.clone()
    }
    fn set_hotspot(&self, ssid: &str, password: &str) -> Result<String, String> {
        self.base.gate()?;
        let mut s = self.st();
        s.calls.push(format!("hotspot {ssid} password {}", if password.is_empty() { "kept" } else { "changed" }));
        let Some(h) = s.hotspot.as_mut() else { return Err("The hotspot's name and password cannot be read on this computer.".into()) };
        if ssid.is_empty() || ssid.len() > 32 {
            return Err("A network name has 1 to 32 characters.".into());
        }
        if !password.is_empty() && !(8..=63).contains(&password.len()) {
            return Err("A hotspot password has 8 to 63 characters.".into());
        }
        h.ssid = ssid.to_string();
        Ok("Saved. The new Wi-Fi name and password apply the next time sharing starts.".into())
    }
    fn set_country(&self, code: &str) -> Result<String, String> {
        self.base.gate()?;
        let mut s = self.st();
        let c = code.trim().to_ascii_uppercase();
        if !c.is_empty() && !(c.len() == 2 && c.chars().all(|x| x.is_ascii_uppercase())) {
            return Err("A country code is two capital letters, for example DE or US.".into());
        }
        s.calls.push(format!("country {c}"));
        let Some(h) = s.hotspot.as_mut() else { return Err("There is no hotspot here.".into()) };
        h.country = c.clone();
        Ok(if c.is_empty() { "Saved. The hotspot uses the card's own rules.".into() } else { format!("Saved. The hotspot asks the radio for the rules of {c} the next time sharing starts.") })
    }
    fn set_band(&self, band: &str) -> Result<String, String> {
        self.base.gate()?;
        let mut s = self.st();
        s.calls.push(format!("band {band}"));
        let Some(h) = s.hotspot.as_mut() else { return Err("There is no hotspot here.".into()) };
        h.band = band.to_string();
        Ok(format!("Hotspot band: {band}. It applies the next time sharing starts."))
    }
    fn set_security(&self, security: &str) -> Result<String, String> {
        self.base.gate()?;
        let mut s = self.st();
        s.calls.push(format!("security {security}"));
        let Some(h) = s.hotspot.as_mut() else { return Err("There is no hotspot here.".into()) };
        h.security = security.to_string();
        Ok(format!("Hotspot security: {security}. It applies the next time sharing starts."))
    }
    fn wired_policy(&self) -> String {
        ["administrators", "everyone", "nobody"][usize::from(self.st().wired % 3)].into()
    }
    fn cycle_wired_policy(&self) -> Result<String, String> {
        self.base.gate()?;
        let mut s = self.st();
        s.wired = (s.wired + 1) % 3;
        let w = ["administrators", "everyone", "nobody"][usize::from(s.wired)];
        s.calls.push(format!("policy {w}"));
        Ok(format!("Sharing through a cable may be started by: {w}."))
    }
}
