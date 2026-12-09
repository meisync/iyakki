use super::*;
use crate::btview::Controller;
use std::sync::Mutex;

fn tree(tag: &str, serdev: bool, modules: &[&str], builtin: &[&str]) -> Roots {
    let d = std::env::temp_dir().join(format!("iyakki-btrec-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let sys = d.join("sys");
    std::fs::create_dir_all(sys.join("class/bluetooth")).unwrap();
    std::fs::create_dir_all(d.join("proc")).unwrap();
    let drv = sys.join("bus/serial/drivers/hci_uart_bcm");
    std::fs::create_dir_all(&drv).unwrap();
    for f in ["bind", "unbind"] {
        std::fs::write(drv.join(f), "").unwrap();
    }
    if serdev {
        std::fs::create_dir_all(sys.join("bus/serial/devices/serial0-0")).unwrap();
        std::os::unix::fs::symlink(sys.join("bus/serial/devices/serial0-0"), drv.join("serial0-0")).unwrap();
    }
    for m in modules {
        std::fs::create_dir_all(sys.join("module").join(m)).unwrap();
        std::fs::write(sys.join("module").join(m).join("initstate"), "live\n").unwrap();
    }
    for m in builtin {
        std::fs::create_dir_all(sys.join("module").join(m)).unwrap();
    }
    Roots { sys, proc_: d.join("proc") }
}

fn st(adapters: &[&str], controllers: Result<Vec<Controller>, String>, held: bool) -> BtState {
    BtState { adapters: adapters.iter().map(|s| s.to_string()).collect(), usb_present: false, switches: vec![], unstarted: vec![], controllers, product: "MacBookPro14,1".into(), fw_file: false, held, needs_firmware: false, recovery: None }
}

fn good() -> Controller {
    Controller { index: 0, configured: true, address: "11:22:33:44:55:66".into(), version: Some(6), manufacturer: 15, supported: 0, current: 0, name: String::new() }
}

#[derive(Default)]
struct FakeRunner {
    calls: Mutex<Vec<String>>,
    fail: bool,
}
impl Runner for FakeRunner {
    fn run(&self, prog: &str, args: &[&str]) -> Result<(), String> {
        self.calls.lock().unwrap().push(format!("{prog} {}", args.join(" ")));
        if self.fail { Err("modprobe: could not run".into()) } else { Ok(()) }
    }
    fn pause(&self, _ms: u64) {}
}

#[test]
fn the_serial_device_is_found_by_sysfs_and_a_machine_without_it_is_never_touched() {
    let r = tree("find", true, &[], &[]);
    assert_eq!(serdev_devices(&r), vec!["serial0-0".to_string()]);
    let none = tree("none", false, &[], &[]);
    assert!(serdev_devices(&none).is_empty());
    // failing: hci0 exists but the management list gives no controller, or no hci appears at all
    assert!(is_failing(&r, &st(&["hci0"], Ok(vec![]), false)));
    assert!(is_failing(&r, &st(&["hci0"], Err("no".into()), false)));
    assert!(is_failing(&r, &st(&[], Ok(vec![]), false)));
    // answering, or held back, or no serdev (a USB adapter or another machine): not our case
    assert!(!is_failing(&r, &st(&["hci0"], Ok(vec![good()]), false)));
    assert!(!is_failing(&r, &st(&[], Ok(vec![]), true)));
    assert!(!is_failing(&none, &st(&["hci0"], Ok(vec![]), false)));
    assert!(!is_failing(&none, &st(&[], Ok(vec![]), false)));
}

#[test]
fn step_one_unbinds_then_binds_the_discovered_serial_device() {
    let r = tree("ub", true, &[], &[]);
    let run = FakeRunner::default();
    apply(Step::UnbindBind, &r, &run).unwrap();
    let drv = r.sys.join("bus/serial/drivers/hci_uart_bcm");
    assert_eq!(std::fs::read_to_string(drv.join("unbind")).unwrap(), "serial0-0");
    assert_eq!(std::fs::read_to_string(drv.join("bind")).unwrap(), "serial0-0");
    assert!(run.calls.lock().unwrap().is_empty(), "no program for step one");
    let none = tree("ub-none", false, &[], &[]);
    assert!(apply(Step::UnbindBind, &none, &run).unwrap_err().contains("no serial device"));
}

#[test]
fn step_two_reloads_only_what_is_a_module_and_loads_it_back() {
    let r = tree("rl", true, &["hci_uart", "btbcm"], &[]);
    let run = FakeRunner::default();
    apply(Step::ReloadDriver, &r, &run).unwrap();
    assert_eq!(*run.calls.lock().unwrap(), vec!["modprobe -r hci_uart", "modprobe -r btbcm", "modprobe btbcm", "modprobe hci_uart"]);
    let builtin = tree("rl-b", true, &[], &["hci_uart", "btbcm"]);
    let run2 = FakeRunner::default();
    assert!(apply(Step::ReloadDriver, &builtin, &run2).unwrap_err().contains("built into the kernel"));
    assert!(run2.calls.lock().unwrap().is_empty(), "built-in drivers are never reloaded");
    let bad = FakeRunner { fail: true, ..Default::default() };
    assert!(apply(Step::ReloadDriver, &r, &bad).is_err());
    assert!(bad.calls.lock().unwrap().iter().any(|c| c == "modprobe hci_uart"), "the load back is tried even when the removal failed");
}

fn lines() -> (Mutex<Vec<String>>,) {
    (Mutex::new(vec![]),)
}

#[test]
fn it_waits_to_settle_spaces_the_tries_and_stops_at_two() {
    let r = tree("bound", true, &["hci_uart"], &[]);
    let run = FakeRunner::default();
    let (log,) = lines();
    let audit = |l: &str| log.lock().unwrap().push(l.to_string());
    let mut rec = Recovery::default();
    assert_eq!(rec.tick(0, false, &r, &run, &audit), Plan::Idle, "nothing failing, nothing done");
    assert_eq!(rec.tick(100, true, &r, &run, &audit), Plan::Wait, "first seen failing: settle first");
    assert_eq!(rec.tick(100 + SETTLE_SECS - 1, true, &r, &run, &audit), Plan::Wait);
    let t1 = 100 + SETTLE_SECS;
    assert_eq!(rec.tick(t1, true, &r, &run, &audit), Plan::Run(Step::UnbindBind));
    assert_eq!(rec.tick(t1 + SPACING_SECS - 1, true, &r, &run, &audit), Plan::Wait, "spaced");
    let t2 = t1 + SPACING_SECS;
    assert_eq!(rec.tick(t2, true, &r, &run, &audit), Plan::Run(Step::ReloadDriver));
    assert_eq!(rec.tick(t2 + SPACING_SECS - 1, true, &r, &run, &audit), Plan::Wait, "time to see whether the second try worked");
    assert_eq!(rec.tick(t2 + SPACING_SECS, true, &r, &run, &audit), Plan::GaveUp);
    assert_eq!(rec.tick(t2 + 1000, true, &r, &run, &audit), Plan::Idle, "no third try, no repeated give-up");
    assert_eq!(run.calls.lock().unwrap().iter().filter(|c| c.starts_with("modprobe -r hci_uart")).count(), 1);
    let log = log.lock().unwrap().clone();
    assert_eq!(log.len(), 3, "{log:?}");
    assert_eq!(log[0], "bluetooth.recover step=unbind_bind result=ok");
    assert_eq!(log[1], "bluetooth.recover step=reload_driver result=ok");
    assert_eq!(log[2], "bluetooth.recover step=check result=gave_up tries=2");
    assert!(log.iter().all(|l| !l.contains(':') || !l.contains("11:22")), "names only, no addresses");
}

#[test]
fn the_address_appearing_after_the_first_try_is_a_success_and_stops_the_second() {
    let r = tree("ok", true, &["hci_uart"], &[]);
    let run = FakeRunner::default();
    let (log,) = lines();
    let audit = |l: &str| log.lock().unwrap().push(l.to_string());
    let mut rec = Recovery::default();
    rec.tick(0, true, &r, &run, &audit);
    assert_eq!(rec.tick(SETTLE_SECS, true, &r, &run, &audit), Plan::Run(Step::UnbindBind));
    assert_eq!(rec.tick(SETTLE_SECS + 5, false, &r, &run, &audit), Plan::Recovered);
    assert_eq!(rec.tick(SETTLE_SECS + 500, false, &r, &run, &audit), Plan::Idle);
    assert!(run.calls.lock().unwrap().is_empty(), "the second step never ran");
    assert_eq!(rec.report().unwrap(), "The controller answered after: unbind and bind.");
    assert_eq!(log.lock().unwrap().last().unwrap(), "bluetooth.recover step=check result=recovered tries=1");
}

#[test]
fn a_failed_step_is_audited_and_counts_as_a_try() {
    let r = tree("fail", false, &[], &[]);
    let run = FakeRunner::default();
    let (log,) = lines();
    let audit = |l: &str| log.lock().unwrap().push(l.to_string());
    let mut rec = Recovery::default();
    rec.tick(0, true, &r, &run, &audit);
    rec.tick(SETTLE_SECS, true, &r, &run, &audit);
    assert!(log.lock().unwrap()[0].starts_with("bluetooth.recover step=unbind_bind result=failed"), "{:?}", log.lock().unwrap());
    assert!(rec.report().unwrap().starts_with("Tried: unbind and bind (failed)."));
}

#[test]
fn the_report_says_what_was_tried_and_gives_the_cold_boot_advice() {
    let r = tree("rep", true, &["hci_uart"], &[]);
    let run = FakeRunner::default();
    let audit = |_: &str| {};
    let mut rec = Recovery::default();
    assert_eq!(rec.report(), None);
    rec.tick(0, true, &r, &run, &audit);
    rec.tick(SETTLE_SECS, true, &r, &run, &audit);
    assert_eq!(rec.report().unwrap(), "Tried: unbind and bind. Waiting to see whether the controller answers.");
    rec.tick(SETTLE_SECS + SPACING_SECS, true, &r, &run, &audit);
    rec.tick(SETTLE_SECS + 2 * SPACING_SECS, true, &r, &run, &audit);
    assert_eq!(
        rec.report().unwrap(),
        "Tried: unbind and bind, reload the driver. Still no answer: switch the computer fully off for 10 seconds and on again, a restart cannot reset this controller."
    );
}

// ------------------------------------------------------------------------------------ KI-5924: the trace reaches the core

fn spool_at(tag: &str) -> Spool {
    let d = std::env::temp_dir().join(format!("iyakki-btspool-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    Spool::at(d.join("bt-recover.state"))
}

#[test]
fn a_try_sends_its_step_line_to_the_audit_sink_and_keeps_it_for_the_core() {
    let sp = spool_at("sink");
    let got = Mutex::new(Vec::<String>::new());
    let sink = |l: &str| got.lock().unwrap().push(l.to_string());
    sp.note(1000, "bluetooth.recover step=unbind_bind result=ok", Some("Tried: unbind and bind. Waiting to see whether the controller answers.".into()), Some(&sink));
    assert_eq!(*got.lock().unwrap(), vec!["bluetooth.recover step=unbind_bind result=ok".to_string()]);
    // a second forward finds nothing new
    sp.forward(1001, &sink);
    assert_eq!(got.lock().unwrap().len(), 1, "a line is audited once");
}

#[test]
fn lines_written_by_another_process_are_forwarded_once_when_the_core_has_its_sink() {
    let sp = spool_at("other");
    sp.note(1000, "bluetooth.recover step=unbind_bind result=ok", None, None);
    sp.note(1001, "bluetooth.recover step=check result=recovered tries=1", None, None);
    let got = Mutex::new(Vec::<String>::new());
    let sink = |l: &str| got.lock().unwrap().push(l.to_string());
    sp.forward(1002, &sink);
    sp.forward(1003, &sink);
    assert_eq!(got.lock().unwrap().len(), 2);
    assert!(got.lock().unwrap()[1].contains("result=recovered"));
}

#[test]
fn the_report_is_written_atomically_and_read_back_by_the_core() {
    let sp = spool_at("report");
    sp.set_report(2000, Some("The controller answered after: unbind and bind.".into()));
    let dir = sp.path().parent().unwrap().to_path_buf();
    let names: Vec<String> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    assert_eq!(names, vec!["bt-recover.state".to_string()], "no temporary file is left behind: {names:?}");
    assert_eq!(sp.report(2100).as_deref(), Some("The controller answered after: unbind and bind."));
    // the report builder of `dev info` shows it
    assert_eq!(report_from(&sp, 2100).as_deref(), Some("The controller answered after: unbind and bind."));
}

#[test]
fn a_stale_or_corrupt_report_file_is_ignored() {
    let sp = spool_at("stale");
    sp.set_report(2000, Some("Tried: unbind and bind.".into()));
    assert_eq!(sp.report(2000 + STALE_SECS + 1), None, "an old file is not this boot's story");
    std::fs::write(sp.path(), "garbage\nno header\n").unwrap();
    assert_eq!(sp.report(2000), None);
    std::fs::write(sp.path(), [0xffu8, 0xfe, 0x00]).unwrap();
    assert_eq!(sp.report(2000), None);
    let got = Mutex::new(Vec::<String>::new());
    sp.forward(2000, &|l: &str| got.lock().unwrap().push(l.to_string()));
    assert!(got.lock().unwrap().is_empty());
    // a note over a corrupt file starts clean
    sp.note(2001, "bluetooth.recover step=check result=gave_up tries=2", None, None);
    assert!(sp.load(2001).is_some());
}

#[test]
fn no_address_or_secret_is_written_in_a_line_or_the_report() {
    let sp = spool_at("scrub");
    let got = Mutex::new(Vec::<String>::new());
    let sink = |l: &str| got.lock().unwrap().push(l.to_string());
    sp.note(3000, "bluetooth.recover step=unbind_bind result=failed (write 88:E9:FE:63:3B:51: busy)", Some("Tried: x for 88:e9:fe:63:3b:51.".into()), Some(&sink));
    let text = std::fs::read_to_string(sp.path()).unwrap().to_lowercase();
    assert!(!text.contains("88:e9"), "{text}");
    assert!(!got.lock().unwrap()[0].to_lowercase().contains("88:e9"));
    assert!(got.lock().unwrap()[0].contains("<address>"));
    // the real step lines carry only names
    let l = audit_line(Step::UnbindBind, &Ok(()));
    assert!(!l.contains(':') || !l.contains("password"));
}

#[test]
fn the_audit_sink_can_be_installed_once_by_the_core_and_replaced() {
    let got = std::sync::Arc::new(Mutex::new(Vec::<String>::new()));
    let g = got.clone();
    let dir = std::env::temp_dir().join(format!("iyakki-btsink-{}", std::process::id()));
    std::env::set_var("IYAKKI_BT_RECOVER_STATE", dir.join("s.state"));
    set_audit_sink(Box::new(move |l: &str| g.lock().unwrap().push(l.to_string())));
    audit("bluetooth.recover step=check result=recovered tries=1");
    assert!(got.lock().unwrap().iter().any(|l| l.contains("result=recovered")));
}
