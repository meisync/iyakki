//! The NET SCAN port: what the Net scan app may ask the core for (F-SDK-923). An SDK app never opens a socket or reads the network (the core rule):
//! it is handed a [`ScanPort`], and the port is the core's (the permission-checked scanner, the account's host policy, the new-device watch, the
//! settings writes for adding a model server, the audit log). The scanner runs in the background: [`ScanPort::scan_start`] starts it and
//! [`ScanPort::scan_poll`] takes what it found since the last call, without waiting; [`ScanPort::scan_stop`] stops it quickly.
//!
//! The data types are the facade's own (`iyakki_tile_api::scan`: `HostInfo`, `Service`, `Kind`, `Subnet`, `Event`, `Device`, `Neighbor`), so the
//! SDK app and the older tile (`iyakki-tile-scan`) share one model. The app asks the port to write the audit lines (`netscan.start`,
//! `netscan.done`, `netsec.*`) with [`ScanPort::audit`], as the older tile did. [`MemScan`] is the in-memory port for tests and the preview: a small network, a scan that answers from a
//! script, a device watch, a clock the test sets, and a record of every ask. Clones share one state.

use std::cell::RefCell;
use std::collections::VecDeque;
use core::net::Ipv4Addr;
use std::rc::Rc;

pub use iyakki_tile_api::scan::{Confidence, Device, Event, HostInfo, Kind, Neighbor, Service, Subnet};

/// The filters of the machine list, in the order of their keys 1 to 6.
pub const FILTERS: [&str; 6] = ["All", "Model servers", "Cameras", "Media", "Devices", "Risks"];

/// Does a machine belong to filter `f` (an index of [`FILTERS`])?
pub fn matches(f: usize, h: &HostInfo) -> bool {
    match f {
        1 => h.services.iter().any(|s| s.kind.is_model_server()),
        2 => h.has(Kind::Camera),
        3 => h.has(Kind::Media),
        4 => h.services.iter().any(|s| matches!(s.kind, Kind::Device | Kind::Printer | Kind::SmartHome | Kind::Platform)),
        5 => h.risky(),
        _ => true,
    }
}

/// A Lemonade server found by the scan (it names itself in its health answer).
pub fn is_lemonade(svc: &Service) -> bool {
    svc.kind == Kind::LlmServer && svc.name.starts_with("Lemonade")
}

/// The name a found model server gets in Settings -> Models.
pub fn provider_id(ip: Ipv4Addr, svc: &Service) -> String {
    let base = if svc.kind == Kind::Ollama { "ollama" } else if is_lemonade(svc) { "lemonade" } else { "llm" };
    let dashed = ip.to_string().replace('.', "-");
    if svc.port == 11434 || svc.port == 1234 { format!("{base}-{dashed}") } else { format!("{base}-{dashed}-{}", svc.port) }
}

/// The address a found model server is reached by.
pub fn base_url(ip: Ipv4Addr, svc: &Service) -> String {
    let scheme = if svc.url.as_deref().is_some_and(|u| u.starts_with("https")) { "https" } else { "http" };
    match svc.kind {
        // OpenAI-compatible servers are reached through their /v1 address; Ollama's own address has no path
        Kind::LlmServer => svc.url.clone().unwrap_or_else(|| format!("{scheme}://{ip}:{}/v1", svc.port)),
        _ => format!("{scheme}://{ip}:{}", svc.port),
    }
}

/// "1h 5m", "3m 4s": an age for a row (the same words the System page uses).
pub fn human_duration(secs: u64) -> String {
    let (d, h, m) = (secs / 86400, secs % 86400 / 3600, secs % 3600 / 60);
    if d > 0 { format!("{d}d {h}h") } else if h > 0 { format!("{h}h {m}m") } else if m > 0 { format!("{m}m {}s", secs % 60) } else { format!("{secs}s") }
}

