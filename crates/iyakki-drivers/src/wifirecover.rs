//! A Broadcom Wi-Fi chip that does not answer when its driver first probes it (Macs: BCM4350 and others on the PCIe bus).
//!
//! Seen on a MacBookPro14,1 on the first start after an update: the driver loaded late and its probe read `0xffffffff` from the chip
//! (`brcmf_chip_recognition: MMIO read failed`, `brcmf_pcie_probe: failed 14e4:43a3`), so there was no `wlan0` until the next restart.
//! A PCI remove and rescan makes the kernel enumerate the chip afresh (a function reset of the device); the driver is then loaded again.
//!
//! [`needs_recovery`] looks (read only): a Broadcom network controller on the PCI bus with no driver bound and no wireless interface.
//! [`recover`] does it, at most a few times, then (once per boot) a stronger round: keep the chip in D0, function reset, and a secondary
//! bus reset of the parent bridge (a remove and rescan does not power-cycle a chip that sleeps in D3cold). When it gives up it writes
//! what the PCI function reports and the kernel's own brcm lines to the log and to `<run>/wifi-recover.txt`, which Settings > Drivers shows. Both go through a [`Roots`] so tests use a folder.

use std::path::{Path, PathBuf};

use crate::run::Runner;

/// Broadcom's PCI vendor id.
pub const VENDOR: u32 = 0x14e4;
/// PCI class 0x02xxxx: network controller (Wi-Fi chips report 0x028000).
const CLASS_NETWORK: u32 = 0x02;
/// The driver loaded again after the reset.
pub const MODULE: &str = "brcmfmac";

#[derive(Clone, Debug)]
pub struct Roots {
    pub sys: PathBuf,
    /// Where the last recovery report is kept for Settings > Drivers (`/run/iyakki`).
    pub run: PathBuf,
}

impl Roots {
    pub fn real() -> Roots {
        Roots { sys: "/sys".into(), run: "/run/iyakki".into() }
    }
}

fn read_hex(p: &Path) -> Option<u32> {
    let t = std::fs::read_to_string(p).ok()?;
    u32::from_str_radix(t.trim().trim_start_matches("0x"), 16).ok()
}

/// Is there a wireless interface (`wlan0`, `wlp2s0`, `wl0`: anything with a `wireless` folder or a `phy80211` link)?
pub fn has_wireless_interface(r: &Roots) -> bool {
    std::fs::read_dir(r.sys.join("class/net")).into_iter().flatten().flatten().any(|e| e.path().join("wireless").exists() || e.path().join("phy80211").exists())
}

/// The PCI address of a Broadcom network controller that has no driver bound, when there is no wireless interface: the chip that
/// failed. `None` when there is nothing to do.
pub fn needs_recovery(r: &Roots) -> Option<String> {
    if has_wireless_interface(r) {
        return None;
    }
    let dir = r.sys.join("bus/pci/devices");
    let mut found: Vec<String> = std::fs::read_dir(&dir)
        .ok()?
        .flatten()
        .filter(|e| {
            let p = e.path();
            read_hex(&p.join("vendor")) == Some(VENDOR) && read_hex(&p.join("class")).is_some_and(|c| c >> 16 == CLASS_NETWORK) && !p.join("driver").exists()
        })
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    found.sort();
    found.into_iter().next()
}

/// The file the last report is kept in (shown in Settings > Drivers).
pub fn report_path(r: &Roots) -> PathBuf {
    r.run.join("wifi-recover.txt")
}

/// The driver is part of the kernel (`/sys/module/brcmfmac` exists but has no `initstate`, which only loadable modules have): a PCI rescan
/// binds it by itself, and `modprobe` would do nothing.
pub fn driver_is_builtin(r: &Roots) -> bool {
    let m = r.sys.join("module").join(MODULE);
    m.exists() && !m.join("initstate").exists()
}

