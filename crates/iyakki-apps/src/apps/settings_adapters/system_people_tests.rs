//! Tests of the real Settings ports of the `system` and `people` areas (lane S7) over the old fakes: every adapter is built on an `Env` whose old port object
//! is the old page fake `FakeSys` (and `FakeNetworkPort`), a private data folder per test and the fake core, so the machine is never touched. Jobs on worker
//! threads are waited for with `wait_until`, never slept on. A canary text stands for the Matrix password: it must never come back in a call, an audit line or
//! a sentence.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use iyakki_app_settings_people::ports::{AnnouncePort, CloudPort, CloudRolesPort, Level, MatrixAuth, MatrixPort, NotifsPort, NRole, RolesErr, RolesOp, Secret, TRole};
use iyakki_app_settings_system::ports::{AreaPort, BatteryPort, CheckState, CheckupsPort, ComputerPort, CrashPort, HostNamePort, MemField, MemoryPort, PowerPort, RadioPort, StartState, StartupAct, StartupPort, TimePort};
use iyakki_testkit::wait_until;

use super::people::{RealAnnounce, RealCloud, RealMatrix, RealNotifs, RealRoles};
use super::system::{RealCheckups, RealBattery, RealComputer, RealCrash, RealHostName, RealMemory, RealPower, RealRadio, RealStartup, RealTime};
use super::Env;
use crate::apps::settings::network_port::FakeNetworkPort;
use crate::apps::settings::system_port::FakeSys;
use crate::apps::tests::{cx_with_admin_store, temp_dir};

const WAIT: Duration = Duration::from_secs(20);
/// Wait for a polled call to hand its answer over (never a sleep).
fn polled<T>(f: impl Fn() -> Option<T>) -> T {
    let got = std::cell::RefCell::new(None);
    wait_until(WAIT, || match f() {
        Some(v) => {
            *got.borrow_mut() = Some(v);
            true
        }
        None => false,
    });
    got.into_inner().expect("the job ended")
}

const CANARY: &str = "CANARY-9b1e4d-never-shown";

struct W {
    env: Env,
    sys: Rc<FakeSys>,
}

/// An `Env` over the made-up machine: the person is `amy`, an administrator or not.
fn world(tag: &str, admin: bool) -> W {
    let cx = cx_with_admin_store(tag);
    let mut env = cx.settings_env();
    let mut sys = FakeSys::new(admin);
    sys.dir = env.dir.clone();
    let sys = Rc::new(sys);
    env.admin = admin;
    env.user = "amy".into();
    env.sys = sys.clone();
    W { env, sys }
}

// ---- the registry -------------------------------------------------------------------------------------------------------------------------

#[test]
fn the_real_registry_puts_the_system_and_people_panels_in_with_their_aliases_and_the_overview_is_the_first_of_them() {
    let w = world("s7-registry", true);
    let r = super::real_registry(&w.env);
    for area in ["system", "people"] {
        assert!(r.areas().iter().any(|a| a.area == area && a.panels > 0), "{area} has its panels");
    }
    for name in ["time", "battery", "power", "computer", "thiscomputer", "computers", "startup", "sessionlog", "crashlog", "memory", "radio", "hostname", "cloud", "cloudroles", "cloudaccess", "roles", "notifications", "matrix", "announce"] {
        assert!(r.find(name).is_some(), "{name} opens a panel");
    }
    assert!(r.find("overview").is_some(), "the Overview has its panel");
    let system = r.areas().iter().find(|a| a.area == "system").unwrap();
    assert!(system.pages.contains(&"overview") && system.panels == 12);
    assert!(r.find("security").is_some(), "the Security page has its panel");
    assert!(r.find("checkups").is_some(), "the Check-ups page has its panel");
    assert_eq!(r.page_title("sessionlog"), "Last session log", "KI-1055: a page is named as the old screen named it");
    assert_eq!(r.page_title("overview"), "Overview");
    let total: usize = r.areas().iter().map(|a| a.panels).sum();
    assert_eq!(total, r.panels().len());
}

#[test]
fn the_adapter_files_name_no_shell_context_and_are_listed_as_migrated_files() {
    let list = include_str!("../../../../iyakki-core/tests/data/migrated_tiles.list");
    for (f, text) in [("system", include_str!("system.rs")), ("people", include_str!("people.rs"))] {
        let path = format!("crates/iyakki-apps/src/apps/settings_adapters/{f}.rs");
        assert!(list.lines().any(|l| l.starts_with(&path)), "{path} is on the migrated list");
        let code = text.split("#[cfg(test)]").next().unwrap();
        assert!(!code.contains("AppCx"), "{f} names the shell context");
        assert!(!code.contains("thread::sleep"), "{f} sleeps");
    }
}

// ---- time ---------------------------------------------------------------------------------------------------------------------------------

