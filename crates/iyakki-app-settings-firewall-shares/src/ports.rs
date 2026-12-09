//! The two ports of the area (plan 2.2: a panel takes everything from its own small port, never from the machine) and an in-memory fake of each.
//! [`FirewallSettingsPort`] is what Settings -> Firewall may ask of the core's firewall engine; [`SharesPort`] is what Settings -> Shared folders
//! may ask of the shared-folder manager and the media server. The real ports are the shell's (over the core); the fakes serve the tests and the
//! browser preview. A port knows who is signed in, and writes the audit lines for what the panel could not see (the panel writes the ones for
//! what the person did, with the same action names the old pages used).

use std::cell::RefCell;
use std::rc::Rc;

pub use iyakki_ui_sdk::firewall::FwStatus;

/// The words of the busy case the fakes use (`set_busy`): what the real port says while the engine holds its lock for another change.
pub const BUSY: &str = "The firewall is busy with another change. Try again in a moment.";

// ---------------------------------------------------------------------------------------------------------------------------------- firewall

/// The ready-made openings of the firewall, from the local network only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Ssh,
    RemoteDesktop,
    SharedFolders,
    K3sApi,
    NodePorts,
    StoreNodePort,
    DnsService,
    WebServer,
    MediaServer,
}

impl Preset {
    pub const ALL: [Preset; 9] = [Preset::Ssh, Preset::RemoteDesktop, Preset::SharedFolders, Preset::K3sApi, Preset::NodePorts, Preset::StoreNodePort, Preset::DnsService, Preset::WebServer, Preset::MediaServer];

    /// The short name (the old simple view's words).
    pub fn title(self) -> &'static str {
        match self {
            Preset::Ssh => "SSH",
            Preset::RemoteDesktop => "Remote desktop",
            Preset::SharedFolders => "File sharing",
            Preset::K3sApi => "Kubernetes (k3s) API",
            Preset::NodePorts => "Kubernetes services",
            Preset::StoreNodePort => "Private app store",
            Preset::DnsService => "Name server (DNS)",
            Preset::WebServer => "Web server",
            Preset::MediaServer => "Media server",
        }
    }

    /// What it lets in, in plain words.
    pub fn explain(self) -> &'static str {
        match self {
            Preset::Ssh => "Computers on your local network can open a remote command line (port 22).",
            Preset::RemoteDesktop => "Browsers on your local network can open this computer's desktop.",
            Preset::SharedFolders => "Your local network can open the folders you share (ports 8081-8180).",
            Preset::K3sApi => "Your local network can talk to this computer's cluster (port 6443).",
            Preset::NodePorts => "Your local network can reach what the cluster publishes (ports 30000-32767).",
            Preset::StoreNodePort => "Your local network can open the private app store (port 30301).",
            Preset::DnsService => "Your local network can ask this computer to look up names (port 53).",
            Preset::WebServer => "Your local network can open this computer's web pages (ports 80 and 443).",
            Preset::MediaServer => "TVs, phones and speakers on your local network can find and play your shared audio and video (ports 1900 and 8181-8190).",
        }
    }

    /// Removing this one can cut the connection the person is using right now.
    pub fn may_lock_out(self) -> bool {
        matches!(self, Preset::Ssh | Preset::RemoteDesktop)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Proto {
    Both,
    Tcp,
    Udp,
}

impl Proto {
    pub const ALL: [&'static str; 3] = ["TCP and UDP", "TCP", "UDP"];
    pub fn label(self) -> &'static str {
        Proto::ALL[self.index()]
    }
    pub fn index(self) -> usize {
        match self {
            Proto::Both => 0,
            Proto::Tcp => 1,
            Proto::Udp => 2,
        }
    }
    pub fn of(i: usize) -> Proto {
        match i {
            1 => Proto::Tcp,
            2 => Proto::Udp,
            _ => Proto::Both,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuleKind {
    Host,
    Ip,
    Range,
    Cidr,
}

impl RuleKind {
    pub const ALL: [RuleKind; 4] = [RuleKind::Host, RuleKind::Ip, RuleKind::Range, RuleKind::Cidr];
    pub fn label(self) -> &'static str {
        match self {
            RuleKind::Host => "Computer name",
            RuleKind::Ip => "IP address",
            RuleKind::Range => "Address range",
            RuleKind::Cidr => "Network",
        }
    }
}

/// One rule: who may connect in, to which ports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FwRule {
    pub id: u32,
    pub kind: RuleKind,
    pub value: String,
    pub proto: Proto,
    pub ports: String,
    pub iface: String,
    pub comment: String,
    pub enabled: bool,
    /// When the rule ends, in seconds since 1970; 0 is never (F-SDK-402).
    pub expires: i64,
}

impl FwRule {
    pub fn new(kind: RuleKind, value: &str) -> FwRule {
        FwRule { id: 0, kind, value: value.trim().to_string(), proto: Proto::Both, ports: String::new(), iface: String::new(), comment: String::new(), enabled: true, expires: 0 }
    }
}

/// How long a rule lasts when it is made: the words of the form and the seconds (0 is never).
pub const RULE_ENDS: [(&str, i64); 3] = [("Never", 0), ("1 hour", 3600), ("1 day", 86400)];

/// "no end", "ended" or "ends in 3 h 5 min" for a rule that ends at `expires`, seen at `now`.
pub fn expiry_text(expires: i64, now: i64) -> String {
    match expires {
        0 => "no end".into(),
        e if e <= now => "ended".into(),
        e => {
            let l = e - now;
            if l >= 86400 {
                format!("ends in {} d {} h", l / 86400, l % 86400 / 3600)
            } else if l >= 3600 {
                format!("ends in {} h {} min", l / 3600, l % 3600 / 60)
            } else {
                format!("ends in {} min", (l / 60).max(1))
            }
        }
    }
}

/// A rule about a connection this computer starts; the first rule that matches decides.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutRuleLine {
    pub id: u32,
    pub enabled: bool,
    pub allow: bool,
    /// An address, `a-b` or `a/len`; empty is any destination.
    pub dest: String,
    pub proto: Proto,
    /// `443`, `80,443`, `8000-8100`; empty is every port.
    pub ports: String,
    /// Only packets that leave on this interface; empty is any.
    pub iface: String,
    pub note: String,
}

/// Lets traffic that arrives on one interface leave on another (this computer as a router).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForwardLine {
    pub id: u32,
    pub enabled: bool,
    pub from_iface: String,
    pub to_iface: String,
    pub dest: String,
    pub proto: Proto,
    pub ports: String,
    pub note: String,
}

