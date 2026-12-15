//! The real ports of the `network` Settings area (row F-SDK-2468): the area crate's [`NetworkPort`], [`LinkPort`], [`SharePort`] and the library's `BtPort`
//! over what the classic pages called: the hardware handle (`env.os.hardware()`: links, addresses, radio switches, bringing a link up or down), the Wi-Fi
//! manager and the saved networks (`WifiEnv`), the private-address module (`MacEnv`), the live Wi-Fi line and sign-in check (`LinkWatch`), the sharing
//! service's backend and the Bluetooth adapter (`BtAdapter`). Every change goes through the same function the classic page called, so the policy, the
//! private-address rules and the supplicant files are the old page's own. The panel writes the audit line of what the person did; the adapter writes none
//! of its own.
//!
//! Slow work (a scan, a join, switching an adapter, changing an address) runs on a [`Worker`](super::jobs::Worker) started with one call and read back
//! with a polled one. Nothing here asks the person: D-NETWORK-01 (the question about the connection in use and the Revert window) is the panel's.
//!
//! The Bluetooth page's own outcome lines (switch, scan, pair, connect, tether, audio, forget; never a PIN or passkey) go to the person's audit log as
//! `settings.bluetooth` through `BtPort::system_log` (F-SDK-2474).

use std::cell::RefCell;
use std::sync::Arc;
use std::time::{Duration, Instant};

use iyakki_app_settings_network::ports as p;
use iyakki_app_settings_network::shareports as sp;
use iyakki_core_api::device_types::devctl::{self as dc, mac as dmac, wifi as dw};
use iyakki_core_api::hardware::{Hardware, LinkKind, BROADCOM_NO_DRIVER_TEXT};
use iyakki_settings_devices::bt::BtPort;
use iyakki_shared::sharing::control::{self, Backend};
use iyakki_shared::sharing::plan::{apply_policy, make_plan};
use iyakki_shared::sharing::policy::Who;
use iyakki_shared::sharing::view::{choices_full, warnings, Choices};
use iyakki_shared::sharing::{human_duration, IfaceInfo, State, Status, DEFAULT_IDLE_HOURS};

use super::bluetooth::BtAdapter;
use super::jobs::Worker;
use super::Env;
use crate::apps::devices::DeviceEnv;
use crate::apps::settings::WifiEnv;

/// How long a look at the adapters stays fresh: the page asks every frame, the machine is asked about every two seconds (and at once after a change).
const FRESH: Duration = Duration::from_secs(2);

/// The four ports of the area, for this person.
pub(crate) fn ports(env: &Env) -> (Box<dyn p::NetworkPort>, Box<dyn p::LinkPort>, Box<dyn sp::SharePort>, Arc<dyn BtPort>) {
    let de = DeviceEnv::real();
    let hw = env.os.hardware();
    let mac = mac_env(&de);
    let (log, user) = (env.audit_log.clone(), env.user.clone());
    let bt = BtAdapter::new(de.ctl.clone(), de.roots.clone()).with_log(Arc::new(move |line| log.record(&user, "settings.bluetooth", line)));
    bt.attach(Box::new(env.os.bt_audio()));
    (Box::new(RealNetwork::new(env, hw.clone(), mac.clone(), WifiEnv::real())), Box::new(RealLink::new(env, hw, WifiEnv::real())), Box::new(RealShare::new(env)), Arc::new(bt))
}

fn mac_env(de: &DeviceEnv) -> dmac::MacEnv {
    #[cfg(any(test, feature = "testing"))]
    {
        dmac::MacEnv { roots: de.roots.clone(), ..dmac::MacEnv::nowhere(de.ctl.clone()) }
    }
    #[cfg(not(any(test, feature = "testing")))]
    {
        dmac::MacEnv { ctl: de.ctl.clone(), roots: de.roots.clone(), ..dmac::MacEnv::real() }
    }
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
        }
    };
}

