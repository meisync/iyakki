//! The read-only touch probe of developer mode (`iyakki dev touch probe`, KI-4045): what a touch panel really sends, seen by the core
//! (root), so a person without root access can still tell WHERE a silent panel is silent.
//!
//! Three layers can be silent, and each one has a different cure: the panel sends no report at all (bus, interrupt, power, firmware), the
//! report arrives at `hidraw` but the kernel makes no input event of it (driver unbound, node grabbed or inhibited), or the report arrives on
//! the mouse-like interface only (the controller is in mouse mode, KI-077). The probe counts all of them side by side for a few seconds.
//!
//! Read only: it opens `/dev/hidrawN` and `/dev/input/eventN` for reading (never grabbing, never writing), asks the device two feature
//! reports (Device Mode, Contact Count Maximum) with `HIDIOCGFEATURE` (a GET_REPORT request: it reads, it never sets), and rebinds nothing.
//! The feature reads come AFTER the counting so they cannot cause the reports they would be blamed for. Of the reports it keeps only the
//! first bytes of the first five, as hex. It runs on its own thread with a hard timeout so a stuck bus read can never block the core
//! ([`probe_bounded`]). All kernel paths are read through [`Roots`], so tests use a made-up tree.
//!
//! For a panel on I2C that answers but never signals (the HP Pavilion 16, 2026-12-06) three more things are read, all reads again: the
//! LEVEL of the panel's interrupt line several times during the window (the kernel's own list of GPIO lines in debugfs), so "the panel
//! never asks" can be told from "the panel asks and the interrupt is lost"; ONE input report asked in the middle of the window
//! (`HIDIOCGINPUT`, a GET_REPORT request), so what the panel would say when asked is seen; and what the firmware's ACPI tables declare
//! for the panel's device (its methods, GPIO and I2C connections: [`crate::acpiscan`]), so a reset or enable line the kernel does not
//! drive shows up. Debugfs is read only when it is already mounted; nothing is mounted, exported or written.

use serde::Serialize;
use std::collections::BTreeSet;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Seconds counted when none is asked for, and the most that can be asked.
pub const DEFAULT_SECS: u64 = 10;
pub const MAX_SECS: u64 = 30;
/// How many reports are shown as hex, and how many bytes of each.
pub const SHOWN_REPORTS: usize = 5;
pub const SHOWN_BYTES: usize = 16;
/// Reads taken from one node per turn of the loop, so a flood on one node cannot starve the others or the clock.
const DRAIN: usize = 256;

const ABS_MT_POSITION_X: u32 = 0x35;
const EV_SYN: u16 = 0;

/// Where the kernel's files are (the real machine, or a made-up tree).
#[derive(Clone)]
pub struct Roots {
    pub sys: PathBuf,
    pub dev: PathBuf,
    /// Where `interrupts` lives (`/proc`).
    pub proc: PathBuf,
    /// Opens a device node for reading, without blocking.
    pub open: Arc<OpenFn>,
}

/// Opens a node for reading.
pub type OpenFn = dyn Fn(&Path) -> io::Result<OwnedFd> + Send + Sync;

impl Roots {
    pub fn real() -> Roots {
        Roots { sys: "/sys".into(), dev: "/dev".into(), proc: "/proc".into(), open: Arc::new(open_read_nonblock) }
    }
}

/// `open(2)` with read only, no blocking, close on exec: never a write, never a grab.
pub fn open_read_nonblock(p: &Path) -> io::Result<OwnedFd> {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(p.as_os_str().as_bytes()).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    // SAFETY: `c` is a valid NUL-terminated path; the flags are plain integers.
    let fd = unsafe { libc::open(c.as_ptr(), libc::O_RDONLY | libc::O_NONBLOCK | libc::O_CLOEXEC) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `fd` was just returned by `open` and is owned by nobody else.
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

/// Reads a feature report: (the `hidraw` node, report id, buffer length) gives the bytes the kernel filled (the first is the report id when it
/// is not 0).
pub type FeatureFn = dyn Fn(&Path, u8, usize) -> io::Result<Vec<u8>> + Send + Sync;

/// `HIDIOCGFEATURE(len)` on a node opened for reading: the GET_REPORT request of the feature report `id`. A read of the device's state, never a set.
pub fn get_feature_real(node: &Path, id: u8, len: usize) -> io::Result<Vec<u8>> {
    let fd = open_read_nonblock(node)?;
    let mut buf = vec![0u8; len.max(2)];
    buf[0] = id;
    // _IOC(_IOC_READ | _IOC_WRITE, 'H', 0x07, len)
    let req = (3u64 << 30) | ((buf.len() as u64) << 16) | (0x48u64 << 8) | 0x07;
    // SAFETY: the kernel writes at most `buf.len()` bytes into `buf`, which is exactly the length encoded in the request.
    let n = unsafe { libc::ioctl(fd.as_raw_fd(), req as _, buf.as_mut_ptr()) };
    if n < 0 {
        return Err(io::Error::last_os_error());
    }
    buf.truncate(n as usize);
    Ok(buf)
}

/// What the HID report descriptor says.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct DescInfo {
    pub bytes: usize,
    /// Top-level collections as `page:usage` in hex (`0d:04` is a touch screen, `01:02` a mouse).
    pub applications: Vec<String>,
    /// Every usage page the descriptor uses, hex, sorted.
    pub pages: Vec<String>,
    /// Finger collections (usage `0d:22`): the contacts one report holds.
    pub fingers: usize,
    pub touch: bool,
    pub pointer: bool,
    pub device_mode_id: Option<u8>,
    pub contact_max_id: Option<u8>,
    pub input_ids: Vec<u8>,
}

/// One feature report asked for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Feature {
    pub name: String,
    pub id: u8,
    /// The bytes after the report id.
    pub value: Option<Vec<u8>>,
    pub error: Option<String>,
}