/// A connection that arrives on `iface` for `port` is sent on to `to`:`to_port`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortForwardLine {
    pub id: u32,
    pub enabled: bool,
    pub iface: String,
    /// TCP or UDP (never both: make two).
    pub proto: Proto,
    pub port: u16,
    pub to: String,
    pub to_port: u16,
    pub note: String,
}

/// The three rule lists of the outgoing part.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OutLists {
    pub rules: Vec<OutRuleLine>,
    pub forwards: Vec<ForwardLine>,
    pub port_forwards: Vec<PortForwardLine>,
}

impl OutLists {
    /// The next free id of each list.
    pub fn next_rule_id(&self) -> u32 {
        self.rules.iter().map(|r| r.id).max().unwrap_or(0) + 1
    }
    pub fn next_forward_id(&self) -> u32 {
        self.forwards.iter().map(|r| r.id).max().unwrap_or(0) + 1
    }
    pub fn next_port_forward_id(&self) -> u32 {
        self.port_forwards.iter().map(|r| r.id).max().unwrap_or(0) + 1
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ping {
    Off,
    Local,
    Anyone,
}

impl Ping {
    pub const ALL: [&'static str; 3] = ["not answered", "from the local network only", "from anywhere"];
    pub fn label(self) -> &'static str {
        Ping::ALL[self.index()]
    }
    pub fn index(self) -> usize {
        match self {
            Ping::Off => 0,
            Ping::Local => 1,
            Ping::Anyone => 2,
        }
    }
    pub fn of(i: usize) -> Ping {
        match i {
            0 => Ping::Off,
            2 => Ping::Anyone,
            _ => Ping::Local,
        }
    }
}

/// The outgoing part, as counts: its rules are edited by the Outgoing form of the old page, which this panel does not have yet.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FwOutgoing {
    pub enabled: bool,
    pub block_by_default: bool,
    pub rules: usize,
    pub forwards: usize,
    pub port_forwards: usize,
    /// The rules themselves (the counts above follow them once [`FwOutgoing::recount`] ran).
    pub lists: OutLists,
}

impl FwOutgoing {
    /// Make the three counts say how long the lists are.
    pub fn recount(&mut self) {
        self.rules = self.lists.rules.len();
        self.forwards = self.lists.forwards.len();
        self.port_forwards = self.lists.port_forwards.len();
    }
}

fn ports_ok(p: &str) -> bool {
    p.split(',').map(str::trim).filter(|p| !p.is_empty()).all(|p| match p.split_once('-') {
        Some((a, b)) => a.parse::<u16>().is_ok_and(|a| a > 0) && b.parse::<u16>().is_ok_and(|b| b > 0),
        None => p.parse::<u16>().is_ok_and(|a| a > 0),
    })
}

fn local_address(a: &str) -> bool {
    a.starts_with("10.") || a.starts_with("192.168.") || a.starts_with("169.254.") || a.strip_prefix("172.").and_then(|r| r.split('.').next()).and_then(|n| n.parse::<u8>().ok()).is_some_and(|n| (16..=31).contains(&n))
}

/// The checks the firewall engine makes of the outgoing lists, in the same words where they are plain: what the in-memory port and a test use. The real
/// port asks the engine's own checker.
pub fn check_outgoing_lists(o: &FwOutgoing) -> Result<(), String> {
    let l = &o.lists;
    if l.rules.len() > MAX_RULES || l.forwards.len() > MAX_RULES || l.port_forwards.len() > MAX_RULES {
        return Err(format!("At most {MAX_RULES} rules of each kind."));
    }
    for r in &l.rules {
        if !ports_ok(&r.ports) {
            return Err(format!("Outgoing rule {}: the ports are 22, 80,443 or 8000-8100.", r.id));
        }
    }
    for f in &l.forwards {
        let w = format!("Forwarding rule {}", f.id);
        if f.from_iface.trim().is_empty() || f.to_iface.trim().is_empty() {
            return Err(format!("{w}: say which interface the traffic comes in on and which it goes out on."));
        }
        if f.from_iface.trim() == f.to_iface.trim() {
            return Err(format!("{w}: coming in and going out on the same interface forwards nothing."));
        }
        if !ports_ok(&f.ports) {
            return Err(format!("{w}: the ports are 22, 80,443 or 8000-8100."));
        }
    }
    for p in &l.port_forwards {
        let w = format!("Port forward {}", p.id);
        if p.iface.trim().is_empty() {
            return Err(format!("{w}: say which interface the connections arrive on."));
        }
        if p.proto == Proto::Both {
            return Err(format!("{w}: choose TCP or UDP (add a second forward for the other)."));
        }
        if p.port == 0 || p.to_port == 0 {
            return Err(format!("{w}: ports are 1 to 65535."));
        }
        if !local_address(&p.to) {
            return Err(format!("{w}: connections are only forwarded to a computer on a local network, not to {}.", if p.to.is_empty() { "nothing" } else { &p.to }));
        }
    }
    if o.enabled && o.block_by_default && !l.rules.iter().any(|r| r.enabled && r.allow) && o.rules == 0 {
        return Err("Blocking outgoing connections by default needs at least one allow rule, or this computer could not reach anything.".into());
    }
    Ok(())
}

/// The settings the person edits (a draft is a copy of this).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FwConfig {
    pub enabled: bool,
    pub presets: Vec<Preset>,
    pub rules: Vec<FwRule>,
    pub ping: Ping,
    pub trust_containers: bool,
    pub vpn_local: bool,
    pub refresh_minutes: u32,
    pub outgoing: FwOutgoing,
}

impl Default for FwConfig {
    fn default() -> FwConfig {
        FwConfig { enabled: true, presets: Vec::new(), rules: Vec::new(), ping: Ping::Local, trust_containers: true, vpn_local: false, refresh_minutes: 30, outgoing: FwOutgoing::default() }
    }
}

/// The most rules the engine keeps.
pub const MAX_RULES: usize = 200;

impl FwConfig {
    pub fn has(&self, p: Preset) -> bool {
        self.presets.contains(&p)
    }

    pub fn set_preset(&mut self, p: Preset, on: bool) {
        self.presets.retain(|x| *x != p);
        if on {
            self.presets.push(p);
        }
    }

    /// Add a rule; returns its id.
    pub fn add(&mut self, mut r: FwRule) -> u32 {
        r.id = self.rules.iter().map(|x| x.id).max().unwrap_or(0) + 1;
        let id = r.id;
        self.rules.push(r);
        id
    }