/// The last `max` kernel lines about the chip: they mention brcm, the vendor id or the PCI address. Each cut at 200 characters.
pub fn kernel_lines(log: &str, addr: &str, max: usize) -> Vec<String> {
    let mut v: Vec<String> = log
        .lines()
        .filter(|l| {
            let low = l.to_ascii_lowercase();
            low.contains("brcm") || low.contains("14e4") || low.contains(addr)
        })
        .map(|l| l.chars().take(200).collect::<String>())
        .collect();
    let n = v.len().saturating_sub(max);
    v.drain(..n);
    v
}

fn read_trim(p: &Path) -> String {
    std::fs::read_to_string(p).map(|t| t.trim().to_string()).unwrap_or_else(|_| "unreadable".into())
}

/// The parent bridge of a PCI function: the folder above it once the sysfs link is followed (`.../0000:00:1d.0/0000:02:00.0`).
pub fn parent_bridge(r: &Roots, addr: &str) -> Option<PathBuf> {
    let real = std::fs::canonicalize(r.sys.join("bus/pci/devices").join(addr)).ok()?;
    let parent = real.parent()?;
    let name = parent.file_name()?.to_string_lossy().into_owned();
    // a root complex folder is `pci0000:00`, not a bridge
    (name.matches(':').count() == 2 && name.contains('.')).then(|| parent.to_path_buf())
}

