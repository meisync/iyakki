//! The real ports of the `system` Settings area (Time, Battery, Power, This computer, Last session log, Startup, Memory, Radio): the area crate's traits over the
//! same old port objects and functions the classic pages used (the time port, the host probe, the startup registry, the crash log, the core's memory handle,
//! the machine's settings), so a change goes through the very function the classic page called. The panel writes the audit line of what the person did; the
//! adapter writes none of its own. Work that takes time (asking a time server, applying the memory setup) runs on one named thread of a [`Worker`] and is polled.
//!
//! The Overview is the ninth panel; its port is `overview.rs`. The Battery page is listed even on a computer without a battery and says so (the
//! classic list left it out).

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use iyakki_app_settings_system::ports::{self as p, BatteryView, ComputerFacts, CrashNote, CrashView, Done, FormSpec, MemField, MemRow, MemoryFacts, PowerFacts, ProfileCard, RadioFacts, ShareKind, StartState, StartupAct, StartupRow, StartupSummary, TimeRow};
use iyakki_battery::{self as battery, BatteryEnv, Reading};
use iyakki_clock as clock;
use iyakki_core_api::crashlog as cl;
use iyakki_core_api::memory::config::{self, human, Config, Resolved, ZramMode};
use iyakki_core_api::memory::{bootspeed, compressed, MemStats, Memory};
use iyakki_shared::hwprofile::Category;
use iyakki_shared::power::{self, PowerEnv, PowerSettings, Profile};
use iyakki_shared::radiorecover::MAX_RETRIES;
use iyakki_shared::startup::StartupState;

use super::jobs::Worker;
use super::Env;
use crate::apps::settings::system_port as sp;

/// The old port objects of these pages, as one handle (the real one is the shell context; a test hands the old fake).
pub(crate) trait SysPorts: sp::TimePort + sp::PowerPort + sp::ComputerPort + sp::StartupPort + sp::CrashPort + sp::CloudPort + sp::NotifsPort {}

impl<T: sp::TimePort + sp::PowerPort + sp::ComputerPort + sp::StartupPort + sp::CrashPort + sp::CloudPort + sp::NotifsPort> SysPorts for T {}

