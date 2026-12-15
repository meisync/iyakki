//! The ports of the `system` Settings area (plan `docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md`, 2.2 and 2.4): what the Time, Battery, Power, This computer,
//! Last session log, Startup, Memory and Radio pages ask of the machine, and an in-memory fake of each. The crate never touches the machine: the real
//! implementation of each trait is the shell adapter's, over the same functions the classic pages called (so the policy, the settings store and the audit
//! log are the old pages' own). Plain types only: the area crate knows no engine type of the machine.
//!
//! Work that takes time (asking a time server, applying the memory setup) is started with one call and read with a polled call on every heartbeat.

use std::sync::{Arc, Mutex};

/// What every page of the area asks: who the person is and the audit log.
pub trait AreaPort {
    /// The person is an administrator.
    fn is_admin(&self) -> bool;
    /// One line of the audit log (the action name and what was done).
    fn audit(&self, action: &str, detail: &str);
}

/// A shared list of audit lines (the fakes keep them here).
pub type AuditLog = Arc<Mutex<Vec<(String, String)>>>;

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// What a change did: the sentence for the person and the audit line the panel writes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Done {
    pub said: String,
    pub action: String,
    pub detail: String,
}

impl Done {
    pub fn new(said: &str, action: &str, detail: &str) -> Done {
        Done { said: said.into(), action: action.into(), detail: detail.into() }
    }
}

macro_rules! mem_area {
    ($t:ident) => {
        impl AreaPort for $t {
            fn is_admin(&self) -> bool {
                self.admin
            }
            fn audit(&self, a: &str, d: &str) {
                lock(&self.audit).push((a.into(), d.into()));
            }
        }
        impl $t {
            pub fn audited(&self) -> Vec<(String, String)> {
                lock(&self.audit).clone()
            }
        }
    };
}

fn refused(r: &Arc<Mutex<Option<String>>>) -> Result<(), String> {
    lock(r).clone().map_or(Ok(()), Err)
}

// ---- Time ---------------------------------------------------------------------------------------------------------------------------------

/// One line of the Time page: a label (empty: a note under the line above), the words, and whether they are a warning.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimeRow {
    pub label: String,
    pub value: String,
    pub warn: bool,
}

pub trait TimePort: AreaPort {
    /// This page may change the machine (bare metal), not only look (a window on someone's computer).
    fn writable(&self) -> bool;
    /// The rows of the page (now, zone, network time, the last answer...).
    fn rows(&self) -> Vec<TimeRow>;
    fn zone_auto(&self) -> bool;
    fn no_ntp(&self) -> bool;
    fn ntp_server(&self) -> String;
    /// The person's own clock face: (12-hour, seconds).
    fn clock_face(&self) -> (bool, bool);
    fn set_clock_face(&self, hour12: bool, seconds: bool);
    /// Every zone the machine knows (its zone files, or the built-in table).
    fn zone_names(&self) -> Vec<String>;
    /// Fix the zone (automatic detection stops).
    fn set_zone(&self, zone: &str) -> Result<(), String>;
    /// Use the zone the machine itself has.
    fn use_machine_zone(&self) -> Result<(), String>;
    fn set_zone_auto(&self, on: bool) -> Result<(), String>;
    /// Look the zone up now; the words of what happened.
    fn detect_zone(&self) -> Result<String, String>;
    /// A lookup is running now (the page shows "Looking up..." and the button waits).
    fn detecting(&self) -> bool;
    /// How the lookup that ended came out, once: `Ok((zone, source))` or `Err(the one short line)`.
    fn detect_result(&self) -> Option<Result<(String, String), String>>;
    /// Every zone the machine knows with its UTC offset now (`("Europe/Berlin", "UTC+01:00")`), for the zone list.
    fn zone_choices(&self) -> Vec<(String, String)>;
    /// The zone in use (empty: the machine's own).
    fn zone_current(&self) -> String;
    fn set_ntp_off(&self, off: bool) -> Result<(), String>;
    fn valid_server(&self, server: &str) -> bool;
    fn set_server(&self, server: &str) -> Result<(), String>;
    /// Ask the time server once and set the clock (`allow_back`: it may be put back by more than a few seconds). Runs in the background.
    fn sync(&self, allow_back: bool) -> Result<(), String>;
    /// The words of the question that is running now.
    fn syncing(&self) -> Option<String>;
    /// The answer of the question that ended, once.
    fn sync_result(&self) -> Option<Result<String, String>>;
}

struct TimeInner {
    zone: String,
    auto: bool,
    no_ntp: bool,
    server: String,
    face: (bool, bool),
    asking: Option<bool>,
    answer: Option<Result<String, String>>,
    syncs: Vec<bool>,
    detects: usize,
    detecting: bool,
    detected: Option<Result<(String, String), String>>,
}

#[derive(Clone)]
pub struct MemTime {
    inner: Arc<Mutex<TimeInner>>,
    pub audit: AuditLog,
    pub refuse: Arc<Mutex<Option<String>>>,
    pub sync_says: Arc<Mutex<Result<String, String>>>,
    pub window: bool,
    admin: bool,
}

impl MemTime {
    pub fn new(admin: bool) -> MemTime {
        MemTime { inner: Arc::new(Mutex::new(TimeInner { zone: "Europe/Berlin".into(), auto: false, no_ntp: false, server: String::new(), face: (false, false), asking: None, answer: None, syncs: Vec::new(), detects: 0, detecting: false, detected: None })), audit: Default::default(), refuse: Default::default(), sync_says: Arc::new(Mutex::new(Ok("The clock was set from time.fake.test.".into()))), window: false, admin }
    }
    pub fn windowed(admin: bool) -> MemTime {
        MemTime { window: true, ..MemTime::new(admin) }
    }
    pub fn zone(&self) -> String {
        lock(&self.inner).zone.clone()
    }
    pub fn syncs(&self) -> Vec<bool> {
        lock(&self.inner).syncs.clone()
    }
    pub fn detects(&self) -> usize {
        lock(&self.inner).detects
    }
    /// The lookup ends with this answer (the fake keeps it running until this is called).
    pub fn finish_detect(&self, r: Result<(String, String), String>) {
        let mut i = lock(&self.inner);
        if i.detecting {
            i.detecting = false;
            if let Ok((z, _)) = &r {
                i.zone = z.clone();
            }
            i.detected = Some(r);
        }
    }
    /// The question ends (the fake keeps it running until this is called).
    pub fn finish_sync(&self) {
        let mut i = lock(&self.inner);
        if i.asking.take().is_some() {
            i.answer = Some(lock(&self.sync_says).clone());
        }
    }
}