/// What the PCI function reports, on one line: the vendor id read from config space (`ffff` = the chip does not answer), the power state
/// files, the reset methods and the parent bridge.
pub fn describe(r: &Roots, addr: &str) -> String {
    let d = r.sys.join("bus/pci/devices").join(addr);
    let vendor = match std::fs::read(d.join("config")) {
        Ok(b) if b.len() >= 2 => format!("{:04x}", u16::from_le_bytes([b[0], b[1]])),
        _ => "unreadable".into(),
    };
    let bridge = parent_bridge(r, addr).and_then(|b| b.file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_else(|| "unknown".into());
    format!(
        "config vendor {vendor}, runtime_status {}, power/control {}, d3cold_allowed {}, enable {}, reset_method {}, parent bridge {bridge}",
        read_trim(&d.join("power/runtime_status")),
        read_trim(&d.join("power/control")),
        read_trim(&d.join("d3cold_allowed")),
        read_trim(&d.join("enable")),
        read_trim(&d.join("reset_method"))
    )
}

fn write_checked(p: &Path, v: &str, what: &str, notes: &mut Vec<String>) -> bool {
    match std::fs::write(p, v) {
        Ok(()) => true,
        Err(e) => {
            notes.push(format!("{what} failed ({e})"));
            false
        }
    }
}

/// Wait for an interface to appear after a rescan (the probe runs in the background).
fn wait_interface(r: &Roots, pause: &dyn Fn(u64)) -> bool {
    for _ in 0..15 {
        if has_wireless_interface(r) {
            return true;
        }
        pause(200);
    }
    false
}

/// Rescan the bus and, when the driver is a loadable module, load it. A built-in driver binds by itself on the rescan.
fn rescan_and_bind(r: &Roots, runner: &dyn Runner, pause: &dyn Fn(u64), addr: &str, notes: &mut Vec<String>) {
    write_checked(&r.sys.join("bus/pci/rescan"), "1", "rescan", notes);
    pause(2000);
    if driver_is_builtin(r) {
        // a device that is there but unbound is probed again by this
        if r.sys.join("bus/pci/drivers_probe").exists() {
            write_checked(&r.sys.join("bus/pci/drivers_probe"), addr, "drivers_probe", notes);
        }
    } else if let Err(e) = runner.run("modprobe", &["-b", MODULE]) {
        notes.push(format!("modprobe {MODULE} failed ({e})"));
    }
}

/// Set the secondary-bus-reset bit in the bridge control register through the bridge's `config` file (offset 0x3e, bit 6): assert, wait,
/// release, wait. Only when the bridge has no `reset_subordinate` or `reset` file of its own.
#[cfg(unix)]
fn sbr_through_config(bridge: &Path, pause: &dyn Fn(u64)) -> Result<(), String> {
    use std::os::unix::fs::FileExt;
    const BRIDGE_CONTROL: u64 = 0x3e;
    const SBR: u8 = 0x40;
    let f = std::fs::OpenOptions::new().read(true).write(true).open(bridge.join("config")).map_err(|e| e.to_string())?;
    let mut b = [0u8; 1];
    // the high byte of the register holds bit 6 of the 16-bit control word: offset 0x3e is the low byte, SBR is bit 6 of the low byte
    f.read_exact_at(&mut b, BRIDGE_CONTROL).map_err(|e| e.to_string())?;
    f.write_all_at(&[b[0] | SBR], BRIDGE_CONTROL).map_err(|e| e.to_string())?;
    pause(100);
    f.write_all_at(&[b[0] & !SBR], BRIDGE_CONTROL).map_err(|e| e.to_string())?;
    pause(500);
    Ok(())
}

#[cfg(not(unix))]
fn sbr_through_config(_bridge: &Path, _pause: &dyn Fn(u64)) -> Result<(), String> {
    Err("not available on this system".into())
}

/// The stronger round, each step logged into `notes`; true when an interface is there afterwards.
fn stronger(r: &Roots, runner: &dyn Runner, pause: &dyn Fn(u64), addr: &str, notes: &mut Vec<String>) -> bool {
    let dev = r.sys.join("bus/pci/devices").join(addr);
    // (a) keep the chip in D0, then remove and rescan; the new function starts with default power files, so set them again
    let keep_awake = |notes: &mut Vec<String>| {
        write_checked(&dev.join("d3cold_allowed"), "0", "d3cold_allowed=0", notes);
        write_checked(&dev.join("power/control"), "on", "power/control=on", notes);
    };
    keep_awake(notes);
    notes.push("step a: kept in D0, remove and rescan".into());
    write_checked(&dev.join("remove"), "1", "remove", notes);
    pause(1000);
    rescan_and_bind(r, runner, pause, addr, notes);
    keep_awake(notes);
    if wait_interface(r, pause) {
        notes.push("step a worked".into());
        return true;
    }
    // (a2) a function reset of the chip, then probe again
    if dev.join("reset").exists() {
        notes.push("step a2: function reset".into());
        if write_checked(&dev.join("reset"), "1", "function reset", notes) {
            pause(1000);
            rescan_and_bind(r, runner, pause, addr, notes);
            if wait_interface(r, pause) {
                notes.push("step a2 worked".into());
                return true;
            }
        }
    }
    // (b) a secondary bus reset of the parent bridge with the chip removed, then rescan
    match parent_bridge(r, addr) {
        None => notes.push("step b skipped: no parent bridge found".into()),
        Some(b) => {
            notes.push(format!("step b: bus reset of the parent bridge {}", b.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
            write_checked(&dev.join("remove"), "1", "remove", notes);
            pause(500);
            let res = if b.join("reset_subordinate").exists() {
                std::fs::write(b.join("reset_subordinate"), "1").map_err(|e| format!("reset_subordinate: {e}"))
            } else if b.join("reset").exists() {
                std::fs::write(b.join("reset"), "1").map_err(|e| format!("reset: {e}"))
            } else {
                sbr_through_config(&b, pause).map_err(|e| format!("bridge control: {e}"))
            };
            if let Err(e) = res {
                notes.push(format!("bridge reset failed ({e})"));
            }
            pause(1500);
            rescan_and_bind(r, runner, pause, addr, notes);
            if wait_interface(r, pause) {
                notes.push("step b worked".into());
                return true;
            }
        }
    }
    false
}

/// Remove the device and scan the bus again (and load the driver when it is a module). At most `attempts` times, stopping as soon as an
/// interface is there; then, once, the stronger round. `pause` waits (a test passes a no-op); `klog` returns the kernel log. Returns one
/// log line when it tried anything; when it gives up the line carries what the PCI function reports and the kernel's brcm lines, and the
/// same text is kept in [`report_path`].
pub fn recover(r: &Roots, runner: &dyn Runner, pause: &dyn Fn(u64), attempts: u32, klog: &dyn Fn() -> String) -> Option<String> {
    let addr = needs_recovery(r)?;
    let before = describe(r, &addr);
    for n in 1..=attempts {
        let remove = r.sys.join("bus/pci/devices").join(&addr).join("remove");
        if let Err(e) = std::fs::write(&remove, "1") {
            return Some(format!("wifi: {addr} did not answer and could not be reset ({e}); {before}"));
        }
        pause(1000);
        let mut notes = Vec::new();
        rescan_and_bind(r, runner, pause, &addr, &mut notes);
        // the probe runs in the background: give it a few seconds
        if wait_interface(r, pause) {
            return Some(format!("wifi: {addr} did not answer at first; reset it (attempt {n}) and the interface is there"));
        }
        if !driver_is_builtin(r) {
            let _ = runner.run("modprobe", &["-r", MODULE]);
            pause(500);
        }
    }
    let mut notes = Vec::new();
    if stronger(r, runner, pause, &addr, &mut notes) {
        return Some(format!("wifi: {addr} did not answer after {attempts} reset(s); the stronger reset worked ({})", notes.join("; ")));
    }
    let after = describe(r, &addr);
    let kernel = kernel_lines(&klog(), &addr, 10);
    let kernel_text = if kernel.is_empty() { "no brcm lines in the kernel log".to_string() } else { kernel.join(" | ") };
    let mut line = format!(
        "wifi: {addr} still does not answer after {attempts} reset(s) and the stronger round ({}); before: {before}; after: {after}; kernel: {kernel_text}; a restart may bring it back",
        notes.join("; ")
    );
    let _ = std::fs::create_dir_all(&r.run);
    if let Err(e) = std::fs::write(report_path(r), &line) {
        line.push_str(&format!(" (the report could not be kept: {e})"));
    }
    Some(line)
}

/// Settings > Drivers: add the last recovery report to the Wi-Fi row that is not working.
pub fn add_report(rows: &mut [crate::known::Row], r: &Roots) {
    let Ok(text) = std::fs::read_to_string(report_path(r)) else { return };
    for row in rows.iter_mut().filter(|w| w.known.id == "mac-wifi-brcmfmac" && w.status != crate::known::Status::Working) {
        row.detail = format!("{} | last recovery: {}", row.detail, text.trim());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct Fake(RefCell<Vec<String>>, Option<PathBuf>);
    impl Runner for Fake {
        fn run(&self, program: &str, args: &[&str]) -> Result<(), String> {
            self.0.borrow_mut().push(format!("{program} {}", args.join(" ")));
            // a successful modprobe brings the interface up
            if let (Some(dir), "modprobe", Some(&"-b")) = (&self.1, program, args.first()) {
                let _ = std::fs::create_dir_all(dir.join("wlan0/wireless"));
            }
            Ok(())
        }
    }

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("iyakki-wifirecover-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("class/net")).unwrap();
        d
    }

    fn pci(root: &Path, addr: &str, vendor: &str, class: &str, driver: bool) {
        let p = root.join("bus/pci/devices").join(addr);
        std::fs::create_dir_all(&p).unwrap();
        std::fs::write(p.join("vendor"), format!("{vendor}\n")).unwrap();
        std::fs::write(p.join("class"), format!("{class}\n")).unwrap();
        if driver {
            std::fs::create_dir_all(p.join("driver")).unwrap();
        }
    }

    #[test]
    fn only_a_broadcom_network_chip_without_a_driver_and_without_an_interface_needs_a_reset() {
        let d = dir("needs");
        let r = Roots { sys: d.clone(), run: d.join("run") };
        assert_eq!(needs_recovery(&r), None, "no devices");
        pci(&d, "0000:02:00.0", "0x14e4", "0x028000", false);
        assert_eq!(needs_recovery(&r).as_deref(), Some("0000:02:00.0"));
        pci(&d, "0000:03:00.0", "0x8086", "0x028000", false);
        pci(&d, "0000:04:00.0", "0x14e4", "0x040000", false); // the camera: not a network chip
        assert_eq!(needs_recovery(&r).as_deref(), Some("0000:02:00.0"));
        std::fs::create_dir_all(d.join("bus/pci/devices/0000:02:00.0/driver")).unwrap();
        assert_eq!(needs_recovery(&r), None, "bound: nothing to do");
        std::fs::remove_dir_all(d.join("bus/pci/devices/0000:02:00.0/driver")).unwrap();
        std::fs::create_dir_all(d.join("class/net/wlan0/wireless")).unwrap();
        assert_eq!(needs_recovery(&r), None, "an interface exists");
    }

    #[test]
    fn the_reset_removes_rescans_loads_the_driver_and_stops_when_the_interface_appears() {
        let d = dir("recover");
        pci(&d, "0000:02:00.0", "0x14e4", "0x028000", false);
        let r = Roots { sys: d.clone(), run: d.join("run") };
        let fake = Fake(RefCell::new(Vec::new()), Some(d.join("class/net")));
        let line = recover(&r, &fake, &|_| {}, 3, &|| String::new()).expect("tried");
        assert!(line.contains("attempt 1") && line.contains("interface is there"), "{line}");
        assert_eq!(std::fs::read_to_string(d.join("bus/pci/devices/0000:02:00.0/remove")).unwrap(), "1");
        assert_eq!(std::fs::read_to_string(d.join("bus/pci/rescan")).unwrap(), "1");
        assert_eq!(fake.0.borrow().as_slice(), ["modprobe -b brcmfmac"]);
    }

    #[test]
    fn a_chip_that_stays_silent_is_tried_a_few_times_and_then_left_alone() {
        let d = dir("silent");
        pci(&d, "0000:02:00.0", "0x14e4", "0x028000", false);
        let r = Roots { sys: d.clone(), run: d.join("run") };
        let fake = Fake(RefCell::new(Vec::new()), None);
        let line = recover(&r, &fake, &|_| {}, 2, &|| String::new()).expect("tried");
        assert!(line.contains("still does not answer after 2"), "{line}");
        assert_eq!(fake.0.borrow().iter().filter(|c| c.starts_with("modprobe -b")).count(), 3, "two attempts and the stronger round");
        assert_eq!(recover(&Roots { sys: std::env::temp_dir().join("iyakki-wifirecover-none"), run: std::env::temp_dir().join("iyakki-wifirecover-none-run") }, &fake, &|_| {}, 2, &|| String::new()), None, "nothing to do on another machine");
    }
    const KLOG: &str = "[ 1.0] usb 1-1: new device\n[ 3.1] brcmfmac 0000:02:00.0: brcmf_chip_recognition: MMIO read failed\n[ 3.2] brcmfmac: brcmf_pcie_probe: failed 14e4:43a3\n[ 4.0] audio: ok";

    /// A made-up tree with the chip below a bridge (`devices/pci0000:00/0000:00:1d.0/0000:02:00.0`), linked from `bus/pci/devices`.
    fn tree(tag: &str, builtin: bool, bridge_files: &[&str], dev_files: &[&str]) -> (PathBuf, Roots) {
        let d = dir(tag);
        let real = d.join("devices/pci0000:00/0000:00:1d.0/0000:02:00.0");
        std::fs::create_dir_all(&real).unwrap();
        std::fs::create_dir_all(d.join("bus/pci/devices")).unwrap();
        std::os::unix::fs::symlink(&real, d.join("bus/pci/devices/0000:02:00.0")).unwrap();
        std::fs::write(real.join("vendor"), "0x14e4\n").unwrap();
        std::fs::write(real.join("class"), "0x028000\n").unwrap();
        std::fs::write(real.join("config"), [0xff, 0xff, 0xff, 0xff]).unwrap();
        std::fs::write(real.join("power_dummy"), "").unwrap();
        std::fs::create_dir_all(real.join("power")).unwrap();
        std::fs::write(real.join("power/runtime_status"), "active\n").unwrap();
        std::fs::write(real.join("power/control"), "auto\n").unwrap();
        std::fs::write(real.join("d3cold_allowed"), "1\n").unwrap();
        std::fs::write(real.join("reset_method"), "bus\n").unwrap();
        for f in dev_files {
            std::fs::write(real.join(f), "").unwrap();
        }
        let bridge = d.join("devices/pci0000:00/0000:00:1d.0");
        for f in bridge_files {
            std::fs::write(bridge.join(f), if *f == "config" { vec![0u8; 0x40] } else { vec![] }).unwrap();
        }
        if builtin {
            std::fs::create_dir_all(d.join("module/brcmfmac")).unwrap();
        } else {
            std::fs::create_dir_all(d.join("module/brcmfmac")).unwrap();
            std::fs::write(d.join("module/brcmfmac/initstate"), "live\n").unwrap();
        }
        let r = Roots { sys: d.clone(), run: d.join("run") };
        (d, r)
    }

    #[test]
    fn a_silent_chip_gets_the_stronger_round_in_order_and_the_log_line_carries_the_facts_and_the_kernel_lines() {
        let (d, r) = tree("strong", true, &["reset_subordinate", "reset"], &["reset"]);
        let fake = Fake(RefCell::new(Vec::new()), None);
        let line = recover(&r, &fake, &|_| {}, 2, &|| KLOG.to_string()).expect("tried");
        assert!(line.contains("still does not answer after 2 reset(s) and the stronger round"), "{line}");
        for step in ["step a: kept in D0", "step a2: function reset", "step b: bus reset of the parent bridge 0000:00:1d.0"] {
            assert!(line.contains(step), "{step} in {line}");
        }
        assert!(line.find("step a:") < line.find("step a2") && line.find("step a2") < line.find("step b"), "{line}");
        // the facts of the function and the kernel's own lines
        assert!(line.contains("config vendor ffff") && line.contains("runtime_status active") && line.contains("d3cold_allowed 0") && line.contains("parent bridge 0000:00:1d.0"), "{line}");
        assert!(line.contains("MMIO read failed") && line.contains("brcmf_pcie_probe: failed 14e4:43a3") && !line.contains("new device") && !line.contains("audio"), "{line}");
        // the power files were set, the bridge was reset through its own file, and the report is kept for Settings
        let dev = d.join("devices/pci0000:00/0000:00:1d.0/0000:02:00.0");
        assert_eq!(std::fs::read_to_string(dev.join("power/control")).unwrap(), "on");
        assert_eq!(std::fs::read_to_string(dev.join("d3cold_allowed")).unwrap(), "0");
        assert_eq!(std::fs::read_to_string(d.join("devices/pci0000:00/0000:00:1d.0/reset_subordinate")).unwrap(), "1");
        assert_eq!(std::fs::read_to_string(report_path(&r)).unwrap(), line);
        // a built-in driver: modprobe is never called
        assert!(fake.0.borrow().is_empty(), "{:?}", fake.0.borrow());
    }

    #[test]
    fn a_loadable_driver_keeps_modprobe_and_a_built_in_one_does_not() {
        let (_d, r) = tree("modprobe", false, &["reset"], &[]);
        assert!(!driver_is_builtin(&r));
        let fake = Fake(RefCell::new(Vec::new()), None);
        recover(&r, &fake, &|_| {}, 1, &String::new).unwrap();
        assert!(fake.0.borrow().iter().any(|c| c == "modprobe -b brcmfmac"));
        let (_d2, r2) = tree("builtin", true, &["reset"], &[]);
        assert!(driver_is_builtin(&r2));
    }

    #[test]
    fn the_stronger_round_stops_when_a_step_brings_the_interface_back() {
        let (d, r) = tree("stepb", true, &["reset_subordinate"], &[]);
        // the interface appears only after the bridge reset: the pause hook creates it once the bridge file was written
        let bridge = d.join("devices/pci0000:00/0000:00:1d.0/reset_subordinate");
        let net = d.join("class/net/wlan0/wireless");
        let fake = Fake(RefCell::new(Vec::new()), None);
        let line = recover(&r, &fake, &|_| if std::fs::read_to_string(&bridge).map(|t| t == "1").unwrap_or(false) { std::fs::create_dir_all(&net).unwrap() }, 1, &|| KLOG.to_string()).unwrap();
        assert!(line.contains("the stronger reset worked") && line.contains("step b worked"), "{line}");
        assert!(!report_path(&r).exists(), "no report when it worked");
    }

    #[test]
    fn without_a_bridge_reset_file_the_secondary_bus_reset_bit_is_set_and_cleared_through_config_space() {
        let (d, r) = tree("sbr", true, &["config"], &[]);
        let cfg = d.join("devices/pci0000:00/0000:00:1d.0/config");
        let seen = RefCell::new(Vec::new());
        let line = recover(&r, &Fake(RefCell::new(Vec::new()), None), &|_| seen.borrow_mut().push(std::fs::read(&cfg).unwrap()[0x3e]), 1, &|| KLOG.to_string()).unwrap();
        assert!(line.contains("step b: bus reset"), "{line}");
        assert!(seen.borrow().contains(&0x40), "the SBR bit was set while it waited");
        assert_eq!(std::fs::read(&cfg).unwrap()[0x3e], 0, "and cleared again");
        assert!(!line.contains("bridge reset failed"), "{line}");
    }

    #[test]
    fn a_failing_step_is_named_in_the_line_never_silent() {
        let (d, r) = tree("fail", true, &[], &[]); // no reset files and no config on the bridge
        let _ = d;
        let line = recover(&r, &Fake(RefCell::new(Vec::new()), None), &|_| {}, 1, &String::new).unwrap();
        assert!(line.contains("bridge reset failed (bridge control"), "{line}");
        assert!(line.contains("no brcm lines in the kernel log"), "{line}");
    }

    #[test]
    fn kernel_lines_keep_only_the_chip_and_the_last_ten() {
        let log: String = (0..30).map(|i| format!("[{i}] brcmfmac line {i}\n[{i}] usb noise\n")).collect();
        let v = kernel_lines(&log, "0000:02:00.0", 10);
        assert_eq!(v.len(), 10);
        assert!(v[9].contains("line 29") && v[0].contains("line 20"));
        assert!(kernel_lines("x 0000:02:00.0 y\nnothing", "0000:02:00.0", 10).len() == 1);
        assert!(kernel_lines(&"brcm ".repeat(100), "a", 1)[0].chars().count() == 200);
    }

    #[test]
    fn the_report_reaches_the_wifi_row_of_settings_drivers() {
        let (_d, r) = tree("report", true, &[], &[]);
        std::fs::create_dir_all(&r.run).unwrap();
        std::fs::write(report_path(&r), "wifi: gave up; kernel: MMIO read failed\n").unwrap();
        let mut rows = vec![crate::known::Row { known: crate::known::by_id("mac-wifi-brcmfmac").unwrap(), status: crate::known::Status::NoDriver, devices: vec![], installed: true, detail: "no driver is bound to it".into() }];
        add_report(&mut rows, &r);
        assert!(rows[0].detail.starts_with("no driver is bound to it | last recovery: wifi: gave up") && rows[0].detail.contains("MMIO read failed"));
        rows[0].status = crate::known::Status::Working;
        rows[0].detail = "ok".into();
        add_report(&mut rows, &r);
        assert_eq!(rows[0].detail, "ok", "a working row is left alone");
    }
}
