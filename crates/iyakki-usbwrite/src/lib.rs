//! The lean writer (F-SDK-9935): list the removable USB disks, refuse every disk that must not be erased,
//! write a lean image onto the chosen one and read it back to prove the bytes.
//!
//! Person-run only: nothing in the chat agent, the core or the shell calls this crate, and it has no chat tool,
//! because it erases disks. Everything that can be tested without a real disk takes an [`Env`] (a sysfs folder,
//! a /dev folder and the text of /proc/mounts), so the tests use a temp folder and a regular file as the disk.
//! To remove: delete this crate and its lines in Cargo.toml and dist/scripts/crate-layers.txt.

pub mod cli;
pub mod mac;
pub mod plist;
pub mod win;
#[cfg(windows)]
pub mod winsys;

use sha2::{Digest, Sha256};
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};

/// Where the facts about the machine come from. The real one points at /sys/block, /dev and /proc/mounts.
pub struct Env {
    /// Folder holding one entry per block device (real: /sys/block).
    pub sys_block: PathBuf,
    /// Folder holding the device nodes (real: /dev).
    pub dev: PathBuf,
    /// Text of /proc/mounts plus /proc/swaps: the first word of each line is a source device.
    pub mounts: String,
}

/// What differs from system to system: where the disks come from, what refuses them, how a mounted volume is
/// released and how the device is made to take the data. Everything else (the refusal rules, the typed
/// confirmation, the write loop, the read-back, the messages) is the same code on every system.
pub trait Platform {
    /// Names of the whole disks to look at.
    fn disk_names(&self) -> Vec<String>;
    /// One whole disk by name, or None when there is none (partitions are not whole disks).
    fn read_disk(&self, name: &str) -> Option<Disk>;
    /// Refusals that come from the machine's facts: virtual device, system disk or mounted, in use.
    fn host_refusals(&self, disk: &Disk) -> Vec<Refusal>;
    /// Mounted volumes that the tool may unmount itself after the person has seen what will be erased.
    fn mounted_volumes(&self, _disk: &Disk) -> Vec<String> {
        Vec::new()
    }
    /// Unmount every volume of the disk.
    fn unmount(&self, _disk: &Disk) -> Result<(), String> {
        Err("this system cannot unmount the disk for you; unmount it first".into())
    }
    /// Make the device take what was written so far.
    fn flush_device(&self, f: &std::fs::File) -> std::io::Result<()> {
        f.sync_data()
    }
    /// `sdb` or `/dev/sdb` to the name used inside the tool.
    fn normalise(&self, name: &str) -> String {
        name.strip_prefix("/dev/").unwrap_or(name).to_string()
    }
    /// An example of a disk name for messages.
    fn example_name(&self) -> &'static str {
        "sdb"
    }
    /// True when writing a disk needs administrator rights and the tool should say so before it asks anything.
    fn needs_admin(&self) -> bool {
        false
    }
    /// How the person gets administrator rights, in words (sudo on Linux and macOS, an Administrator Command Prompt on Windows).
    fn admin_hint(&self) -> &'static str {
        "Run the same command again with sudo in front of it."
    }
}

/// One partition of a disk, for the words shown before the erase.
#[derive(Debug, Clone, PartialEq)]
pub struct Partition {
    pub name: String,
    pub bytes: u64,
}

/// One block device as found in sysfs.
#[derive(Debug, Clone, PartialEq)]
pub struct Disk {
    pub name: String,
    pub node: PathBuf,
    pub bytes: u64,
    pub model: String,
    pub removable: bool,
    pub usb: bool,
    pub partitions: Vec<Partition>,
}

/// Why a disk is not allowed to be erased. `Display` gives the sentence shown to the person.
#[derive(Debug, Clone, PartialEq)]
pub enum Refusal {
    /// loop, device-mapper, ram, zram, md, nbd, optical: never a USB stick, never overridable.
    Virtual,
    /// A filesystem of this disk is mounted or in swap (the running system lives here if / is on it).
    Mounted(String),
    /// Another device (LVM, encryption) sits on this disk.
    InUse(String),
    /// No medium or size zero.
    NoMedium,
    /// Not flagged removable or not on the USB bus: only the named override lifts this.
    NotRemovableUsb,
    /// The image is larger than the disk.
    TooSmall { image: u64, disk: u64 },
}