/// One input node of a HID device.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct EvNode {
    pub node: String,
    pub name: String,
    pub multitouch: bool,
    pub inhibited: Option<bool>,
    /// Events other than the sync marks counted in the probe time.
    pub events: u64,
    pub opened: bool,
    pub error: Option<String>,
}

/// The interrupt of a panel's I2C client in `/proc/interrupts`, counted before and after the window.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Irq {
    pub name: String,
    pub before: u64,
    pub after: u64,
}

/// The interrupt line of an I2C panel as the kernel lists it, and its level as sampled during the window.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Line {
    /// The interrupt's number, the chip it hangs on (`intel-gpio`) and its number there (the GPIO's offset in the chip), from `/proc/interrupts`.
    pub irq: u32,
    pub chip: String,
    pub hwirq: String,
    /// `level` or `edge` (`/sys/kernel/irq/N/type`).
    pub trigger: Option<String>,
    /// The line asks for attention when it is low.
    pub active_low: Option<bool>,
    /// How often the line was read high and low during the window.
    pub high: u32,
    pub low: u32,
    /// Why no level could be read (not a GPIO line, no debugfs).
    pub note: Option<String>,
}

impl Line {
    /// (samples at the asking level, samples at the idle level); `None` when it is not known which level asks.
    pub fn asking_idle(&self) -> Option<(u32, u32)> {
        self.active_low.map(|low| if low { (self.low, self.high) } else { (self.high, self.low) })
    }
}

/// What the probe adds for an I2C panel (see the module text).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Extra {
    pub line: Option<Line>,
    /// The input report(s) asked once in the middle of the window.
    pub polled: Vec<Feature>,
    /// The firmware's ACPI block of the device, as lines.
    pub acpi: Vec<String>,
}

/// One `hidraw` node: a touch interface, or the mouse-like interface of the same USB device.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct HidNode {
    pub node: String,
    pub hid_id: String,
    pub name: String,
    /// `I2C`, `USB` or `other`.
    pub bus: String,
    pub driver: Option<String>,
    /// `multi-touch` or `mouse-like`.
    pub role: String,
    pub desc: DescInfo,
    pub power: Option<String>,
    pub opened: bool,
    pub error: Option<String>,
    pub reports: u64,
    pub first: Vec<String>,
    pub features: Vec<Feature>,
    pub evdev: Vec<EvNode>,
    pub irq: Option<Irq>,
    pub extra: Extra,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Report {
    pub seconds: u64,
    pub timed_out: bool,
    pub hid: Vec<HidNode>,
    /// Multi-touch input nodes that no hidraw node leads to.
    pub other_evdev: Vec<EvNode>,
    pub verdict: String,
    pub lines: Vec<String>,
}

/// The seconds to count: 10 when none is given, at least 1, at most 30.
pub fn clamp_secs(asked: Option<u64>) -> u64 {
    asked.map_or(DEFAULT_SECS, |n| n.clamp(1, MAX_SECS))
}

fn page_text(p: u16) -> String {
    if p > 0xff { format!("{p:04x}") } else { format!("{p:02x}") }
}

/// Walks a HID report descriptor (short items only; a damaged one just ends the walk).
pub fn parse_descriptor(d: &[u8]) -> DescInfo {
    let mut info = DescInfo { bytes: d.len(), ..Default::default() };
    let (mut page, mut report_id) = (0u16, 0u8);
    let mut usages: Vec<(u16, u16)> = Vec::new();
    let mut stack: Vec<(u16, u16)> = Vec::new();
    let mut pages: BTreeSet<u16> = BTreeSet::new();
    let mut i = 0usize;
    while i < d.len() {
        let b = d[i];
        if b == 0xFE {
            // a long item: its data size is the next byte
            let n = d.get(i + 1).copied().unwrap_or(0) as usize;
            i += 3 + n;
            continue;
        }
        let size = if b & 3 == 3 { 4 } else { (b & 3) as usize };
        let (typ, tag) = ((b >> 2) & 3, b >> 4);
        if i + 1 + size > d.len() {
            break;
        }
        let mut val: u32 = 0;
        for k in 0..size {
            val |= (d[i + 1 + k] as u32) << (8 * k);
        }
        i += 1 + size;
        match (typ, tag) {
            (1, 0) => {
                page = val as u16;
                pages.insert(page);
            }
            (1, 8) => report_id = val as u8,
            (2, 0) => usages.push(if size == 4 { ((val >> 16) as u16, val as u16) } else { (page, val as u16) }),
            (0, 0xA) => {
                let u = usages.last().copied().unwrap_or((page, 0));
                if stack.is_empty() {
                    info.applications.push(format!("{}:{:02x}", page_text(u.0), u.1));
                    info.touch |= u.0 == 0x0D && (u.1 == 0x04 || u.1 == 0x05);
                    info.pointer |= u.0 == 0x01 && (u.1 == 0x01 || u.1 == 0x02);
                } else if u == (0x0D, 0x22) {
                    info.fingers += 1;
                }
                stack.push(u);
                usages.clear();
            }
            (0, 0xC) => {
                stack.pop();
                usages.clear();
            }
            (0, 8) => {
                if !info.input_ids.contains(&report_id) {
                    info.input_ids.push(report_id);
                }
                usages.clear();
            }
            (0, 0xB) => {
                for u in &usages {
                    if *u == (0x0D, 0x52) {
                        info.device_mode_id = Some(report_id);
                    } else if *u == (0x0D, 0x55) {
                        info.contact_max_id = Some(report_id);
                    }
                }
                usages.clear();
            }
            (0, 9) => usages.clear(),
            _ => {}
        }
    }
    info.pages = pages.into_iter().map(page_text).collect();
    info
}