    pub fn remove(&mut self, id: u32) -> bool {
        let n = self.rules.len();
        self.rules.retain(|r| r.id != id);
        n != self.rules.len()
    }

    pub fn rule_mut(&mut self, id: u32) -> Option<&mut FwRule> {
        self.rules.iter_mut().find(|r| r.id == id)
    }

    /// Does this configuration only let more in than `base` (nothing can lock the person out)?
    pub fn only_opens_from(&self, base: &FwConfig) -> bool {
        if !self.enabled {
            return true;
        }
        base.enabled
            && base.presets.iter().all(|p| self.has(*p))
            && base.rules.iter().all(|r| self.rules.contains(r))
            && self.ping.index() >= base.ping.index()
            && (self.trust_containers || !base.trust_containers)
            && self.outgoing == base.outgoing
    }

    /// How many entries differ from `base` (a rough count for the banner).
    pub fn change_count(&self, base: &FwConfig) -> usize {
        let mut n = self.rules.iter().filter(|r| !base.rules.contains(r)).count() + base.rules.iter().filter(|r| !self.rules.contains(r)).count();
        n += Preset::ALL.iter().filter(|p| self.has(**p) != base.has(**p)).count();
        n + usize::from(self.ping != base.ping) + usize::from(self.enabled != base.enabled) + usize::from(self.trust_containers != base.trust_containers) + usize::from(self.vpn_local != base.vpn_local) + usize::from(self.refresh_minutes != base.refresh_minutes)
    }
}

/// What the engine says now besides the configuration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FwView {
    pub status: FwStatus,
    pub last_error: Option<String>,
    /// Remote diagnostics (boot parameter) is on, so SSH is allowed from the local network.
    pub ssh_boot: bool,
    pub warnings: Vec<String>,
}

/// One connection the firewall turned away.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Blocked {
    pub ago_secs: i64,
    pub src: String,
    pub proto: String,
    pub dport: u16,
    pub count: u32,
}

/// What `apply` did: whether the change only opens and so was kept at once (otherwise the 60-second Keep/Undo runs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Applied {
    pub kept: bool,
}

/// What Settings -> Firewall may ask of the core. Every call that can fail says why in a sentence (shown to the person as it is).
pub trait FirewallSettingsPort {
    /// The signed-in person is an administrator (the panel asks again at every change; the page is hidden from others by its gate).
    fn is_admin(&self) -> bool;
    /// False in a window on someone else's computer: the page shows and changes nothing.
    fn writable(&self) -> bool;
    fn view(&self) -> Result<FwView, String>;
    /// The settings in force.
    fn config(&self) -> Result<FwConfig, String>;
    /// Check one rule the way the engine will; `Ok` carries the warnings.
    fn check_rule(&self, r: &FwRule) -> Result<Vec<String>, String>;
    /// The local networks (`192.168.1.0/24`, ...): what "my local network" means for a custom port.
    fn local_networks(&self) -> Vec<String>;
    /// Hand a draft to the engine. A change that only opens is kept at once; any other starts the 60-second Keep/Undo.
    fn apply(&mut self, cfg: FwConfig) -> Result<Applied, String>;
    fn keep(&mut self) -> Result<(), String>;
    fn revert(&mut self) -> Result<(), String>;
    /// The emergency off.
    fn disable_now(&mut self) -> Result<(), String>;
    fn dns_refresh(&mut self);
    /// How many were blocked since the rules were applied, and the last few (newest first).
    fn blocked(&self) -> (u64, Vec<Blocked>);
    fn clear_blocked(&mut self);
    /// "VPN kill switch is active ..." while the VPN guard is in place.
    fn vpn_line(&self) -> Option<String>;
    /// `(rule id, packets let in)` per counted rule.
    fn rule_counts(&self) -> Vec<(u32, u64)>;
    fn audit(&mut self, action: &str, detail: &str);
    /// Check the outgoing lists the way the engine will; an error says what is wrong (F-SDK-402).
    fn check_outgoing(&self, o: &FwOutgoing) -> Result<(), String> {
        check_outgoing_lists(o)
    }
    /// The seconds since 1970 now (a rule's end time is counted from it).
    fn now(&self) -> i64 {
        0
    }
    /// The whole configuration as JSON text (the rules and the presets), to copy and import on another computer.
    fn export_json(&self) -> Result<String, String> {
        Err("This computer cannot export the rules.".into())
    }
    /// Read exported text into a configuration (a draft: nothing is applied).
    fn import_json(&self, _text: &str) -> Result<FwConfig, String> {
        Err("This computer cannot import rules.".into())
    }
    /// Put text on the clipboard.
    fn copy(&mut self, _text: &str) {}
    /// The text last copied, if any.
    fn clipboard(&self) -> Option<String> {
        None
    }
}

#[derive(Clone, Debug)]
struct FwMem {
    admin: bool,
    writable: bool,
    status: FwStatus,
    cfg: FwConfig,
    /// The configuration to go back to on Undo (set while a change waits for Keep).
    kept: Option<FwConfig>,
    last_error: Option<String>,
    busy: bool,
    refuse_apply: Option<String>,
    blocked: Vec<Blocked>,
    blocked_total: u64,
    vpn: Option<String>,
    counts: Vec<(u32, u64)>,
    audit: Vec<(String, String)>,
    dns_refreshes: usize,
    local: Vec<String>,
    clip: Option<String>,
    now: i64,
}

/// The in-memory firewall: it keeps what it is told, runs the Keep/Undo as a state (no clock), and writes its audit lines to a list.
#[derive(Clone)]
pub struct MemFirewallSettings(Rc<RefCell<FwMem>>);

impl Default for MemFirewallSettings {
    fn default() -> MemFirewallSettings {
        MemFirewallSettings(Rc::new(RefCell::new(FwMem {
            admin: true,
            writable: true,
            status: FwStatus::On,
            cfg: FwConfig::default(),
            kept: None,
            last_error: None,
            busy: false,
            refuse_apply: None,
            blocked: Vec::new(),
            blocked_total: 0,
            vpn: None,
            counts: Vec::new(),
            audit: Vec::new(),
            dns_refreshes: 0,
            local: vec!["192.168.1.0/24".into()],
            clip: None,
            now: 1_000_000,
        })))
    }
}