fn kind_in(k: LinkKind) -> p::Kind {
    match k {
        LinkKind::Ethernet => p::Kind::Ethernet,
        LinkKind::Wifi => p::Kind::Wifi,
    }
}

fn mode_in(m: dmac::MacMode) -> p::MacMode {
    match m {
        dmac::MacMode::Off => p::MacMode::Off,
        dmac::MacMode::PerNetwork => p::MacMode::PerNetwork,
        dmac::MacMode::Random => p::MacMode::Random,
    }
}

fn mode_out(m: p::MacMode) -> dmac::MacMode {
    match m {
        p::MacMode::Off => dmac::MacMode::Off,
        p::MacMode::PerNetwork => dmac::MacMode::PerNetwork,
        p::MacMode::Random => dmac::MacMode::Random,
    }
}

/// The interface holding the IPv4 default route in the text of the routing table (the lowest metric of the routes that are up).
pub(crate) fn default_iface(route_text: &str) -> Option<String> {
    let mut best: Option<(u32, String)> = None;
    for l in route_text.lines().skip(1) {
        let f: Vec<&str> = l.split_whitespace().collect();
        if f.len() < 8 || f[1] != "00000000" || f[7] != "00000000" || u32::from_str_radix(f[3], 16).unwrap_or(0) & 1 == 0 {
            continue;
        }
        let metric = f[6].parse::<u32>().unwrap_or(u32::MAX);
        if best.as_ref().is_none_or(|(m, _)| metric < *m) {
            best = Some((metric, f[0].to_string()));
        }
    }
    best.map(|(_, n)| n)
}

/// The gateway of the default route through `iface` (hex little-endian in the routing table).
pub(crate) fn gateway_of(route_text: &str, iface: &str) -> Option<String> {
    route_text.lines().skip(1).find_map(|l| {
        let f: Vec<&str> = l.split_whitespace().collect();
        if f.len() < 8 || f[0] != iface || f[1] != "00000000" || f[7] != "00000000" {
            return None;
        }
        let g = u32::from_str_radix(f[2], 16).ok()?;
        let b = g.to_le_bytes();
        Some(format!("{}.{}.{}.{}", b[0], b[1], b[2], b[3]))
    })
}

fn no_wifi(roots: &dc::Roots) -> String {
    if dc::broadcom_wifi_without_driver(roots) {
        BROADCOM_NO_DRIVER_TEXT.to_string()
    } else {
        "This computer has no Wi-Fi adapter.".to_string()
    }
}

// ---- Network ----------------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealNetwork {
    env: Env,
    hw: Arc<dyn Hardware>,
    mac: dmac::MacEnv,
    wifi: WifiEnv,
    host: bool,
    jobs: Worker<Result<String, String>>,
    scan: Worker<Result<Vec<dw::Ap>, String>>,
    seen: RefCell<Vec<dw::Ap>>,
    forgotten: RefCell<Option<dw::Known>>,
    cache: RefCell<Option<(Instant, Vec<p::Adapter>)>>,
}

area_port!(RealNetwork);

impl RealNetwork {
    pub(crate) fn new(env: &Env, hw: Arc<dyn Hardware>, mac: dmac::MacEnv, wifi: WifiEnv) -> RealNetwork {
        // a window on another computer: the host operating system owns the addresses
        let host = mac.host_managed || crate::apps::settings::StorageEnv::real().virtual_disks.is_some();
        let mac = dmac::MacEnv { host_managed: host, ..mac };
        RealNetwork { env: env.clone(), hw, mac, wifi, host, jobs: Worker::default(), scan: Worker::default(), seen: RefCell::new(Vec::new()), forgotten: RefCell::new(None), cache: RefCell::new(None) }
    }

    /// The saved networks of this port (tests put some in).
    #[cfg(test)]
    pub(crate) fn wifi_known(&self) -> Arc<dw::KnownStore> {
        self.wifi.known.clone()
    }

    fn forget_cache(&self) {
        *self.cache.borrow_mut() = None;
    }