// ------------------------------------------------------------------ what is there

fn read_text(p: &Path) -> Option<String> {
    std::fs::read_to_string(p).ok().map(|s| s.trim().to_string())
}

fn list(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir).map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
    v.sort();
    v
}

fn numbered(name: &str, prefix: &str) -> bool {
    name.strip_prefix(prefix).is_some_and(|r| !r.is_empty() && r.bytes().all(|c| c.is_ascii_digit()))
}

/// `HID_ID=0018:000004F3:000042B4` becomes `("I2C", "0018:04F3:42B4")`.
fn parse_hid_id(uevent: &str) -> (String, String) {
    let id = uevent.lines().find_map(|l| l.strip_prefix("HID_ID=")).unwrap_or("");
    let parts: Vec<&str> = id.split(':').collect();
    if parts.len() != 3 {
        return ("other".into(), id.to_string());
    }
    let tail = |s: &str| s[s.len().saturating_sub(4)..].to_ascii_uppercase();
    let bus = match parts[0].to_ascii_lowercase().trim_start_matches('0') {
        "18" => "I2C",
        "3" => "USB",
        _ => "other",
    };
    (bus.to_string(), format!("{}:{}:{}", parts[0].to_ascii_uppercase(), tail(parts[1]), tail(parts[2])))
}

fn evnode(dir: &Path, input: &str, node: &str) -> EvNode {
    let abs = read_text(&dir.join(input).join("capabilities/abs")).unwrap_or_default();
    EvNode {
        node: node.to_string(),
        name: read_text(&dir.join(input).join("name")).unwrap_or_default(),
        multitouch: crate::touchrecover::cap_bit(&abs, ABS_MT_POSITION_X),
        inhibited: read_text(&dir.join(input).join("inhibited")).map(|s| s == "1"),
        events: 0,
        opened: false,
        error: None,
    }
}

struct Cand {
    node: String,
    dev_dir: PathBuf,
    desc: DescInfo,
    group: Option<PathBuf>,
}

/// The USB device a HID device hangs on (`.../1-5/1-5:1.0/0003:...`): the two interfaces of one monitor share it.
fn usb_group(dev_dir: &Path) -> Option<PathBuf> {
    let real = std::fs::canonicalize(dev_dir).ok()?;
    let g = real.parent()?.parent()?;
    crate::touchrecover::is_usb_device_name(&g.file_name()?.to_string_lossy()).then(|| g.to_path_buf())
}

fn candidates(roots: &Roots) -> Vec<Cand> {
    let base = roots.sys.join("class/hidraw");
    let mut out = Vec::new();
    for n in list(&base).into_iter().filter(|n| numbered(n, "hidraw")) {
        let dev_dir = base.join(&n).join("device");
        let Ok(raw) = std::fs::read(dev_dir.join("report_descriptor")) else { continue };
        out.push(Cand { group: usb_group(&dev_dir), node: n, dev_dir, desc: parse_descriptor(&raw) });
    }
    out
}