/// Size in words, binary units.
pub fn human(b: u64) -> String {
    const U: [&str; 5] = ["bytes", "KiB", "MiB", "GiB", "TiB"];
    let mut v = b as f64;
    let mut i = 0;
    while v >= 1024.0 && i < 4 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{b} bytes")
    } else {
        format!("{v:.1} {}", U[i])
    }
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refusal::Virtual => write!(f, "this is a loop, device-mapper, RAM, optical or network device, never a USB stick"),
            Refusal::Mounted(s) => write!(f, "a filesystem of this disk is mounted or in swap ({s}); the running system may live on it"),
            Refusal::InUse(s) => write!(f, "another device sits on this disk ({s}: encryption or volume manager)"),
            Refusal::NoMedium => write!(f, "no medium in the disk (size is zero)"),
            Refusal::NotRemovableUsb => write!(f, "not a removable disk on the USB bus (pass --allow-non-removable NAME NAME to override, typing the exact name twice)"),
            Refusal::TooSmall { image, disk } => write!(f, "the image is {image} bytes but the disk holds only {disk} bytes"),
        }
    }
}

/// What the person asked for beyond the default.
#[derive(Debug, Clone, Default)]
pub struct Override {
    /// `--allow-non-removable NAME NAME`: the exact device name typed twice.
    pub names: Option<(String, String)>,
}

const VIRTUAL_PREFIXES: [&str; 8] = ["loop", "dm-", "ram", "zram", "md", "nbd", "sr", "fd"];

fn read_trim(p: &Path) -> Option<String> {
    std::fs::read_to_string(p).ok().map(|s| s.trim().to_string())
}

fn sectors(p: &Path) -> u64 {
    read_trim(p).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0).saturating_mul(512)
}

/// True when the sysfs entry sits under a `usbN` folder of the device tree (looked at after `devices`).
fn on_usb(entry: &Path) -> bool {
    let real = std::fs::canonicalize(entry).unwrap_or_else(|_| entry.to_path_buf());
    let comps: Vec<String> = real.components().map(|c| c.as_os_str().to_string_lossy().to_string()).collect();
    let start = comps.iter().position(|c| c == "devices").map(|i| i + 1).unwrap_or(0);
    comps[start..].iter().any(|c| c.len() > 3 && c.starts_with("usb") && c[3..].chars().all(|ch| ch.is_ascii_digit()))
}

fn read_disk_sys(env: &Env, name: &str) -> Option<Disk> {
    let dir = env.sys_block.join(name);
    read_trim(&dir.join("size"))?;
    let mut partitions: Vec<Partition> = std::fs::read_dir(&dir)
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.path().join("partition").exists())
                .map(|e| Partition { name: e.file_name().to_string_lossy().to_string(), bytes: sectors(&e.path().join("size")) })
                .collect()
        })
        .unwrap_or_default();
    partitions.sort_by(|a, b| a.name.cmp(&b.name));
    Some(Disk {
        name: name.to_string(),
        node: env.dev.join(name),
        bytes: sectors(&dir.join("size")),
        model: read_trim(&dir.join("device/model")).filter(|m| !m.is_empty()).unwrap_or_else(|| "unknown model".into()),
        removable: read_trim(&dir.join("removable")).as_deref() == Some("1"),
        usb: on_usb(&dir),
        partitions,
    })
}

impl Platform for Env {
    fn disk_names(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(&self.sys_block).map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect()).unwrap_or_default();
        names.sort();
        names
    }
    fn read_disk(&self, name: &str) -> Option<Disk> {
        read_disk_sys(self, name)
    }
    fn host_refusals(&self, disk: &Disk) -> Vec<Refusal> {
        let mut r = Vec::new();
        if VIRTUAL_PREFIXES.iter().any(|p| disk.name.starts_with(p)) {
            r.push(Refusal::Virtual);
        }
        if let Some(src) = self.mounts.lines().filter_map(|l| l.split_whitespace().next()).find(|s| belongs(s, &disk.name)) {
            r.push(Refusal::Mounted(src.to_string()));
        }
        let dir = self.sys_block.join(&disk.name);
        let holder = has_holders(&dir).or_else(|| disk.partitions.iter().find_map(|p| has_holders(&dir.join(&p.name))));
        if let Some(h) = holder {
            r.push(Refusal::InUse(h));
        }
        r
    }
}

/// Every block device of the machine with the refusals that apply before any image is known.
pub fn list_disks(env: &dyn Platform) -> Vec<(Disk, Vec<Refusal>)> {
    env.disk_names()
        .iter()
        .filter_map(|n| env.read_disk(n))
        .map(|d| {
            let r = refusals(env, &d, None, &Override::default());
            (d, r)
        })
        .collect()
}