    /// The private address the adapter is given before it is switched on, when the setting calls for one; the sentence starts with a space.
    fn private_note(hw: &dyn Hardware, mac: &dmac::MacEnv, name: &str) -> String {
        if mac.host_managed {
            return String::new();
        }
        let cfg = mac.config();
        let Some(kind) = hw.links().into_iter().find(|l| l.name == name).map(|l| l.kind) else { return String::new() };
        let ssid = if kind == LinkKind::Wifi { mac.preferred_ssid() } else { None };
        if !cfg.mode_for(kind, name, ssid.as_deref()).is_private() {
            return String::new();
        }
        match mac.apply_now(name, ssid.as_deref(), true) {
            Ok(m) => format!(" {m}"),
            Err(e) => format!(" Private MAC address not applied ({e}); the hardware address is used."),
        }
    }

    fn start_join(&self, iface: String, k: dw::Known) -> Result<(), String> {
        let (w, store) = (self.wifi.wifi.clone(), self.wifi.known.clone());
        let mac = dmac::MacEnv { roots: self.wifi.roots.clone(), ..self.mac.clone() };
        let words = format!("joining {}", k.ssid);
        self.forget_cache();
        self.jobs.start(&words, move || dw::join_now(&w, &store, &mac, &iface, k))
    }
}

impl p::NetworkPort for RealNetwork {
    /// F-SDK-9976a: the adapters and the private addresses are the core's hardware facts.
    fn served(&self) -> bool {
        self.hw.served()
    }
    fn adapters(&self) -> Vec<p::Adapter> {
        if let Some((t, v)) = &*self.cache.borrow() {
            if t.elapsed() < FRESH {
                return v.clone();
            }
        }
        let (links, ips) = (self.hw.links(), self.hw.ipv4());
        let route = dc::route_table(&self.mac.roots);
        let default = default_iface(&route);
        let only = links.iter().filter(|l| l.up && l.carrier).count() == 1;
        let v: Vec<p::Adapter> = links
            .into_iter()
            .map(|l| {
                let ipv4 = ips.iter().find(|(n, _)| *n == l.name).map(|(_, a)| a.clone());
                let ssid = if l.kind == LinkKind::Wifi && l.carrier { self.wifi.wifi.current_ssid(&l.name) } else { None };
                let session = !self.mac.host_managed && self.mac.carries_session(&l.name);
                let in_use = match &default {
                    Some(d) => *d == l.name || session,
                    None => session || (only && l.up && l.carrier && ipv4.is_some()),
                };
                p::Adapter { name: l.name, kind: kind_in(l.kind), up: l.up, carrier: l.carrier, mac: l.mac, speed: l.speed, ipv4, ssid, in_use, carries_session: session }
            })
            .collect();
        *self.cache.borrow_mut() = Some((Instant::now(), v.clone()));
        v
    }

    fn no_driver_note(&self) -> Option<String> {
        self.hw.broadcom_wifi_without_driver().then(|| BROADCOM_NO_DRIVER_TEXT.to_string())
    }

    fn host_managed(&self) -> bool {
        self.host
    }

    fn set_adapter(&self, name: &str, on: bool) -> Result<(), String> {
        self.env.need_admin()?;
        let (hw, mac, name) = (self.hw.clone(), self.mac.clone(), name.to_string());
        let words = format!("turning {name} {}", if on { "on" } else { "off" });
        self.forget_cache();
        self.jobs.start(&words, move || {
            let l = hw.links().into_iter().find(|l| l.name == name).ok_or_else(|| format!("There is no adapter {name}."))?;
            let word = if on { "on" } else { "off" };
            if l.kind == LinkKind::Wifi {
                let ids: Vec<String> = hw.rfkill().into_iter().filter(|k| k.kind == "wlan").map(|k| k.id).collect();
                if on {
                    ids.iter().try_for_each(|id| hw.set_rfkill(id, false))?;
                    let note = RealNetwork::private_note(&*hw, &mac, &name);
                    hw.set_link(&name, true)?;
                    hw.dhcp(&name)?;
                    Ok(format!("Wi-Fi {name} turned {word}.{note}"))
                } else {
                    hw.set_link(&name, false)?;
                    ids.iter().try_for_each(|id| hw.set_rfkill(id, true))?;
                    Ok(format!("Wi-Fi {name} turned {word}."))
                }
            } else if on {
                let note = RealNetwork::private_note(&*hw, &mac, &name);
                hw.set_link(&name, true)?;
                hw.dhcp(&name)?;
                Ok(format!("Ethernet {name} turned {word}.{note}"))
            } else {
                hw.set_link(&name, false)?;
                Ok(format!("Ethernet {name} turned {word}."))
            }
        })
    }