fn build_nodes(roots: &Roots) -> (Vec<HidNode>, Vec<EvNode>) {
    let cands = candidates(roots);
    let touch_groups: Vec<&PathBuf> = cands.iter().filter(|c| c.desc.touch).filter_map(|c| c.group.as_ref()).collect();
    let mut hid = Vec::new();
    let mut covered: BTreeSet<String> = BTreeSet::new();
    for c in &cands {
        let role = if c.desc.touch {
            "multi-touch"
        } else if c.desc.pointer && c.group.as_ref().is_some_and(|g| touch_groups.contains(&g)) {
            "mouse-like"
        } else {
            continue;
        };
        let uevent = read_text(&c.dev_dir.join("uevent")).unwrap_or_default();
        let (bus, hid_id) = parse_hid_id(&uevent);
        let mut evdev = Vec::new();
        for input in list(&c.dev_dir.join("input")).into_iter().filter(|n| numbered(n, "input")) {
            for ev in list(&c.dev_dir.join("input").join(&input)).into_iter().filter(|n| numbered(n, "event")) {
                covered.insert(ev.clone());
                evdev.push(evnode(&c.dev_dir.join("input"), &input, &ev));
            }
        }
        let real = std::fs::canonicalize(&c.dev_dir).unwrap_or_else(|_| c.dev_dir.clone());
        let parent = real.parent().map(Path::to_path_buf);
        let features = [("Device Mode", c.desc.device_mode_id), ("Contact Count Maximum", c.desc.contact_max_id)]
            .into_iter()
            .filter(|_| role == "multi-touch")
            .filter_map(|(name, id)| id.map(|id| Feature { name: name.to_string(), id, value: None, error: Some("not asked".into()) }))
            .collect();
        hid.push(HidNode {
            node: c.node.clone(),
            hid_id,
            name: uevent.lines().find_map(|l| l.strip_prefix("HID_NAME=")).unwrap_or("").to_string(),
            bus,
            driver: std::fs::read_link(c.dev_dir.join("driver")).ok().and_then(|d| d.file_name().map(|f| f.to_string_lossy().into_owned())),
            role: role.into(),
            desc: c.desc.clone(),
            power: parent.as_ref().and_then(|p| read_text(&p.join("power/runtime_status"))),
            opened: false,
            error: None,
            reports: 0,
            first: Vec::new(),
            features,
            evdev,
            irq: None,
            extra: Extra::default(),
        });
    }
    // multi-touch input nodes that no hidraw node leads to
    let mut other = Vec::new();
    let inputs = roots.sys.join("class/input");
    for input in list(&inputs).into_iter().filter(|n| numbered(n, "input")) {
        for ev in list(&inputs.join(&input)).into_iter().filter(|n| numbered(n, "event")) {
            let e = evnode(&inputs, &input, &ev);
            if e.multitouch && !covered.contains(&ev) {
                other.push(e);
            }
        }
    }
    (hid, other)
}

/// The summed count of every `/proc/interrupts` line that names `key` (`None`: no such line).
fn irq_count(roots: &Roots, key: &str) -> Option<u64> {
    let text = std::fs::read_to_string(roots.proc.join("interrupts")).ok()?;
    let mut found = None;
    for l in text.lines().filter(|l| l.contains(key)) {
        let sum: u64 = l.split_once(':')?.1.split_whitespace().map_while(|t| t.parse::<u64>().ok()).sum();
        found = Some(found.unwrap_or(0) + sum);
    }
    found
}

/// The client name the interrupt is listed under: the I2C client directory above the HID device, `i2c-ELAN2513:00`.
fn irq_key(roots: &Roots, node: &str) -> Option<String> {
    let dev = roots.sys.join("class/hidraw").join(node).join("device");
    let real = std::fs::canonicalize(dev).ok()?;
    let n = real.parent()?.file_name()?.to_string_lossy().into_owned();
    n.contains(':').then_some(n).map(|n| n.strip_prefix("i2c-").map(str::to_string).unwrap_or(n))
}

/// The line `/proc/interrupts` lists for `key`: its number, chip and number on the chip; the trigger from `/sys/kernel/irq`.
fn irq_line(roots: &Roots, key: &str) -> Option<Line> {
    let text = std::fs::read_to_string(roots.proc.join("interrupts")).ok()?;
    let l = text.lines().find(|l| l.split_whitespace().last().is_some_and(|t| t == key || t.strip_prefix("i2c-") == Some(key)))?;
    let (num, rest) = l.split_once(':')?;
    let irq: u32 = num.trim().parse().ok()?;
    let words: Vec<&str> = rest.split_whitespace().skip_while(|t| t.parse::<u64>().is_ok()).collect();
    let (chip, hwirq) = (words.first()?.to_string(), words.get(1).filter(|_| words.len() >= 3).map(|s| s.to_string()).unwrap_or_default());
    let trigger = read_text(&roots.sys.join("kernel/irq").join(irq.to_string()).join("type"));
    Some(Line { irq, chip, hwirq, trigger, ..Default::default() })
}

/// The level of the GPIO line with offset `offset` in its chip, from the kernel's list of the lines in use (debugfs `gpio`):
/// (it reads high, it is active low). `None`: not listed.
///
/// ```text
/// gpiochip0: GPIOs 512-974, parent: platform/INTC1083:00, INTC1083:00:
///  gpio-651 (                    |interrupt           ) in  hi IRQ ACTIVE LOW
/// ```
pub fn gpio_level(text: &str, offset: u32) -> Option<(bool, bool)> {
    let mut base: Option<u32> = None;
    for l in text.lines() {
        if let Some(r) = l.strip_prefix("gpiochip") {
            base = r.split_once("GPIOs ").and_then(|x| x.1.split('-').next()).and_then(|b| b.trim().parse().ok());
            continue;
        }
        let Some(r) = l.trim_start().strip_prefix("gpio-") else { continue };
        let n: Option<u32> = r.split(|c: char| !c.is_ascii_digit()).next().and_then(|d| d.parse().ok());
        if n.zip(base).is_none_or(|(n, b)| n.checked_sub(b) != Some(offset)) {
            continue;
        }
        let after = r.rsplit_once(')')?.1;
        let mut w = after.split_whitespace();
        let (_dir, level) = (w.next()?, w.next()?);
        let high = match level {
            "hi" => true,
            "lo" => false,
            _ => return None,
        };
        return Some((high, after.contains("ACTIVE LOW")));
    }
    None
}