/// The real ports of the area, for this person.
#[allow(clippy::type_complexity)]
pub(crate) fn ports(env: &Env) -> (Box<dyn p::TimePort>, Box<dyn p::BatteryPort>, Box<dyn p::PowerPort>, Box<dyn p::ComputerPort>, Box<dyn p::StartupPort>, Box<dyn p::CrashPort>, Box<dyn p::MemoryPort>, Box<dyn p::RadioPort>) {
    (Box::new(RealTime::new(env)), Box::new(RealBattery::new(env)), Box::new(RealPower::new(env)), Box::new(RealComputer { env: env.clone() }), Box::new(RealStartup { env: env.clone() }), Box::new(RealCrash { env: env.clone() }), Box::new(RealMemory::new(env)), Box::new(RealRadio { env: env.clone() }))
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

fn ago(secs: i64) -> String {
    match secs {
        s if s < 90 => "a moment ago".into(),
        s if s < 5400 => format!("{} minutes ago", s / 60),
        s => format!("{} hours ago", s / 3600),
    }
}

// ---- Time ---------------------------------------------------------------------------------------------------------------------------------

/// Changes the clock for a sync (the real one needs root; tests record).
pub(crate) type ClockSetter = Arc<dyn Fn(f64) -> Result<(), String> + Send + Sync>;

pub(crate) struct RealTime {
    pub(super) env: Env,
    set_clock: ClockSetter,
    /// Tell the rest of the process (the assistant, the calendar) about a new zone. Off in tests, which share one process.
    global_zone: bool,
    job: Worker<String>,
    /// A "Detect now" that runs: (when it started, the time of the last lookup before it). It ended when the settings carry a newer lookup time.
    lookup: std::sync::Mutex<Option<(i64, i64)>>,
}

/// How long the page waits for a lookup before it says so (the core's own limit is 30 seconds).
const LOOKUP_WAIT_SECS: i64 = 45;

area_port!(RealTime);

impl RealTime {
    pub(crate) fn new(env: &Env) -> RealTime {
        let set_clock: ClockSetter = if crate::TESTING { Arc::new(|_| Err("The clock is not set in tests.".to_string())) } else { Arc::new(|unix| crate::agent().ntp().set_clock(unix)) };
        RealTime { env: env.clone(), set_clock, global_zone: !crate::TESTING, job: Worker::default(), lookup: std::sync::Mutex::new(None) }
    }

    /// Use another way to set the clock (tests record).
    #[cfg(test)]
    pub(crate) fn with_clock_setter(mut self, f: ClockSetter) -> RealTime {
        self.set_clock = f;
        self
    }

    fn update(&self, f: impl FnOnce(&mut iyakki_shared::settings::TimeSettings)) -> Result<(), String> {
        let mut f = Some(f);
        let r = self.env.sys.time_update(&mut |t| {
            if let Some(f) = f.take() {
                f(t)
            }
        });
        if r.is_ok() && self.global_zone {
            clock::set_chosen_zone(&self.env.sys.time_settings().zone);
        }
        r
    }
}

impl p::TimePort for RealTime {
    fn writable(&self) -> bool {
        !iyakki_shared::hostfiles::enabled()
    }
    fn rows(&self) -> Vec<TimeRow> {
        use iyakki_core_api::contract::SettingValue;
        let sys = &self.env.sys;
        let mut t = sys.time_settings();
        // the zone, the network-time switch and the server are read through the core contract
        if let Some(SettingValue::Text(z)) = sys.contract_setting("time.zone") {
            t.zone = z;
        }
        if let Some(SettingValue::Bool(b)) = sys.contract_setting("time.no_ntp") {
            t.no_ntp = b;
        }
        if let Some(SettingValue::Text(n)) = sys.contract_setting("time.ntp_server") {
            t.ntp_server = n;
        }
        let z = clock::Zone::system();
        let now = clock::now_unix();
        let (h12, secs) = sys.clock_face();
        let row = |l: &str, v: String, w: bool| TimeRow { label: l.into(), value: v, warn: w };
        let mut rows = vec![row("Now", clock::format(&z, now, "%A %d %B %Y, %H:%M:%S %Z (UTC%z)"), clock::looks_wrong(now))];
        let list = clock::zone_names();
        let source = if clock::has_zone_files() { "from the machine's zone files" } else { "from the built-in list (this image has no time zone package)" };
        rows.push(row("Time zone", if t.zone.is_empty() { format!("the machine's own ({})", z.local(now).abbrev) } else { t.zone.clone() }, false));
        rows.push(row("Zones known", format!("{} {source}", list.len()), false));
        let auto = if t.zone_auto {
            let last = if t.zone_checked_at > 0 { format!(" · last lookup {}: {}", ago(now - t.zone_checked_at), t.zone_note) } else { " · not looked up yet".to_string() };
            format!("on (from the public IP address){last}")
        } else {
            "off: the zone is fixed (Detect automatically switches it on)".to_string()
        };
        rows.push(row("Automatic zone", auto, t.zone_auto && t.zone_note.starts_with("Could not")));
        rows.push(row("", iyakki_shared::tzdetect::EXPLAIN.to_string(), false));
        rows.push(row("Your clock", format!("{}-hour{}", if h12 { 12 } else { 24 }, if secs { ", with seconds" } else { "" }), false));
        let st = sys.ntp_status();
        let server = if t.ntp_server.is_empty() { "time.cloudflare.com, then pool.ntp.org".to_string() } else { t.ntp_server.clone() };
        rows.push(row("Network time", if t.no_ntp { "off".to_string() } else { format!("on · {server}") }, false));
        if st.last_sync > 0 {
            rows.push(row("Last answer", format!("{} from {}", ago(now - st.last_sync), st.server), false));
        }
        if !st.message.is_empty() {
            rows.push(row("", st.message.clone(), st.pending_back.is_some()));
        }
        if clock::looks_wrong(now) {
            rows.push(row("", "The clock looks wrong: this computer has not set its time (no clock battery, or the network was not up yet). Press y to ask the time server now.".to_string(), true));
        }
        rows
    }
    fn zone_auto(&self) -> bool {
        self.env.sys.time_settings().zone_auto
    }
    fn no_ntp(&self) -> bool {
        self.env.sys.time_settings().no_ntp
    }
    fn ntp_server(&self) -> String {
        self.env.sys.time_settings().ntp_server
    }
    fn clock_face(&self) -> (bool, bool) {
        self.env.sys.clock_face()
    }
    fn set_clock_face(&self, hour12: bool, seconds: bool) {
        self.env.sys.set_clock_face(hour12, seconds);
    }
    fn zone_names(&self) -> Vec<String> {
        clock::zone_names()
    }
    fn set_zone(&self, zone: &str) -> Result<(), String> {
        self.update(|t| {
            t.zone = zone.to_string();
            t.zone_auto = false;
        })
    }
    fn use_machine_zone(&self) -> Result<(), String> {
        self.update(|t| {
            t.zone.clear();
            t.zone_auto = false;
        })
    }
    fn set_zone_auto(&self, on: bool) -> Result<(), String> {
        self.update(|t| t.zone_auto = on)
    }
    fn detect_zone(&self) -> Result<String, String> {
        let global = self.global_zone;
        let before = self.env.sys.time_settings().zone_checked_at;
        let started = self.env.sys.zone_lookup_in_background(Arc::new(move |z: &str| {
            if global {
                clock::set_chosen_zone(z);
            }
        }));
        if started {
            *self.lookup.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some((clock::now_unix(), before));
        }
        Ok(if started { "Looking up the time zone...".to_string() } else { "A lookup is already running.".to_string() })
    }
    fn detecting(&self) -> bool {
        let now = clock::now_unix();
        match *self.lookup.lock().unwrap_or_else(std::sync::PoisonError::into_inner) {
            Some((at, before)) => self.env.sys.time_settings().zone_checked_at == before && now - at < LOOKUP_WAIT_SECS,
            None => false,
        }
    }
    fn detect_result(&self) -> Option<Result<(String, String), String>> {
        let mut g = self.lookup.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (at, before) = (*g)?;
        let t = self.env.sys.time_settings();
        if t.zone_checked_at != before {
            *g = None;
            // the note is "source: zone" after a lookup that worked, else the one short line it failed with
            return Some(match t.zone_note.split_once(": ") {
                Some((src, zone)) if !t.zone_note.starts_with("Could not") => Ok((zone.to_string(), src.to_string())),
                _ => Err(t.zone_note),
            });
        }
        if clock::now_unix() - at >= LOOKUP_WAIT_SECS {
            *g = None;
            return Some(Err("Could not detect: no lookup service answered in time. Pick your zone from the list.".into()));
        }
        None
    }
    fn zone_choices(&self) -> Vec<(String, String)> {
        let now = clock::now_unix();
        clock::zone_names()
            .into_iter()
            .map(|n| {
                let off = clock::Zone::named(&n).map_or(0, |z| z.local(now).offset);
                let (sign, a) = if off < 0 { ('-', -off) } else { ('+', off) };
                let label = format!("UTC{sign}{:02}:{:02}", a / 3600, a % 3600 / 60);
                (n, label)
            })
            .collect()
    }
    fn zone_current(&self) -> String {
        self.env.sys.time_settings().zone
    }
    fn set_ntp_off(&self, off: bool) -> Result<(), String> {
        self.update(|t| t.no_ntp = off)
    }
    fn valid_server(&self, server: &str) -> bool {
        self.env.sys.ntp_valid_server(server)
    }
    fn set_server(&self, server: &str) -> Result<(), String> {
        self.update(|t| t.ntp_server = server.to_string())
    }
    fn sync(&self, allow_back: bool) -> Result<(), String> {
        let t = self.env.sys.time_settings();
        let servers = self.env.sys.ntp_servers_for(&t.ntp_server);
        let job = self.env.sys.ntp_sync_job(servers, allow_back, self.set_clock.clone());
        self.job.start("Asking the time server", job)
    }
    fn syncing(&self) -> Option<String> {
        self.job.busy()
    }
    fn sync_result(&self) -> Option<Result<String, String>> {
        self.job.take().map(|r| match r {
            Ok(m) if m.starts_with("Could not") || m.contains("could not be set") => Err(m),
            other => other,
        })
    }
}

// ---- Battery ------------------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealBattery {
    pub(super) env: Env,
    sys: BatteryEnv,
    cache: RefCell<Option<(Instant, Reading)>>,
    tracker: RefCell<battery::Tracker>,
}