mem_area!(MemTime);

impl TimePort for MemTime {
    fn writable(&self) -> bool {
        !self.window
    }
    fn rows(&self) -> Vec<TimeRow> {
        let i = lock(&self.inner);
        let row = |l: &str, v: String, w: bool| TimeRow { label: l.into(), value: v, warn: w };
        vec![
            row("Now", "Friday 27 November 2026, 10:00:00 CET (UTC+0100)".into(), false),
            row("Time zone", if i.zone.is_empty() { "the machine's own (UTC)".into() } else { i.zone.clone() }, false),
            row("Automatic zone", if i.auto { "on (from the public IP address)".into() } else { "off: the zone is fixed (Detect automatically switches it on)".into() }, false),
            row("Your clock", format!("{}-hour{}", if i.face.0 { 12 } else { 24 }, if i.face.1 { ", with seconds" } else { "" }), false),
            row("Network time", if i.no_ntp { "off".into() } else { format!("on · {}", if i.server.is_empty() { "time.cloudflare.com, then pool.ntp.org" } else { &i.server }) }, false),
            row("", "The clock looks wrong: this computer has not set its time. Press y to ask the time server now.".into(), true),
        ]
    }
    fn zone_auto(&self) -> bool {
        lock(&self.inner).auto
    }
    fn no_ntp(&self) -> bool {
        lock(&self.inner).no_ntp
    }
    fn ntp_server(&self) -> String {
        lock(&self.inner).server.clone()
    }
    fn clock_face(&self) -> (bool, bool) {
        lock(&self.inner).face
    }
    fn set_clock_face(&self, hour12: bool, seconds: bool) {
        lock(&self.inner).face = (hour12, seconds);
    }
    fn zone_names(&self) -> Vec<String> {
        ["Africa/Cairo", "America/New_York", "Asia/Tokyo", "Europe/Berlin", "Europe/London", "Europe/Paris", "UTC"].iter().map(|s| s.to_string()).collect()
    }
    fn set_zone(&self, zone: &str) -> Result<(), String> {
        refused(&self.refuse)?;
        let mut i = lock(&self.inner);
        i.zone = zone.into();
        i.auto = false;
        Ok(())
    }
    fn use_machine_zone(&self) -> Result<(), String> {
        refused(&self.refuse)?;
        let mut i = lock(&self.inner);
        i.zone.clear();
        i.auto = false;
        Ok(())
    }
    fn set_zone_auto(&self, on: bool) -> Result<(), String> {
        refused(&self.refuse)?;
        lock(&self.inner).auto = on;
        Ok(())
    }
    fn detect_zone(&self) -> Result<String, String> {
        refused(&self.refuse)?;
        let mut i = lock(&self.inner);
        if i.detecting {
            return Ok("A lookup is already running.".into());
        }
        i.detects += 1;
        i.detecting = true;
        Ok("Looking up the time zone...".into())
    }
    fn detecting(&self) -> bool {
        lock(&self.inner).detecting
    }
    fn detect_result(&self) -> Option<Result<(String, String), String>> {
        lock(&self.inner).detected.take()
    }
    fn zone_choices(&self) -> Vec<(String, String)> {
        let off = |n: &str| match n {
            "Africa/Cairo" => "UTC+02:00",
            "America/New_York" => "UTC-05:00",
            "Asia/Tokyo" => "UTC+09:00",
            "Europe/Berlin" | "Europe/Paris" => "UTC+01:00",
            _ => "UTC+00:00",
        };
        self.zone_names().into_iter().map(|n| { let o = off(&n).to_string(); (n, o) }).collect()
    }
    fn zone_current(&self) -> String {
        lock(&self.inner).zone.clone()
    }
    fn set_ntp_off(&self, off: bool) -> Result<(), String> {
        refused(&self.refuse)?;
        lock(&self.inner).no_ntp = off;
        Ok(())
    }
    fn valid_server(&self, s: &str) -> bool {
        !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
    }
    fn set_server(&self, s: &str) -> Result<(), String> {
        refused(&self.refuse)?;
        lock(&self.inner).server = s.into();
        Ok(())
    }
    fn sync(&self, allow_back: bool) -> Result<(), String> {
        refused(&self.refuse)?;
        let mut i = lock(&self.inner);
        if i.asking.is_some() {
            return Err("Wait until \u{201C}Asking the time server\u{201D} has finished.".into());
        }
        i.asking = Some(allow_back);
        i.syncs.push(allow_back);
        Ok(())
    }
    fn syncing(&self) -> Option<String> {
        lock(&self.inner).asking.map(|_| "Asking the time server".to_string())
    }
    fn sync_result(&self) -> Option<Result<String, String>> {
        lock(&self.inner).answer.take()
    }
}

// ---- Battery ------------------------------------------------------------------------------------------------------------------------------