/// Read the line's level once and count it (nothing when the line is no GPIO line or the kernel's list cannot be read: said in `note`).
fn sample_line(roots: &Roots, line: &mut Line) {
    let Ok(offset) = line.hwirq.parse::<u32>() else {
        line.note = Some(format!("the interrupt hangs on {} (not a GPIO line): it has no level this probe can read", line.chip));
        return;
    };
    let file = roots.sys.join("kernel/debug/gpio");
    match std::fs::read_to_string(&file) {
        Err(e) => line.note = Some(format!("{}: {e} (the kernel's debug files are not mounted or not readable)", file.display())),
        Ok(text) => match gpio_level(&text, offset) {
            None => line.note = Some(format!("{} does not list line {offset} of a GPIO chip", file.display())),
            Some((high, active_low)) => {
                line.note = None;
                line.active_low = Some(active_low);
                if high {
                    line.high += 1;
                } else {
                    line.low += 1;
                }
            }
        },
    }
}

/// How often the line's level is read during the window.
const SAMPLE_EVERY: Duration = Duration::from_millis(200);

/// `HIDIOCGINPUT(len)` on a node opened for reading: the GET_REPORT request of the input report `id`. A read of the device's state, never a set.
pub fn get_input_real(node: &Path, id: u8, len: usize) -> io::Result<Vec<u8>> {
    let fd = open_read_nonblock(node)?;
    let mut buf = vec![0u8; len.max(2)];
    buf[0] = id;
    // _IOC(_IOC_READ | _IOC_WRITE, 'H', 0x0A, len)
    let req = (3u64 << 30) | ((buf.len() as u64) << 16) | (0x48u64 << 8) | 0x0A;
    // SAFETY: the kernel writes at most `buf.len()` bytes into `buf`, which is exactly the length encoded in the request.
    let n = unsafe { libc::ioctl(fd.as_raw_fd(), req as _, buf.as_mut_ptr()) };
    if n < 0 {
        return Err(io::Error::last_os_error());
    }
    buf.truncate(n as usize);
    Ok(buf)
}

// ------------------------------------------------------------------ counting

struct Live {
    fd: OwnedFd,
    /// `Ok((hid index, None))` for a hidraw node, `(hid index, Some(ev index))` for an input node, `(usize::MAX, Some(i))` for the others.
    at: (usize, Option<usize>),
}

fn hex(b: &[u8]) -> String {
    b.iter().take(SHOWN_BYTES).map(|x| format!("{x:02x}")).collect::<Vec<_>>().join(" ")
}

/// One evdev record as the Linux kernel writes it on a 64-bit system (`struct input_event`: a 16-byte time, then type, code, value). Written out here so
/// this module also compiles on macOS, where `libc::input_event` does not exist (the build hosts that are Macs check the crates that depend on it).
#[repr(C)]
#[derive(Clone, Copy)]
struct InputEvent {
    _sec: i64,
    _usec: i64,
    kind: u16,
    _code: u16,
    _value: i32,
}

// On a 64-bit Linux the own record and the kernel's are the same size (checked when compiled there; macOS has no `libc::input_event`).
#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
const _: () = assert!(std::mem::size_of::<InputEvent>() == std::mem::size_of::<libc::input_event>());

fn drain(l: &Live, hid: &mut [HidNode], other: &mut [EvNode]) -> bool {
    let fd: RawFd = l.fd.as_raw_fd();
    let ev_size = std::mem::size_of::<InputEvent>();
    let mut buf = vec![0u8; ev_size * 64];
    for _ in 0..DRAIN {
        // SAFETY: reads at most `buf.len()` bytes into `buf` from a descriptor `l` owns.
        let n = unsafe { libc::read(fd, buf.as_mut_ptr().cast(), if l.at.1.is_some() { buf.len() } else { 4096.min(buf.len()) }) };
        if n < 0 {
            return io::Error::last_os_error().kind() == io::ErrorKind::WouldBlock;
        }
        if n == 0 {
            return false;
        }
        let n = n as usize;
        match l.at {
            (h, None) => {
                let node = &mut hid[h];
                node.reports += 1;
                if node.first.len() < SHOWN_REPORTS {
                    node.first.push(hex(&buf[..n]));
                }
            }
            (h, Some(e)) => {
                let target = if h == usize::MAX { &mut other[e] } else { &mut hid[h].evdev[e] };
                for chunk in buf[..n].chunks_exact(ev_size) {
                    // SAFETY: `chunk` holds exactly one `input_event` worth of bytes; the read is unaligned.
                    let ev: InputEvent = unsafe { std::ptr::read_unaligned(chunk.as_ptr().cast()) };
                    if ev.kind != EV_SYN {
                        target.events += 1;
                    }
                }
            }
        }
    }
    true
}

/// Counts for `window` on this thread.
pub fn probe(roots: &Roots, feature: &FeatureFn, window: Duration) -> Report {
    probe_with(roots, feature, None, window)
}