    fn start_scan(&self) -> Result<(), String> {
        self.env.need_admin()?;
        let Some(iface) = self.wifi.iface() else { return Err(no_wifi(&self.wifi.roots)) };
        let w = self.wifi.wifi.clone();
        self.scan.start("looking for Wi-Fi networks", move || w.scan(&iface))
    }

    fn take_scan(&self) -> Option<Result<Vec<p::Ap>, String>> {
        let r = self.scan.take()?.and_then(|x| x);
        let saved: Vec<String> = self.wifi.known.list().into_iter().map(|k| k.ssid).collect();
        Some(r.map(|aps| {
            *self.seen.borrow_mut() = aps.clone();
            aps.into_iter()
                .map(|a| p::Ap { bars: a.bars() as u8, security: a.security.label().to_string(), band: a.band().to_string(), secured: a.security != dw::Security::Open, joinable: a.security.joinable(), connected: a.connected, saved: saved.contains(&a.ssid), ssid: a.ssid })
                .collect()
        }))
    }

    fn join(&self, req: &p::JoinRequest) -> Result<(), String> {
        self.env.need_admin()?;
        let Some(iface) = self.wifi.iface() else { return Err(no_wifi(&self.wifi.roots)) };
        let saved = self.wifi.known.list().into_iter().find(|k| k.ssid == req.ssid).filter(|_| req.passphrase.is_empty());
        let k = match saved {
            Some(k) => k,
            None => {
                let sec = self.seen.borrow().iter().find(|a| a.ssid == req.ssid).map(|a| a.security).unwrap_or(if req.passphrase.is_empty() { dw::Security::Open } else { dw::Security::Wpa2 });
                dw::Known::new(&req.ssid, &req.passphrase, sec, req.hidden, iyakki_clock::now_unix())?
            }
        };
        self.start_join(iface, k)
    }

    fn join_enterprise(&self, req: &p::EnterpriseJoin) -> Result<(), String> {
        use iyakki_core_api::device_types::devctl::wifi_ext::{EapMethod, Enterprise};
        self.env.need_admin()?;
        let Some(iface) = self.wifi.iface() else { return Err(no_wifi(&self.wifi.roots)) };
        let method = match req.method.as_str() {
            "TTLS" => EapMethod::Ttls,
            "TLS" => EapMethod::Tls,
            _ => EapMethod::Peap,
        };
        let opt = |s: &str| Some(s.trim().to_string()).filter(|s| !s.is_empty());
        let e = Enterprise {
            method,
            identity: req.identity.trim().to_string(),
            anonymous_identity: opt(&req.outer_name),
            password: if method == EapMethod::Tls { None } else { Some(req.password.clone()) },
            inner: None,
            ca_cert: req.ca_cert.trim().to_string(),
            server_name_match: opt(&req.server_name),
            client_cert: opt(&req.client_cert),
            private_key: opt(&req.private_key),
            private_key_password: None,
        };
        let k = dw::Known::new_enterprise(&req.ssid, req.hidden, e, iyakki_clock::now_unix())?;
        self.start_join(iface, k)
    }

    fn join_wep(&self, ssid: &str, key: &str, hidden: bool) -> Result<(), String> {
        self.env.need_admin()?;
        let Some(iface) = self.wifi.iface() else { return Err(no_wifi(&self.wifi.roots)) };
        let k = dw::Known::new_wep(ssid, key, hidden, iyakki_clock::now_unix())?;
        self.start_join(iface, k)
    }