#[test]
fn time_changes_go_through_the_old_time_port_and_a_refusal_comes_back_in_words() {
    let w = world("s7-time", true);
    let t = RealTime::new(&w.env);
    assert!(t.writable() && t.zone_names().len() > 10);
    t.set_zone("Europe/Berlin").unwrap();
    assert_eq!(w.sys.time.lock().unwrap().zone, "Europe/Berlin");
    assert!(!t.zone_auto(), "a zone chosen by hand stops the automatic lookup");
    t.set_zone_auto(true).unwrap();
    assert!(t.zone_auto());
    t.set_ntp_off(true).unwrap();
    assert!(t.no_ntp());
    t.set_server("ntp.example.org").unwrap();
    assert_eq!(t.ntp_server(), "ntp.example.org");
    assert!(t.valid_server("ntp.example.org") && !t.valid_server("bad host!"));
    t.use_machine_zone().unwrap();
    assert_eq!(w.sys.time.lock().unwrap().zone, "");
    t.set_clock_face(true, true);
    assert_eq!(t.clock_face(), (true, true));
    let rows = t.rows();
    assert!(rows.iter().any(|r| r.label == "Time zone") && rows.iter().any(|r| r.label == "Network time" && r.value == "off"));
    *w.sys.refuse.lock().unwrap() = Some("The settings are busy; try again.".into());
    assert_eq!(t.set_zone_auto(false).unwrap_err(), "The settings are busy; try again.");
}

#[test]
fn time_asking_the_server_runs_on_a_worker_and_the_answer_is_read_once_with_a_failure_as_an_error() {
    let w = world("s7-time-sync", true);
    *w.sys.ntp_answer.lock().unwrap() = "Set the clock from time.fake.test.".into();
    let set = Arc::new(std::sync::Mutex::new(Vec::<f64>::new()));
    let s2 = set.clone();
    let t = RealTime::new(&w.env).with_clock_setter(Arc::new(move |u| {
        s2.lock().unwrap().push(u);
        Ok(())
    }));
    t.sync(true).unwrap();
    let got = polled(|| t.sync_result());
    assert_eq!(got.unwrap(), "Set the clock from time.fake.test.");
    assert_eq!(set.lock().unwrap().len(), 1, "the clock was set through the setter the page was given");
    assert_eq!(w.sys.sync_log.lock().unwrap().clone(), vec![(vec!["time.fake.test".to_string()], true)]);
    assert!(t.sync_result().is_none() && t.syncing().is_none(), "read once");
    *w.sys.ntp_answer.lock().unwrap() = "Could not reach any time server.".into();
    t.sync(false).unwrap();
    let got = polled(|| t.sync_result());
    assert_eq!(got.unwrap_err(), "Could not reach any time server.");
    assert_eq!(t.detect_zone().unwrap(), "Looking up the time zone...");
    assert!(t.detecting(), "a lookup that has not stored its answer is running");
    assert!(t.detect_result().is_none());
    // the core stores the lookup: a newer lookup time and the note
    {
        let mut st = w.sys.time.lock().unwrap();
        st.zone_checked_at += 5;
        st.zone_note = "ipinfo.io: Asia/Kolkata".into();
    }
    assert!(!t.detecting());
    assert_eq!(t.detect_result(), Some(Ok(("Asia/Kolkata".to_string(), "ipinfo.io".to_string()))));
    assert!(t.detect_result().is_none(), "read once");
    // a lookup that fails ends in the short line the core stored
    assert_eq!(t.detect_zone().unwrap(), "Looking up the time zone...");
    {
        let mut st = w.sys.time.lock().unwrap();
        st.zone_checked_at += 5;
        st.zone_note = "Could not detect: the lookup services are busy. Pick your zone from the list.".into();
    }
    assert_eq!(t.detect_result(), Some(Err("Could not detect: the lookup services are busy. Pick your zone from the list.".to_string())));
    w.sys.lookup_busy.store(true, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(t.detect_zone().unwrap(), "A lookup is already running.");
    assert!(!t.detecting(), "a lookup this page did not start is not this page's to wait for");
}

#[test]
fn the_zone_list_has_every_zone_with_its_offset_and_the_current_zone() {
    let w = world("s7-time-zones", true);
    let t = RealTime::new(&w.env);
    let list = t.zone_choices();
    assert!(list.len() >= 20, "{}", list.len());
    let find = |n: &str| list.iter().find(|(z, _)| z == n).map(|(_, o)| o.clone());
    assert_eq!(find("Asia/Kolkata").as_deref(), Some("UTC+05:30"));
    assert_eq!(find("UTC").as_deref(), Some("UTC+00:00"));
    assert!(list.iter().all(|(_, o)| o.starts_with("UTC") && o.len() == 9), "{list:?}");
    t.set_zone("Asia/Kolkata").unwrap();
    assert_eq!(t.zone_current(), "Asia/Kolkata");
}

// ---- battery ------------------------------------------------------------------------------------------------------------------------------

fn put(root: &std::path::Path, rel: &str, content: &str) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, content).unwrap();
}

fn laptop_sys(tag: &str) -> std::path::PathBuf {
    let d = temp_dir(&format!("{tag}-sys"));
    for (k, v) in [("type", "Battery"), ("status", "Discharging"), ("capacity", "64"), ("energy_now", "32000000"), ("energy_full", "50000000"), ("energy_full_design", "60000000"), ("power_now", "8000000"), ("cycle_count", "301"), ("technology", "Li-ion")] {
        put(&d, &format!("class/power_supply/BAT0/{k}"), &format!("{v}\n"));
    }
    put(&d, "class/power_supply/ADP1/type", "Mains\n");
    put(&d, "class/power_supply/ADP1/online", "0\n");
    d
}