impl MemFirewallSettings {
    pub fn set_admin(&self, on: bool) {
        self.0.borrow_mut().admin = on;
    }
    pub fn set_writable(&self, on: bool) {
        self.0.borrow_mut().writable = on;
    }
    /// While busy every read and write answers [`BUSY`].
    pub fn set_busy(&self, on: bool) {
        self.0.borrow_mut().busy = on;
    }
    /// The next `apply` is refused with this sentence (the engine's own refusal).
    pub fn refuse_apply(&self, why: Option<&str>) {
        self.0.borrow_mut().refuse_apply = why.map(String::from);
    }
    pub fn set_status(&self, s: FwStatus) {
        self.0.borrow_mut().status = s;
    }
    pub fn set_config(&self, c: FwConfig) {
        self.0.borrow_mut().cfg = c;
    }
    pub fn set_blocked(&self, total: u64, list: Vec<Blocked>) {
        let mut m = self.0.borrow_mut();
        m.blocked_total = total;
        m.blocked = list;
    }
    pub fn set_vpn_line(&self, l: Option<&str>) {
        self.0.borrow_mut().vpn = l.map(String::from);
    }
    pub fn set_counts(&self, c: Vec<(u32, u64)>) {
        self.0.borrow_mut().counts = c;
    }
    pub fn current(&self) -> FwConfig {
        self.0.borrow().cfg.clone()
    }
    pub fn status(&self) -> FwStatus {
        self.0.borrow().status.clone()
    }
    pub fn audit_lines(&self) -> Vec<(String, String)> {
        self.0.borrow().audit.clone()
    }
    pub fn dns_refreshes(&self) -> usize {
        self.0.borrow().dns_refreshes
    }
    /// What the clipboard holds (a test reads it back).
    pub fn clipped(&self) -> Option<String> {
        self.0.borrow().clip.clone()
    }
    pub fn set_clip(&self, t: &str) {
        self.0.borrow_mut().clip = Some(t.to_string());
    }
    pub fn set_now(&self, t: i64) {
        self.0.borrow_mut().now = t;
    }
}

/// The first line of the text the in-memory port exports and reads back.
const MEM_EXPORT: &str = "firewall-rules-memory-format";

fn simple_check(r: &FwRule) -> Result<Vec<String>, String> {
    if r.value.trim().is_empty() {
        return Err("Type a computer name, an address, a range or a network.".into());
    }
    for p in r.ports.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let ok = match p.split_once('-') {
            Some((a, b)) => a.parse::<u16>().is_ok_and(|a| a > 0) && b.parse::<u16>().is_ok_and(|b| b > 0),
            None => p.parse::<u16>().is_ok_and(|a| a > 0),
        };
        if !ok {
            return Err(format!("\"{p}\" is not a port: use 22, 80,443 or 8000-8100."));
        }
    }
    Ok(if r.kind == RuleKind::Host { vec!["A name is only as trustworthy as your DNS.".into()] } else { Vec::new() })
}

impl FirewallSettingsPort for MemFirewallSettings {
    fn is_admin(&self) -> bool {
        self.0.borrow().admin
    }
    fn writable(&self) -> bool {
        self.0.borrow().writable
    }
    fn view(&self) -> Result<FwView, String> {
        let m = self.0.borrow();
        if m.busy {
            return Err(BUSY.into());
        }
        Ok(FwView { status: m.status.clone(), last_error: m.last_error.clone(), ssh_boot: false, warnings: Vec::new() })
    }
    fn config(&self) -> Result<FwConfig, String> {
        let m = self.0.borrow();
        if m.busy {
            return Err(BUSY.into());
        }
        Ok(m.cfg.clone())
    }
    fn check_rule(&self, r: &FwRule) -> Result<Vec<String>, String> {
        simple_check(r)
    }
    fn local_networks(&self) -> Vec<String> {
        self.0.borrow().local.clone()
    }
    fn apply(&mut self, cfg: FwConfig) -> Result<Applied, String> {
        let mut m = self.0.borrow_mut();
        if m.busy {
            return Err(BUSY.into());
        }
        if let Some(w) = m.refuse_apply.take() {
            m.last_error = Some(w.clone());
            return Err(w);
        }
        if cfg.rules.len() > MAX_RULES {
            return Err(format!("At most {MAX_RULES} rules."));
        }
        check_outgoing_lists(&cfg.outgoing)?;
        let waiting = matches!(m.status, FwStatus::Pending { .. });
        let opens = !waiting && cfg.only_opens_from(&m.cfg);
        if !waiting {
            m.kept = Some(m.cfg.clone());
        }
        m.status = if !cfg.enabled { FwStatus::Off } else if opens { FwStatus::On } else { FwStatus::Pending { secs_left: 60 } };
        if opens {
            m.kept = None;
        }
        m.cfg = cfg;
        m.last_error = None;
        Ok(Applied { kept: opens })
    }
    fn keep(&mut self) -> Result<(), String> {
        let mut m = self.0.borrow_mut();
        if !matches!(m.status, FwStatus::Pending { .. }) {
            return Err("There is nothing waiting to be kept.".into());
        }
        m.kept = None;
        m.status = FwStatus::On;
        Ok(())
    }
    fn revert(&mut self) -> Result<(), String> {
        let mut m = self.0.borrow_mut();
        match m.kept.take() {
            Some(c) => {
                m.status = if c.enabled { FwStatus::On } else { FwStatus::Off };
                m.cfg = c;
                Ok(())
            }
            None => Err("There is nothing to go back to.".into()),
        }
    }
    fn disable_now(&mut self) -> Result<(), String> {
        let mut m = self.0.borrow_mut();
        m.cfg.enabled = false;
        m.status = FwStatus::Off;
        m.kept = None;
        Ok(())
    }
    fn dns_refresh(&mut self) {
        self.0.borrow_mut().dns_refreshes += 1;
    }
    fn blocked(&self) -> (u64, Vec<Blocked>) {
        let m = self.0.borrow();
        (m.blocked_total, m.blocked.clone())
    }
    fn clear_blocked(&mut self) {
        let mut m = self.0.borrow_mut();
        m.blocked.clear();
        m.blocked_total = 0;
    }
    fn vpn_line(&self) -> Option<String> {
        self.0.borrow().vpn.clone()
    }
    fn rule_counts(&self) -> Vec<(u32, u64)> {
        self.0.borrow().counts.clone()
    }
    fn audit(&mut self, action: &str, detail: &str) {
        self.0.borrow_mut().audit.push((action.into(), detail.into()));
    }
    fn now(&self) -> i64 {
        self.0.borrow().now
    }
    fn export_json(&self) -> Result<String, String> {
        // the memory port keeps its own simple text: one line per rule after the first line
        let m = self.0.borrow();
        let mut out = vec![MEM_EXPORT.to_string()];
        for r in &m.cfg.rules {
            out.push(format!("{}|{}|{}|{}|{}|{}|{}|{}", r.kind.label(), r.value, r.proto.index(), r.ports, r.iface, r.comment, u8::from(r.enabled), r.expires));
        }
        Ok(out.join("\n"))
    }
    fn import_json(&self, text: &str) -> Result<FwConfig, String> {
        let mut lines = text.lines();
        if lines.next() != Some(MEM_EXPORT) {
            return Err("That is not an export of the firewall rules.".into());
        }
        let mut c = self.0.borrow().cfg.clone();
        c.rules.clear();
        for l in lines {
            let f: Vec<&str> = l.split('|').collect();
            if f.len() != 8 {
                return Err("A rule line of the export is damaged.".into());
            }
            let kind = RuleKind::ALL.iter().copied().find(|k| k.label() == f[0]).ok_or("A rule line of the export has an unknown type.")?;
            let mut r = FwRule::new(kind, f[1]);
            r.proto = Proto::of(f[2].parse().unwrap_or(0));
            r.ports = f[3].into();
            r.iface = f[4].into();
            r.comment = f[5].into();
            r.enabled = f[6] == "1";
            r.expires = f[7].parse().unwrap_or(0);
            c.add(r);
        }
        Ok(c)
    }
    fn copy(&mut self, text: &str) {
        self.0.borrow_mut().clip = Some(text.to_string());
    }
    fn clipboard(&self) -> Option<String> {
        self.0.borrow().clip.clone()
    }
}