/// Is `source` (a /dev path from /proc/mounts or /proc/swaps) the disk or one of its partitions?
fn belongs(source: &str, disk: &str) -> bool {
    let Some(n) = source.strip_prefix("/dev/") else { return false };
    let Some(rest) = n.strip_prefix(disk) else { return false };
    let digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
    rest.is_empty() || digits(rest) || (disk.ends_with(|c: char| c.is_ascii_digit()) && rest.strip_prefix('p').is_some_and(digits))
}

fn has_holders(dir: &Path) -> Option<String> {
    std::fs::read_dir(dir.join("holders")).ok()?.flatten().next().map(|e| e.file_name().to_string_lossy().to_string())
}

/// Refusals for one disk before any image is known (`image` = None) or with the image size.
/// Only NotRemovableUsb can be lifted, and only by the exact name typed twice.
pub fn refusals(env: &dyn Platform, disk: &Disk, image: Option<u64>, ov: &Override) -> Vec<Refusal> {
    let mut r = env.host_refusals(disk);
    if disk.bytes == 0 {
        r.push(Refusal::NoMedium);
    }
    let lifted = matches!(&ov.names, Some((a, b)) if a == b && *a == disk.name);
    if !(disk.removable && disk.usb) && !lifted {
        r.push(Refusal::NotRemovableUsb);
    }
    if let Some(img) = image {
        if img > disk.bytes {
            r.push(Refusal::TooSmall { image: img, disk: disk.bytes });
        }
    }
    r
}

/// Find the named disk (`sdb` or `/dev/sdb`), check every rule again and return it, or the sentences of refusal.
/// Called again right before the write, so a disk mounted in between is caught.
pub fn choose(env: &dyn Platform, name: &str, image: u64, ov: &Override) -> Result<Disk, Vec<String>> {
    let n = env.normalise(name);
    let n = n.as_str();
    if n.is_empty() || n.contains('/') || n.contains("..") {
        return Err(vec![format!("{name} is not a disk name such as {}", env.example_name())]);
    }
    let Some(d) = env.read_disk(n) else {
        return Err(vec![format!("no whole disk named {n} (only whole disks are accepted, not partitions; run the list command)")]);
    };
    let r = refusals(env, &d, Some(image), ov);
    if r.is_empty() {
        Ok(d)
    } else {
        Err(r.iter().map(|x| format!("refused {}: {x}", d.name)).collect())
    }
}

/// What the image is: its size once decompressed and its SHA-256.
#[derive(Debug, Clone, PartialEq)]
pub struct ImageInfo {
    pub bytes: u64,
    pub sha256: String,
    pub compressed: bool,
}

fn hex(d: &[u8]) -> String {
    d.iter().map(|x| format!("{x:02x}")).collect()
}

/// Open the image as a stream of the raw disk bytes (raw, or zstd). xz is refused in words:
/// the workspace has a zstd decoder but no xz one, so decompress it first (xz -d).
pub fn open_image(path: &Path) -> Result<(Box<dyn Read>, bool), String> {
    let name = path.display();
    let mut f = std::fs::File::open(path).map_err(|e| format!("cannot open the image {name}: {e}"))?;
    let mut magic = [0u8; 6];
    let n = fill(&mut f, &mut magic).map_err(|e| format!("cannot read the image {name}: {e}"))?;
    drop(f);
    let f = std::fs::File::open(path).map_err(|e| format!("cannot open the image {name}: {e}"))?;
    if n >= 4 && magic[..4] == [0x28, 0xB5, 0x2F, 0xFD] {
        let d = ruzstd::decoding::StreamingDecoder::new(f).map_err(|e| format!("{name} looks like zstd but cannot be opened: {e}"))?;
        return Ok((Box::new(d), true));
    }
    if n >= 6 && magic == [0xFD, b'7', b'z', b'X', b'Z', 0] {
        return Err(format!("{name} is xz-compressed; this tool reads raw .img and .img.zst only, so decompress it first (xz -d)"));
    }
    Ok((Box::new(f), false))
}