#[test]
fn battery_reads_the_fake_sys_and_the_three_switches_are_kept_in_the_machines_settings() {
    let w = world("s7-battery", true);
    let b = RealBattery::with_env(&w.env, iyakki_battery::BatteryEnv::at(laptop_sys("s7-battery")));
    let v = b.reading();
    assert!(v.shown && v.readable && (v.fill - 0.64).abs() < 0.01, "{v:?}");
    assert!(v.bar_words.starts_with("64%") && v.bar_words.contains("Discharging"), "{}", v.bar_words);
    assert!(v.rows.iter().all(|(l, _)| l != "Charge" && l != "Status"), "the bar says both");
    assert!(v.rows.iter().any(|(l, _)| l == "Charge cycles"), "{:?}", v.rows);
    let s = b.switches();
    assert!(s.show_percent && s.warnings && s.shutdown);
    b.set_hide_percent(true).unwrap();
    b.set_no_warnings(true).unwrap();
    b.set_no_shutdown(true).unwrap();
    let c = w.env.settings_get().battery;
    assert!(!c.show_percent() && !c.warnings() && !c.shutdown_at_critical());
    assert_eq!(b.switches(), iyakki_app_settings_system::ports::BatterySwitches { show_percent: false, warnings: false, shutdown: false });
    let none = RealBattery::with_env(&w.env, iyakki_battery::BatteryEnv::at(temp_dir("s7-battery-none")));
    assert!(!none.reading().shown, "a desktop has no battery");
}

// ---- power --------------------------------------------------------------------------------------------------------------------------------

#[test]
fn power_choices_are_written_to_the_machine_and_kept_in_the_settings_and_what_it_cannot_do_is_refused() {
    let w = world("s7-power", true);
    {
        let mut c = w.sys.caps.lock().unwrap();
        c.profiles = true;
        c.sleep = true;
        c.lid = true;
    }
    *w.sys.fan.lock().unwrap() = Some(false);
    let p = RealPower::new(&w.env);
    let f = p.facts();
    assert!(f.profiles && f.cards.len() == 3 && f.fan == Some((false, "fake fans".into())));
    let d = p.set_profile(0).unwrap();
    assert_eq!((d.action.as_str(), d.detail.as_str(), d.said.as_str()), ("settings.power", "profile=Performance", "Power profile: Performance."));
    assert_eq!(*w.sys.profile.lock().unwrap(), Some(iyakki_shared::power::Profile::Performance), "written to the processor");
    assert!(p.facts().cards[0].on, "kept in the machine's settings");
    let d = p.cycle_sleep().unwrap();
    assert!(d.detail.starts_with("sleep_after_min=") && p.facts().sleep_after_min > 0);
    assert!(p.cycle_lid().unwrap().detail.starts_with("lid="));
    assert!(p.cycle_button().unwrap().detail.starts_with("button="));
    assert_eq!(p.toggle_sleep_when_busy().unwrap().detail, "sleep_when_busy=true");
    let d = p.toggle_fan().unwrap();
    assert_eq!((d.action.as_str(), d.detail.as_str()), ("settings.fan", "on"));
    assert_eq!(p.toggle_sleep_experimental().unwrap_err(), "This is not a T2 Mac.");
    assert!(p.set_profile(9).is_err());
    w.sys.caps.lock().unwrap().sleep = false;
    assert_eq!(p.cycle_sleep().unwrap_err(), "This computer cannot sleep, so there is nothing to set.");
    *w.sys.refuse.lock().unwrap() = Some("The processor refused.".into());
    assert_eq!(p.set_profile(1).unwrap_err(), "The processor refused.");
}

// ---- this computer ------------------------------------------------------------------------------------------------------------------------

#[test]
fn this_computer_maps_the_page_and_every_change_and_startup_step_goes_to_the_old_port() {
    let w = world("s7-computer", true);
    let c = RealComputer { env: w.env.clone() };
    assert!(c.facts().is_none(), "this install keeps no per-computer settings");
    *w.sys.computer.lock().unwrap() = Some(iyakki_agent_api::ComputerPage { me_id: "aaaa".into(), me_label: "Kitchen laptop".into(), shared: [iyakki_shared::hwprofile::Category::Sound].into_iter().collect(), me_seen: Some((3, 1_700_000_000, 1_790_000_000)), all: vec![("aaaa".into(), "Kitchen laptop".into(), 1_790_000_000), ("bbbb".into(), "Office mini".into(), 1_780_000_000)] });
    let f = c.facts().unwrap();
    assert_eq!((f.me_label.as_str(), f.me_seen), ("Kitchen laptop", Some((3, 1_700_000_000, 1_790_000_000))));
    assert_eq!(f.kinds.len(), 6);
    assert!(f.kinds.iter().any(|k| k.key == "sound" && k.shared) && f.kinds.iter().any(|k| k.key == "gpu" && !k.shared));
    assert_eq!(f.others(), vec![("bbbb".to_string(), "Office mini".to_string())]);
    c.set_shared("gpu", true).unwrap();
    assert_eq!(c.set_shared("nothing", true).unwrap_err(), "No such kind of setting.");
    c.copy_from("bbbb").unwrap();
    c.reset().unwrap();
    c.forget("bbbb").unwrap();
    for a in [StartupAct::Register, StartupAct::First, StartupAct::Next, StartupAct::Revert] {
        c.startup_apply(a).unwrap();
    }
    assert_eq!(w.sys.comp_calls.lock().unwrap().clone(), vec!["sharing gpu=true", "copy bbbb", "reset", "forget bbbb", "startup Register", "startup First", "startup Next", "startup Revert"]);
    assert!(!c.reboot_into());
    c.startup_apply(StartupAct::RebootInto(true)).unwrap();
    assert!(c.reboot_into() && c.startup_line() == "fake firmware order");
    // F-SDK-7502: the adapter hands the core's boot order to the page
    assert_eq!(c.startup_order(), vec!["IYAKKI", "Windows", "Ubuntu"]);
    *w.sys.refuse.lock().unwrap() = Some("The firmware refused.".into());
    assert_eq!(c.startup_apply(StartupAct::First).unwrap_err(), "The firmware refused.");
}