// ----------------------------------------------------------------------------------------------------------------------------------- shares

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShareAccess {
    /// A secret address that can be changed to revoke it.
    #[default]
    Token,
    Password,
    /// Anyone on the local network.
    Open,
    /// This machine only.
    Local,
}

impl ShareAccess {
    pub const CHOICES: [&'static str; 4] = ["Secret link (recommended)", "Password (sent in clear over HTTP)", "Anyone on the local network", "This machine only"];
    pub fn label(self) -> &'static str {
        match self {
            ShareAccess::Token => "secret link",
            ShareAccess::Password => "password",
            ShareAccess::Open => "anyone on the local network",
            ShareAccess::Local => "this machine only",
        }
    }
    pub fn index(self) -> usize {
        match self {
            ShareAccess::Token => 0,
            ShareAccess::Password => 1,
            ShareAccess::Open => 2,
            ShareAccess::Local => 3,
        }
    }
    pub fn of(i: usize) -> ShareAccess {
        match i {
            1 => ShareAccess::Password,
            2 => ShareAccess::Open,
            3 => ShareAccess::Local,
            _ => ShareAccess::Token,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShareMode {
    #[default]
    Files,
    Website,
}

/// What visitors may do: the permission of the folder tree.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Uploads {
    #[default]
    ReadOnly,
    Upload,
    UploadAndFolders,
    UploadFoldersReplace,
}

impl Uploads {
    pub const CHOICES: [&'static str; 4] = ["Read only", "Visitors may upload new files", "Uploads and new folders", "Uploads, folders and replacing files"];
    pub fn index(self) -> usize {
        match self {
            Uploads::ReadOnly => 0,
            Uploads::Upload => 1,
            Uploads::UploadAndFolders => 2,
            Uploads::UploadFoldersReplace => 3,
        }
    }
    pub fn of(i: usize) -> Uploads {
        match i {
            1 => Uploads::Upload,
            2 => Uploads::UploadAndFolders,
            3 => Uploads::UploadFoldersReplace,
            _ => Uploads::ReadOnly,
        }
    }
}

/// How long a share runs before it stops by itself: the choices of the old form.
pub const EXPIRIES: [(&str, u64); 4] = [("1 hour", 3600), ("1 day", 86400), ("7 days", 604800), ("never", 0)];

/// The values of the share form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShareDraft {
    pub name: String,
    pub folder: String,
    pub mode: ShareMode,
    pub access: ShareAccess,
    /// Never shown again after it is sent to the port; empty on an edit means keep the current one.
    pub password: String,
    pub confirm_open: bool,
    pub uploads: Uploads,
    pub max_upload_mb: u64,
    pub show_hidden: bool,
    pub expiry_secs: u64,
    pub bind: String,
    pub port: u16,
    pub keep_running: bool,
}

impl ShareDraft {
    pub fn new(folder: &str) -> ShareDraft {
        let name: String = folder.rsplit('/').find(|s| !s.is_empty()).unwrap_or("").chars().filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.')).collect();
        ShareDraft { name, folder: folder.to_string(), mode: ShareMode::Files, access: ShareAccess::Token, password: String::new(), confirm_open: false, uploads: Uploads::ReadOnly, max_upload_mb: 25, show_hidden: false, expiry_secs: 86400, bind: "all".into(), port: 0, keep_running: false }
    }
}

/// One share as the manager reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShareInfo {
    pub id: String,
    pub name: String,
    pub folder: String,
    pub mode: ShareMode,
    pub access: ShareAccess,
    pub uploads: Uploads,
    pub show_hidden: bool,
    pub port: u16,
    pub expiry_secs: u64,
    pub running: bool,
    /// Seconds until it stops by itself, while it runs.
    pub left: Option<i64>,
    pub clients: usize,
    pub urls: Vec<String>,
    pub error: Option<String>,
}

/// What Settings -> Shared folders may ask of the shared-folder manager and the media server.
/// A QR code: `size` modules a side, row by row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Qr {
    pub size: usize,
    pub bits: Vec<bool>,
}

/// One call to the player a casting button makes (each runs on the port's worker; the page reads the answer on its heartbeat).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CastJob {
    /// Look for players on the local network.
    Find,
    /// Play item `item` (an id from [`SharesPort::cast_items`]) on `player`.
    Play { player: String, item: String },
    Pause { player: String },
    Resume { player: String },
    /// Jump by this many seconds (negative: back).
    Jump { player: String, secs: i64 },
    Progress { player: String },
    Stop { player: String },
}

/// What a casting call brought back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CastAnswer {
    Found(Vec<String>),
    Said(String),
    /// A line of progress and the position in seconds when the player said one.
    Progress(String, Option<u64>),
}