/// What the battery page draws.
#[derive(Clone, Debug, PartialEq)]
pub struct BatteryView {
    /// The page has something to show (a battery, or one the kernel cannot read yet).
    pub shown: bool,
    /// A charge level is known (the bar is drawn).
    pub readable: bool,
    /// 0 to 1.
    pub fill: f32,
    /// "83% · Discharging".
    pub bar_words: String,
    /// The bar is low (draw it in the warning colour).
    pub low: bool,
    /// The facts (label, value), without the ones the bar already says.
    pub rows: Vec<(String, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BatterySwitches {
    pub show_percent: bool,
    pub warnings: bool,
    pub shutdown: bool,
}

pub trait BatteryPort: AreaPort {
    fn reading(&self) -> BatteryView;
    fn switches(&self) -> BatterySwitches;
    fn set_hide_percent(&self, hide: bool) -> Result<(), String>;
    fn set_no_warnings(&self, off: bool) -> Result<(), String>;
    fn set_no_shutdown(&self, off: bool) -> Result<(), String>;
}

#[derive(Clone)]
pub struct MemBattery {
    sw: Arc<Mutex<BatterySwitches>>,
    pub view: Arc<Mutex<BatteryView>>,
    pub audit: AuditLog,
    pub refuse: Arc<Mutex<Option<String>>>,
    admin: bool,
}

impl MemBattery {
    pub fn new(admin: bool) -> MemBattery {
        let view = BatteryView { shown: true, readable: true, fill: 0.83, bar_words: "83% · Discharging".into(), low: false, rows: vec![("Health".into(), "92% of the design capacity".into()), ("Cycles".into(), "212".into())] };
        MemBattery { sw: Arc::new(Mutex::new(BatterySwitches { show_percent: true, warnings: true, shutdown: true })), view: Arc::new(Mutex::new(view)), audit: Default::default(), refuse: Default::default(), admin }
    }
    pub fn without_battery(admin: bool) -> MemBattery {
        let m = MemBattery::new(admin);
        *lock(&m.view) = BatteryView { shown: false, readable: false, fill: 0.0, bar_words: String::new(), low: false, rows: Vec::new() };
        m
    }
    pub fn now(&self) -> BatterySwitches {
        *lock(&self.sw)
    }
}

mem_area!(MemBattery);

impl BatteryPort for MemBattery {
    fn reading(&self) -> BatteryView {
        lock(&self.view).clone()
    }
    fn switches(&self) -> BatterySwitches {
        *lock(&self.sw)
    }
    fn set_hide_percent(&self, hide: bool) -> Result<(), String> {
        refused(&self.refuse)?;
        lock(&self.sw).show_percent = !hide;
        Ok(())
    }
    fn set_no_warnings(&self, off: bool) -> Result<(), String> {
        refused(&self.refuse)?;
        lock(&self.sw).warnings = !off;
        Ok(())
    }
    fn set_no_shutdown(&self, off: bool) -> Result<(), String> {
        refused(&self.refuse)?;
        lock(&self.sw).shutdown = !off;
        Ok(())
    }
}

// ---- Power --------------------------------------------------------------------------------------------------------------------------------

/// One of the profile cards.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileCard {
    pub label: String,
    pub help: String,
    pub on: bool,
}

/// What the Power page shows (what the machine can do, and the choices).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PowerFacts {
    pub profiles: bool,
    pub sleep: bool,
    pub lid: bool,
    pub t2: bool,
    pub cards: Vec<ProfileCard>,
    pub sleep_after_min: u32,
    pub sleep_when_busy: bool,
    pub lid_label: String,
    pub lid_on: bool,
    pub button_label: String,
    pub button_on: bool,
    pub sleep_experimental: bool,
    /// The fan card: whether the system runs the fans, and its line. `None`: no fan the system can run.
    pub fan: Option<(bool, String)>,
    /// The profile the processor is in now.
    pub now: Option<String>,
    /// What this machine cannot do, in words.
    pub limits: Vec<String>,
}

pub trait PowerPort: AreaPort {
    fn facts(&self) -> PowerFacts;
    /// Choose the profile by the index of its card.
    fn set_profile(&self, i: usize) -> Result<Done, String>;
    fn cycle_sleep(&self) -> Result<Done, String>;
    fn cycle_lid(&self) -> Result<Done, String>;
    fn cycle_button(&self) -> Result<Done, String>;
    fn toggle_sleep_when_busy(&self) -> Result<Done, String>;
    fn toggle_sleep_experimental(&self) -> Result<Done, String>;
    fn toggle_fan(&self) -> Result<Done, String>;
}

struct PowerInner {
    facts: PowerFacts,
    profile: usize,
}

#[derive(Clone)]
pub struct MemPower {
    inner: Arc<Mutex<PowerInner>>,
    pub audit: AuditLog,
    pub refuse: Arc<Mutex<Option<String>>>,
    admin: bool,
}

const PROFILES: [(&str, &str); 3] = [("Performance", "Fastest; the computer runs hotter and louder."), ("Balanced", "The usual choice."), ("Power saver", "Slower and cooler; the battery lasts longer.")];

impl MemPower {
    pub fn new(admin: bool) -> MemPower {
        let cards = PROFILES.iter().enumerate().map(|(i, (l, h))| ProfileCard { label: (*l).into(), help: (*h).into(), on: i == 1 }).collect();
        let facts = PowerFacts { profiles: true, sleep: true, lid: true, t2: false, cards, sleep_after_min: 0, sleep_when_busy: false, lid_label: "lock the screen".into(), lid_on: true, button_label: "open the power card".into(), button_on: false, sleep_experimental: false, fan: Some((false, "The firmware's curve runs the fans.".into())), now: Some("Balanced".into()), limits: vec!["This computer cannot hibernate.".into()] };
        MemPower { inner: Arc::new(Mutex::new(PowerInner { facts, profile: 1 })), audit: Default::default(), refuse: Default::default(), admin }
    }
    /// A computer that cannot sleep and has no lid switch.
    pub fn plain(admin: bool) -> MemPower {
        let m = MemPower::new(admin);
        {
            let mut i = lock(&m.inner);
            i.facts.sleep = false;
            i.facts.lid = false;
            i.facts.fan = None;
        }
        m
    }
    pub fn t2(admin: bool) -> MemPower {
        let m = MemPower::new(admin);
        lock(&m.inner).facts.t2 = true;
        m
    }
    pub fn profile(&self) -> usize {
        lock(&self.inner).profile
    }
    /// What the processor reports now, whatever was chosen (a driver that does not take the change).
    pub fn set_now(&self, label: &str) {
        lock(&self.inner).facts.now = Some(label.to_string());
    }
    pub fn sleep_after(&self) -> u32 {
        lock(&self.inner).facts.sleep_after_min
    }
}

mem_area!(MemPower);