// ---- last session log ---------------------------------------------------------------------------------------------------------------------

#[test]
fn the_session_log_reads_the_kept_files_marks_the_note_seen_and_copies_into_the_home() {
    let w = world("s7-crash", true);
    let u = iyakki_core_api::crashlog::Unclean { boot_id: "ffff".into(), started: 1_792_771_000, last_line: "last words".into(), uptime_s: 42, file: "kmsg-crash-ffff.log".into(), audited: true, seen: false, marker: true };
    w.sys.crash.set(|s| {
        s.unclean = Some(u);
        s.files.insert("kmsg-crash-ffff.log".into(), (0..300).map(|i| format!("line {i}")).collect());
        s.files.insert("kmsg-previous-1.log".into(), vec!["old boot".into()]);
        s.current = Some("kmsg-current.log".into());
        s.files.insert("kmsg-current.log".into(), vec!["now".into()]);
    });
    let c = RealCrash { env: w.env.clone() };
    let v = c.view(0);
    assert_eq!(v.name, "kmsg-crash-ffff.log");
    assert_eq!(v.lines.len(), 200, "the last 200 lines");
    assert_eq!(v.lines.last().unwrap(), "line 299");
    let n = v.note.unwrap();
    assert_eq!((n.uptime_s, n.last_line.as_str()), (42, "last words"));
    assert_eq!(c.view(1).lines, vec!["old boot".to_string()]);
    assert_eq!(c.view(2).name, "kmsg-current.log");
    assert!(c.copy_to_home(0).unwrap().contains("kernel-log-kmsg-crash-ffff.log"));
    assert!(c.mark_seen());
    assert!(c.view(0).note.is_none(), "the note is cleared, the file stays");
    assert!(!c.mark_seen());
    assert!(w.sys.crash.calls().contains(&"mark_seen".to_string()));
    w.sys.crash.set(|s| s.files.clear());
    assert!(c.copy_to_home(1).is_err());
}

// ---- startup ------------------------------------------------------------------------------------------------------------------------------

#[test]
fn startup_maps_every_state_and_a_retry_reaches_the_service_by_its_id() {
    let w = world("s7-startup", true);
    w.sys.startup.starting("clock", "waiting for the network");
    w.sys.startup.failed("k3s", "no space left");
    w.sys.startup.ready("firewall");
    let s = RealStartup { env: w.env.clone() };
    let rows = s.rows();
    let row = |id: &str| rows.iter().find(|r| r.id == id).unwrap().clone();
    assert_eq!((row("clock").state, row("clock").detail.as_str(), row("clock").goes.as_deref()), (StartState::Starting, "waiting for the network", Some("tab:time")));
    assert_eq!((row("k3s").state, row("k3s").detail.as_str(), row("k3s").can_retry), (StartState::Failed, "no space left", true));
    assert_eq!(row("firewall").state, StartState::Ready);
    assert_eq!(row("touch").goes, None);
    assert!(s.summary().not_ready >= 2 && s.summary().tracked >= s.summary().ready);
    s.poll();
    assert_eq!(w.sys.polled.load(std::sync::atomic::Ordering::SeqCst), 1);
    s.retry("k3s");
    s.retry("no-such-service");
    assert_eq!(w.sys.retried.lock().unwrap().clone(), vec!["k3s"]);
}

// ---- radio --------------------------------------------------------------------------------------------------------------------------------

#[test]
fn radio_keeps_the_two_choices_in_the_machines_settings() {
    let w = world("s7-radio", true);
    let r = RealRadio { env: w.env.clone() };
    let f = r.facts();
    assert_eq!((f.retries, f.max, f.auto_switch), (2, 5, true), "the defaults");
    r.set_retries(4).unwrap();
    r.set_auto_switch(false).unwrap();
    let f = r.facts();
    assert_eq!((f.retries, f.auto_switch), (4, false));
    let s = w.env.settings_get().radio;
    assert!(s.no_auto_switch && s.retries() == 4, "kept in the settings file");
}

// ---- memory -------------------------------------------------------------------------------------------------------------------------------

#[derive(Default)]
struct FakeSwap(std::sync::Mutex<Vec<String>>);