/// Read until `buf` is full or the stream ends; returns the bytes read.
fn fill(r: &mut dyn Read, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match r.read(&mut buf[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(n)
}

/// Read the whole image once: size and SHA-256 of the raw bytes.
pub fn measure(path: &Path) -> Result<ImageInfo, String> {
    let (mut r, compressed) = open_image(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut bytes = 0u64;
    loop {
        let n = fill(&mut *r, &mut buf).map_err(|e| format!("cannot read the image {}: {e}", path.display()))?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        bytes += n as u64;
    }
    if bytes == 0 {
        return Err(format!("the image {} is empty", path.display()));
    }
    Ok(ImageInfo { bytes, sha256: hex(&h.finalize()), compressed })
}

/// The words shown before the erase.
pub fn describe(disk: &Disk) -> String {
    let mut s = format!("This will ERASE everything on {} ({}, {}).", disk.node.display(), disk.model, human(disk.bytes));
    if disk.partitions.is_empty() {
        s.push_str("\nIt shows no partitions now.");
    } else {
        s.push_str("\nIt holds these partitions now, all of which will be lost:");
        for p in &disk.partitions {
            s.push_str(&format!("\n  {} ({})", p.name, human(p.bytes)));
        }
    }
    s
}

/// The person must type the device name (`sdb` or `/dev/sdb`). Returns true only on an exact match.
/// `test_yes` is the env-var test door; the caller passes whether IYAKKI_USBWRITE_TEST_YES is "1".
pub fn confirm(input: &mut dyn BufRead, out: &mut dyn Write, disk: &Disk, test_yes: bool) -> bool {
    if test_yes {
        return true;
    }
    let _ = writeln!(out, "{}", describe(disk));
    let _ = write!(out, "To continue type the device name ({}) and press Enter: ", disk.name);
    let _ = out.flush();
    let mut line = String::new();
    if input.read_line(&mut line).unwrap_or(0) == 0 {
        return false;
    }
    let t = line.trim();
    t == disk.name || t == format!("/dev/{}", disk.name) || t == disk.node.display().to_string()
}

pub const BLOCK: usize = 4 * 1024 * 1024;

/// Plain progress at every ten percent, shared by the write and the read-back.
struct Pct {
    next: u64,
}

impl Pct {
    fn new() -> Pct {
        Pct { next: 10 }
    }
    fn at(&mut self, done: u64, total: u64, verb: &str, say: &mut dyn FnMut(String)) {
        if total == 0 {
            return;
        }
        while self.next <= 100 && done.saturating_mul(100) / total >= self.next {
            say(format!("{verb} {}% ({} of {})", self.next, human(done), human(total)));
            self.next += 10;
        }
    }
}

/// Where the machine-readable progress goes (install.sh draws its bar from it). The default does nothing, so the tool without the
/// `--progress-fd` / `--progress-file` flag behaves exactly as before. One implementation for Linux, macOS and Windows.
pub trait ProgressSink {
    /// `phase` is `write`, `flush`, `readback` or `verified`; `percent` is 0..=100 (the flush has none: it is 0).
    fn phase(&mut self, _phase: &str, _percent: u64, _done: u64, _total: u64) {}
    /// The run failed after the write began; `reason` is one line.
    fn failed(&mut self, _reason: &str) {}
}

/// The sink that drops everything.
pub struct NoProgress;
impl ProgressSink for NoProgress {}

/// Writes one line per event: `PROGRESS <phase> <percent> <done_bytes> <total_bytes>` and `PROGRESS failed 0 0 0 <reason>`.
pub struct LineProgress<W: Write> {
    w: W,
}

impl<W: Write> LineProgress<W> {
    pub fn new(w: W) -> Self {
        LineProgress { w }
    }
    pub fn into_inner(self) -> W {
        self.w
    }
    fn put(&mut self, l: String) {
        // a reader that went away must not stop the write: the progress is a courtesy, the disk is the job
        let _ = self.w.write_all(format!("{l}\n").as_bytes());
        let _ = self.w.flush();
    }
}

impl<W: Write> ProgressSink for LineProgress<W> {
    fn phase(&mut self, phase: &str, percent: u64, done: u64, total: u64) {
        self.put(format!("PROGRESS {phase} {percent} {done} {total}"));
    }
    fn failed(&mut self, reason: &str) {
        let one: String = reason.chars().map(|c| if c == '\n' || c == '\r' { ' ' } else { c }).collect();
        self.put(format!("PROGRESS failed 0 0 0 {one}"));
    }
}

/// One progress event at every whole percent that changes (0 at the start), never twice, never backwards.
struct Steps {
    last: Option<u64>,
}

impl Steps {
    fn new() -> Steps {
        Steps { last: None }
    }
    fn at(&mut self, phase: &str, done: u64, total: u64, sink: &mut dyn ProgressSink) {
        if total == 0 {
            return;
        }
        let pct = (done.saturating_mul(100) / total).min(100);
        if self.last.map_or(true, |l| pct > l) {
            self.last = Some(pct);
            sink.phase(phase, pct, done, total);
        }
    }
}

/// A sink that makes the device take what was written every `every` bytes, so the progress lines say what is on the
/// stick and not what is waiting in the machine's cache (a slow stick took minutes to flush after a "100%").
pub struct FlushingSink<'a, W: Write> {
    inner: W,
    every: u64,
    pending: u64,
    flush: Box<dyn FnMut(&mut W) -> std::io::Result<()> + 'a>,
}

impl<'a, W: Write> FlushingSink<'a, W> {
    pub fn new(inner: W, every: u64, flush: Box<dyn FnMut(&mut W) -> std::io::Result<()> + 'a>) -> Self {
        FlushingSink { inner, every: every.max(1), pending: 0, flush }
    }
}

impl<W: Write> Write for FlushingSink<'_, W> {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        let n = self.inner.write(b)?;
        self.pending += n as u64;
        if self.pending >= self.every {
            (self.flush)(&mut self.inner).map_err(|e| std::io::Error::new(e.kind(), format!("the device did not take the data: {e}")))?;
            self.pending = 0;
        }
        Ok(n)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

/// A device that cannot be synced has no cache to flush: a raw character device (macOS `/dev/rdiskN`) answers fsync with ENOTTY (25), some
/// others with EINVAL (22), ENOTSUP (45 on macOS, 95 on Linux). The write already reached it, so that counts as flushed; any other error
/// (EIO, ENOSPC, ENODEV) is a real failure and stays one. (Found 2026-12-04 on an Apple M6: the first flush at 32 MiB stopped the write.)
pub fn sync_ok_if_unsupported(r: std::io::Result<()>) -> std::io::Result<()> {
    match r {
        Err(e) if matches!(e.raw_os_error(), Some(25) | Some(22) | Some(45) | Some(95)) => Ok(()),
        other => other,
    }
}

/// How much is written between two flushes to the device.
pub const FLUSH_EVERY: u64 = 32 * 1024 * 1024;

/// The MBR disk id (the "disk signature") sits at bytes 440..444 of the first sector. The IYAKKI image carries the fixed id 0x41465300, so
/// two sticks written from it would be the same disk to Linux (`PARTUUID=41465300-01` twice) and the first stage could not tell which one the
/// computer started from (KI-3941). The writer stamps a random id into the bytes it writes.
pub const DISK_ID_AT: u64 = 440;
/// The id the image is built with: never stamped.
pub const IMAGE_DISK_ID: u32 = 0x4146_5300;

/// What the writer does with the disk id of an image.
#[derive(Debug, Clone, PartialEq)]
pub enum StampPlan {
    /// Replace bytes 440..444 with this id while writing (and while reading back).
    Stamp(u32),
    /// Write the image as it is; the sentence says why.
    Unchanged(String),
}

/// Decide from the first sector of the image. `new_id` is the source of random ids (never 0, never the image's own, never the id the image
/// already has: those draws are thrown away). A sector without the 0x55AA boot signature, or a GPT protective MBR (a partition of type 0xEE),
/// is left alone.
pub fn stamp_plan(sector0: &[u8], new_id: &mut dyn FnMut() -> u32) -> StampPlan {
    if sector0.len() < 512 || sector0[510] != 0x55 || sector0[511] != 0xAA {
        return StampPlan::Unchanged("the image has no MBR boot signature (0x55AA at bytes 510-511), so no disk id is stamped and it is copied unchanged".into());
    }
    if (0..4).any(|i| sector0[446 + 16 * i + 4] == 0xEE) {
        return StampPlan::Unchanged("the image is a GPT disk (a protective MBR), so no disk id is stamped and it is copied unchanged".into());
    }
    let current = u32::from_le_bytes([sector0[440], sector0[441], sector0[442], sector0[443]]);
    for _ in 0..64 {
        let id = new_id();
        if id != 0 && id != IMAGE_DISK_ID && id != current {
            return StampPlan::Stamp(id);
        }
    }
    StampPlan::Unchanged("no usable random disk id could be drawn, so no disk id is stamped and it is copied unchanged".into())
}

/// Put `id` into the bytes of `buf` (stream bytes `pos..pos+len`) that fall on 440..444.
pub fn apply_stamp(pos: u64, buf: &mut [u8], id: u32) {
    for (i, b) in id.to_le_bytes().iter().enumerate() {
        let at = DISK_ID_AT + i as u64;
        if at >= pos && at < pos + buf.len() as u64 {
            buf[(at - pos) as usize] = *b;
        }
    }
}

/// A random 32-bit id. The standard library's hasher is seeded from the operating system on every platform, so this needs no extra crate
/// (and no /dev/urandom on Windows); the clock and the process id are mixed in as well.
pub fn random_disk_id() -> u32 {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
    h.write_u32(std::process::id());
    let v = h.finish();
    (v ^ (v >> 32)) as u32
}

/// Read the first sector of the image (decompressed) for [`stamp_plan`].
fn first_sector(image: &Path) -> Result<Vec<u8>, String> {
    let (mut r, _) = open_image(image)?;
    let mut b = vec![0u8; 512];
    let n = fill(&mut *r, &mut b).map_err(|e| format!("cannot read the image {}: {e}", image.display()))?;
    b.truncate(n);
    Ok(b)
}

/// Copy the image stream to the sink in blocks, with plain progress lines (at every 10 percent).
/// Returns the bytes written. The caller fsyncs.
pub fn write_stream(src: &mut dyn Read, sink: &mut dyn Write, total: u64, block: usize, say: &mut dyn FnMut(String)) -> Result<u64, String> {
    write_stream_progress(src, sink, total, block, say, &mut NoProgress)
}

/// [`write_stream`] that also tells `progress` at every whole percent (phase `write`).
pub fn write_stream_progress(src: &mut dyn Read, sink: &mut dyn Write, total: u64, block: usize, say: &mut dyn FnMut(String), progress: &mut dyn ProgressSink) -> Result<u64, String> {
    write_stream_stamped(src, sink, total, block, say, progress, None)
}

/// [`write_stream_progress`] that replaces the MBR disk id (bytes 440..444) with `stamp` on the way to the sink.
pub fn write_stream_stamped(src: &mut dyn Read, sink: &mut dyn Write, total: u64, block: usize, say: &mut dyn FnMut(String), progress: &mut dyn ProgressSink, stamp: Option<u32>) -> Result<u64, String> {
    let mut buf = vec![0u8; block.max(1)];
    let mut done = 0u64;
    let mut pct = Pct::new();
    let mut steps = Steps::new();
    steps.at("write", 0, total, progress);
    loop {
        let n = fill(src, &mut buf).map_err(|e| format!("cannot read the image at byte {done}: {e}"))?;
        if n == 0 {
            break;
        }
        if let Some(id) = stamp {
            apply_stamp(done, &mut buf[..n], id);
        }
        sink.write_all(&buf[..n]).map_err(|e| format!("write failed at byte {done}: {e}"))?;
        done += n as u64;
        pct.at(done, total, "written", say);
        steps.at("write", done, total, progress);
    }
    if done != total {
        return Err(format!("the image ended after {done} bytes but {total} were expected; it changed while it was being written"));
    }
    Ok(done)
}

/// Read the disk back and compare with a second pass over the image: fail loudly with the first differing offset,
/// then check the SHA-256 of what was read against the image's. Ok means verified.
pub fn verify(image: &Path, disk_node: &Path, info: &ImageInfo, block: usize, say: &mut dyn FnMut(String)) -> Result<(), String> {
    verify_progress(image, disk_node, info, block, say, &mut NoProgress)
}

/// [`verify`] that also tells `progress` at every whole percent (phase `readback`).
pub fn verify_progress(image: &Path, disk_node: &Path, info: &ImageInfo, block: usize, say: &mut dyn FnMut(String), progress: &mut dyn ProgressSink) -> Result<(), String> {
    verify_stamped(image, disk_node, info, block, None, say, progress)
}

/// [`verify_progress`] for a disk written with `stamp` (the MBR disk id replaced): the disk is compared with the image WITH the same four
/// bytes replaced, and the SHA-256 of what was read back is checked against that stamped stream; the image's own SHA-256 (`info`) must still
/// match the image file itself, so a file that changed after it was measured is still caught.
pub fn verify_stamped(image: &Path, disk_node: &Path, info: &ImageInfo, block: usize, stamp: Option<u32>, say: &mut dyn FnMut(String), progress: &mut dyn ProgressSink) -> Result<(), String> {
    let (mut img, _) = open_image(image)?;
    let mut raw_hash = Sha256::new(); // of the image as the file has it (before the stamp)
    let mut want_hash = Sha256::new(); // of the image as it should be on the disk (after the stamp)
    let mut disk = std::fs::File::open(disk_node).map_err(|e| format!("cannot read back {}: {e}", disk_node.display()))?;
    let mut a = vec![0u8; block.max(1)];
    let mut b = vec![0u8; block.max(1)];
    let mut pos = 0u64;
    let mut hd = Sha256::new();
    let mut pct = Pct::new();
    let mut steps = Steps::new();
    steps.at("readback", 0, info.bytes, progress);
    loop {
        let n = fill(&mut *img, &mut a).map_err(|e| format!("cannot read the image at byte {pos}: {e}"))?;
        if n == 0 {
            break;
        }
        raw_hash.update(&a[..n]);
        if let Some(id) = stamp {
            apply_stamp(pos, &mut a[..n], id);
        }
        want_hash.update(&a[..n]);
        let m = fill(&mut disk, &mut b[..n]).map_err(|e| format!("read back failed at byte {pos}: {e}"))?;
        if m < n {
            return Err(format!("verify FAILED: the disk ends at byte {} but the image has more", pos + m as u64));
        }
        if let Some(i) = (0..n).find(|&i| a[i] != b[i]) {
            let at = pos + i as u64;
            // Was it the disk or the image file that moved? Measure the image again and compare with the first hash.
            let image_moved = measure(image).map(|x| x.sha256 != info.sha256).unwrap_or(true);
            return Err(if image_moved {
                format!("verify FAILED: mismatch at byte {at}; the image file also changed after it was measured (SHA-256 differs)")
            } else {
                format!("verify FAILED: mismatch, the disk differs from the image at byte {at}")
            });
        }
        hd.update(&b[..n]);
        pos += n as u64;
        pct.at(pos, info.bytes, "read back", say);
        steps.at("readback", pos, info.bytes, progress);
    }
    if pos != info.bytes {
        return Err(format!("verify FAILED: the image gave {pos} bytes but {} were measured; it changed after it was measured", info.bytes));
    }
    let got = hex(&hd.finalize());
    if hex(&raw_hash.finalize()) != info.sha256 {
        return Err(format!("verify FAILED: the image file changed after it was measured (its SHA-256 is no longer {})", info.sha256));
    }
    if stamp.is_none() {
        if got != info.sha256 {
            return Err(format!("verify FAILED: SHA-256 of the bytes read back is {got}, the image's is {}", info.sha256));
        }
        say(format!("verified: {} read back from {} match the image (SHA-256 {})", human(pos), disk_node.display(), info.sha256));
        return Ok(());
    }
    let want = hex(&want_hash.finalize());
    if got != want {
        return Err(format!("verify FAILED: SHA-256 of the bytes read back is {got}, the stamped image's is {want}"));
    }
    say(format!("verified: {} read back from {} match the image with its disk id replaced (SHA-256 of what was written {got}; the image's own {})", human(pos), disk_node.display(), info.sha256));
    Ok(())
}

/// Ask Linux to drop cached pages so the read-back comes from the medium (best effort, needs root).
fn drop_caches(say: &mut dyn FnMut(String)) {
    #[cfg(target_os = "linux")]
    {
        if std::fs::write("/proc/sys/vm/drop_caches", "3").is_err() {
            say("note: could not drop the page cache, so the read-back may be served from memory".into());
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = say;
}

/// The whole run for one chosen disk: write, fsync, verify. Prints plain lines through `say`.
/// The last line is the `verified` line; on any failure an Err is returned and no success line is printed.
pub fn run_write(image: &Path, disk: &Disk, info: &ImageInfo, say: &mut dyn FnMut(String)) -> Result<(), String> {
    run_write_with(image, disk, info, &|f: &std::fs::File| f.sync_data(), say)
}

/// [`run_write`] with the system's way of making the device take the data (fsync on Linux, F_FULLFSYNC on macOS).
pub fn run_write_with(image: &Path, disk: &Disk, info: &ImageInfo, flush: &dyn Fn(&std::fs::File) -> std::io::Result<()>, say: &mut dyn FnMut(String)) -> Result<(), String> {
    run_write_progress(image, disk, info, flush, say, &mut NoProgress)
}

/// [`run_write_with`] that also tells `progress`: `write` and `readback` at every whole percent, `flush` once, `verified` at the end, or
/// `failed` with the reason. The human lines through `say` are the same with or without it.
pub fn run_write_progress(image: &Path, disk: &Disk, info: &ImageInfo, flush: &dyn Fn(&std::fs::File) -> std::io::Result<()>, say: &mut dyn FnMut(String), progress: &mut dyn ProgressSink) -> Result<(), String> {
    run_write_stamped(image, disk, info, flush, say, progress, &mut random_disk_id)
}

/// [`run_write_progress`] with the source of the random disk id given (tests pass a fixed one).
pub fn run_write_stamped(image: &Path, disk: &Disk, info: &ImageInfo, flush: &dyn Fn(&std::fs::File) -> std::io::Result<()>, say: &mut dyn FnMut(String), progress: &mut dyn ProgressSink, new_id: &mut dyn FnMut() -> u32) -> Result<(), String> {
    let r = run_write_inner(image, disk, info, flush, say, progress, new_id);
    match &r {
        Ok(()) => progress.phase("verified", 100, info.bytes, info.bytes),
        Err(e) => progress.failed(e),
    }
    r
}

fn run_write_inner(image: &Path, disk: &Disk, info: &ImageInfo, flush: &dyn Fn(&std::fs::File) -> std::io::Result<()>, say: &mut dyn FnMut(String), progress: &mut dyn ProgressSink, new_id: &mut dyn FnMut() -> u32) -> Result<(), String> {
    let (mut src, _) = open_image(image)?;
    let stamp = match stamp_plan(&first_sector(image)?, new_id) {
        StampPlan::Stamp(id) => {
            say(format!("stamped a unique disk id {id:08x} so two IYAKKI sticks can be told apart"));
            Some(id)
        }
        StampPlan::Unchanged(why) => {
            say(format!("no disk id stamped: {why}"));
            None
        }
    };
    let mut sink = std::fs::OpenOptions::new()
        .write(true)
        .open(&disk.node)
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::PermissionDenied {
                format!("cannot open {} for writing: {e}. Writing a disk needs administrator rights: {} (the tool never asks for a password)", disk.node.display(), if cfg!(windows) { "open an Administrator Command Prompt and run this command again there" } else { "run this command again with sudo in front of it" })
            } else if e.raw_os_error() == Some(16) || (cfg!(windows) && e.raw_os_error() == Some(32)) {
                format!("cannot open {} for writing: {e}. Something still uses the disk: eject its volumes (on a Mac: diskutil unmountDisk; on Windows: close every program using the stick) and try again", disk.node.display())
            } else {
                format!("cannot open {} for writing: {e}", disk.node.display())
            }
        })?;
    say(format!("writing {} to {} in blocks of {}", human(info.bytes), disk.node.display(), human(BLOCK as u64)));
    {
        let mut fsink = FlushingSink::new(&mut sink, FLUSH_EVERY, Box::new(|w: &mut &mut std::fs::File| flush(w)));
        write_stream_stamped(&mut *src, &mut fsink, info.bytes, BLOCK, say, progress, stamp)?;
    }
    progress.phase("flush", 0, info.bytes, info.bytes);
    say("flushing the last data to the stick: this can take several minutes on a slow stick, do not unplug it".into());
    flush(&sink).map_err(|e| format!("the final flush of {} failed: {e}", disk.node.display()))?;
    sync_ok_if_unsupported(sink.sync_all()).map_err(|e| format!("fsync of {} failed: {e}", disk.node.display()))?;
    drop(sink);
    say("write finished and flushed; reading the disk back".into());
    drop_caches(say);
    verify_stamped(image, &disk.node, info, BLOCK, stamp, say, progress)
}

/// Read the real machine's facts (Linux only).
pub fn real_env() -> Result<Env, String> {
    #[cfg(target_os = "linux")]
    {
        let mut mounts = std::fs::read_to_string("/proc/mounts").map_err(|e| format!("cannot read /proc/mounts: {e}"))?;
        mounts.push('\n');
        mounts.push_str(&std::fs::read_to_string("/proc/swaps").unwrap_or_default());
        Ok(Env { sys_block: PathBuf::from("/sys/block"), dev: PathBuf::from("/dev"), mounts })
    }
    #[cfg(not(target_os = "linux"))]
    {
        Err("not yet: the lean writer runs on Linux and macOS only; use real_platform".into())
    }
}

/// The real machine's platform: Linux (sysfs), macOS (diskutil) or Windows (DeviceIoControl). `allow_disk_image` is the loudly named
/// test-only door that lets macOS offer a disk image instead of a real disk.
pub fn real_platform(allow_disk_image: bool) -> Result<Box<dyn Platform>, String> {
    #[cfg(target_os = "macos")]
    {
        Ok(Box::new(mac::Mac::real(allow_disk_image)))
    }
    #[cfg(windows)]
    {
        let _ = allow_disk_image;
        Ok(Box::new(winsys::real()))
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = allow_disk_image;
        Ok(Box::new(real_env()?))
    }
}

/// True when the program runs with administrator rights (root on Linux and macOS, an elevated prompt on Windows).
pub fn is_admin() -> bool {
    #[cfg(windows)]
    {
        winsys::is_admin()
    }
    #[cfg(not(windows))]
    {
        mac::is_admin()
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_mac;
#[cfg(test)]
mod tests_win;
#[cfg(test)]
mod tests_progress;
#[cfg(test)]
mod tests_stamp;