impl PowerPort for MemPower {
    fn facts(&self) -> PowerFacts {
        lock(&self.inner).facts.clone()
    }
    fn set_profile(&self, i: usize) -> Result<Done, String> {
        refused(&self.refuse)?;
        let mut g = lock(&self.inner);
        if i >= g.facts.cards.len() {
            return Err("No such profile.".into());
        }
        g.profile = i;
        for (j, c) in g.facts.cards.iter_mut().enumerate() {
            c.on = j == i;
        }
        let l = g.facts.cards[i].label.clone();
        g.facts.now = Some(l.clone());
        Ok(Done::new(&format!("Power profile: {l}."), "settings.power", &format!("profile={l}")))
    }
    fn cycle_sleep(&self) -> Result<Done, String> {
        refused(&self.refuse)?;
        let mut g = lock(&self.inner);
        if !g.facts.sleep {
            return Err("This computer cannot sleep, so there is nothing to set.".into());
        }
        g.facts.sleep_after_min = match g.facts.sleep_after_min {
            0 => 15,
            15 => 30,
            _ => 0,
        };
        let m = g.facts.sleep_after_min;
        Ok(Done::new(&if m == 0 { "The computer will not sleep by itself.".to_string() } else { format!("The computer sleeps after {m} minutes without use, unless something is running.") }, "settings.power", &format!("sleep_after_min={m}")))
    }
    fn cycle_lid(&self) -> Result<Done, String> {
        refused(&self.refuse)?;
        let mut g = lock(&self.inner);
        if !g.facts.lid {
            return Err("This computer shows no lid switch, so there is nothing to set.".into());
        }
        let next = if g.facts.lid_label == "lock the screen" { "sleep" } else { "lock the screen" };
        g.facts.lid_label = next.into();
        Ok(Done::new(&format!("Closing the lid: {next}."), "settings.power", &format!("lid={next}")))
    }
    fn cycle_button(&self) -> Result<Done, String> {
        refused(&self.refuse)?;
        let mut g = lock(&self.inner);
        g.facts.button_on = !g.facts.button_on;
        g.facts.button_label = if g.facts.button_on { "sleep".into() } else { "open the power card".into() };
        let l = g.facts.button_label.clone();
        Ok(Done::new(&format!("The power button: {l}."), "settings.power", &format!("button={l}")))
    }
    fn toggle_sleep_when_busy(&self) -> Result<Done, String> {
        refused(&self.refuse)?;
        let mut g = lock(&self.inner);
        g.facts.sleep_when_busy = !g.facts.sleep_when_busy;
        let on = g.facts.sleep_when_busy;
        Ok(Done::new(if on { "It may sleep while an install, download, job or model is working." } else { "It never sleeps while an install, download, job or model is working." }, "settings.power", &format!("sleep_when_busy={on}")))
    }
    fn toggle_sleep_experimental(&self) -> Result<Done, String> {
        refused(&self.refuse)?;
        let mut g = lock(&self.inner);
        if !g.facts.t2 {
            return Err("This is not a T2 Mac.".into());
        }
        g.facts.sleep_experimental = !g.facts.sleep_experimental;
        let on = g.facts.sleep_experimental;
        Ok(Done::new(if on { "Real sleep is tried on this Mac. If it does not wake, hold the power button and start again." } else { "When idle this Mac only switches to the power saver profile." }, "settings.power", &format!("sleep_experimental={on}")))
    }
    fn toggle_fan(&self) -> Result<Done, String> {
        refused(&self.refuse)?;
        let mut g = lock(&self.inner);
        let Some((on, line)) = g.facts.fan.clone() else { return Err("This computer has no fan the system can run.".into()) };
        g.facts.fan = Some((!on, line));
        let on = !on;
        Ok(Done::new(if on { "IYAKKI runs the fans now (within a few seconds)." } else { "The firmware runs the fans again (within a few seconds)." }, "settings.fan", if on { "on" } else { "off" }))
    }
}

// ---- This computer ------------------------------------------------------------------------------------------------------------------------

/// One kind of setting that is kept per computer or shared by all.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShareKind {
    pub key: String,
    pub label: String,
    pub shared: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComputerFacts {
    pub me_id: String,
    pub me_label: String,
    /// (times started, first seen, last seen) as seconds since 1970.
    pub me_seen: Option<(u64, i64, i64)>,
    pub kinds: Vec<ShareKind>,
    /// Every computer the install has seen: (id, label, last seen).
    pub all: Vec<(String, String, i64)>,
}

impl ComputerFacts {
    /// The other computers: (id, label).
    pub fn others(&self) -> Vec<(String, String)> {
        self.all.iter().filter(|(id, _, _)| *id != self.me_id).map(|(id, l, _)| (id.clone(), l.clone())).collect()
    }
}

/// A change of the firmware's boot entries (the core asks the capability again).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartupAct {
    Register,
    First,
    Next,
    Revert,
    /// "Restart through `iyakki dev reboot` starts IYAKKI once" on or off.
    RebootInto(bool),
}

pub trait ComputerPort: AreaPort {
    /// `None`: this install keeps no per-computer settings.
    fn facts(&self) -> Option<ComputerFacts>;
    fn set_shared(&self, key: &str, shared: bool) -> Result<String, String>;
    fn copy_from(&self, id: &str) -> Result<String, String>;
    fn reset(&self) -> Result<String, String>;
    fn forget(&self, id: &str) -> Result<String, String>;
    /// "Restart into IYAKKI" is on.
    fn reboot_into(&self) -> bool;
    /// One line about the firmware's boot entries.
    fn startup_line(&self) -> String;
    fn startup_apply(&self, a: StartupAct) -> Result<String, String>;
    /// The firmware's boot order as entry names, first to last; empty when the computer has none to show.
    fn startup_order(&self) -> Vec<String> {
        Vec::new()
    }
}

struct ComputerInner {
    facts: Option<ComputerFacts>,
    order: Vec<String>,
    saved_order: Option<Vec<String>>,
    reboot_into: bool,
    calls: Vec<String>,
}

#[derive(Clone)]
pub struct MemComputer {
    inner: Arc<Mutex<ComputerInner>>,
    pub audit: AuditLog,
    pub refuse: Arc<Mutex<Option<String>>>,
    admin: bool,
}