impl iyakki_core_api::device_types::zram::Swapper for FakeSwap {
    fn swapon(&self, p: &std::path::Path, prio: i32) -> Result<(), String> {
        self.0.lock().unwrap().push(format!("on {} {prio}", p.file_name().unwrap().to_string_lossy()));
        Ok(())
    }
    fn swapoff(&self, p: &std::path::Path) -> Result<(), String> {
        self.0.lock().unwrap().push(format!("off {}", p.file_name().unwrap().to_string_lossy()));
        Ok(())
    }
}

/// A made-up machine: 4 GiB of RAM, zram0 in use (2 GiB, zstd) with 1 MiB stored.
fn machine(tag: &str) -> (std::path::PathBuf, iyakki_core_api::device_types::zram::Env) {
    let root = temp_dir(&format!("{tag}-mem"));
    let z = root.join("sys/block/zram0");
    std::fs::create_dir_all(&z).unwrap();
    std::fs::write(z.join("comp_algorithm"), "lzo lzo-rle lz4 [zstd]\n").unwrap();
    std::fs::write(z.join("disksize"), "2147483648\n").unwrap();
    std::fs::write(z.join("mm_stat"), "1048576 262144 300000 0 0 0 0 0 0\n").unwrap();
    std::fs::write(z.join("reset"), "").unwrap();
    std::fs::create_dir_all(root.join("dev")).unwrap();
    std::fs::File::create(root.join("dev/zram0")).unwrap().set_len(1 << 20).unwrap();
    std::fs::create_dir_all(root.join("proc/sys/vm")).unwrap();
    std::fs::create_dir_all(root.join("proc/pressure")).unwrap();
    std::fs::write(root.join("proc/pressure/memory"), "some avg10=1.50 avg60=0.75 avg300=0.10 total=1\n").unwrap();
    std::fs::write(root.join("proc/meminfo"), "MemTotal: 4194304 kB\nMemFree: 1000000 kB\nMemAvailable: 2000000 kB\nSwapTotal: 2097148 kB\nSwapFree: 2097148 kB\n").unwrap();
    std::fs::write(root.join("proc/swaps"), "Filename Type Size Used Priority\n/dev/zram0 partition 2097148 0 100\n").unwrap();
    let env = iyakki_core_api::device_types::zram::Env::under(&root);
    (root, env)
}

fn mem(tag: &str, cmdline: &str, writable: bool) -> (W, RealMemory, std::path::PathBuf, Arc<FakeSwap>) {
    let w = world(tag, true);
    let (root, env) = machine(tag);
    let sw = Arc::new(FakeSwap::default());
    let m = RealMemory::with(&w.env, Arc::new(iyakki_core_local::LocalMemory::new(env, sw.clone(), root.join("system.conf"))), cmdline, writable);
    (w, m, root, sw)
}

#[test]
fn memory_edits_stay_in_the_draft_preview_apply_runs_on_a_worker_and_save_writes_the_conf() {
    let (_w, m, root, _sw) = mem("s7-mem", "", true);
    let f = m.facts();
    assert!(!f.dirty && f.report.iter().any(|l| l.contains("4.0 GiB total")) && f.report.iter().any(|l| l.contains("ratio 4.0:1")), "{:?}", f.report);
    assert!(f.rows.iter().any(|r| r.label == "Swappiness" && r.value == "100"));
    assert_eq!(m.form(MemField::Zram).unwrap().init, "auto");
    assert!(m.submit(MemField::Zram, "bogus").is_err() && m.submit(MemField::Swappiness, "201").is_err());
    m.submit(MemField::Zram, "50%").unwrap();
    m.submit(MemField::Swappiness, "60").unwrap();
    assert!(m.facts().dirty && m.facts().rows[0].value.starts_with("50%"));
    assert!(m.preview().starts_with("Preview below."));
    assert!(!m.facts().preview.is_empty());
    let lines = m.apply_check().unwrap();
    assert!(!lines.is_empty());
    let d = m.apply().unwrap();
    assert_eq!((d.action.as_str(), d.detail.starts_with("zram=50%")), ("memory.apply", true), "{d:?}");
    let r = polled(|| m.apply_result());
    assert!(r.is_ok(), "{r:?}");
    let d = m.save().unwrap();
    assert_eq!(d.action, "memory.save");
    assert!(d.detail.contains("swappiness=60"));
    let conf = std::fs::read_to_string(root.join("system.conf")).unwrap();
    assert!(conf.contains("50%") && conf.contains("60"), "{conf}");
    assert!(!m.facts().dirty, "what is saved is what the page shows");
}

#[test]
fn memory_a_boot_option_locks_a_setting_and_a_window_on_another_computer_only_looks() {
    let (_w, m, _root, _sw) = mem("s7-mem-lock", "iyakki.swappiness=80", true);
    let f = m.facts();
    assert!(f.rows.iter().any(|r| r.label == "Swappiness" && r.locked.as_deref() == Some("iyakki.swappiness")));
    assert_eq!(m.form(MemField::Swappiness).unwrap_err(), "Locked by the boot option iyakki.swappiness. Edit the boot entry to change it.");
    assert!(m.toggle_boot(true).is_ok());
    let (_w, window, _root, _sw) = mem("s7-mem-window", "", false);
    assert!(!window.writable());
}