    fn use_saved(&self, ssid: &str) -> Result<(), String> {
        self.env.need_admin()?;
        let Some(iface) = self.wifi.iface() else { return Err(no_wifi(&self.wifi.roots)) };
        let Some(k) = self.wifi.known.list().into_iter().find(|k| k.ssid == ssid) else { return Err(format!("{ssid} is not saved.")) };
        self.start_join(iface, k)
    }

    fn saved(&self) -> Vec<p::Saved> {
        self.wifi.known.list().into_iter().map(|k| p::Saved { ssid: k.ssid, hidden: k.hidden }).collect()
    }

    fn forget(&self, ssid: &str) -> Result<String, String> {
        self.env.need_admin()?;
        let entry = self.wifi.known.list().into_iter().find(|k| k.ssid == ssid);
        match self.wifi.known.forget(ssid) {
            Ok(true) => {
                *self.forgotten.borrow_mut() = entry;
                if let Some(iface) = self.wifi.iface() {
                    let _ = self.wifi.wifi.apply(&iface, &self.wifi.known.list());
                }
                self.forget_cache();
                Ok(format!("Forgot {ssid}."))
            }
            Ok(false) => Err(format!("{ssid} was not saved.")),
            Err(e) => Err(e),
        }
    }

    fn restore_forgotten(&self, ssid: &str) -> Result<String, String> {
        self.env.need_admin()?;
        let taken = self.forgotten.borrow_mut().take();
        let k = match taken {
            Some(k) if k.ssid == ssid => k,
            other => {
                *self.forgotten.borrow_mut() = other;
                return Err(format!("{ssid} cannot be put back any more."));
            }
        };
        self.wifi.known.add(k)?;
        self.forget_cache();
        Ok(format!("{ssid} is saved again."))
    }

    fn mac_rows(&self) -> Vec<p::MacRow> {
        self.hw
            .mac_infos(&self.mac.config())
            .into_iter()
            .map(|i| p::MacRow { iface: i.iface, kind: kind_in(i.kind), permanent: i.permanent, current: i.current, private: i.private, mode: mode_in(i.mode) })
            .collect()
    }

    fn set_mac_mode(&self, iface: &str, mode: p::MacMode) -> Result<String, String> {
        self.env.need_admin()?;
        if self.host {
            return Err("The MAC address is managed by the host operating system here (this is a window on another computer).".into());
        }
        let Some(kind) = self.hw.links().into_iter().find(|l| l.name == iface).map(|l| l.kind) else { return Err(format!("There is no adapter {iface}.")) };
        self.mac.set_mode(Some(kind), None, mode_out(mode))?;
        let name = if kind == LinkKind::Wifi { "Wi-Fi" } else { "Ethernet" };
        Ok(format!("Private MAC address for {name}: {}. It applies on the next connection; choose \u{201c}Change address now\u{201d} to apply it now.", mode_out(mode).key()))
    }

    fn apply_mac(&self, iface: &str) -> Result<(), String> {
        self.env.need_admin()?;
        if self.host {
            return Err("The MAC address is managed by the host operating system here (this is a window on another computer).".into());
        }
        let mac = self.mac.clone();
        let (w, known) = (self.wifi.wifi.clone(), self.wifi.known.clone());
        let iface = iface.to_string();
        self.forget_cache();
        self.jobs.start("changing the MAC address", move || {
            let wifi = dc::links(&mac.roots).iter().any(|l| l.name == iface && l.kind == LinkKind::Wifi);
            let ssid = if wifi { w.current_ssid(&iface) } else { None };
            let said = mac.apply_now(&iface, ssid.as_deref(), true)?;
            if wifi {
                let eff = ssid.or_else(|| mac.preferred_ssid());
                let mode = mac.config().mode_for(LinkKind::Wifi, &iface, eff.as_deref());
                w.apply_with(&iface, &known.list(), mode, true)?;
            } else {
                w.dhcp(&iface, true)?;
            }
            Ok(format!("{said} Reconnecting."))
        })
    }