impl MemComputer {
    pub fn new(admin: bool) -> MemComputer {
        let kinds = [("sound", "Sound"), ("display", "Display"), ("keyboard", "Keyboard and pointer"), ("microphone", "Microphone"), ("gpu", "GPU"), ("power", "Power")].iter().map(|(k, l)| ShareKind { key: (*k).into(), label: (*l).into(), shared: false }).collect();
        let facts = ComputerFacts { me_id: "aaaa".into(), me_label: "Kitchen laptop".into(), me_seen: Some((3, 1_700_000_000, 1_790_000_000)), kinds, all: vec![("aaaa".into(), "Kitchen laptop".into(), 1_790_000_000), ("bbbb".into(), "Office mini".into(), 1_780_000_000)] };
        MemComputer { inner: Arc::new(Mutex::new(ComputerInner { facts: Some(facts), order: ["Windows", "IYAKKI", "Ubuntu"].map(String::from).to_vec(), saved_order: None, reboot_into: false, calls: Vec::new() })), audit: Default::default(), refuse: Default::default(), admin }
    }
    /// This computer is the only one the install has seen.
    pub fn alone(admin: bool) -> MemComputer {
        let m = MemComputer::new(admin);
        if let Some(f) = lock(&m.inner).facts.as_mut() {
            f.all.truncate(1);
        }
        m
    }
    pub fn without_profile(admin: bool) -> MemComputer {
        let m = MemComputer::new(admin);
        lock(&m.inner).facts = None;
        m
    }
    /// A computer whose firmware shows no boot order (the page says only the result).
    pub fn without_order(admin: bool) -> MemComputer {
        let m = MemComputer::new(admin);
        lock(&m.inner).order.clear();
        m
    }
    pub fn calls(&self) -> Vec<String> {
        lock(&self.inner).calls.clone()
    }
}

mem_area!(MemComputer);

impl ComputerPort for MemComputer {
    fn facts(&self) -> Option<ComputerFacts> {
        lock(&self.inner).facts.clone()
    }
    fn set_shared(&self, key: &str, shared: bool) -> Result<String, String> {
        refused(&self.refuse)?;
        let mut g = lock(&self.inner);
        g.calls.push(format!("sharing {key}={shared}"));
        if let Some(f) = g.facts.as_mut() {
            if let Some(k) = f.kinds.iter_mut().find(|k| k.key == key) {
                k.shared = shared;
            }
        }
        Ok("Changed.".into())
    }
    fn copy_from(&self, id: &str) -> Result<String, String> {
        refused(&self.refuse)?;
        lock(&self.inner).calls.push(format!("copy {id}"));
        Ok(format!("Copied from {id}."))
    }
    fn reset(&self) -> Result<String, String> {
        refused(&self.refuse)?;
        lock(&self.inner).calls.push("reset".into());
        Ok("Reset.".into())
    }
    fn forget(&self, id: &str) -> Result<String, String> {
        refused(&self.refuse)?;
        lock(&self.inner).calls.push(format!("forget {id}"));
        Ok(format!("Forgot {id}."))
    }
    fn reboot_into(&self) -> bool {
        lock(&self.inner).reboot_into
    }
    fn startup_line(&self) -> String {
        "IYAKKI is second in the firmware's boot order.".into()
    }
    fn startup_apply(&self, a: StartupAct) -> Result<String, String> {
        refused(&self.refuse)?;
        let mut g = lock(&self.inner);
        g.calls.push(format!("startup {a:?}"));
        match a {
            StartupAct::RebootInto(on) => g.reboot_into = on,
            StartupAct::First => {
                g.saved_order = Some(g.order.clone());
                g.order.sort_by_key(|e| e != "IYAKKI");
            }
            StartupAct::Revert => {
                if let Some(o) = g.saved_order.take() {
                    g.order = o;
                }
            }
            _ => {}
        }
        Ok("Done.".into())
    }
    fn startup_order(&self) -> Vec<String> {
        lock(&self.inner).order.clone()
    }
}

// ---- Check-ups (F-SDK-7504) ---------------------------------------------------------------------------------------------------------------

/// How a check-up ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CheckState {
    Pass,
    /// The check could not be carried out; the reason in words.
    CouldNotRun(String),
    /// The check ran and found a problem; what it found.
    Fail(String),
}

/// The last DOCTOR run of one computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub computer: String,
    /// This is the computer the page runs on.
    pub this: bool,
    /// When, as a date and time in words.
    pub when: String,
    pub state: CheckState,
}

/// The last widget evidence run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvidenceRun {
    pub when: String,
    pub checked: u32,
    pub state: CheckState,
}

pub trait CheckupsPort {
    /// The last DOCTOR run of each computer, this one first; empty when none was kept.
    fn doctor_runs(&self) -> Vec<Run>;
    fn widget_evidence(&self) -> Option<EvidenceRun>;
}

/// An install that keeps no check-up results yet: the page says so.
pub struct NoCheckups;

impl CheckupsPort for NoCheckups {
    fn doctor_runs(&self) -> Vec<Run> {
        Vec::new()
    }
    fn widget_evidence(&self) -> Option<EvidenceRun> {
        None
    }
}

#[derive(Clone)]
pub struct MemCheckups {
    runs: Arc<Mutex<Vec<Run>>>,
    evidence: Arc<Mutex<Option<EvidenceRun>>>,
}

impl MemCheckups {
    /// Three computers, one of each result, and a passed evidence run.
    pub fn new() -> MemCheckups {
        let run = |c: &str, this: bool, when: &str, state| Run { computer: c.into(), this, when: when.into(), state };
        MemCheckups {
            runs: Arc::new(Mutex::new(vec![
                run("Kitchen laptop", true, "2026-11-30 08:15", CheckState::Pass),
                run("Office mini", false, "2026-11-29 18:02", CheckState::CouldNotRun("the dev cluster is not reachable".into())),
                run("Garage box", false, "2026-11-20 07:40", CheckState::Fail("the disk is 96% full".into())),
            ])),
            evidence: Arc::new(Mutex::new(Some(EvidenceRun { when: "2026-12-01 21:30".into(), checked: 24, state: CheckState::Pass }))),
        }
    }
    pub fn empty() -> MemCheckups {
        MemCheckups { runs: Default::default(), evidence: Default::default() }
    }
    pub fn set_runs(&self, v: Vec<Run>) {
        *lock(&self.runs) = v;
    }
    pub fn set_evidence(&self, e: Option<EvidenceRun>) {
        *lock(&self.evidence) = e;
    }
}

impl Default for MemCheckups {
    fn default() -> Self {
        MemCheckups::new()
    }
}