/// What the Net scan app asks of the core. The port knows who is signed in; the app never names a person. A call may be refused with a sentence.
pub trait ScanPort {
    /// The networks this machine is on.
    fn subnets(&mut self) -> Vec<Subnet>;
    /// The addresses of a network (cut to the /24 around this machine when it is big).
    fn hosts_of(&mut self, s: &Subnet) -> Vec<Ipv4Addr>;
    /// What a person typed (`192.168.1.0/24`, `192.168.1.20`, `192.168.1.10-50`), checked to be on the local network.
    fn parse_targets(&mut self, text: &str) -> Result<Vec<Ipv4Addr>, String>;
    /// Start a scan; refused (nothing is touched) when the permission is not given. `ports` is a list to try instead of the default one (tests).
    fn scan_start(&mut self, targets: Vec<Ipv4Addr>, ports: Option<Vec<u16>>) -> Result<(), String>;
    /// What the running scan found since the last call (nothing while it has nothing new).
    fn scan_poll(&mut self) -> Vec<Event>;
    /// Stop the running scan quickly.
    fn scan_stop(&mut self);
    /// The account's host policy lets it touch `ip`.
    fn allows_host(&mut self, ip: &str) -> bool;
    /// The account may change settings (administrators).
    fn admin(&mut self) -> bool;
    /// One audit line of the signed-in person.
    fn audit(&mut self, action: &str, subject: &str);
    /// Add a found model server to Settings -> Models (administrators); what to tell the person.
    fn add_model_server(&mut self, ip: Ipv4Addr, svc: &Service, id: &str, address: &str, model: &str, key: &str) -> Result<String, String>;
    /// Now, in seconds since 1970 (the ages in the device list).
    fn now(&mut self) -> i64;
    /// Put a text in the person's copy slot (an address to paste elsewhere).
    fn copy_text(&mut self, text: &str);
    // ---- the new-device watch
    fn watching(&mut self) -> bool;
    fn set_watching(&mut self, on: bool);
    /// What a finished scan saw, so the watch knows who is on the network.
    fn observe_scan(&mut self, seen: &[Neighbor], now: i64);
    fn devices(&mut self) -> Vec<Device>;
    fn untrusted_count(&mut self) -> usize;
    fn trust(&mut self, mac: &str) -> bool;
    fn trust_all(&mut self) -> usize;
    fn rename_device(&mut self, mac: &str, name: &str) -> bool;
    fn forget_device(&mut self, mac: &str) -> bool;
}

struct Mem {
    admin: bool,
    allow: bool,
    start_error: Option<String>,
    queue: VecDeque<Event>,
    per_poll: usize,
    started: Vec<(Vec<Ipv4Addr>, Option<Vec<u16>>)>,
    stops: usize,
    running: bool,
    devices: Vec<Device>,
    watching: bool,
    observed: Vec<Vec<Neighbor>>,
    renamed: Vec<(String, String)>,
    trusted: Vec<String>,
    forgotten: Vec<String>,
    audit: Vec<(String, String)>,
    added: Vec<(Ipv4Addr, String, String, String, String)>,
    add_result: Result<String, String>,
    copied: Vec<String>,
    now: i64,
}

/// The in-memory port (see the module text). The made-up machine is on `192.168.7.5/30`, whose one other address is `192.168.7.6`.
#[derive(Clone)]
pub struct MemScan(Rc<RefCell<Mem>>);

impl Default for MemScan {
    fn default() -> Self {
        MemScan::new()
    }
}

impl MemScan {
    pub fn new() -> MemScan {
        MemScan(Rc::new(RefCell::new(Mem {
            admin: true,
            allow: true,
            start_error: None,
            queue: VecDeque::new(),
            per_poll: usize::MAX,
            started: Vec::new(),
            stops: 0,
            running: false,
            devices: Vec::new(),
            watching: false,
            observed: Vec::new(),
            renamed: Vec::new(),
            trusted: Vec::new(),
            forgotten: Vec::new(),
            audit: Vec::new(),
            added: Vec::new(),
            add_result: Ok("Added".into()),
            copied: Vec::new(),
            now: 10_000,
        })))
    }

    /// A made-up network with one Ollama server, one camera with a risk and one printer, found by a scan (put on the queue now).
    pub fn example() -> MemScan {
        let m = MemScan::new();
        for e in example_events() {
            m.say(e);
        }
        m
    }