area_port!(RealBattery);

impl RealBattery {
    pub(crate) fn new(env: &Env) -> RealBattery {
        RealBattery::with_env(env, if crate::TESTING { BatteryEnv::at("/nonexistent-iyakki-sys") } else { BatteryEnv::real() })
    }

    /// Look at another folder than /sys (tests).
    pub(crate) fn with_env(env: &Env, sys: BatteryEnv) -> RealBattery {
        RealBattery { env: env.clone(), sys, cache: RefCell::new(None), tracker: RefCell::new(battery::Tracker::new()) }
    }

    fn read(&self) -> Reading {
        if let Some((at, r)) = &*self.cache.borrow() {
            if at.elapsed() < Duration::from_secs(2) {
                return r.clone();
            }
        }
        let mut r = battery::read(&self.sys);
        self.tracker.borrow_mut().apply(&mut r);
        *self.cache.borrow_mut() = Some((Instant::now(), r.clone()));
        r
    }

    fn save(&self, f: impl FnOnce(&mut battery::BatterySettings)) -> Result<(), String> {
        let mut f = Some(f);
        let r = self.env.settings_update(&mut |s| {
            if let Some(f) = f.take() {
                f(&mut s.battery)
            }
        });
        *self.cache.borrow_mut() = None;
        r
    }
}

impl p::BatteryPort for RealBattery {
    fn reading(&self) -> BatteryView {
        let r = self.read();
        let rows = r.rows().into_iter().filter(|(l, _)| !(r.readable() && (l == "Charge" || l == "Status"))).collect();
        BatteryView { shown: r.shown(), readable: r.readable(), fill: r.fill_fraction(), bar_words: format!("{} · {}", r.percent_text(), r.status_words()), low: r.low_band() != battery::LowBand::Normal, rows }
    }
    fn switches(&self) -> p::BatterySwitches {
        let c = self.env.settings_get().battery;
        p::BatterySwitches { show_percent: c.show_percent(), warnings: c.warnings(), shutdown: c.shutdown_at_critical() }
    }
    fn set_hide_percent(&self, hide: bool) -> Result<(), String> {
        self.save(|s| s.hide_percent = hide)
    }
    fn set_no_warnings(&self, off: bool) -> Result<(), String> {
        self.save(|s| s.no_warnings = off)
    }
    fn set_no_shutdown(&self, off: bool) -> Result<(), String> {
        self.save(|s| s.no_shutdown = off)
    }
}

// ---- Power --------------------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealPower {
    pub(super) env: Env,
    sys: PowerEnv,
}

area_port!(RealPower);

const PROFILES: [Profile; 3] = [Profile::Performance, Profile::Balanced, Profile::PowerSaver];

impl RealPower {
    pub(crate) fn new(env: &Env) -> RealPower {
        RealPower::with_env(env, if crate::TESTING { PowerEnv::at("/nonexistent-iyakki-sys") } else { PowerEnv::real() })
    }

    /// Look at another folder than /sys (tests).
    pub(crate) fn with_env(env: &Env, sys: PowerEnv) -> RealPower {
        RealPower { env: env.clone(), sys }
    }

    fn cfg(&self) -> PowerSettings {
        self.env.settings_get().power
    }

    fn save(&self, what: &str, said: String, f: impl FnOnce(&mut PowerSettings)) -> Result<Done, String> {
        let mut f = Some(f);
        self.env.settings_update(&mut |s| {
            if let Some(f) = f.take() {
                f(&mut s.power)
            }
        })?;
        Ok(Done { said, action: "settings.power".into(), detail: what.into() })
    }
}

impl p::PowerPort for RealPower {
    fn facts(&self) -> PowerFacts {
        let caps = self.env.sys.power_caps(&self.sys);
        let now = self.env.sys.power_current(&self.sys);
        let cfg = self.cfg();
        PowerFacts {
            profiles: caps.profiles,
            sleep: caps.sleep,
            lid: caps.lid,
            t2: caps.t2,
            cards: PROFILES.iter().map(|p| ProfileCard { label: p.label().into(), help: p.help().into(), on: cfg.profile == *p }).collect(),
            sleep_after_min: cfg.sleep_after_min,
            sleep_when_busy: cfg.sleep_when_busy,
            lid_label: cfg.lid.label().into(),
            lid_on: cfg.lid != power::LidAction::Nothing,
            button_label: cfg.button.label().into(),
            button_on: cfg.button != power::ButtonAction::Card,
            sleep_experimental: cfg.sleep_experimental,
            fan: self.env.sys.power_fan_card(&self.sys).map(|f| (f.enabled, f.line)),
            now: now.map(|p| p.label().to_string()),
            limits: power::limits(&caps),
        }
    }
    fn set_profile(&self, i: usize) -> Result<Done, String> {
        let profile = *PROFILES.get(i).ok_or("No such profile.")?;
        self.env.sys.power_set_profile(&self.sys, profile)?;
        self.save(&format!("profile={profile:?}"), format!("Power profile: {}.", profile.label()), |s| s.profile = profile)
    }
    fn cycle_sleep(&self) -> Result<Done, String> {
        if !self.env.sys.power_caps(&self.sys).sleep {
            return Err("This computer cannot sleep, so there is nothing to set.".into());
        }
        let m = self.cfg().next_sleep();
        let said = if m == 0 { "The computer will not sleep by itself.".to_string() } else { format!("The computer sleeps after {m} minutes without use, unless something is running.") };
        self.save(&format!("sleep_after_min={m}"), said, |s| s.sleep_after_min = m)
    }
    fn cycle_lid(&self) -> Result<Done, String> {
        if !self.env.sys.power_caps(&self.sys).lid {
            return Err("This computer shows no lid switch, so there is nothing to set.".into());
        }
        let next = self.cfg().lid.next();
        let said = match next {
            power::LidAction::Nothing => "Closing the lid does nothing.".to_string(),
            power::LidAction::Lock => "Closing the lid locks the screen. Apps and runs go on.".to_string(),
            power::LidAction::Sleep => "Closing the lid locks the screen and sleeps the computer, unless sleeping is not possible or something is running (then it only locks).".to_string(),
        };
        self.save(&format!("lid={next:?}"), said, |s| s.lid = next)
    }
    fn cycle_button(&self) -> Result<Done, String> {
        let next = self.cfg().button.next();
        self.save(&format!("button={next:?}"), format!("The power button: {}.", next.label()), |s| s.button = next)
    }
    fn toggle_sleep_when_busy(&self) -> Result<Done, String> {
        let on = !self.cfg().sleep_when_busy;
        let said = if on { "It may sleep while an install, download, job or model is working." } else { "It never sleeps while an install, download, job or model is working." };
        self.save(&format!("sleep_when_busy={on}"), said.into(), |s| s.sleep_when_busy = on)
    }
    fn toggle_sleep_experimental(&self) -> Result<Done, String> {
        if !self.env.sys.power_caps(&self.sys).t2 {
            return Err("This is not a T2 Mac.".into());
        }
        let on = !self.cfg().sleep_experimental;
        let said = if on { "Real sleep is tried on this Mac. If it does not wake, hold the power button and start again." } else { "When idle this Mac only switches to the power saver profile." };
        self.save(&format!("sleep_experimental={on}"), said.into(), |s| s.sleep_experimental = on)
    }
    fn toggle_fan(&self) -> Result<Done, String> {
        let on = self.env.sys.power_fan_toggle(&self.sys)?;
        let said = if on { "IYAKKI runs the fans now (within a few seconds). The firmware's own curve takes over again on any doubt." } else { "The firmware runs the fans again (within a few seconds)." };
        Ok(Done { said: said.into(), action: "settings.fan".into(), detail: if on { "on" } else { "off" }.into() })
    }
}