// ---- cloud mode ---------------------------------------------------------------------------------------------------------------------------

#[test]
fn cloud_mode_goes_round_through_the_old_setting_and_show_all_ai_is_kept() {
    let w = world("s7-cloud", true);
    let c = RealCloud { env: w.env.clone() };
    let f = c.facts();
    assert_eq!((f.setting.as_str(), f.ai_summary.as_str(), f.show_all_ai), ("Automatic", "fake machine", false));
    assert_eq!(c.next_setting().unwrap(), "On");
    assert_eq!(*w.sys.cloud.lock().unwrap(), iyakki_cloudmode::Setting::On);
    assert_eq!(c.facts().setting, "On");
    c.set_show_all_ai(true).unwrap();
    assert!(w.sys.show_ai.load(std::sync::atomic::Ordering::SeqCst) && c.facts().show_all_ai);
    *w.sys.refuse.lock().unwrap() = Some("The settings are busy; try again.".into());
    assert_eq!(c.next_setting().unwrap_err(), "The settings are busy; try again.");
}

// ---- cloud access -------------------------------------------------------------------------------------------------------------------------

#[test]
fn cloud_access_makes_the_first_owner_once_changes_the_lists_through_the_model_and_keeps_the_trail() {
    let w = world("s7-roles", true);
    let r = RealRoles { env: w.env.clone() };
    assert_eq!(r.load().unwrap(), None);
    assert!(matches!(r.apply(RolesOp::AddNamespace("docs".into())), Err(RolesErr::Failed(_))), "no roles yet");
    let (me, said) = r.make_owner().unwrap();
    assert_eq!(me, "amy");
    assert!(said.contains("first owner"));
    assert!(r.make_owner().is_err(), "once");
    let v = r.load().unwrap().unwrap();
    assert_eq!((v.mine, v.tenant.clone()), (Some(TRole::Owner), vec![("amy".to_string(), TRole::Owner)]));
    let a = r.apply(RolesOp::AddTenant("bob".into(), TRole::Member)).unwrap();
    assert!(a.change.contains("bob") && a.trail_error.is_none());
    r.apply(RolesOp::AddNamespace("docs".into())).unwrap();
    r.apply(RolesOp::AddNsMember { ns: "docs".into(), name: "bob".into(), role: NRole::Viewer }).unwrap();
    let v = r.load().unwrap().unwrap();
    let docs = v.namespaces.iter().find(|n| n.name == "docs").unwrap();
    assert!(docs.role.is_some() && docs.members.contains(&("bob".to_string(), NRole::Viewer)));
    // a role change of a person who is in already is a change, audited like the others
    assert!(r.apply(RolesOp::AddTenant("bob".into(), TRole::Admin)).unwrap().change.contains("Admin"));
    assert!(matches!(r.apply(RolesOp::AddNsMember { ns: "nowhere".into(), name: "bob".into(), role: NRole::Viewer }), Err(RolesErr::Refused(_))), "a namespace that is not there is refused by the model");
    assert!(r.trail().len() >= 4, "{:?}", r.trail());
    r.apply(RolesOp::RemoveNsMember { ns: "docs".into(), name: "bob".into() }).unwrap();
    r.apply(RolesOp::RemoveTenant("bob".into())).unwrap();
    r.apply(RolesOp::DeleteNamespace("docs".into())).unwrap();
    assert!(r.load().unwrap().unwrap().namespaces.is_empty());
    // a person of another name than the owner is refused by the model, which is the server's rule and not the page's
    let other = RealRoles { env: Env { user: "eve".into(), ..w.env.clone() } };
    assert!(matches!(other.apply(RolesOp::AddNamespace("x".into())), Err(RolesErr::Refused(_))));
    assert_eq!(other.load().unwrap().unwrap().mine, None);
}

#[test]
fn cloud_access_the_shared_vault_setting_is_checked_refuses_a_token_and_is_saved_with_the_actor() {
    let w = world("s7-vault", true);
    let r = RealRoles { env: w.env.clone() };
    let e = r.vault_check("external https://vault.example.org kv/team hvs.CAESIabcdefghij").unwrap_err();
    assert!(e.contains("looks like a token") && !e.contains("hvs."), "{e}");
    assert!(r.vault_check("nonsense").is_err());
    assert!(r.vault_check("builtin").unwrap().contains("Change the shared vault to builtin?"));
    let d = r.vault_save("builtin").unwrap();
    assert_eq!((d.action.as_str(), d.detail.as_str()), ("settings.shared_vault_provider", "builtin"));
    assert!(d.said.contains("Secrets already stored are not moved"));
    assert!(!r.vault_line().is_empty());
}

// ---- notifications, matrix, announce ------------------------------------------------------------------------------------------------------