    fn take_done(&self) -> Option<Result<String, String>> {
        let r = self.jobs.take()?;
        self.forget_cache();
        Some(r.and_then(|x| x))
    }

    fn busy(&self) -> Option<String> {
        self.jobs.busy().or_else(|| self.scan.busy())
    }
}

// ---- Link -------------------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealLink {
    env: Env,
    hw: Arc<dyn Hardware>,
    wifi: WifiEnv,
    watch: RefCell<iyakki_shared::wifilink::LinkWatch>,
    roots: dc::Roots,
}

area_port!(RealLink);

impl RealLink {
    pub(crate) fn new(env: &Env, hw: Arc<dyn Hardware>, wifi: WifiEnv) -> RealLink {
        let roots = wifi.roots.clone();
        RealLink { env: env.clone(), hw, wifi, watch: RefCell::new(Default::default()), roots }
    }
}

impl p::LinkPort for RealLink {
    fn facts(&self) -> p::LinkFacts {
        let route = dc::route_table(&self.roots);
        let adapter = default_iface(&route).or_else(|| self.wifi.iface());
        let link = adapter.as_ref().and_then(|a| self.hw.links().into_iter().find(|l| l.name == *a));
        let kind = link.as_ref().map(|l| kind_in(l.kind));
        let ssid = link.as_ref().filter(|l| l.kind == LinkKind::Wifi).and_then(|l| self.wifi.wifi.current_ssid(&l.name));
        let ipv4 = adapter.as_ref().and_then(|a| self.hw.ipv4().into_iter().find(|(n, _)| n == a).map(|(_, i)| i));
        let watch = self.watch.borrow();
        let check = match (watch.sign_in_url().is_some(), iyakki_shared::wifilink::portal_seen()) {
            (true, _) | (_, Some(true)) => p::Check::NeedsSignIn,
            (_, Some(false)) => p::Check::Online,
            _ => p::Check::Unknown,
        };
        p::LinkFacts { gateway: adapter.as_ref().and_then(|a| gateway_of(&route, a)), speed: link.as_ref().and_then(|l| l.speed), adapter, kind, ssid, line: watch.line(), ipv4, check, sign_in_url: watch.sign_in_url() }
    }

    fn tick(&self, secs: u64) {
        let Some(iface) = self.wifi.iface() else { return };
        let w = self.wifi.wifi.clone();
        let link: iyakki_shared::wifilink::LinkJob = Arc::new(move || w.link_text(&iface));
        let probe = iyakki_shared::wifilink::probe_job(&self.env.dir);
        self.watch.borrow_mut().tick(secs, Some(link), probe);
    }

    fn wifi_adapters(&self) -> Vec<String> {
        self.wifi.adapters()
    }

    fn wifi_adapter(&self) -> Option<String> {
        self.wifi.iface()
    }

    fn use_wifi_adapter(&self, name: &str) -> Result<String, String> {
        self.env.need_admin()?;
        if !self.wifi.adapters().iter().any(|a| a == name) {
            return Err(format!("There is no Wi-Fi adapter {name}."));
        }
        self.wifi.known.set_chosen_adapter(Some(name)).map_err(|e| format!("The choice could not be kept: {e}"))?;
        *self.watch.borrow_mut() = Default::default();
        Ok(format!("Wi-Fi adapter {name} is in use now."))
    }

    fn open_sign_in(&self, url: &str) -> Result<String, String> {
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            return Err("Only an http or https address is opened.".into());
        }
        // the panel hands the shell `Open::App("browser", "newtab:<address>")`, which opens it: nothing is queued here (F-SDK-2473)
        Ok("Opening the network's sign-in page in the Browser.".into())
    }
}

// ---- Share internet ---------------------------------------------------------------------------------------------------------------------

const NOT_SERVED: &str = "Sharing is not served over the UI socket yet.";