// ---- This computer ------------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealComputer {
    pub(super) env: Env,
}

area_port!(RealComputer);

impl p::ComputerPort for RealComputer {
    fn facts(&self) -> Option<ComputerFacts> {
        let c = self.env.sys.computer_page()?;
        Some(ComputerFacts {
            me_id: c.me_id.clone(),
            me_label: c.me_label.clone(),
            me_seen: c.me_seen.map(|(b, f, l)| (u64::from(b), f, l)),
            kinds: Category::ALL.iter().map(|cat| ShareKind { key: cat.key().into(), label: cat.label().into(), shared: c.shared.contains(cat) }).collect(),
            all: c.all.clone(),
        })
    }
    fn set_shared(&self, key: &str, shared: bool) -> Result<String, String> {
        let cat = Category::ALL.iter().copied().find(|c| c.key() == key).ok_or("No such kind of setting.")?;
        self.env.sys.computer_set_sharing(cat, shared)
    }
    fn copy_from(&self, id: &str) -> Result<String, String> {
        self.env.sys.computer_copy_from(id)
    }
    fn reset(&self) -> Result<String, String> {
        self.env.sys.computer_reset()
    }
    fn forget(&self, id: &str) -> Result<String, String> {
        self.env.sys.computer_forget(id)
    }
    fn reboot_into(&self) -> bool {
        self.env.sys.reboot_into_iyakki()
    }
    fn startup_line(&self) -> String {
        self.env.sys.startup_status_line()
    }
    fn startup_order(&self) -> Vec<String> {
        self.env.sys.startup_order()
    }
    fn startup_apply(&self, a: StartupAct) -> Result<String, String> {
        use iyakki_core_api::startupdisk::StartupAction as A;
        // the firmware is the core's: the handle checks the administrator again and the capability behind the core
        match a {
            StartupAct::Register => self.env.sys.startup_apply(A::Register),
            StartupAct::First => self.env.sys.startup_apply(A::First),
            StartupAct::Next => self.env.sys.startup_apply(A::Next),
            StartupAct::Revert => self.env.sys.startup_apply(A::Revert),
            StartupAct::RebootInto(on) => self.env.sys.set_reboot_into_iyakki(on).map(|()| String::new()),
        }
    }
}

// ---- Check-ups (F-SDK-7504) ---------------------------------------------------------------------------------------------------------------

/// The real Check-ups port: the results `iyakki_shared::checkups::Store` keeps under the person's home folder (written by the DOCTOR app when its slow reads
/// end and by the evidence runner). Read only; a computer with no file says "no run" as the page always did. How to remove: put `NoCheckups` back in `mod.rs`.
pub(crate) struct RealCheckups {
    pub(super) env: Env,
    /// The name of this computer (its run is listed first and marked).
    pub(super) this: String,
    /// A folder to read instead of the person's (a test keeps its own, the fake home is shared between tests).
    pub(super) folder: Option<PathBuf>,
}

impl RealCheckups {
    pub(crate) fn new(env: &Env) -> RealCheckups {
        RealCheckups { env: env.clone(), this: crate::hostname::current("iyakki"), folder: None }
    }

    fn store(&self) -> iyakki_shared::checkups::Store {
        if let Some(f) = &self.folder {
            return iyakki_shared::checkups::Store::new(f);
        }
        let home = self.env.core.file_scope().home_root(&self.env.user, &self.env.dir);
        iyakki_shared::checkups::Store::new(&iyakki_shared::checkups::folder(&home))
    }
}

fn when_words(unix: i64) -> String {
    clock::format(&clock::Zone::system(), unix, "%F %H:%M")
}

fn check_state(s: iyakki_shared::checkups::State, detail: &str) -> p::CheckState {
    use iyakki_shared::checkups::State;
    match s {
        State::Pass => p::CheckState::Pass,
        State::CouldNotRun => p::CheckState::CouldNotRun(detail.to_string()),
        State::Fail => p::CheckState::Fail(detail.to_string()),
    }
}