impl CheckupsPort for MemCheckups {
    fn doctor_runs(&self) -> Vec<Run> {
        lock(&self.runs).clone()
    }
    fn widget_evidence(&self) -> Option<EvidenceRun> {
        lock(&self.evidence).clone()
    }
}

// ---- Last session log ---------------------------------------------------------------------------------------------------------------------

/// The note that the last session ended unexpectedly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrashNote {
    /// When the session started, in words (date and time).
    pub started: String,
    pub uptime_s: u64,
    pub last_line: String,
}

/// What the viewer shows: the note, the name of the kept file and its last lines.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct CrashView {
    pub note: Option<CrashNote>,
    pub name: String,
    pub lines: Vec<String>,
}

pub trait CrashPort: AreaPort {
    /// 0 the session that ended unexpectedly (else the newest crash file), 1 the boot before this one, 2 this boot.
    fn view(&self, which: u8) -> CrashView;
    /// "I have seen it": clear the note (the log file stays). `false` when there was no note.
    fn mark_seen(&self) -> bool;
    /// A copy of the shown log as a new private file in the person's home: the path.
    fn copy_to_home(&self, which: u8) -> Result<String, String>;
}

#[derive(Clone)]
pub struct MemCrash {
    view: Arc<Mutex<CrashView>>,
    pub audit: AuditLog,
    pub refuse: Arc<Mutex<Option<String>>>,
    copies: Arc<Mutex<Vec<u8>>>,
    admin: bool,
}

impl MemCrash {
    pub fn new(admin: bool) -> MemCrash {
        let v = CrashView { note: Some(CrashNote { started: "2026-11-26 09:12".into(), uptime_s: 5400, last_line: "usb 1-2: reset".into() }), name: "kmsg-crash-1.log".into(), lines: (0..40).map(|i| format!("[{i:>5}.000] kernel line {i}")).collect() };
        MemCrash { view: Arc::new(Mutex::new(v)), audit: Default::default(), refuse: Default::default(), copies: Default::default(), admin }
    }
    pub fn clean(admin: bool) -> MemCrash {
        let m = MemCrash::new(admin);
        *lock(&m.view) = CrashView::default();
        m
    }
    pub fn copies(&self) -> Vec<u8> {
        lock(&self.copies).clone()
    }
    /// The lines the kept log gives (none: the log could not be read).
    pub fn set_lines(&self, lines: Vec<String>) {
        lock(&self.view).lines = lines;
    }
}

mem_area!(MemCrash);

impl CrashPort for MemCrash {
    fn view(&self, which: u8) -> CrashView {
        let mut v = lock(&self.view).clone();
        if which != 0 && !v.name.is_empty() {
            v.name = format!("kmsg-which-{which}.log");
        }
        v
    }
    fn mark_seen(&self) -> bool {
        lock(&self.view).note.take().is_some()
    }
    fn copy_to_home(&self, which: u8) -> Result<String, String> {
        refused(&self.refuse)?;
        if lock(&self.view).name.is_empty() {
            return Err("There is no kept log to copy for this choice.".into());
        }
        lock(&self.copies).push(which);
        Ok("/home/amy/session-log-1.txt".into())
    }
}

// ---- Startup ------------------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartState {
    Ready,
    Starting,
    Pending,
    Failed,
    Stopped,
    Disabled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupRow {
    pub id: String,
    pub name: String,
    pub state: StartState,
    /// The step it is on, or the reason it failed.
    pub detail: String,
    /// Seconds it has been starting.
    pub age: u64,
    pub can_retry: bool,
    /// The item of the page of its own (`tab:<name>`), if it has one.
    pub goes: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StartupSummary {
    pub ready: usize,
    pub tracked: usize,
    /// How many rows are not ready.
    pub not_ready: usize,
}

pub trait StartupPort: AreaPort {
    fn rows(&self) -> Vec<StartupRow>;
    fn summary(&self) -> StartupSummary;
    /// Look at the services again now.
    fn poll(&self);
    /// Start the service again (in the background).
    fn retry(&self, id: &str);
}

#[derive(Clone)]
pub struct MemStartup {
    rows: Arc<Mutex<Vec<StartupRow>>>,
    pub audit: AuditLog,
    log: Arc<Mutex<Vec<String>>>,
    admin: bool,
}

impl MemStartup {
    pub fn new(admin: bool) -> MemStartup {
        let r = |id: &str, name: &str, st: StartState, d: &str, retry: bool, goes: Option<&str>| StartupRow { id: id.into(), name: name.into(), state: st, detail: d.into(), age: 7, can_retry: retry, goes: goes.map(|s| s.to_string()) };
        let rows = vec![r("net", "Network", StartState::Ready, "", false, Some("tab:network")), r("models", "Models", StartState::Failed, "the model folder is missing", true, Some("tab:models")), r("cluster", "Cluster", StartState::Starting, "pulling images", false, None), r("fw", "Firewall", StartState::Stopped, "", false, Some("tab:firewall"))];
        MemStartup { rows: Arc::new(Mutex::new(rows)), audit: Default::default(), log: Default::default(), admin }
    }
    pub fn log(&self) -> Vec<String> {
        lock(&self.log).clone()
    }
}

mem_area!(MemStartup);

impl StartupPort for MemStartup {
    fn rows(&self) -> Vec<StartupRow> {
        lock(&self.rows).clone()
    }
    fn summary(&self) -> StartupSummary {
        let r = lock(&self.rows);
        let ready = r.iter().filter(|x| x.state == StartState::Ready).count();
        StartupSummary { ready, tracked: r.len(), not_ready: r.iter().filter(|x| !matches!(x.state, StartState::Ready | StartState::Stopped | StartState::Disabled)).count() }
    }
    fn poll(&self) {
        lock(&self.log).push("poll".into());
    }
    fn retry(&self, id: &str) {
        lock(&self.log).push(format!("retry {id}"));
    }
}

// ---- Memory -------------------------------------------------------------------------------------------------------------------------------

/// The settings a form edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemField {
    Zram,
    Algo,
    Swappiness,
    Swapfile,
}

/// What a form asks: its title, the label of the one field, what it starts with and a hint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormSpec {
    pub title: String,
    pub label: String,
    pub init: String,
    pub hint: String,
}