pub(crate) struct RealShare {
    env: Env,
    backend: Option<Arc<dyn Backend>>,
    seen: RefCell<Option<(Instant, Vec<IfaceInfo>, bool, Option<String>, Option<String>)>>,
}

area_port!(RealShare);

impl RealShare {
    pub(crate) fn new(env: &Env) -> RealShare {
        RealShare { env: env.clone(), backend: crate::agent().host_probe().sharing_backend(&env.dir), seen: RefCell::new(None) }
    }

    /// For tests: a backend of their own (the in-memory machine of the old page tests).
    #[cfg(test)]
    pub(crate) fn with_backend(env: &Env, b: Arc<dyn Backend>) -> RealShare {
        RealShare { env: env.clone(), backend: Some(b), seen: RefCell::new(None) }
    }

    fn b(&self) -> Result<&Arc<dyn Backend>, String> {
        self.backend.as_ref().ok_or_else(|| NOT_SERVED.to_string())
    }

    fn look(&self) -> (Vec<IfaceInfo>, bool, Option<String>, Option<String>) {
        if let Some((t, i, w, wy, ny)) = &*self.seen.borrow() {
            if t.elapsed() < FRESH {
                return (i.clone(), *w, wy.clone(), ny.clone());
            }
        }
        let Some(b) = &self.backend else { return (Vec::new(), false, Some(NOT_SERVED.into()), None) };
        let wifi = b.wifi_ap();
        let why = if wifi { None } else { b.wifi_ap_why() };
        let nap = b.nap_why();
        let ifs = b.interfaces();
        *self.seen.borrow_mut() = Some((Instant::now(), ifs.clone(), wifi, why.clone(), nap.clone()));
        (ifs, wifi, why, nap)
    }

    fn choices(&self) -> Choices {
        let (i, w, wy, ny) = self.look();
        choices_full(&i, w, wy.as_deref(), ny.as_deref())
    }

    fn forget(&self) {
        *self.seen.borrow_mut() = None;
    }
}

fn choice_in(c: iyakki_shared::sharing::view::Choice) -> sp::Choice {
    sp::Choice { name: c.name, label: c.label, usable: c.usable, why: c.why }
}

impl sp::SharePort for RealShare {
    fn can_start(&self) -> bool {
        self.backend.as_ref().is_some_and(|b| b.policy().may_start_any(self.env.admin))
    }

    fn may_stop(&self) -> bool {
        match &self.backend {
            Some(b) => self.env.admin || b.request().by == self.env.user,
            None => false,
        }
    }

    fn uplinks(&self) -> Vec<sp::Choice> {
        self.choices().uplinks.into_iter().map(choice_in).collect()
    }

    fn downs(&self) -> Vec<sp::Choice> {
        self.choices().downs.into_iter().map(choice_in).collect()
    }

    fn wifi_line(&self) -> Option<String> {
        self.choices().wifi_line
    }

    fn status(&self) -> sp::ShareStatus {
        let Some(b) = &self.backend else { return sp::ShareStatus::off() };
        let s: Status = b.status();
        sp::ShareStatus {
            state: match s.state {
                State::Off => sp::ShareState::Off,
                State::On => sp::ShareState::On,
                State::Failed => sp::ShareState::Failed,
            },
            uplink: s.uplink,
            downstream: s.downstream,
            subnet: s.subnet,
            gateway: s.gateway,
            clients: s.clients.iter().map(|c| format!("{} {}", if c.name.is_empty() { &c.mac } else { &c.name }, c.ip)).collect(),
            rx_bytes: s.rx_bytes,
            tx_bytes: s.tx_bytes,
            off_in: s.off_in_secs.map(human_duration),
            note: s.note,
        }
    }

    fn current(&self) -> Option<sp::ShareRequest> {
        let r = self.backend.as_ref()?.request();
        Some(sp::ShareRequest { uplink: r.uplink?, via: r.via?, hours: if r.idle_hours == 0 { DEFAULT_IDLE_HOURS } else { r.idle_hours }, isolate: r.isolate, allow_lan: r.allow_lan })
    }