impl p::CheckupsPort for RealCheckups {
    fn doctor_runs(&self) -> Vec<p::Run> {
        let mut runs: Vec<p::Run> = self.store().read().doctor.into_iter().map(|(computer, d)| p::Run { this: computer == self.this, when: when_words(d.unix), state: check_state(d.state, &d.detail), computer }).collect();
        // this computer first, then the newest
        runs.sort_by(|a, b| b.this.cmp(&a.this).then(b.when.cmp(&a.when)));
        runs
    }
    fn widget_evidence(&self) -> Option<p::EvidenceRun> {
        self.store().read().evidence.map(|e| p::EvidenceRun { when: when_words(e.unix), checked: e.checked, state: check_state(e.state, &e.detail) })
    }
}

// ---- Last session log ---------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealCrash {
    pub(super) env: Env,
}

area_port!(RealCrash);

impl RealCrash {
    fn dir(&self) -> PathBuf {
        self.env.dir.join(cl::LOG_SUBDIR)
    }

    fn target(&self, which: u8) -> Option<String> {
        let (dir, log) = (self.dir(), self.env.sys.crashlog());
        match which {
            0 => log.read_unclean(&dir).map(|u| u.file).filter(|f| !f.is_empty() && log.has_file(&dir, f)).or_else(|| log.latest_crash(&dir)),
            1 => log.previous_file(&dir).or_else(|| Some("kmsg-previous-1.log".to_string()).filter(|f| log.has_file(&dir, f))),
            _ => log.current_file(&dir),
        }
    }
}

impl p::CrashPort for RealCrash {
    fn view(&self, which: u8) -> CrashView {
        let (dir, log) = (self.dir(), self.env.sys.crashlog());
        let note = log.read_unclean(&dir).filter(|u| !u.seen).map(|u| CrashNote { started: cl::wall(u.started), uptime_s: u.uptime_s as u64, last_line: u.last_line });
        let name = self.target(which);
        let lines = name.as_ref().map(|n| log.last_lines(&dir, n, 200)).unwrap_or_default();
        CrashView { note, name: name.unwrap_or_default(), lines }
    }
    fn mark_seen(&self) -> bool {
        let (dir, log) = (self.dir(), self.env.sys.crashlog());
        let had = log.read_unclean(&dir).is_some_and(|u| !u.seen);
        log.mark_seen(&dir);
        had
    }
    fn copy_to_home(&self, which: u8) -> Result<String, String> {
        let name = self.target(which).ok_or("There is no kept log to copy for this choice.")?;
        let home = self.env.sys.home_for_writes();
        self.env.sys.crashlog().copy_to_folder(&self.dir(), &name, &home, clock::now_unix()).map(|f| f.display().to_string())
    }
}

// ---- Startup ------------------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealStartup {
    pub(super) env: Env,
}

area_port!(RealStartup);

impl p::StartupPort for RealStartup {
    fn rows(&self) -> Vec<StartupRow> {
        self.env
            .sys
            .startup_rows()
            .into_iter()
            .map(|r| {
                let (state, detail) = match &r.state {
                    StartupState::Ready => (StartState::Ready, String::new()),
                    StartupState::Starting { .. } => (StartState::Starting, r.step.clone()),
                    StartupState::Pending => (StartState::Pending, r.step.clone()),
                    StartupState::Failed(why) => (StartState::Failed, why.clone()),
                    StartupState::Stopped => (StartState::Stopped, String::new()),
                    StartupState::Disabled => (StartState::Disabled, String::new()),
                };
                StartupRow { id: r.id.into(), name: r.name.into(), state, detail, age: r.age, can_retry: r.can_retry, goes: r.goes.item().map(|s| s.to_string()) }
            })
            .collect()
    }
    fn summary(&self) -> StartupSummary {
        let s = self.env.sys.startup_summary();
        StartupSummary { ready: s.ready, tracked: s.tracked, not_ready: s.rows.len() }
    }
    fn poll(&self) {
        self.env.sys.startup_poll();
    }
    fn retry(&self, id: &str) {
        if let Some(r) = self.env.sys.startup_rows().into_iter().find(|r| r.id == id) {
            self.env.sys.startup_retry(r.id);
        }
    }
}

// ---- Radio --------------------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealRadio {
    pub(super) env: Env,
}

area_port!(RealRadio);

impl p::RadioPort for RealRadio {
    fn facts(&self) -> RadioFacts {
        let r = self.env.settings_get().radio;
        RadioFacts { retries: r.retries(), max: MAX_RETRIES, auto_switch: r.auto_switch() }
    }
    fn set_retries(&self, n: u32) -> Result<(), String> {
        self.env.settings_update(&mut |s| s.radio.retries = Some(n))
    }
    fn set_auto_switch(&self, on: bool) -> Result<(), String> {
        self.env.settings_update(&mut |s| s.radio.no_auto_switch = !on)
    }
}

// ---- Memory -------------------------------------------------------------------------------------------------------------------------------

/// What the page edits: the draft next to what the machine says now.
struct MemSt {
    resolved: Resolved,
    draft: Config,
    exp: compressed::Experiment,
    exp_saved: compressed::Experiment,
    exp_locked: bool,
    bs: bootspeed::BootSpeed,
    bs_saved: bootspeed::BootSpeed,
    stats: MemStats,
    preview: Vec<String>,
    loaded: bool,
}

pub(crate) struct RealMemory {
    pub(super) env: Env,
    memory: Arc<dyn Memory>,
    cmdline: String,
    writable: bool,
    st: RefCell<MemSt>,
    job: Worker<Result<String, String>>,
}

area_port!(RealMemory);

impl RealMemory {
    pub(crate) fn new(env: &Env) -> RealMemory {
        RealMemory::with(env, env.os.memory(), &crate::host().cmdline(), !iyakki_shared::hostfiles::enabled())
    }

    /// Use another machine's files and `system.conf` (tests).
    pub(crate) fn with(env: &Env, memory: Arc<dyn Memory>, cmdline: &str, writable: bool) -> RealMemory {
        let st = MemSt { resolved: config::resolve("", ""), draft: Config::default(), exp: compressed::Experiment::Off, exp_saved: compressed::Experiment::Off, exp_locked: false, bs: Default::default(), bs_saved: Default::default(), stats: MemStats::default(), preview: Vec::new(), loaded: false };
        let m = RealMemory { env: env.clone(), memory, cmdline: cmdline.into(), writable, st: RefCell::new(st), job: Worker::default() };
        m.load(true);
        m
    }