    /// Put an answer of the scan on the queue; the app takes it on its next poll.
    pub fn say(&self, e: Event) {
        self.0.borrow_mut().queue.push_back(e);
    }

    /// How many answers one poll hands over (default: all that are waiting).
    pub fn per_poll(&self, n: usize) {
        self.0.borrow_mut().per_poll = n.max(1);
    }

    pub fn set_admin(&self, on: bool) {
        self.0.borrow_mut().admin = on;
    }

    pub fn set_allow(&self, on: bool) {
        self.0.borrow_mut().allow = on;
    }

    pub fn set_start_error(&self, e: Option<&str>) {
        self.0.borrow_mut().start_error = e.map(str::to_string);
    }

    pub fn set_now(&self, t: i64) {
        self.0.borrow_mut().now = t;
    }

    pub fn set_add_result(&self, r: Result<&str, &str>) {
        self.0.borrow_mut().add_result = r.map(str::to_string).map_err(str::to_string);
    }

    pub fn set_devices(&self, d: Vec<Device>) {
        self.0.borrow_mut().devices = d;
    }

    pub fn started(&self) -> Vec<(Vec<Ipv4Addr>, Option<Vec<u16>>)> {
        self.0.borrow().started.clone()
    }

    pub fn stops(&self) -> usize {
        self.0.borrow().stops
    }

    pub fn observed(&self) -> Vec<Vec<Neighbor>> {
        self.0.borrow().observed.clone()
    }

    pub fn renamed(&self) -> Vec<(String, String)> {
        self.0.borrow().renamed.clone()
    }

    pub fn trusted(&self) -> Vec<String> {
        self.0.borrow().trusted.clone()
    }

    pub fn forgotten(&self) -> Vec<String> {
        self.0.borrow().forgotten.clone()
    }

    pub fn added(&self) -> Vec<(Ipv4Addr, String, String, String, String)> {
        self.0.borrow().added.clone()
    }

    pub fn copied(&self) -> Vec<String> {
        self.0.borrow().copied.clone()
    }

    pub fn watch_on(&self) -> bool {
        self.0.borrow().watching
    }

    /// Every audit line as `action subject`, one per line.
    pub fn audit_text(&self) -> String {
        self.0.borrow().audit.iter().map(|(a, s)| format!("{a} {s}")).collect::<Vec<_>>().join("\n")
    }
}

/// The answers of [`MemScan::example`].
pub fn example_events() -> Vec<Event> {
    let mut ollama = Service::new(11434, Kind::Ollama, "Ollama 0.5.7");
    ollama.models = vec!["llama3.2:3b".into(), "qwen3:32b".into()];
    ollama.url = Some("http://192.168.7.6:11434".into());
    ollama.detail = "answers the public version question".into();
    let mut cam = Service::new(554, Kind::Camera, "Camera (RTSP)");
    cam.risk = Some("answers without a password".into());
    cam.url = Some("rtsp://192.168.7.7:554/".into());
    let mut printer = Service::new(631, Kind::Printer, "Printer (IPP)");
    printer.detail = "a laser printer".into();
    let mut a = HostInfo::new(Ipv4Addr::new(192, 168, 7, 6));
    a.services = vec![ollama];
    a.mac = Some("AA:BB:CC:00:00:06".into());
    let mut b = HostInfo::new(Ipv4Addr::new(192, 168, 7, 7));
    b.services = vec![cam];
    let mut c = HostInfo::new(Ipv4Addr::new(192, 168, 7, 8));
    c.services = vec![printer];
    vec![Event::Started { hosts: 3, ports: 2 }, Event::Progress { done: 3, total: 6 }, Event::Host(a), Event::Host(b), Event::Host(c), Event::Finished { hosts: 3, services: 3, cancelled: false }]
}

impl ScanPort for MemScan {
    fn subnets(&mut self) -> Vec<Subnet> {
        vec![Subnet { iface: "eth0".into(), addr: Ipv4Addr::new(192, 168, 7, 5), prefix: 30 }]
    }