/// F-SHARE-15: what the person asks for when they share a folder of a developer volume claim (read only, always).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VolumeShareRequest {
    pub namespace: String,
    pub claim: String,
    /// Empty: the whole claim.
    pub folder: String,
    /// Empty: named after the claim and folder.
    pub name: String,
    /// This machine only instead of a secret link on the network.
    pub this_machine_only: bool,
    /// 1 to 168.
    pub hours: u32,
}

/// F-SHARE-15: one read-only share of a developer volume folder that runs now (never its address: the person opens that from the share's own card).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VolumeShareView {
    pub id: String,
    pub name: String,
    pub namespace: String,
    pub claim: String,
    /// Empty: the whole claim.
    pub folder: String,
    /// `link` (a secret address on the network) or `this machine`.
    pub access: String,
    /// Seconds until it switches itself off (0: never).
    pub left_secs: i64,
}

/// A package drop that is ready: the command for the other computer (it is copied) and the port it answers on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageDrop {
    pub how: String,
    pub port: u16,
}

pub trait SharesPort {
    fn is_admin(&self) -> bool;
    fn list(&mut self) -> Result<Vec<ShareInfo>, String>;
    /// The values of share `id`, to start the edit form from.
    fn draft_of(&self, id: &str) -> Option<ShareDraft>;
    /// Make a share (stopped). The manager checks the folder rule (administrators any folder, others their own home) and says why in a sentence.
    fn create(&mut self, d: &ShareDraft) -> Result<String, String>;
    fn update(&mut self, id: &str, d: &ShareDraft) -> Result<(), String>;
    fn start(&mut self, id: &str) -> Result<(), String>;
    fn stop(&mut self, id: &str) -> Result<(), String>;
    fn delete(&mut self, id: &str) -> Result<(), String>;
    /// A new secret for the link (the old address stops working).
    fn new_token(&mut self, id: &str) -> Result<(), String>;
    /// Stop everything; returns how many were running.
    fn stop_all(&mut self) -> usize;
    /// `(port, files)` while the media server is on.
    fn media_status(&self) -> Option<(u16, usize)>;
    /// How many shared folders the media server would offer.
    fn media_folders(&self) -> usize;
    /// The players that follow the media server for changes, as `(address, service, seconds left)` (empty while it is off): who plays from this computer (F-SDK-3700).
    fn media_followers(&self) -> Vec<(String, String, i64)> {
        Vec::new()
    }
    fn media_set(&mut self, on: bool) -> Result<String, String>;
    /// Does the firewall keep the local network out of this share's port?
    fn firewall_blocks(&self, port: u16) -> bool;
    /// Switch the Shared folders preset on (the firewall's own rules apply: kept at once, it only opens). Administrators only. `Ok(true)` when kept.
    fn open_firewall_for_shares(&mut self) -> Result<bool, String>;
    /// The person's home folder, where a new share starts.
    fn home_folder(&self) -> String;
    /// The addresses of this computer on the local network (the "Listen on" choices besides all of them).
    fn lan_addresses(&self) -> Vec<String>;
    fn audit(&mut self, action: &str, detail: &str);
    /// The QR code of the first address of share `id` (None when there is none or no generator).
    fn qr_of(&self, _id: &str) -> Option<Qr> {
        None
    }
    /// The audio and video the media server offers: `(id, title, is video)`.
    fn cast_items(&self) -> Vec<(String, String, bool)> {
        Vec::new()
    }
    /// Start one casting call; refused while another runs.
    fn cast_start(&mut self, _job: CastJob) -> Result<(), String> {
        Err("Casting is not available here.".into())
    }
    /// The answer of the casting call that ended, once.
    fn cast_poll(&mut self) -> Option<Result<CastAnswer, String>> {
        None
    }
    /// Open a package drop for ten minutes and say how to send to it (administrators). The port copies the command.
    fn package_drop(&mut self) -> Result<PackageDrop, String> {
        Err("Receiving a package is not available here.".into())
    }
    /// Share a folder of a developer volume claim read only (administrators; the core checks the namespace, the claim and that no pod writes
    /// to it, and answers with the words to show). The address is never part of the answer: the person opens it from the share's own card.
    fn volume_share(&mut self, _req: &VolumeShareRequest) -> Result<String, String> {
        Err("Sharing a developer volume is not available here.".into())
    }
    /// The developer volume shares that run now (administrators see them; an ordinary account and a port that has none answer an empty list).
    fn volume_shares(&mut self) -> Vec<VolumeShareView> {
        Vec::new()
    }
    /// Switch one developer volume share off by its id (administrators; it only closes access).
    fn volume_share_stop(&mut self, _id: &str) -> Result<(), String> {
        Err("Sharing a developer volume is not available here.".into())
    }
}

struct ShMem {
    admin: bool,
    shares: Vec<(ShareInfo, ShareDraft)>,
    next: u32,
    media: Option<(u16, usize)>,
    followers: Vec<(String, String, i64)>,
    blocked_ports: Vec<u16>,
    busy: bool,
    fw_open: bool,
    audit: Vec<(String, String)>,
    home: String,
    cast_players: Vec<String>,
    cast_calls: Vec<CastJob>,
    cast_answer: Option<Result<CastAnswer, String>>,
    cast_running: bool,
    package: Option<String>,
    clipboard: Option<String>,
    volume_calls: Vec<VolumeShareRequest>,
    volume_refusal: Option<String>,
    volumes: Vec<VolumeShareView>,
    volume_stop_error: Option<String>,
}

/// The in-memory shared-folder manager.
#[derive(Clone)]
pub struct MemShares(Rc<RefCell<ShMem>>);

impl Default for MemShares {
    fn default() -> MemShares {
        MemShares(Rc::new(RefCell::new(ShMem { admin: true, shares: Vec::new(), next: 1, media: None, followers: Vec::new(), blocked_ports: Vec::new(), busy: false, fw_open: false, audit: Vec::new(), home: "/home/person".into(), cast_players: Vec::new(), cast_calls: Vec::new(), cast_answer: None, cast_running: false, package: None, clipboard: None, volume_calls: Vec::new(), volume_refusal: None, volumes: Vec::new(), volume_stop_error: None })))
    }
}

pub const SHARES_BUSY: &str = "The shared-folder service is busy. Try again in a moment.";

impl MemShares {
    pub fn set_admin(&self, on: bool) {
        self.0.borrow_mut().admin = on;
    }
    pub fn set_busy(&self, on: bool) {
        self.0.borrow_mut().busy = on;
    }