    /// Read `system.conf`, the command line and the kernel's figures. `reset`: discard unsaved edits.
    fn load(&self, reset: bool) {
        let conf = self.memory.read_conf();
        let mut m = self.st.borrow_mut();
        m.resolved = config::resolve(&self.cmdline, &conf);
        let (exp, locked) = compressed::resolve_experiment(&self.cmdline, &conf);
        (m.exp_saved, m.exp_locked) = (exp, locked);
        m.bs_saved = bootspeed::resolve(&self.cmdline, &conf);
        if reset || !m.loaded {
            m.bs = m.bs_saved;
            m.exp = exp;
            m.draft = m.resolved.config.clone();
            m.preview.clear();
        }
        m.loaded = true;
        m.stats = self.memory.stats();
    }

    fn ram(&self) -> u64 {
        self.st.borrow().stats.total
    }

    /// What applying would set up: the person's own choices, or, with the experiment on, the plan made for this machine.
    fn effective(&self) -> compressed::Plan {
        let on_disk = self.memory.data_on_disk(&self.env.dir);
        let free = if on_disk { self.memory.data_free(&self.env.dir) } else { None };
        let m = self.st.borrow();
        compressed::plan(&m.draft, m.exp, free, m.stats.total)
    }

    fn locked(&self, f: MemField) -> Option<&'static str> {
        let r = &self.st.borrow().resolved;
        match f {
            MemField::Zram | MemField::Algo if r.zram_locked => Some("iyakki.zram"),
            MemField::Swappiness if r.swappiness_locked => Some("iyakki.swappiness"),
            MemField::Swapfile if r.swapfile_locked => Some("iyakki.swapfile"),
            _ => None,
        }
    }

    fn dirty(&self) -> bool {
        let m = self.st.borrow();
        m.draft != m.resolved.config || m.exp != m.exp_saved || (m.bs.record, m.bs.prefetch) != (m.bs_saved.record, m.bs_saved.prefetch)
    }
}

/// The figures as lines for the page.
fn report_lines(m: &MemStats) -> Vec<String> {
    let mut v = vec![format!("RAM        {} total, {} available, {} free", human(m.total), human(m.available), human(m.free))];
    v.push(match m.pressure {
        Some([a, b, c]) => format!("Pressure   memory stall {a:.1}% (10 s)  {b:.1}% (1 min)  {c:.1}% (5 min)"),
        None => "Pressure   not available on this kernel".into(),
    });
    v.push(format!("Swap       {} used of {}", human(m.swap_used), human(m.swap_total)));
    for (path, used, size, prio) in &m.swaps {
        v.push(format!("  {path}  priority {prio}  {} of {}", human(*used), human(*size)));
    }
    match &m.zram {
        Some(z) => {
            v.push(format!("{:<10} {}  disk size {}  algorithms: {}", z.device, if z.algorithm.is_empty() { "?".into() } else { z.algorithm.clone() }, human(z.disksize), z.available_algorithms.join(" ")));
            v.push(format!("           stores {} as {} (ratio {}), RAM used {}", human(z.orig), human(z.compressed), z.ratio().map_or("-".into(), |r| format!("{r:.1}:1")), human(z.mem_used)));
        }
        None => v.push("zram       not present in this kernel".into()),
    }
    v
}