/// One setting row: label, value, the boot option that locks it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemRow {
    pub label: String,
    pub value: String,
    pub locked: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryFacts {
    pub rows: Vec<MemRow>,
    /// The edited settings differ from the saved ones.
    pub dirty: bool,
    /// What applying would change (after Preview).
    pub preview: Vec<String>,
    /// The memory figures, as lines.
    pub report: Vec<String>,
}

pub trait MemoryPort: AreaPort {
    /// A window on someone's computer only looks.
    fn writable(&self) -> bool;
    fn facts(&self) -> MemoryFacts;
    /// Read `system.conf`, the command line and the kernel's figures again (the edits are kept).
    fn reload(&self);
    fn form(&self, f: MemField) -> Result<FormSpec, String>;
    fn submit(&self, f: MemField, text: &str) -> Result<String, String>;
    fn toggle_zswap(&self) -> Result<String, String>;
    fn toggle_experimental(&self) -> Result<String, String>;
    /// `record`: the boot-order record; else the read-ahead.
    fn toggle_boot(&self, record: bool) -> Result<String, String>;
    fn preview(&self) -> String;
    /// What applying would do now, as lines for the question, or the reason it is refused.
    fn apply_check(&self) -> Result<Vec<String>, String>;
    /// Reconfigure the running system in the background.
    fn apply(&self) -> Result<Done, String>;
    fn applying(&self) -> Option<String>;
    fn apply_result(&self) -> Option<Result<String, String>>;
    /// Write `system.conf` for the next boots.
    fn save(&self) -> Result<Done, String>;
}

struct MemoryInner {
    zram: String,
    saved_zram: String,
    swappiness: u32,
    zswap: bool,
    exp: bool,
    record: bool,
    prefetch: bool,
    preview: Vec<String>,
    applying: bool,
    result: Option<Result<String, String>>,
    applied: usize,
    saves: usize,
}

#[derive(Clone)]
pub struct MemMemory {
    inner: Arc<Mutex<MemoryInner>>,
    pub audit: AuditLog,
    pub window: bool,
    pub lock_swappiness: bool,
    pub refuse_apply: Arc<Mutex<Option<String>>>,
    pub refuse: Arc<Mutex<Option<String>>>,
    admin: bool,
}

impl MemMemory {
    pub fn new(admin: bool) -> MemMemory {
        MemMemory { inner: Arc::new(Mutex::new(MemoryInner { zram: "auto".into(), saved_zram: "auto".into(), swappiness: 100, zswap: false, exp: false, record: false, prefetch: false, preview: Vec::new(), applying: false, result: None, applied: 0, saves: 0 })), audit: Default::default(), window: false, lock_swappiness: false, refuse_apply: Default::default(), refuse: Default::default(), admin }
    }
    pub fn windowed(admin: bool) -> MemMemory {
        MemMemory { window: true, ..MemMemory::new(admin) }
    }
    pub fn locked(admin: bool) -> MemMemory {
        MemMemory { lock_swappiness: true, ..MemMemory::new(admin) }
    }
    pub fn zram(&self) -> String {
        lock(&self.inner).zram.clone()
    }
    pub fn saved_zram(&self) -> String {
        lock(&self.inner).saved_zram.clone()
    }
    pub fn applied(&self) -> usize {
        lock(&self.inner).applied
    }
    /// The apply in the background ends.
    pub fn finish_apply(&self) {
        let mut g = lock(&self.inner);
        if g.applying {
            g.applying = false;
            g.applied += 1;
            g.result = Some(Ok("Applied: zram set up again".into()));
        }
    }
}

mem_area!(MemMemory);

impl MemoryPort for MemMemory {
    fn writable(&self) -> bool {
        !self.window
    }
    fn facts(&self) -> MemoryFacts {
        let g = lock(&self.inner);
        let lock_opt = if self.lock_swappiness { Some("iyakki.swappiness".to_string()) } else { None };
        MemoryFacts {
            rows: vec![MemRow { label: "Compressed memory".into(), value: g.zram.clone(), locked: None }, MemRow { label: "Swappiness".into(), value: g.swappiness.to_string(), locked: lock_opt }, MemRow { label: "zswap".into(), value: if g.zswap { "on" } else { "off" }.into(), locked: None }],
            dirty: g.zram != g.saved_zram,
            preview: g.preview.clone(),
            report: vec!["RAM        8.0 GiB total, 5.0 GiB available, 2.0 GiB free".into(), "Swap       0 B used of 4.0 GiB".into()],
        }
    }
    fn reload(&self) {}
    fn form(&self, f: MemField) -> Result<FormSpec, String> {
        if self.lock_swappiness && f == MemField::Swappiness {
            return Err("Locked by the boot option iyakki.swappiness. Edit the boot entry to change it.".into());
        }
        let g = lock(&self.inner);
        Ok(match f {
            MemField::Zram => FormSpec { title: "Compressed memory (zram)".into(), label: "auto, off, a size (4G) or a share of RAM (50%)".into(), init: g.zram.clone(), hint: "auto = half of RAM".into() },
            MemField::Algo => FormSpec { title: "zram compressor".into(), label: "auto, zstd, lz4 or lzo-rle".into(), init: "auto".into(), hint: "auto = zstd".into() },
            MemField::Swappiness => FormSpec { title: "Swappiness".into(), label: "0 to 200 (100 suits zram)".into(), init: g.swappiness.to_string(), hint: "how eagerly memory is moved to swap".into() },
            MemField::Swapfile => FormSpec { title: "Swap file on the data disk".into(), label: "off, or a size such as 2G".into(), init: "off".into(), hint: "no hibernation".into() },
        })
    }
    fn submit(&self, f: MemField, text: &str) -> Result<String, String> {
        let v = text.trim();
        let mut g = lock(&self.inner);
        match f {
            MemField::Zram => {
                if !(matches!(v, "auto" | "off") || v.ends_with('G') || v.ends_with('%')) {
                    return Err("enter auto, off, a size like 4G, or a percentage like 50%".into());
                }
                g.zram = v.into();
            }
            MemField::Swappiness => g.swappiness = v.parse::<u32>().ok().filter(|n| *n <= 200).ok_or("enter a number from 0 to 200")?,
            MemField::Algo | MemField::Swapfile => {}
        }
        g.preview.clear();
        Ok("Changed here only. Press Preview, then Apply now and/or Save for next boots.".into())
    }
    fn toggle_zswap(&self) -> Result<String, String> {
        let mut g = lock(&self.inner);
        g.zswap = !g.zswap;
        Ok(format!("zswap {} (not applied yet).", if g.zswap { "on" } else { "off" }))
    }
    fn toggle_experimental(&self) -> Result<String, String> {
        let mut g = lock(&self.inner);
        g.exp = !g.exp;
        Ok(format!("Experimental compressed memory {} (not applied yet).", if g.exp { "on" } else { "off" }))
    }
    fn toggle_boot(&self, record: bool) -> Result<String, String> {
        let mut g = lock(&self.inner);
        let on = if record { &mut g.record } else { &mut g.prefetch };
        *on = !*on;
        let now = *on;
        Ok(format!("{} {} (not saved yet).", if record { "Recording the boot order" } else { "Reading the boot files ahead" }, if now { "on" } else { "off" }))
    }
    fn preview(&self) -> String {
        let mut g = lock(&self.inner);
        g.preview = vec![format!("zram: {}", g.zram), "swap file: unchanged".into()];
        if g.zram != g.saved_zram { "Preview below. Nothing has changed yet.".into() } else { "No changes to apply; the preview shows the current setup.".into() }
    }
    fn apply_check(&self) -> Result<Vec<String>, String> {
        refused(&self.refuse_apply)?;
        Ok(vec![format!("zram: {}", lock(&self.inner).zram)])
    }
    fn apply(&self) -> Result<Done, String> {
        let mut g = lock(&self.inner);
        if g.applying {
            return Err("Wait until \u{201C}Applying\u{201D} has finished.".into());
        }
        g.applying = true;
        Ok(Done::new("Applying", "memory.apply", &format!("zram={}", g.zram)))
    }
    fn applying(&self) -> Option<String> {
        lock(&self.inner).applying.then(|| "Applying".to_string())
    }
    fn apply_result(&self) -> Option<Result<String, String>> {
        lock(&self.inner).result.take()
    }
    fn save(&self) -> Result<Done, String> {
        refused(&self.refuse)?;
        let mut g = lock(&self.inner);
        g.saved_zram = g.zram.clone();
        g.saves += 1;
        Ok(Done::new("Saved. These settings are used from the next boot.", "memory.save", &format!("zram={} swappiness={} zswap={}", g.zram, g.swappiness, g.zswap)))
    }
}