/// [`probe`], and with `input` one input report of each I2C multi-touch panel is asked once in the middle of the window.
pub fn probe_with(roots: &Roots, feature: &FeatureFn, input: Option<&FeatureFn>, window: Duration) -> Report {
    let (mut hid, mut other) = build_nodes(roots);
    // the interrupt counts before the window (before anything is opened)
    let keys: Vec<Option<String>> = hid.iter().map(|h| if h.bus == "I2C" { irq_key(roots, &h.node) } else { None }).collect();
    let before: Vec<Option<u64>> = keys.iter().map(|k| k.as_ref().and_then(|k| irq_count(roots, k))).collect();
    // the interrupt line of each I2C panel, its level read now, every [`SAMPLE_EVERY`] and once more at the end
    for (h, node) in hid.iter_mut().enumerate() {
        node.extra.line = keys[h].as_ref().and_then(|k| irq_line(roots, k));
    }
    let sample = |hid: &mut [HidNode]| {
        for l in hid.iter_mut().filter_map(|n| n.extra.line.as_mut()) {
            sample_line(roots, l);
        }
    };
    sample(&mut hid);
    let (started, mut next_sample, mut asked) = (Instant::now(), Instant::now() + SAMPLE_EVERY, false);
    let mut live: Vec<Live> = Vec::new();
    for (h, node) in hid.iter_mut().enumerate() {
        match (roots.open)(&roots.dev.join(&node.node)) {
            Ok(fd) => {
                node.opened = true;
                live.push(Live { fd, at: (h, None) });
            }
            Err(e) => node.error = Some(e.to_string()),
        }
        for e in 0..node.evdev.len() {
            match (roots.open)(&roots.dev.join("input").join(&node.evdev[e].node)) {
                Ok(fd) => {
                    node.evdev[e].opened = true;
                    live.push(Live { fd, at: (h, Some(e)) });
                }
                Err(err) => node.evdev[e].error = Some(err.to_string()),
            }
        }
    }
    for (i, e) in other.iter_mut().enumerate() {
        match (roots.open)(&roots.dev.join("input").join(&e.node)) {
            Ok(fd) => {
                e.opened = true;
                live.push(Live { fd, at: (usize::MAX, Some(i)) });
            }
            Err(err) => e.error = Some(err.to_string()),
        }
    }
    let deadline = Instant::now() + window;
    while !live.is_empty() {
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        if now >= next_sample {
            next_sample = now + SAMPLE_EVERY;
            sample(&mut hid);
        }
        // one input report asked, in the middle of the window (what the panel says when it is asked instead of signalling)
        if let (Some(ask), false, true) = (input, asked, now.duration_since(started) >= window / 2) {
            asked = true;
            for node in hid.iter_mut().filter(|n| n.bus == "I2C" && n.role == "multi-touch") {
                let Some(&id) = node.desc.input_ids.first() else { continue };
                let (value, error) = match ask(&roots.dev.join(&node.node), id, 64) {
                    Ok(d) => (Some(if id != 0 && !d.is_empty() { d[1..].to_vec() } else { d }), None),
                    Err(e) => (None, Some(e.to_string())),
                };
                node.extra.polled.push(Feature { name: "input report".into(), id, value, error });
            }
        }
        let ms = (deadline - now).as_millis().clamp(1, 100) as i32;
        let mut fds: Vec<libc::pollfd> = live.iter().map(|l| libc::pollfd { fd: l.fd.as_raw_fd(), events: libc::POLLIN, revents: 0 }).collect();
        // SAFETY: `fds` is a valid array of `pollfd` for the duration of the call.
        unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, ms) };
        let mut dead = Vec::new();
        for (i, p) in fds.iter().enumerate() {
            if p.revents & (libc::POLLIN | libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 && !drain(&live[i], &mut hid, &mut other) {
                dead.push(i);
            }
        }
        for i in dead.into_iter().rev() {
            live.remove(i);
        }
    }
    drop(live);
    sample(&mut hid);
    // what the firmware declares for each I2C panel (read after the counting; the tables are read once)
    let mut tables: Option<Result<Vec<(String, Vec<u8>)>, String>> = None;
    for node in hid.iter_mut().filter(|n| n.bus == "I2C") {
        let client = std::fs::canonicalize(roots.sys.join("class/hidraw").join(&node.node).join("device")).ok().and_then(|d| d.parent().map(Path::to_path_buf));
        let Some(path) = client.and_then(|c| read_text(&c.join("firmware_node/path"))) else { continue };
        node.extra.acpi = match tables.get_or_insert_with(|| crate::acpiscan::read_tables(&roots.sys)) {
            Ok(t) => crate::acpiscan::lines(&path, t),
            Err(e) => vec![format!("ACPI {path}: the ACPI tables could not be read: {e}")],
        };
    }
    // the interrupt counts after it, and the two feature reports (after the counting: asking must not cause what is counted)
    for (h, node) in hid.iter_mut().enumerate() {
        if let (Some(k), Some(b)) = (&keys[h], before[h]) {
            node.irq = Some(Irq { name: k.clone(), before: b, after: irq_count(roots, k).unwrap_or(b) });
        }
        let devpath = roots.dev.join(&node.node);
        for f in &mut node.features {
            match feature(&devpath, f.id, 8) {
                Ok(d) => {
                    f.value = Some(if f.id != 0 && !d.is_empty() { d[1..].to_vec() } else { d });
                    f.error = None;
                }
                Err(e) => f.error = Some(e.to_string()),
            }
        }
    }
    let mut r = Report { seconds: window.as_secs(), timed_out: false, hid, other_evdev: other, verdict: String::new(), lines: Vec::new() };
    r.verdict = verdict(&r);
    r.lines = lines(&r);
    r
}