#[test]
fn notifications_levels_and_the_camera_description_go_to_the_inbox_through_the_old_port() {
    let w = world("s7-notifs", false);
    let n = RealNotifs { env: w.env.clone() };
    let rows = n.rows();
    assert_eq!(rows.iter().map(|r| r.source.as_str()).collect::<Vec<_>>(), ["jobs", "devices"]);
    assert!(rows.iter().all(|r| r.level == Level::Show));
    n.set_level("jobs", Level::Quiet).unwrap();
    assert_eq!(n.rows()[0].level, Level::Quiet);
    assert_eq!(w.sys.levels.lock().unwrap().get("jobs"), Some(&iyakki_shared::inbox::Level::Quiet));
    n.set_camvision(true).unwrap();
    assert!(n.camvision());
    assert!(n.reach_line().starts_with("Where to reach me: nothing set up."));
    *w.sys.refuse.lock().unwrap() = Some("The inbox is busy.".into());
    assert_eq!(n.set_level("jobs", Level::Off).unwrap_err(), "The inbox is busy.");
}

#[test]
fn matrix_signs_in_on_a_worker_checks_the_network_policy_and_the_password_never_comes_back() {
    let mut w = world("s7-matrix", false);
    let m = RealMatrix::new(&w.env);
    assert!(m.facts().account.is_none(), "no account: the page offers to connect");
    assert_eq!(m.test_send().unwrap_err(), "Connect a Matrix account first (press a).");
    assert_eq!(m.add("Home", "", MatrixAuth::Token(Secret::new(CANARY)), "").unwrap_err(), "Enter the address of the homeserver.");
    let sys = Rc::new(FakeSys::new(false));
    sys.blocked_hosts.lock().unwrap().push("blocked.test".into());
    w.env.sys = sys.clone();
    let m = RealMatrix::new(&w.env);
    let e = m.add("Home", "https://blocked.test", MatrixAuth::Password { user: "alice".into(), password: Secret::new(CANARY) }, "").unwrap_err();
    assert_eq!(e, "Your account may not reach blocked.test (the network policy of this account).");
    m.add("Home", "https://matrix.fake.test", MatrixAuth::Password { user: "alice".into(), password: Secret::new(CANARY) }, "!room:fake.test").unwrap();
    let (ok, text) = polled(|| m.poll());
    assert!(ok, "{text}");
    assert!(text.starts_with("Signed in as @alice:fake.test and kept the access token in your vault."), "{text}");
    assert!(!text.contains(CANARY));
    let calls = sys.matrix.called();
    assert_eq!(calls, vec!["add Home https://matrix.fake.test alice !room:fake.test"]);
    assert!(!format!("{calls:?}").contains(CANARY) && !format!("{:?}", sys.audited()).contains(CANARY));
    let f = m.facts();
    assert_eq!(f.account.unwrap().user_id, "@alice:fake.test");
    assert_eq!(f.rooms.len(), 1);
    // the copy, a room, a test message and the removal
    m.set_mirror(true).unwrap();
    assert!(m.facts().mirror_on);
    let r = m.set_room_mirror("!room:fake.test", false).unwrap();
    assert!(!r.mirror);
    m.test_send().unwrap();
    let (ok, text) = polled(|| m.poll());
    assert!(ok && text.contains("(Home)"), "{text}");
    assert_eq!(m.remove().unwrap(), "Home");
    assert!(m.facts().account.is_none() && m.remove().is_err());
}

#[test]
fn announce_goes_through_the_network_port_and_names_the_device() {
    let mut w = world("s7-announce", true);
    let net = Rc::new(FakeNetworkPort::new("s7-announce-net", true));
    net.announce.store(true, std::sync::atomic::Ordering::SeqCst);
    w.env.net = net.clone();
    let a = RealAnnounce { env: w.env.clone() };
    assert!(a.on() && a.name().ends_with(".local"));
    a.set(false).unwrap();
    assert!(!a.on() && !net.announce.load(std::sync::atomic::Ordering::SeqCst));
    a.set(true).unwrap();
    assert!(a.on());
}

// ---- check-ups (F-SDK-7504) ---------------------------------------------------------------------------------------------------------------