impl p::MemoryPort for RealMemory {
    fn writable(&self) -> bool {
        self.writable
    }
    fn facts(&self) -> MemoryFacts {
        let reason = self.effective().reason;
        let m = self.st.borrow();
        let ram = m.stats.total;
        let zram_value = m.draft.zram_value().split(',').next().unwrap_or("auto").to_string();
        let r = &m.resolved;
        let lock = |b: bool, o: &str| if b { Some(o.to_string()) } else { None };
        let row = |l: &str, v: String, locked: Option<String>| MemRow { label: l.into(), value: v, locked };
        let rows = vec![
            row(
                "Compressed memory",
                zram_value
                    + &match m.draft.zram {
                        ZramMode::On => format!("   ({} at this RAM size)", human(config::disk_size(m.draft.size, ram))),
                        ZramMode::Off => String::new(),
                    },
                lock(r.zram_locked, "iyakki.zram"),
            ),
            row("Compressor", m.draft.algo.clone().unwrap_or_else(|| "auto (zstd, then lz4, then lzo-rle)".into()), lock(r.zram_locked, "iyakki.zram")),
            row("Swappiness", m.draft.swappiness.to_string(), lock(r.swappiness_locked, "iyakki.swappiness")),
            row("Swap file", m.draft.swapfile.map_or("off".to_string(), |b| format!("{} on the data disk", human(b))), lock(r.swapfile_locked, "iyakki.swapfile")),
            row("zswap", if m.draft.zswap { "on" } else { "off" }.to_string(), lock(r.zswap_locked, "iyakki.zswap")),
            row("Compressed memory, experimental", format!("{}   ({})", m.exp.id(), reason), lock(m.exp_locked, "iyakki.zram=exp")),
            row("Record the boot order", if m.bs.record { "on   (developer option: notes the files the first 90 seconds open)" } else { "off" }.to_string(), lock(m.bs_saved.record_locked, "iyakki.bootrecord")),
            row("Read boot files ahead", if m.bs.prefetch { "on   (developer option: reads the recorded files into memory after the start; not measured)" } else { "off" }.to_string(), lock(m.bs_saved.prefetch_locked, "iyakki.prefetch")),
        ];
        let dirty = m.draft != m.resolved.config || m.exp != m.exp_saved || (m.bs.record, m.bs.prefetch) != (m.bs_saved.record, m.bs_saved.prefetch);
        MemoryFacts { rows, dirty, preview: m.preview.clone(), report: report_lines(&m.stats) }
    }
    fn reload(&self) {
        self.load(false);
    }
    fn form(&self, f: MemField) -> Result<FormSpec, String> {
        if let Some(opt) = self.locked(f) {
            return Err(format!("Locked by the boot option {opt}. Edit the boot entry to change it."));
        }
        let m = self.st.borrow();
        let d = &m.draft;
        let (title, label, init, hint) = match f {
            MemField::Zram => ("Compressed memory (zram)", "auto, off, a size (4G) or a share of RAM (50%)", d.zram_value().split(',').next().unwrap_or("auto").to_string(), "auto = half of RAM (all of it up to 2 GiB)"),
            MemField::Algo => ("zram compressor", "auto, zstd, lz4 or lzo-rle", d.algo.clone().unwrap_or_else(|| "auto".into()), "auto = zstd, then lz4, then lzo-rle"),
            MemField::Swappiness => ("Swappiness", "0 to 200 (100 suits zram)", d.swappiness.to_string(), "how eagerly memory is moved to swap"),
            MemField::Swapfile => ("Swap file on the data disk", "off, or a size such as 2G", d.swapfile.map_or("off".to_string(), |b| human(b).replace(" GiB", "G").replace(" MiB", "M")), "written in full on the data disk; no hibernation"),
        };
        Ok(FormSpec { title: title.into(), label: label.into(), init, hint: hint.into() })
    }
    fn submit(&self, f: MemField, text: &str) -> Result<String, String> {
        let v = text.trim().to_string();
        let mut m = self.st.borrow_mut();
        let d = &mut m.draft;
        match f {
            MemField::Zram => {
                let (mode, size, algo) = config::parse_zram_value(&v).ok_or("enter auto, off, a size like 4G, or a percentage like 50%")?;
                (d.zram, d.size) = (mode, size);
                if algo.is_some() {
                    d.algo = algo;
                }
            }
            MemField::Algo => {
                d.algo = match v.to_ascii_lowercase().as_str() {
                    "" | "auto" => None,
                    a if ["zstd", "lz4", "lzo-rle", "lzo", "lz4hc", "deflate", "842"].contains(&a) => Some(a.to_string()),
                    _ => return Err("choose auto, zstd, lz4 or lzo-rle".into()),
                }
            }
            MemField::Swappiness => d.swappiness = v.parse::<u32>().ok().filter(|n| *n <= 200).ok_or("enter a number from 0 to 200")?,
            MemField::Swapfile => d.swapfile = if matches!(v.as_str(), "off" | "0" | "") { None } else { Some(config::parse_bytes(&v).filter(|b| *b >= 64 << 20).ok_or("enter off, or a size of at least 64M such as 2G")?) },
        }
        m.preview.clear();
        Ok("Changed here only. Press Preview, then Apply now and/or Save for next boots.".into())
    }
    fn toggle_zswap(&self) -> Result<String, String> {
        if self.st.borrow().resolved.zswap_locked {
            return Err("Locked by the boot option iyakki.zswap.".into());
        }
        let mut m = self.st.borrow_mut();
        m.draft.zswap = !m.draft.zswap;
        m.preview.clear();
        Ok(format!("zswap {} (not applied yet).", if m.draft.zswap { "on" } else { "off" }))
    }
    fn toggle_experimental(&self) -> Result<String, String> {
        if self.st.borrow().exp_locked {
            return Err("Locked by the boot option iyakki.zram=exp or iyakki.compressed.".into());
        }
        {
            let mut m = self.st.borrow_mut();
            m.exp = if m.exp == compressed::Experiment::On { compressed::Experiment::Off } else { compressed::Experiment::On };
            m.preview.clear();
        }
        Ok(format!("Experimental compressed memory {} (not applied yet). {}", self.st.borrow().exp.id(), self.effective().reason))
    }
    fn toggle_boot(&self, record: bool) -> Result<String, String> {
        let mut m = self.st.borrow_mut();
        let (locked, opt, what) = if record { (m.bs_saved.record_locked, "iyakki.bootrecord", "Recording the boot order") } else { (m.bs_saved.prefetch_locked, "iyakki.prefetch", "Reading the boot files ahead") };
        if locked {
            return Err(format!("Locked by the boot option {opt}."));
        }
        let on = if record { &mut m.bs.record } else { &mut m.bs.prefetch };
        *on = !*on;
        let now = *on;
        Ok(format!("{what} {} (not saved yet). Developer option, used from the next start; it is not measured to make a start faster.", if now { "on" } else { "off" }))
    }
    fn preview(&self) -> String {
        self.st.borrow_mut().stats = self.memory.stats();
        let cfg = self.effective().config;
        let lines = iyakki_core_api::memory::preview(&self.st.borrow().stats, &cfg, self.ram());
        self.st.borrow_mut().preview = lines;
        if self.dirty() { "Preview below. Nothing has changed yet.".into() } else { "No changes to apply; the preview shows the current setup.".into() }
    }
    fn apply_check(&self) -> Result<Vec<String>, String> {
        self.st.borrow_mut().stats = self.memory.stats();
        if self.st.borrow().stats.has_zram_swap() {
            iyakki_core_api::memory::swapoff_safe(&self.st.borrow().stats)?;
        }
        let cfg = self.effective().config;
        let lines = iyakki_core_api::memory::preview(&self.st.borrow().stats, &cfg, self.ram());
        self.st.borrow_mut().preview = lines.clone();
        Ok(lines)
    }
    fn apply(&self) -> Result<Done, String> {
        let (memory, cfg, ram) = (self.memory.clone(), self.effective().config, self.ram());
        let detail = format!("zram={} swappiness={} swapfile={:?}", cfg.zram_value(), cfg.swappiness, cfg.swapfile);
        let on_disk = self.memory.data_on_disk(&self.env.dir);
        // the press that confirmed the change goes with the job: the job thread is not inside the dispatch
        let press = iyakki_core_api::guarded::gesture_ticket();
        self.job.start("Applying", move || {
            let work = move || match memory.reconfigure(&cfg, ram) {
                Err(e) => Err(e),
                Ok(mut steps) => {
                    steps.extend(memory.apply_swapfile(cfg.swapfile, on_disk));
                    let bad = steps.iter().filter(|s| !s.ok).count();
                    let text = steps.iter().map(|s| s.msg.clone()).collect::<Vec<_>>().join("; ");
                    if bad == 0 { Ok(format!("Applied: {text}")) } else { Err(format!("Applied with problems: {text}")) }
                }
            };
            match press {
                Some(p) => p.redeem(work),
                None => work(),
            }
        })?;
        Ok(Done { said: "Applying".into(), action: "memory.apply".into(), detail })
    }
    fn applying(&self) -> Option<String> {
        self.job.busy()
    }
    fn apply_result(&self) -> Option<Result<String, String>> {
        self.job.take().map(|r| r.and_then(|x| x))
    }
    fn save(&self) -> Result<Done, String> {
        let (d, exp, bs, exp_locked, rec_locked, pre_locked) = {
            let m = self.st.borrow();
            (m.draft.clone(), m.exp, m.bs, m.exp_locked, m.bs_saved.record_locked, m.bs_saved.prefetch_locked)
        };
        self.memory
            .save_conf(&d)
            .and_then(|_| if exp_locked { Ok(()) } else { self.memory.set_conf_key("compressed-memory", Some(compressed::conf_value(exp))) })
            .and_then(|_| if rec_locked { Ok(()) } else { self.memory.set_conf_key(bootspeed::KEY_RECORD, Some(bootspeed::conf_value(bs.record))) })
            .and_then(|_| if pre_locked { Ok(()) } else { self.memory.set_conf_key(bootspeed::KEY_PREFETCH, Some(bootspeed::conf_value(bs.prefetch))) })?;
        self.load(true);
        let locked: Vec<&str> = [MemField::Zram, MemField::Swappiness, MemField::Swapfile].iter().filter_map(|f| self.locked(*f)).collect();
        let said = if locked.is_empty() { "Saved. These settings are used from the next boot.".to_string() } else { format!("Saved, but the boot option{} {} still override{} at boot.", if locked.len() > 1 { "s" } else { "" }, locked.join(", "), if locked.len() > 1 { "" } else { "s" }) };
        Ok(Done { said, action: "memory.save".into(), detail: format!("zram={} swappiness={} swapfile={:?} zswap={} compressed-memory={} boot-record={} boot-prefetch={}", d.zram_value(), d.swappiness, d.swapfile, d.zswap, exp.id(), bs.record, bs.prefetch) })
    }
}