/// [`probe`] on its own thread; when it has not answered after `hard`, the answer is a report that says so and the thread is left to end by itself.
pub fn probe_bounded(roots: Roots, feature: Arc<FeatureFn>, secs: u64, hard: Duration) -> Report {
    probe_bounded_with(roots, feature, None, secs, hard)
}

/// [`probe_bounded`] with the way to ask one input report (see [`probe_with`]).
pub fn probe_bounded_with(roots: Roots, feature: Arc<FeatureFn>, input: Option<Arc<FeatureFn>>, secs: u64, hard: Duration) -> Report {
    let (tx, rx) = std::sync::mpsc::channel();
    let started = std::thread::Builder::new().name("touch-probe".into()).spawn(move || {
        let _ = tx.send(probe_with(&roots, feature.as_ref(), input.as_deref(), Duration::from_secs(secs)));
    });
    let timed_out = |why: &str| {
        let mut r = Report { seconds: secs, timed_out: true, ..Default::default() };
        r.verdict = verdict(&r);
        r.lines = vec![why.to_string()];
        r
    };
    match started {
        Err(e) => timed_out(&format!("the probe thread could not start: {e}")),
        Ok(_) => rx.recv_timeout(hard).unwrap_or_else(|_| timed_out("the probe did not answer in time; its thread is left to end by itself")),
    }
}

/// The real machine, with the hard limit `secs + 8`.
pub fn probe_real(secs: u64) -> Report {
    probe_bounded_with(Roots::real(), Arc::new(get_feature_real), Some(Arc::new(get_input_real)), secs, Duration::from_secs(secs + 8))
}

// ------------------------------------------------------------------ words

fn mt_sums(r: &Report) -> (u64, u64, u64, bool) {
    let mut reports = 0;
    let mut events = r.other_evdev.iter().map(|e| e.events).sum::<u64>();
    let mut pointer = 0;
    let mut any_open = r.other_evdev.iter().any(|e| e.opened);
    for h in &r.hid {
        if h.role == "multi-touch" {
            reports += h.reports;
            events += h.evdev.iter().filter(|e| e.multitouch || e.events > 0).map(|e| e.events).sum::<u64>();
            any_open |= h.opened || h.evdev.iter().any(|e| e.opened);
        } else {
            pointer += h.reports + h.evdev.iter().map(|e| e.events).sum::<u64>();
        }
    }
    (reports, events, pointer, any_open)
}

/// The plain-words verdict of a finished report.
pub fn verdict(r: &Report) -> String {
    if r.timed_out {
        return "The probe did not finish in time: a read of the device is stuck (the bus or the panel may be hung), so nothing can be said about the reports. Look at the kernel log for I2C or HID errors.".into();
    }
    if r.hid.is_empty() && r.other_evdev.is_empty() {
        return "No touch device is listed: no hidraw node with a touch-screen descriptor and no multi-touch input node. The kernel has no driver bound to the panel (see `iyakki dev dmesg --grep i2c`).".into();
    }
    let (reports, events, pointer, any_open) = mt_sums(r);
    let secs = r.seconds;
    if !any_open {
        let why = r.hid.iter().find_map(|h| h.error.clone()).or_else(|| r.other_evdev.iter().find_map(|e| e.error.clone())).unwrap_or_default();
        return format!("The touch nodes could not be opened by the core ({why}), so nothing was counted.");
    }
    let touched = " (a screen that nobody touched during the probe looks the same: run it again and touch the screen the whole time)";
    if reports > 0 && events > 0 {
        return format!("Reports arrive and the kernel turns them into events ({reports} reports at hidraw, {events} events at evdev in {secs} s): the panel and its driver work; if the screen still does nothing, look above the kernel (which display the shell maps it to).");
    }
    if reports > 0 {
        let inhibited = r.hid.iter().flat_map(|h| &h.evdev).any(|e| e.inhibited == Some(true));
        let why = if inhibited { "the input node is inhibited (its `inhibited` file says 1)" } else { "the driver is not hid-multitouch for this panel, or another program grabbed the input node" };
        return format!("Reports arrive at hidraw but evdev stays empty ({reports} reports, 0 events in {secs} s): the panel talks, the kernel does not turn its reports into input events: {why}.");
    }
    if events > 0 {
        return format!("Input events arrive at evdev ({events} in {secs} s), so touch reaches the kernel; hidraw saw no report (it may not be readable here). The panel works.");
    }
    if pointer > 0 {
        return format!("Nothing arrives on the multi-touch interface, but the mouse-like interface of the same device reports ({pointer} in {secs} s): the controller is in mouse mode (KI-077). Only a power loss of the panel (unplug it, or a full power-off) puts it back in multi-touch mode.");
    }
    let asked: Vec<&Feature> = r.hid.iter().filter(|h| h.role == "multi-touch").flat_map(|h| &h.features).collect();
    let answered = asked.iter().any(|f| f.value.is_some());
    let mut s = format!("No report reached hidraw and no event reached evdev in {secs} s.");
    if answered {
        s.push_str(" The panel answers feature requests, so its bus and its power are fine; it sends no reports");
    } else if !asked.is_empty() {
        s.push_str(" The panel does not answer a feature request either: its firmware is in a bad state or the bus to it is dead. The next step is a full power cycle (shut down, unplug the charger, hold the power button 30 s), not another driver rebind");
    } else {
        s.push_str(" The feature reports could not be asked");
    }
    if let Some(i) = r.hid.iter().filter(|h| h.role == "multi-touch").find_map(|h| h.irq.as_ref()) {
        if i.after > i.before {
            s.push_str(&format!("; its interrupt line fired {} time(s) but no report was read: the driver's read of the panel fails or returns nothing", i.after - i.before));
        } else {
            s.push_str(&format!("; its interrupt line did not fire at all (count stayed {}): the panel is not signalling", i.before));
            // the level of the line itself, when it could be read, says on which side of the pin the silence is
            let line = r.hid.iter().filter(|h| h.role == "multi-touch").find_map(|h| h.extra.line.as_ref());
            match line.and_then(|l| l.asking_idle().map(|x| (l, x))) {
                Some((l, (0, idle))) if idle > 0 => s.push_str(&format!(". The line itself was read {idle} time(s) during the window and never left its idle level ({}): the panel does not ask for attention, so the fault is on the panel's side (its firmware state, an enable or reset line nobody drives, or the hardware), not in the interrupt setup", if l.active_low == Some(true) { "high" } else { "low" })),
                Some((_, (asking, idle))) if asking > 0 => s.push_str(&format!(". The line itself WAS at its asking level in {asking} of {} sample(s) while the count did not move: the panel asks and the interrupt is lost, so the interrupt setup of the pin is at fault (the pin controller or the GPIO interrupt configuration: software)", asking + idle)),
                _ => {}
            }
        }
    }
    s.push('.');
    s.push_str(touched);
    s
}