// ---- Radio --------------------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RadioFacts {
    /// How many times the same station is connected again (0 to `max`).
    pub retries: u32,
    pub max: u32,
    /// After the tries the radio goes on to the next station.
    pub auto_switch: bool,
}

pub trait RadioPort: AreaPort {
    fn facts(&self) -> RadioFacts;
    fn set_retries(&self, n: u32) -> Result<(), String>;
    fn set_auto_switch(&self, on: bool) -> Result<(), String>;
}

#[derive(Clone)]
pub struct MemRadio {
    inner: Arc<Mutex<RadioFacts>>,
    pub audit: AuditLog,
    pub refuse: Arc<Mutex<Option<String>>>,
    admin: bool,
}

impl MemRadio {
    pub fn new(admin: bool) -> MemRadio {
        MemRadio { inner: Arc::new(Mutex::new(RadioFacts { retries: 2, max: 5, auto_switch: true })), audit: Default::default(), refuse: Default::default(), admin }
    }
    pub fn now(&self) -> RadioFacts {
        *lock(&self.inner)
    }
}

mem_area!(MemRadio);

impl RadioPort for MemRadio {
    fn facts(&self) -> RadioFacts {
        *lock(&self.inner)
    }
    fn set_retries(&self, n: u32) -> Result<(), String> {
        refused(&self.refuse)?;
        lock(&self.inner).retries = n;
        Ok(())
    }
    fn set_auto_switch(&self, on: bool) -> Result<(), String> {
        refused(&self.refuse)?;
        lock(&self.inner).auto_switch = on;
        Ok(())
    }
}

// ---- Overview -----------------------------------------------------------------------------------------------------------------------------

/// One thing that needs attention: the page that fixes it, what is wrong and why it matters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attention {
    /// The deep-link name of the page that fixes it (`firewall`, `models`, `time`).
    pub page: String,
    pub title: String,
    pub why: String,
}

/// What the Overview page asks of the machine: the list of what needs attention, built by the adapter from the pages' own state (the firewall, the model
/// choice, the clock, Bluetooth firmware, the crash note, the update state, the place the data is kept). Only pages this account has are mentioned.
pub trait OverviewPort: AreaPort {
    /// What needs attention now, most important first.
    fn attention(&self) -> Vec<Attention>;
    /// This account may open the DOCTOR app (Share diagnostics).
    fn allows_doctor(&self) -> bool;
}

/// The in-memory Overview: a list the test sets.
#[derive(Clone)]
pub struct MemOverview {
    admin: bool,
    audit: AuditLog,
    items: Arc<Mutex<Vec<Attention>>>,
    doctor: Arc<Mutex<bool>>,
}

mem_area!(MemOverview);

impl MemOverview {
    pub fn new(admin: bool) -> MemOverview {
        MemOverview { admin, audit: Default::default(), items: Default::default(), doctor: Arc::new(Mutex::new(true)) }
    }
    /// Make `items` the list of what needs attention.
    pub fn set_attention(&self, items: &[(&str, &str, &str)]) {
        *lock(&self.items) = items.iter().map(|(p, t, w)| Attention { page: (*p).into(), title: (*t).into(), why: (*w).into() }).collect();
    }
    /// The account may (or may not) open DOCTOR.
    pub fn allow_doctor(&self, on: bool) {
        *lock(&self.doctor) = on;
    }
}

impl OverviewPort for MemOverview {
    fn attention(&self) -> Vec<Attention> {
        lock(&self.items).clone()
    }
    fn allows_doctor(&self) -> bool {
        *lock(&self.doctor)
    }
}

pub use super::hostport::{HostNamePort, MemHostName};
pub use super::secport::{MemSecurity, PqRow, SecurityPort};