    /// The players that follow the media server (shown while it is on).
    pub fn set_followers(&self, list: Vec<(String, String, i64)>) {
        self.0.borrow_mut().followers = list;
    }
    /// The firewall blocks this port from the local network (until `open_firewall_for_shares`).
    pub fn block_port(&self, p: u16) {
        self.0.borrow_mut().blocked_ports.push(p);
    }
    pub fn firewall_opened(&self) -> bool {
        self.0.borrow().fw_open
    }
    pub fn audit_lines(&self) -> Vec<(String, String)> {
        self.0.borrow().audit.clone()
    }
    pub fn shares(&self) -> Vec<ShareInfo> {
        self.0.borrow().shares.iter().map(|s| s.0.clone()).collect()
    }
    /// The players a "Find players" will bring back.
    pub fn set_players(&self, names: &[&str]) {
        self.0.borrow_mut().cast_players = names.iter().map(|n| n.to_string()).collect();
    }
    /// The casting calls made so far, in order.
    pub fn cast_calls(&self) -> Vec<CastJob> {
        self.0.borrow().cast_calls.clone()
    }
    /// The call that is running ends with this answer (the next poll hands it over).
    pub fn finish_cast(&self, a: Result<CastAnswer, String>) {
        let mut m = self.0.borrow_mut();
        m.cast_running = false;
        m.cast_answer = Some(a);
    }
    /// The volume shares the page asked for, in order.
    pub fn volume_requests(&self) -> Vec<VolumeShareRequest> {
        self.0.borrow().volume_calls.clone()
    }
    /// A developer volume share that runs now (the page lists it with a stop row).
    pub fn add_running_volume(&self, v: VolumeShareView) {
        self.0.borrow_mut().volumes.push(v);
    }
    /// The core answers every stop of a developer volume share with these words (a pod began to write and it ended the share by itself).
    pub fn fail_volume_stops(&self, why: &str) {
        self.0.borrow_mut().volume_stop_error = Some(why.to_string());
    }
    /// The developer volume shares that still run.
    pub fn running_volumes(&self) -> Vec<VolumeShareView> {
        self.0.borrow().volumes.clone()
    }
    /// The core refuses every volume share from now on, in these words.
    pub fn refuse_volumes(&self, why: &str) {
        self.0.borrow_mut().volume_refusal = Some(why.to_string());
    }
    pub fn copied(&self) -> Option<String> {
        self.0.borrow().clipboard.clone()
    }
    /// The package drop is open (the address the other computer sends to).
    pub fn package_open(&self) -> Option<String> {
        self.0.borrow().package.clone()
    }
}

fn info_of(id: &str, port: u16, d: &ShareDraft, running: bool) -> ShareInfo {
    ShareInfo {
        id: id.into(),
        name: d.name.clone(),
        folder: d.folder.clone(),
        mode: d.mode,
        access: d.access,
        uploads: if d.mode == ShareMode::Website { Uploads::ReadOnly } else { d.uploads },
        show_hidden: d.show_hidden,
        port,
        expiry_secs: d.expiry_secs,
        running,
        left: running.then_some(d.expiry_secs as i64).filter(|s| *s > 0),
        clients: 0,
        urls: vec![format!("http://192.168.1.20:{port}/")],
        error: None,
    }
}