// ---- Host name (F-SDK-9961) ---------------------------------------------------------------------------------------------------------------

/// The real Host name port: the same name rules (`crate::hostname`, the installer's), the same `system.conf` and the same core call (`hardware().set_hostname`,
/// which asks the person first) the classic Host name page used. The seams of `with` stand for those in a test.
/// The core call that changes the name, as a seam for a test: the name and the file `/etc/hostname`.
pub(crate) type HostNameSetter = Arc<dyn Fn(&str, &std::path::Path) -> Result<(), String> + Send + Sync>;

pub(crate) struct RealHostName {
    env: Env,
    /// A name that stands for the computer's own (tests); `None` reads the kernel's.
    now: Option<String>,
    conf: PathBuf,
    etc: PathBuf,
    cmdline: String,
    writable: bool,
    /// A test seam for the core call; `None` is the real thing.
    apply: Option<HostNameSetter>,
}

area_port!(RealHostName);

impl RealHostName {
    pub(crate) fn new(env: &Env) -> RealHostName {
        RealHostName { env: env.clone(), now: None, conf: env.os.memory().conf_path(), etc: "/etc/hostname".into(), cmdline: crate::host().cmdline(), writable: !iyakki_shared::hostfiles::enabled(), apply: None }
    }

    /// Other files, command line and core call (tests).
    #[cfg(test)]
    pub(crate) fn with(env: &Env, now: &str, conf: &std::path::Path, etc: &std::path::Path, cmdline: &str, writable: bool, apply: Option<HostNameSetter>) -> RealHostName {
        RealHostName { env: env.clone(), now: Some(now.into()), conf: conf.into(), etc: etc.into(), cmdline: cmdline.into(), writable, apply }
    }
}

impl p::HostNamePort for RealHostName {
    fn writable(&self) -> bool {
        self.writable
    }
    fn now(&self) -> String {
        self.now.clone().unwrap_or_else(|| crate::hostname::current("iyakki"))
    }
    fn kept(&self) -> Option<String> {
        crate::hostname::saved(&self.conf)
    }
    fn locked_by(&self) -> Option<String> {
        crate::hostname::locked_by(&self.cmdline)
    }
    fn hint(&self) -> String {
        crate::hostname::HINT.to_string()
    }
    fn check(&self, name: &str) -> Result<String, String> {
        crate::hostname::check(name)
    }
    fn save(&self, name: &str) -> Result<(), String> {
        crate::hostname::save(&self.conf, name)
    }
    fn apply(&self, name: &str) -> Result<(), String> {
        match &self.apply {
            Some(f) => f(name, &self.etc),
            None => self.env.os.hardware().set_hostname(name, &self.etc),
        }
    }
}

// ---- Security (F-PQ-03) -------------------------------------------------------------------------------------------------------------------

/// The real Security port: the core's `pq_security` facet for the signed-in person (the core checks the administrator and audits the change by endpoint name;
/// the page adds its own audit line). Names and counters only.
pub(crate) struct RealSecurity {
    env: Env,
}

area_port!(RealSecurity);

impl RealSecurity {
    pub(crate) fn new(env: &Env) -> RealSecurity {
        RealSecurity { env: env.clone() }
    }
}

impl p::SecurityPort for RealSecurity {
    fn rows(&self) -> Result<Vec<p::PqRow>, String> {
        Ok(self
            .env
            .core
            .pq_security()
            .status(&self.env.user)?
            .into_iter()
            .map(|e| p::PqRow { endpoint: e.endpoint, label: e.label, on: e.hybrid_offer, accepted: e.accepted, hybrid: e.hybrid, classical: e.classical, downgrades: e.downgrades, last_group: e.last_group })
            .collect())
    }
    fn set(&self, endpoint: &str, on: bool) -> Result<(), String> {
        self.env.core.pq_security().set(&self.env.user, endpoint, on)
    }
}