    fn warnings(&self, isolate: bool, hours: u8) -> Vec<String> {
        warnings(isolate, hours)
    }

    fn start(&self, r: &sp::ShareRequest) -> Result<String, String> {
        let b = self.b()?;
        let prev = b.request();
        let policy = b.policy();
        if !policy.may_start_any(self.env.admin) {
            return Err(policy.may_start(iyakki_shared::sharing::LinkKind::Ethernet, self.env.admin).err().map(|e| e.line()).unwrap_or_else(|| iyakki_shared::sharing::policy::BLOCKED_LINE.into()));
        }
        let req = control::start_request(&prev, Some(r.uplink.clone()), Some(r.via.clone()), r.hours, r.isolate, r.allow_lan, &self.env.user, self.env.admin);
        let (ifs, ap, ..) = self.look();
        make_plan(&ifs, &req, ap, &[]).and_then(|mut pl| apply_policy(&mut pl, &policy, &req)).map_err(|e| e.line())?;
        b.submit(&req)?;
        self.forget();
        Ok(format!("Starting to share {} through {}. The list of devices fills in as they connect.", r.uplink, r.via))
    }

    fn stop(&self) -> Result<String, String> {
        let b = self.b()?;
        let prev = b.request();
        if !self.env.admin && prev.by != self.env.user {
            return Err("Only an administrator or the person who started sharing can stop it.".into());
        }
        b.submit(&control::stop_request(&prev, &self.env.user))?;
        self.forget();
        Ok("Sharing is being switched off.".into())
    }

    fn hotspot(&self) -> Option<sp::Hotspot> {
        let b = self.backend.as_ref()?;
        let (ssid, _) = b.hotspot()?;
        Some(sp::Hotspot { ssid, country: b.hotspot_country(), band: b.hotspot_band(), security: b.hotspot_security() })
    }

    fn set_hotspot(&self, ssid: &str, password: &str) -> Result<String, String> {
        self.env.need_admin()?;
        let b = self.b()?;
        let (_, old_pass) = b.hotspot().ok_or("The hotspot's name and password cannot be read on this computer.")?;
        let pass = if password.is_empty() { old_pass } else { password.to_string() };
        b.set_hotspot(ssid.trim(), &pass)?;
        self.forget();
        Ok("Saved. The new Wi-Fi name and password apply the next time sharing starts.".into())
    }

    fn set_country(&self, code: &str) -> Result<String, String> {
        self.env.need_admin()?;
        let c = code.trim().to_ascii_uppercase();
        self.b()?.set_hotspot_country(&c)?;
        Ok(if c.is_empty() { "Saved. The hotspot uses the card's own rules.".into() } else { format!("Saved. The hotspot asks the radio for the rules of {c} the next time sharing starts.") })
    }

    fn set_band(&self, band: &str) -> Result<String, String> {
        self.env.need_admin()?;
        self.b()?.set_hotspot_band(band)?;
        Ok(format!("Hotspot band: {band}. It applies the next time sharing starts."))
    }

    fn set_security(&self, security: &str) -> Result<String, String> {
        self.env.need_admin()?;
        self.b()?.set_hotspot_security(security)?;
        Ok(format!("Hotspot security: {security}. It applies the next time sharing starts; a card that cannot do WPA3 itself keeps WPA2."))
    }

    fn wired_policy(&self) -> String {
        self.backend.as_ref().map(|b| b.policy().wired.word().to_string()).unwrap_or_else(|| "admins".into())
    }

    fn cycle_wired_policy(&self) -> Result<String, String> {
        self.env.need_admin()?;
        let b = self.b()?;
        let mut pol = b.policy();
        pol.wired = match pol.wired {
            Who::Admins => Who::Users,
            Who::Users => Who::Nobody,
            Who::Nobody => Who::Admins,
        };
        let w = pol.wired.word();
        b.set_policy(&pol, &self.env.user, true)?;
        Ok(format!("Sharing through a cable may be started by: {w}."))
    }
}