impl SharesPort for MemShares {
    fn is_admin(&self) -> bool {
        self.0.borrow().admin
    }
    fn list(&mut self) -> Result<Vec<ShareInfo>, String> {
        let m = self.0.borrow();
        if m.busy {
            return Err(SHARES_BUSY.into());
        }
        Ok(m.shares.iter().map(|s| s.0.clone()).collect())
    }
    fn draft_of(&self, id: &str) -> Option<ShareDraft> {
        self.0.borrow().shares.iter().find(|s| s.0.id == id).map(|s| s.1.clone())
    }
    fn create(&mut self, d: &ShareDraft) -> Result<String, String> {
        let mut m = self.0.borrow_mut();
        if m.busy {
            return Err(SHARES_BUSY.into());
        }
        if d.name.trim().is_empty() {
            return Err("Give the share a name.".into());
        }
        if d.folder.trim().is_empty() || !d.folder.starts_with('/') {
            return Err("The folder is a full path.".into());
        }
        if !m.admin && !d.folder.starts_with(&m.home) {
            return Err("Only administrators can share a folder outside their own home.".into());
        }
        if d.access == ShareAccess::Open && !d.confirm_open {
            return Err("Type OPEN to confirm that everyone on this network can see these files.".into());
        }
        if d.access == ShareAccess::Password && d.password.chars().count() < 8 {
            return Err("A password has 8 or more characters.".into());
        }
        if m.shares.iter().any(|s| s.0.name == d.name) {
            return Err(format!("There is already a share called {}.", d.name));
        }
        let id = format!("s{}", m.next);
        m.next += 1;
        let port = if d.port == 0 { 8080 + m.next as u16 } else { d.port };
        let mut d2 = d.clone();
        d2.port = port;
        d2.password.clear();
        let info = info_of(&id, port, &d2, false);
        m.shares.push((info, d2));
        Ok(id)
    }
    fn update(&mut self, id: &str, d: &ShareDraft) -> Result<(), String> {
        let mut m = self.0.borrow_mut();
        if m.busy {
            return Err(SHARES_BUSY.into());
        }
        let s = m.shares.iter_mut().find(|s| s.0.id == id).ok_or("That share is gone.")?;
        let running = s.0.running;
        let port = if d.port == 0 { s.0.port } else { d.port };
        let mut d2 = d.clone();
        d2.port = port;
        d2.password.clear();
        s.0 = info_of(id, port, &d2, running);
        s.1 = d2;
        Ok(())
    }
    fn start(&mut self, id: &str) -> Result<(), String> {
        let mut m = self.0.borrow_mut();
        if m.busy {
            return Err(SHARES_BUSY.into());
        }
        let s = m.shares.iter_mut().find(|s| s.0.id == id).ok_or("That share is gone.")?;
        s.0.running = true;
        s.0.left = Some(s.0.expiry_secs as i64).filter(|x| *x > 0);
        Ok(())
    }
    fn stop(&mut self, id: &str) -> Result<(), String> {
        let mut m = self.0.borrow_mut();
        let s = m.shares.iter_mut().find(|s| s.0.id == id).ok_or("That share is gone.")?;
        s.0.running = false;
        s.0.left = None;
        Ok(())
    }
    fn delete(&mut self, id: &str) -> Result<(), String> {
        let mut m = self.0.borrow_mut();
        let n = m.shares.len();
        m.shares.retain(|s| s.0.id != id);
        if n == m.shares.len() {
            return Err("That share is gone.".into());
        }
        Ok(())
    }
    fn new_token(&mut self, id: &str) -> Result<(), String> {
        let mut m = self.0.borrow_mut();
        let s = m.shares.iter_mut().find(|s| s.0.id == id).ok_or("That share is gone.")?;
        if s.0.access != ShareAccess::Token {
            return Err("Only a share with a secret link has a secret to change.".into());
        }
        Ok(())
    }
    fn stop_all(&mut self) -> usize {
        let mut m = self.0.borrow_mut();
        let n = m.shares.iter().filter(|s| s.0.running).count();
        for s in m.shares.iter_mut() {
            s.0.running = false;
            s.0.left = None;
        }
        n
    }
    fn media_status(&self) -> Option<(u16, usize)> {
        self.0.borrow().media
    }
    fn media_folders(&self) -> usize {
        self.0.borrow().shares.iter().filter(|s| s.0.mode == ShareMode::Files).count()
    }
    fn media_followers(&self) -> Vec<(String, String, i64)> {
        let m = self.0.borrow();
        if m.media.is_some() { m.followers.clone() } else { Vec::new() }
    }
    fn media_set(&mut self, on: bool) -> Result<String, String> {
        let mut m = self.0.borrow_mut();
        if !on {
            m.media = None;
            return Ok("The media server is off.".into());
        }
        let n = m.shares.iter().filter(|s| s.0.mode == ShareMode::Files).count();
        if n == 0 {
            return Err("There is no folder shared as Files to offer: make a share first.".into());
        }
        m.media = Some((8181, n * 10));
        Ok(format!("The media server is on (port 8181, {n} folder(s))."))
    }
    fn firewall_blocks(&self, port: u16) -> bool {
        let m = self.0.borrow();
        !m.fw_open && m.blocked_ports.contains(&port)
    }
    fn open_firewall_for_shares(&mut self) -> Result<bool, String> {
        let mut m = self.0.borrow_mut();
        if !m.admin {
            return Err("Only administrators can change the firewall.".into());
        }
        m.fw_open = true;
        Ok(true)
    }
    fn home_folder(&self) -> String {
        self.0.borrow().home.clone()
    }
    fn qr_of(&self, id: &str) -> Option<Qr> {
        // a small fixed pattern: the memory port has no generator, but the page must be shown drawing one
        let m = self.0.borrow();
        m.shares.iter().find(|s| s.0.id == id).and_then(|s| s.0.urls.first()).map(|u| {
            let size = 5;
            let bits = (0..size * size).map(|i| (i + u.len()) % 3 != 0).collect();
            Qr { size, bits }
        })
    }
    fn cast_items(&self) -> Vec<(String, String, bool)> {
        vec![("a1".into(), "Holiday video".into(), true), ("a2".into(), "Morning song".into(), false)]
    }
    fn cast_start(&mut self, job: CastJob) -> Result<(), String> {
        let mut m = self.0.borrow_mut();
        if m.cast_running {
            return Err("Wait until the last call to the player has finished.".into());
        }
        m.cast_calls.push(job.clone());
        // the memory port answers at once; the page still reads the answer on its heartbeat
        m.cast_answer = Some(match job {
            CastJob::Find if m.cast_players.is_empty() => Err("No player answered on the local network.".into()),
            CastJob::Find => Ok(CastAnswer::Found(m.cast_players.clone())),
            CastJob::Play { player, item } => Ok(CastAnswer::Said(format!("{item} is playing on {player}."))),
            CastJob::Pause { player } => Ok(CastAnswer::Said(format!("Paused {player}."))),
            CastJob::Resume { player } => Ok(CastAnswer::Said(format!("Resumed {player}."))),
            CastJob::Jump { player, secs } => Ok(CastAnswer::Said(format!("Moved {player} by {secs} s."))),
            CastJob::Progress { player } => Ok(CastAnswer::Progress(format!("{player}: 1:05 of 3:00"), Some(65))),
            CastJob::Stop { player } => Ok(CastAnswer::Said(format!("Stopped {player}."))),
        });
        Ok(())
    }
    fn cast_poll(&mut self) -> Option<Result<CastAnswer, String>> {
        self.0.borrow_mut().cast_answer.take()
    }
    fn package_drop(&mut self) -> Result<PackageDrop, String> {
        let mut m = self.0.borrow_mut();
        if !m.admin {
            return Err("Only administrators can open a package drop.".into());
        }
        let how = "curl -T package.tar.gz -u iyakki:secret http://192.168.1.20:8095".to_string();
        m.package = Some(how.clone());
        m.clipboard = Some(how.clone());
        Ok(PackageDrop { how, port: 8095 })
    }
    fn volume_share(&mut self, req: &VolumeShareRequest) -> Result<String, String> {
        let mut m = self.0.borrow_mut();
        if !m.admin {
            return Err("Only administrators can share a developer volume.".into());
        }
        if let Some(why) = m.volume_refusal.clone() {
            return Err(why);
        }
        m.volume_calls.push(req.clone());
        let id = format!("vol{}", m.volume_calls.len());
        m.volumes.push(VolumeShareView { id, name: if req.name.is_empty() { req.claim.clone() } else { req.name.clone() }, namespace: req.namespace.clone(), claim: req.claim.clone(), folder: req.folder.clone(), access: if req.this_machine_only { "this machine".into() } else { "link".into() }, left_secs: i64::from(req.hours) * 3600 });
        Ok(format!("{} is shared read only for {} hour(s).", if req.name.is_empty() { &req.claim } else { &req.name }, req.hours))
    }
    fn volume_shares(&mut self) -> Vec<VolumeShareView> {
        let m = self.0.borrow();
        if m.admin { m.volumes.clone() } else { Vec::new() }
    }
    fn volume_share_stop(&mut self, id: &str) -> Result<(), String> {
        let mut m = self.0.borrow_mut();
        if !m.admin {
            return Err("Only administrators can stop a volume share.".into());
        }
        if let Some(why) = m.volume_stop_error.clone() {
            return Err(why);
        }
        let before = m.volumes.len();
        m.volumes.retain(|v| v.id != id);
        if m.volumes.len() == before {
            return Err("no such share is running".into());
        }
        Ok(())
    }
    fn lan_addresses(&self) -> Vec<String> {
        vec!["192.168.1.20".into()]
    }
    fn audit(&mut self, action: &str, detail: &str) {
        self.0.borrow_mut().audit.push((action.into(), detail.into()));
    }
}