/// The report as text lines (without the verdict).
pub fn lines(r: &Report) -> Vec<String> {
    let mut out = vec![format!("touch probe: counted for {} s, read only (nothing was written, grabbed or rebound)", r.seconds)];
    for h in &r.hid {
        out.push(format!(
            "{} {} ({}, {}) {}, driver {}, power {}, {} contacts, applications {}, usage pages {}",
            h.node,
            h.name,
            h.bus,
            h.hid_id,
            h.role,
            h.driver.as_deref().unwrap_or("none"),
            h.power.as_deref().unwrap_or("unknown"),
            h.desc.fingers,
            h.desc.applications.join(" "),
            h.desc.pages.join(" ")
        ));
        match (&h.error, h.opened) {
            (Some(e), false) => out.push(format!("  {} could not be opened: {e}", h.node)),
            _ => out.push(format!("  {}: {} reports", h.node, h.reports)),
        }
        for (i, f) in h.first.iter().enumerate() {
            out.push(format!("    report {}: {f}", i + 1));
        }
        for e in &h.evdev {
            match (&e.error, e.opened) {
                (Some(err), false) => out.push(format!("  {} could not be opened: {err}", e.node)),
                _ => out.push(format!("  {} ({}): {} events{}{}", e.node, e.name, e.events, if e.multitouch { ", multi-touch" } else { "" }, if e.inhibited == Some(true) { ", INHIBITED" } else { "" })),
            }
        }
        for f in &h.features {
            match (&f.value, &f.error) {
                (Some(v), _) => out.push(format!("  {} (report {}): {}", f.name, f.id, if v.is_empty() { "empty".to_string() } else { v.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ") })),
                (None, e) => out.push(format!("  {} (report {}): cannot read: {}", f.name, f.id, e.as_deref().unwrap_or("no answer"))),
            }
        }
        if let Some(i) = &h.irq {
            out.push(format!("  interrupt {}: {} before, {} after ({} in the window)", i.name, i.before, i.after, i.after.saturating_sub(i.before)));
        }
        if let Some(l) = &h.extra.line {
            let what = format!("irq {} ({} {}{}{})", l.irq, l.chip, l.hwirq, l.trigger.as_ref().map(|t| format!(", {t}")).unwrap_or_default(), match l.active_low {
                Some(true) => ", active low",
                Some(false) => ", active high",
                None => "",
            });
            match (&l.note, l.high + l.low) {
                (Some(why), 0) => out.push(format!("  line: {what}: its level could not be read: {why}")),
                _ => {
                    let (hi, lo) = if l.active_low == Some(false) { ("asking", "idle") } else { ("idle", "asking") };
                    out.push(format!("  line: {what}: read {} time(s) in the window: high ({hi}) {}, low ({lo}) {}", l.high + l.low, l.high, l.low));
                }
            }
        }
        for f in &h.extra.polled {
            match (&f.value, &f.error) {
                (Some(v), _) => out.push(format!("  input report {} asked once (GET_REPORT): {}", f.id, if v.is_empty() { "empty".to_string() } else { hex(v) })),
                (None, e) => out.push(format!("  input report {} asked once (GET_REPORT): cannot read: {}", f.id, e.as_deref().unwrap_or("no answer"))),
            }
        }
        for a in &h.extra.acpi {
            out.push(format!("  {a}"));
        }
    }
    for e in &r.other_evdev {
        out.push(format!("{} ({}): {} events, multi-touch, no hidraw node leads to it", e.node, e.name, e.events));
    }
    out
}

#[cfg(all(test, target_os = "linux"))]
#[path = "touchdiag_tests.rs"]
mod tests;