    fn hosts_of(&mut self, s: &Subnet) -> Vec<Ipv4Addr> {
        // a /30 has two hosts besides this machine's own address
        vec![Ipv4Addr::new(192, 168, 7, 6)].into_iter().filter(|ip| *ip != s.addr).collect()
    }

    fn parse_targets(&mut self, text: &str) -> Result<Vec<Ipv4Addr>, String> {
        text.trim().parse::<Ipv4Addr>().map(|ip| vec![ip]).map_err(|_| format!("{text} is not an IPv4 address"))
    }

    fn scan_start(&mut self, targets: Vec<Ipv4Addr>, ports: Option<Vec<u16>>) -> Result<(), String> {
        let mut m = self.0.borrow_mut();
        if let Some(e) = &m.start_error {
            return Err(e.clone());
        }
        m.started.push((targets, ports));
        m.running = true;
        Ok(())
    }

    fn scan_poll(&mut self) -> Vec<Event> {
        let mut m = self.0.borrow_mut();
        let n = m.per_poll.min(m.queue.len());
        m.queue.drain(..n).collect()
    }

    fn scan_stop(&mut self) {
        let mut m = self.0.borrow_mut();
        m.stops += 1;
        if m.running {
            // a stopped scan ends at once with what it had
            m.queue.retain(|e| !matches!(e, Event::Finished { .. }));
            let hosts = m.queue.iter().filter(|e| matches!(e, Event::Host(_))).count();
            m.queue.push_back(Event::Finished { hosts, services: 0, cancelled: true });
        }
    }

    fn allows_host(&mut self, _ip: &str) -> bool {
        self.0.borrow().allow
    }

    fn admin(&mut self) -> bool {
        self.0.borrow().admin
    }

    fn audit(&mut self, action: &str, subject: &str) {
        self.0.borrow_mut().audit.push((action.into(), subject.into()));
    }

    fn add_model_server(&mut self, ip: Ipv4Addr, _svc: &Service, id: &str, address: &str, model: &str, key: &str) -> Result<String, String> {
        let mut m = self.0.borrow_mut();
        m.added.push((ip, id.into(), address.into(), model.into(), key.into()));
        m.add_result.clone()
    }

    fn now(&mut self) -> i64 {
        self.0.borrow().now
    }

    fn copy_text(&mut self, text: &str) {
        self.0.borrow_mut().copied.push(text.to_string());
    }

    fn watching(&mut self) -> bool {
        self.0.borrow().watching
    }

    fn set_watching(&mut self, on: bool) {
        self.0.borrow_mut().watching = on;
    }

    fn observe_scan(&mut self, seen: &[Neighbor], _now: i64) {
        self.0.borrow_mut().observed.push(seen.to_vec());
    }

    fn devices(&mut self) -> Vec<Device> {
        self.0.borrow().devices.clone()
    }

    fn untrusted_count(&mut self) -> usize {
        self.0.borrow().devices.iter().filter(|d| !d.trusted).count()
    }

    fn trust(&mut self, mac: &str) -> bool {
        let mut m = self.0.borrow_mut();
        m.trusted.push(mac.into());
        for d in m.devices.iter_mut().filter(|d| d.mac == mac) {
            d.trusted = true;
        }
        true
    }

    fn trust_all(&mut self) -> usize {
        let mut m = self.0.borrow_mut();
        let n = m.devices.iter().filter(|d| !d.trusted).count();
        for d in m.devices.iter_mut() {
            d.trusted = true;
        }
        n
    }

    fn rename_device(&mut self, mac: &str, name: &str) -> bool {
        let mut m = self.0.borrow_mut();
        m.renamed.push((mac.into(), name.into()));
        if mac == "gone" {
            return false;
        }
        for d in m.devices.iter_mut().filter(|d| d.mac == mac) {
            d.name = name.to_string();
        }
        true
    }

    fn forget_device(&mut self, mac: &str) -> bool {
        let mut m = self.0.borrow_mut();
        m.forgotten.push(mac.into());
        m.devices.retain(|d| d.mac != mac);
        true
    }
}