/// The page reads what the DOCTOR hook and the evidence runner kept: this computer first, the others newest first, the evidence run beside them, and a
/// computer with no file says there is no run.
#[test]
fn the_checkups_port_reads_the_results_kept_under_the_home_folder() {
    use iyakki_shared::checkups::{State, Store};
    let w = world("s7-checkups", true);
    let own = std::env::temp_dir().join(format!("iyakki-checkups-port-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&own);
    let c = RealCheckups { env: w.env.clone(), this: "Kitchen".into(), folder: Some(own.clone()) };
    assert!(c.doctor_runs().is_empty() && c.widget_evidence().is_none(), "no file, no run");
    let s = Store::new(&own);
    s.record_doctor("Garage", 1_790_000_000, State::Fail, "the disk is 96% full").unwrap();
    s.record_doctor("Kitchen", 1_780_000_000, State::Pass, "").unwrap();
    s.record_doctor("Office", 1_789_000_000, State::CouldNotRun, "the dev cluster is not reachable").unwrap();
    s.record_evidence(1_791_000_000, 24, State::Pass, "").unwrap();
    let runs = c.doctor_runs();
    assert_eq!(runs.iter().map(|r| r.computer.as_str()).collect::<Vec<_>>(), ["Kitchen", "Garage", "Office"], "this computer first, then newest first");
    assert!(runs[0].this && !runs[1].this && runs[0].state == CheckState::Pass);
    assert_eq!(runs[1].state, CheckState::Fail("the disk is 96% full".into()));
    assert_eq!(runs[2].state, CheckState::CouldNotRun("the dev cluster is not reachable".into()));
    assert!(runs[0].when.len() == 16 && runs[0].when.starts_with("20"), "{}", runs[0].when);
    let e = c.widget_evidence().unwrap();
    assert_eq!((e.checked, e.state), (24, CheckState::Pass));
}

// ---- Host name (F-SDK-9961) ---------------------------------------------------------------------------------------------------------------

/// The real Host name port over a private `system.conf`, a private `/etc/hostname` and a seam that stands for the core's `set_hostname` (which asks first on
/// the real machine): the name is read, checked with the installer's rules, kept in the file, used through the seam, and a boot option locks it.
#[test]
fn the_host_name_port_checks_keeps_and_applies_a_name_and_a_boot_option_locks_it() {
    let w = world("s7-hostname", true);
    let dir = temp_dir("s7-hostname-files");
    let conf = dir.join("system.conf");
    let etc = dir.join("hostname");
    let seen: Arc<std::sync::Mutex<Vec<(String, std::path::PathBuf)>>> = Default::default();
    let log = seen.clone();
    let apply: super::system::HostNameSetter = Arc::new(move |n, p| {
        log.lock().unwrap().push((n.to_string(), p.to_path_buf()));
        if n == "refused-name" { Err("the core said no".into()) } else { Ok(()) }
    });
    let p = RealHostName::with(&w.env, "kitchen-mac", &conf, &etc, "quiet", true, Some(apply.clone()));
    assert_eq!((p.now().as_str(), p.kept(), p.locked_by(), p.writable()), ("kitchen-mac", None, None, true));
    assert!(p.check("Garden PC").is_err() && p.check("-bad").is_err() && p.check("").is_err());
    assert_eq!(p.check("  garden-pc ").unwrap(), "garden-pc");
    assert!(p.hint().contains("Lower-case"));
    p.save("garden-pc").unwrap();
    assert_eq!(p.kept(), Some("garden-pc".to_string()), "the name is kept in system.conf");
    p.apply("garden-pc").unwrap();
    assert_eq!(seen.lock().unwrap().clone(), vec![("garden-pc".to_string(), etc.clone())], "the core call got the name and the file");
    assert_eq!(p.apply("refused-name").unwrap_err(), "the core said no");
    let locked = RealHostName::with(&w.env, "kitchen-mac", &conf, &etc, "quiet iyakki.hostname=lab-1", true, Some(apply));
    assert_eq!(locked.locked_by(), Some("lab-1".to_string()));
    let window = RealHostName::with(&w.env, "kitchen-mac", &conf, &etc, "", false, None);
    assert!(!window.writable());
    p.audit("hostname.apply", "garden-pc");
    assert!(w.env.audit_log.recent(50).iter().any(|l| l.contains("hostname.apply") && l.contains("garden-pc")), "the port writes the audit line the panel asks for");
}

/// F-SDK-7498 (test first): a missing audit trail is "no trail yet" (no reason), a trail that cannot be read gives the reason (here the path is a folder).
#[test]
fn the_roles_port_tells_no_trail_yet_from_a_trail_it_could_not_read() {
    let w = world("s7-roles-trail", true);
    let r = RealRoles { env: w.env.clone() };
    assert_eq!((r.trail(), r.trail_unreadable()), (Vec::<String>::new(), None), "no file is no trail yet, not an error");
    let path = iyakki_shared::cloudroles::audit_path(&w.env.dir);
    std::fs::create_dir_all(&path).unwrap();
    assert!(r.trail().is_empty());
    let why = r.trail_unreadable().expect("a path that cannot be read as a file is said");
    assert!(!why.is_empty(), "{why}");
}

// ---- Security (F-PQ-03) ------------------------------------------------------------------------------------------------------------------

#[test]
fn the_real_security_port_reads_the_cores_endpoints_and_the_core_decides_who_may_switch() {
    use super::system::RealSecurity;
    use iyakki_app_settings_system::ports::SecurityPort;
    // not an administrator: the page reads, the core refuses the switch
    let mut w = world("sec-read", false);
    w.env.core = Arc::new(iyakki_core_fake::FakeCore::new());
    let p = RealSecurity::new(&w.env);
    let rows = p.rows().expect("the status");
    assert_eq!(rows.iter().map(|r| r.label.as_str()).collect::<Vec<_>>(), ["Connector", "Relay", "Remote access"]);
    assert!(rows.iter().all(|r| r.on));
    assert!(p.set("relay", false).is_err(), "the core refuses a person who is not an administrator");
    assert!(p.rows().unwrap().iter().all(|r| r.on), "nothing changed");
    // the core's administrator
    let mut a = world("sec-admin", true);
    a.env.core = Arc::new(iyakki_core_fake::FakeCore::new());
    a.env.user = "admin".into();
    let p = RealSecurity::new(&a.env);
    p.set("relay", false).expect("an administrator switches it");
    let rows = p.rows().unwrap();
    assert!(!rows.iter().find(|r| r.endpoint == "relay").unwrap().on);
    assert!(rows.iter().filter(|r| r.endpoint != "relay").all(|r| r.on));
    assert!(p.set("nowhere", true).is_err());
}
