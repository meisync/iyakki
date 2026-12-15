//! Pure decisions of the first-stage init (docs/BOOT-SPEED.md). The system calls are in `main.rs`; everything that can be wrong
//! without a kernel (reading a label, parsing the pointer file, ordering the places the root may come from) is here and tested.

pub mod layers;
pub mod picker;

/// Label of the boot volume and of the data volume (same names as `iyakki-storage` and the installer).
pub const BOOT_LABEL: &str = "IYAKKI-BOOT";
pub const DATA_LABEL: &str = "IYAKKI-DATA";
/// The seed root on the FAT boot volume (`boot/root.sfs`), written by the image build and by `iyakki-usb`.
pub const SEED_IMAGE: &str = "boot/root.sfs";
/// Roots that were put on the data volume by an update: `iyakki/root/<id>/root.sfs` or `iyakki/root/<id>/tree/`, chosen by the
/// pointer files `iyakki/root/current` and `iyakki/root/previous` (one line: the id; an optional second line `size=BYTES`).
pub const ROOTS_DIR: &str = "iyakki/root";

/// Label of a FAT boot sector (first 512 bytes of the partition): the label of the boot sector itself, FAT32 (offset 71, type text at 82) or
/// FAT12/16 (offset 43, type text at 54), trimmed of the padding spaces. Formatters differ: some leave the type text empty, some write the
/// label only in the root directory (see `fat_label_in_root`), some use FAT16 for a small volume.
pub fn fat32_label(sector: &[u8]) -> Option<String> {
    if sector.len() < 512 || sector[510] != 0x55 || sector[511] != 0xAA {
        return None;
    }
    let bps = u16::from_le_bytes([sector[11], sector[12]]);
    if !matches!(bps, 512 | 1024 | 2048 | 4096) || sector[13] == 0 || !sector[13].is_power_of_two() {
        return None;
    }
    let fatsz16 = u16::from_le_bytes([sector[22], sector[23]]);
    let (lo, ty) = if fatsz16 == 0 { (71, &sector[82..90]) } else { (43, &sector[54..62]) };
    let is_fat32 = fatsz16 == 0 && u32::from_le_bytes([sector[36], sector[37], sector[38], sector[39]]) > 0;
    if !is_fat32 && fatsz16 == 0 {
        return None;
    }
    if !(ty.starts_with(b"FAT") || ty.iter().all(|&c| c == b' ' || c == 0)) {
        return None;
    }
    Some(String::from_utf8_lossy(&sector[lo..lo + 11]).trim_end().to_string())
}

/// Where a FAT32 volume's root directory starts and how long to read: (byte offset in the partition, bytes), from its boot sector.
pub fn fat32_root_dir(sector: &[u8]) -> Option<(u64, usize)> {
    fat32_label(sector)?;
    let bps = u16::from_le_bytes([sector[11], sector[12]]) as u64;
    let spc = sector[13] as u64;
    let rsvd = u16::from_le_bytes([sector[14], sector[15]]) as u64;
    let nfats = sector[16] as u64;
    let fatsz = u32::from_le_bytes([sector[36], sector[37], sector[38], sector[39]]) as u64;
    let root = u32::from_le_bytes([sector[44], sector[45], sector[46], sector[47]]) as u64;
    if fatsz == 0 || root < 2 {
        return None;
    }
    Some(((rsvd + nfats * fatsz) * bps + (root - 2) * spc * bps, (spc * bps).min(32768) as usize))
}

/// The volume-label entry (attribute 0x08, not a long-name entry) of a FAT root directory block, trimmed.
pub fn fat_label_in_root(dir: &[u8]) -> Option<String> {
    for e in dir.chunks_exact(32) {
        if e[0] == 0 {
            break;
        }
        if e[0] != 0xE5 && e[11] & 0x3F == 0x08 {
            return Some(String::from_utf8_lossy(&e[..11]).trim_end().to_string());
        }
    }
    None
}

/// Is this label the boot volume's (FAT labels are upper case by convention but some tools keep what they were given).
pub fn is_boot_label(l: &str) -> bool {
    l.trim().eq_ignore_ascii_case(BOOT_LABEL)
}

/// Label of an ext2/3/4 filesystem (`sb` is the 1024 bytes that start at byte offset 1024 of the partition).
pub fn ext4_label(sb: &[u8]) -> Option<String> {
    if sb.len() < 136 || sb[56] != 0x53 || sb[57] != 0xEF {
        return None;
    }
    let raw = &sb[120..136];
    let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
    Some(String::from_utf8_lossy(&raw[..end]).to_string())
}

/// Does this ext4 superblock say the volume was not cleanly unmounted (`needs_recovery`, bit 0x4 of `s_feature_incompat` at byte 0x60)?
/// Mounting it then replays the journal first, which on a slow USB stick with its write cache off took 37.6 s (KI-3977). `sb`: the 1024
/// bytes at byte offset 1024 of the partition.
pub fn ext4_needs_recovery(sb: &[u8]) -> bool {
    sb.len() >= 0x64 && sb[56] == 0x53 && sb[57] == 0xEF && u32::from_le_bytes([sb[0x60], sb[0x61], sb[0x62], sb[0x63]]) & 0x4 != 0
}

/// What the screen says while the data volume's journal is replayed (the logo alone for half a minute looked like a hang).
pub const RECOVERY_NOTICE: &str = "checking the data volume after an unclean shutdown; this can take up to a minute";

/// The line that repeats while that goes on, every 5 seconds.
pub fn recovery_progress(secs: u64) -> String {
    format!("still checking the data volume ({secs} s); please do not unplug the drive")
}

/// What a pointer file names.
#[derive(Debug, PartialEq, Eq, Clone)]
pub struct Pointer {
    pub id: String,
    pub size: Option<u64>,
}

/// An id is a plain folder name: letters, digits, `.`, `_`, `-`, 1 to 64 characters, never `..`.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id != "." && !id.contains("..") && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

impl Pointer {
    pub fn parse(text: &str) -> Option<Pointer> {
        let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
        let id = lines.next()?;
        if !valid_id(id) {
            return None;
        }
        let size = lines.find_map(|l| l.strip_prefix("size=")).and_then(|v| v.trim().parse().ok());
        Some(Pointer { id: id.to_string(), size })
    }
}

/// Where a root comes from.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Volume {
    Data,
    Boot,
}

/// A way of presenting a root: a squashfs image attached to a loop device, or a folder with the extracted files.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Kind {
    Image,
    Tree,
}

#[derive(Debug, PartialEq, Eq, Clone)]
pub struct Candidate {
    pub volume: Volume,
    pub kind: Kind,
    /// Path inside the volume, no leading slash.
    pub path: String,
    /// The size the pointer promised (an image of another size is a half-written update and is skipped).
    pub size: Option<u64>,
}

/// The roots to try, best first: the data volume's `current`, then its `previous` (rollback), then the seed on the boot volume.
/// `kind_of` says what `iyakki/root/<id>/` holds (an image file, a tree folder, or nothing usable).
pub fn candidates(current: Option<&Pointer>, previous: Option<&Pointer>, kind_of: &dyn Fn(&str) -> Option<Kind>, boot_seed: bool) -> Vec<Candidate> {
    let mut out = Vec::new();
    let mut seen: Vec<&str> = Vec::new();
    for p in [current, previous].into_iter().flatten() {
        if seen.contains(&p.id.as_str()) {
            continue;
        }
        seen.push(&p.id);
        let base = format!("{ROOTS_DIR}/{}", p.id);
        match kind_of(&base) {
            Some(Kind::Tree) => out.push(Candidate { volume: Volume::Data, kind: Kind::Tree, path: format!("{base}/tree"), size: None }),
            Some(Kind::Image) => out.push(Candidate { volume: Volume::Data, kind: Kind::Image, path: format!("{base}/root.sfs"), size: p.size }),
            None => {}
        }
    }
    if boot_seed {
        out.push(Candidate { volume: Volume::Boot, kind: Kind::Image, path: SEED_IMAGE.to_string(), size: None });
    }
    out
}

/// The first start of a stick written from the lean image: the partition after the boot volume is the image's blank 1 MiB one (the core
/// stretches and formats it later), so no IYAKKI-DATA label will ever appear and waiting `WAIT_FOR_SECOND_MS` for one is 3 s of logo for
/// nothing (4.4 s instead of 1.4 s to the root, QEMU and the Lenovo stick, 2026-12-04). `report` holds the scan's lines (`sda2 1 MB no known
/// file system`). Only that exact layout counts: a next partition of 4 MB or less with no file system.
pub fn blank_data_partition_follows(boot_dev: &str, report: &[String]) -> bool {
    let name = boot_dev.strip_prefix("/dev/").unwrap_or(boot_dev);
    let stem = name.trim_end_matches(|c: char| c.is_ascii_digit());
    let Some(num) = name[stem.len()..].parse::<u32>().ok().filter(|_| !stem.is_empty()) else { return false };
    let next = format!("{stem}{}", num + 1);
    report.iter().any(|l| {
        let mut w = l.split_whitespace();
        let (Some(n), Some(size), Some(unit)) = (w.next(), w.next(), w.next()) else { return false };
        let rest: Vec<&str> = w.collect();
        n == next && unit == "MB" && size.parse::<f64>().is_ok_and(|v| v <= 4.0) && rest == ["no", "known", "file", "system"]
    })
}

/// How long the first stage waits for the stick (a USB SSD appears 0.5 to 3 s after the kernel starts; behind a Mac's Thunderbolt/T2 chain possibly much later, so 60 s), and for the
/// second volume once the first one is there (both partitions of a disk are registered together; the extra seconds are for a slow scan).
pub const WAIT_FOR_DEVICES_MS: u64 = 60_000;
pub const WAIT_FOR_SECOND_MS: u64 = 3_000;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Wait {
    /// Both volumes are there, or one is and the other had its chance: go on.
    Go,
    /// Look again shortly.
    Keep,
    /// Nothing appeared in time: say so clearly and do not hang.
    GiveUp,
}

/// `since_first_ms`: time since the first of the two volumes was seen (None while none is), `since_start_ms`: time since the search began.
pub fn wait_decision(boot: bool, data: bool, since_first_ms: Option<u64>, since_start_ms: u64) -> Wait {
    if boot && data {
        return Wait::Go;
    }
    if (boot || data) && since_first_ms.is_some_and(|t| t >= WAIT_FOR_SECOND_MS) {
        return Wait::Go;
    }
    if since_start_ms > WAIT_FOR_DEVICES_MS {
        return if boot || data { Wait::Go } else { Wait::GiveUp };
    }
    Wait::Keep
}

/// Keep a text log bounded: `old` (what is in the file) plus `new`, at most `max` bytes, cut at a line start, newest kept.
pub fn bounded_log(old: &str, new: &str, max: usize) -> String {
    let all = format!("{old}{new}");
    if all.len() <= max {
        return all;
    }
    let mut cut = all.len() - max;
    while cut < all.len() && !all.is_char_boundary(cut) {
        cut += 1;
    }
    // start at the next line so no half line is kept
    let rest = &all[cut..];
    match rest.find('\n') {
        Some(i) => rest[i + 1..].to_string(),
        None => rest.to_string(),
    }
}

/// One `/dev/kmsg` record (`pri,seq,usec,flags;text`) as a log line `[ s.uuuuuu] text`; continuation lines (start with a space) are dropped.
pub fn kmsg_line(rec: &str) -> Option<String> {
    let first = rec.lines().next()?;
    let (head, text) = first.split_once(';')?;
    let usec: u64 = head.split(',').nth(2)?.parse().ok()?;
    Some(format!("[{:>5}.{:06}] {}", usec / 1_000_000, usec % 1_000_000, text))
}

/// Human size of a block device given its 512-byte sector count (`/sys/class/block/X/size`).
pub fn human_size(sectors: u64) -> String {
    let b = sectors * 512;
    if b >= 1 << 30 { format!("{:.1} GB", b as f64 / (1u64 << 30) as f64) } else { format!("{:.0} MB", b as f64 / (1u64 << 20) as f64) }
}

/// Mount options of the overlay that carries the writes (upper layer on tmpfs, which can be swapped out to zram/disk).
pub fn overlay_options(lower: &str, upper: &str, work: &str) -> String {
    format!("lowerdir={lower},upperdir={upper},workdir={work}")
}

// ------------------------------------------------------------------------------------------------ patch layers (docs/development/REMOTE-PATCH.md)

/// Hot patches (`iyakki dev patch`) live on the data volume: `iyakki/patches/active` lists the active ids (one per line, the one that wins first),
/// `iyakki/patches/<id>/layer/` is the tree that goes over the root as an extra overlay lower layer, `iyakki/patches/<id>/layer.txt` describes it
/// (see [`parse_layer_info`]). Nothing here is ever required for a boot: a patch that cannot be used is skipped, and after [`PATCH_GUARD_MAX`]
/// starts that did not reach the running system (`iyakki/patches/boot-count`, removed by the system once it is up) none is used.
pub const PATCHES_DIR: &str = "iyakki/patches";
pub const PATCH_GUARD_MAX: u32 = 3;
pub const PATCH_MAX_LAYERS: usize = 16;
pub const PATCH_MAX_ENTRIES: usize = 2000;

/// The ids named by the `active` file: valid ids only, each once, at most [`PATCH_MAX_LAYERS`].
pub fn parse_active(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for l in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        if valid_id(l) && !out.iter().any(|x| x == l) && out.len() < PATCH_MAX_LAYERS {
            out.push(l.to_string());
        }
    }
    out
}

/// What a patch layer must contain, as its `layer.txt` says.
#[derive(Debug, PartialEq, Eq, Clone)]
pub struct LayerInfo {
    pub id: String,
    /// The root id the patch was made for (`*`: any root).
    pub base: String,
    /// (kind, size, path in the layer): kind `file` (exact size), `link` or `del` (a whiteout) must exist.
    pub entries: Vec<(String, u64, String)>,
}

fn layer_path_ok(p: &str) -> bool {
    p.starts_with('/') && p.len() <= 400 && !p.contains(['\n', ',', ':']) && p.split('/').skip(1).all(|c| !c.is_empty() && c != "." && c != "..")
}

/// `iyakki-patch-layer 1`, `id=ID`, `base=ROOT-ID|*`, then lines `file SIZE /path`, `link 0 /path`, `del 0 /path`. Anything else is not a layer.
pub fn parse_layer_info(text: &str) -> Option<LayerInfo> {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    if lines.next()? != "iyakki-patch-layer 1" {
        return None;
    }
    let (mut id, mut base, mut entries) = (None, None, Vec::new());
    for l in lines {
        if let Some(v) = l.strip_prefix("id=") {
            id = Some(v.to_string()).filter(|v| valid_id(v));
        } else if let Some(v) = l.strip_prefix("base=") {
            base = Some(v.to_string()).filter(|v| v == "*" || valid_id(v));
        } else {
            let mut it = l.splitn(3, ' ');
            let (kind, size, path) = (it.next()?, it.next()?.parse::<u64>().ok()?, it.next()?);
            if !matches!(kind, "file" | "link" | "del") || !layer_path_ok(path) || entries.len() >= PATCH_MAX_ENTRIES {
                return None;
            }
            entries.push((kind.to_string(), size, path.to_string()));
        }
    }
    Some(LayerInfo { id: id?, base: base?, entries })
}

/// The id of the root a candidate path names (`iyakki/root/<id>/tree` gives `<id>`); None for the seed on the boot volume.
pub fn root_id_of(path: &str) -> Option<&str> {
    path.strip_prefix(ROOTS_DIR)?.strip_prefix('/')?.split('/').next().filter(|id| valid_id(id))
}

/// Which patch layers to put over the root, and why the others are not.
#[derive(Debug, PartialEq, Eq, Default)]
pub struct PatchPlan {
    /// Paths on the data volume (no leading slash), highest priority first.
    pub layers: Vec<String>,
    /// (id, reason) of every patch left out, for the log.
    pub skipped: Vec<(String, String)>,
    /// Too many starts in a row did not reach the running system: no patch is used.
    pub guard: bool,
}

/// Decide the layers. `attempts`: starts that began with patches and were not marked good; `root_id`: the id of the chosen root;
/// `read(path)`: a text file of the data volume; `stat(path)`: size of an entry there without following a link (None: missing).
pub fn plan_patches(active: &str, attempts: u32, root_id: Option<&str>, read: &dyn Fn(&str) -> Option<String>, stat: &dyn Fn(&str) -> Option<u64>) -> PatchPlan {
    let ids = parse_active(active);
    let mut plan = PatchPlan::default();
    if ids.is_empty() {
        return plan;
    }
    if attempts >= PATCH_GUARD_MAX {
        plan.guard = true;
        plan.skipped = ids.into_iter().map(|i| (i, format!("{attempts} starts in a row did not reach the system")) ).collect();
        return plan;
    }
    for id in ids {
        let base = format!("{PATCHES_DIR}/{id}");
        let skip = |why: &str| (id.clone(), why.to_string());
        let Some(info) = read(&format!("{base}/layer.txt")).and_then(|t| parse_layer_info(&t)) else {
            plan.skipped.push(skip("layer.txt is missing or not valid"));
            continue;
        };
        if info.id != id {
            plan.skipped.push(skip("layer.txt names another patch"));
            continue;
        }
        if info.base != "*" && Some(info.base.as_str()) != root_id {
            plan.skipped.push(skip(&format!("made for root {}, not this one (obsolete)", info.base)));
            continue;
        }
        let bad = info.entries.iter().find(|(k, size, p)| match stat(&format!("{base}/layer{p}")) {
            None => true,
            Some(n) => k == "file" && n != *size,
        });
        if let Some((_, _, p)) = bad {
            plan.skipped.push(skip(&format!("{p} is missing or has the wrong size")));
            continue;
        }
        plan.layers.push(format!("{base}/layer"));
    }
    plan
}

/// Overlay options with patch layers (full paths) over the root, which stays the lowest layer.
pub fn overlay_options_patched(patches: &[String], lower: &str, upper: &str, work: &str) -> String {
    let mut l = patches.join(":");
    if !l.is_empty() {
        l.push(':');
    }
    l.push_str(lower);
    overlay_options(&l, upper, work)
}

/// The start counter file's text as a number (anything unreadable counts as 0).
pub fn parse_count(text: &str) -> u32 {
    text.trim().parse().unwrap_or(0)
}

/// The kernel command line asks for a pause with a shell instead of the switch (`iyakki.stage1=shell`), or for the root
/// to be taken from one place only (`iyakki.root=boot` ignores updates on the data volume: the rollback of last resort).
#[derive(Debug, PartialEq, Eq, Default)]
pub struct Options {
    pub shell: bool,
    pub boot_only: bool,
    /// `iyakki.root=previous`: the root the last update replaced (the boot menu's "previous version" entry), never the current one.
    pub previous: bool,
    /// `iyakki.data=/dev/sdb2`: the data partition the person chose; without it the system takes the data volume of its own disk.
    pub data: Option<String>,
    /// `iyakki.root=ram` (F-SDK-2426): the root is the full RAM disk itself, no card is looked for (a network boot has no card).
    pub ram: bool,
    /// `iyakki.bootpart=<partuuid>` (KI-3941): the partition the loader (the firmware's start) came from; the boot volume is exactly that one.
    pub bootpart: Option<String>,
}

/// What to do about a root held in the RAM disk (F-SDK-2426).
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum RamRoot {
    /// Start the system that is already unpacked in the RAM disk (`/sbin/init`), no volume mounted.
    UseRamDisk,
    /// The card path decides (a volume was found, or the RAM disk holds no system).
    NoRamRoot,
    /// `iyakki.root=ram` was given but the RAM disk is the lean one (no `/sbin/init`): say so exactly, do not wait for a card.
    AskedButLean,
}

/// Decides whether the root comes from the RAM disk. `asked`: the command line word; `boot`/`data`: a volume was found;
/// `ram_has_system`: `/sbin/init` exists in the RAM disk (the full initrd has it, the lean one does not). Pure: main.rs reads the facts.
/// Asked for: the RAM disk wins even if a card is present (a network boot must not depend on a stray card). Not asked for: only when
/// no volume appeared at all and the RAM disk holds a whole system (the card-less last resort, instead of failing).
pub fn ram_root(asked: bool, boot: bool, data: bool, ram_has_system: bool) -> RamRoot {
    match (asked, ram_has_system) {
        (true, true) => RamRoot::UseRamDisk,
        (true, false) => RamRoot::AskedButLean,
        (false, true) if !boot && !data => RamRoot::UseRamDisk,
        _ => RamRoot::NoRamRoot,
    }
}

/// With `iyakki.root=ram` the search for a card is skipped altogether (it would only cost the 10 s wait).
pub fn skip_wait_for_card(o: &Options) -> bool {
    o.ram
}

pub fn options(cmdline: &str) -> Options {
    let mut o = Options::default();
    for t in cmdline.split_whitespace() {
        match t {
            "iyakki.stage1=shell" => o.shell = true,
            "iyakki.root=boot" => o.boot_only = true,
            "iyakki.root=previous" => o.previous = true,
            "iyakki.root=ram" => o.ram = true,
            _ => {
                if let Some(b) = t.strip_prefix("iyakki.bootpart=").and_then(bootpart_text) {
                    o.bootpart = Some(b);
                }
                if let Some(d) = t.strip_prefix("iyakki.data=").filter(|d| d.starts_with("/dev/")) {
                    o.data = Some(d.to_string());
                }
            }
        }
    }
    o
}

/// The colour of row `y` of `h` rows of the boot picture: the vertical gradient of GRUB's background (`iyakki-bg.png`: 7,14,28 at the top
/// to 3,5,12 at the bottom), so the screen goes from GRUB's picture to the boot animation without a black gap.
pub fn bg_colour(y: u32, h: u32) -> [u8; 3] {
    let t = if h <= 1 { 0.0 } else { y.min(h - 1) as f32 / (h - 1) as f32 };
    let mix = |a: f32, b: f32| (a + (b - a) * t).round() as u8;
    [mix(7.0, 3.0), mix(14.0, 5.0), mix(28.0, 12.0)]
}

/// One pixel of 32 or 16 bits as the framebuffer wants it, from the (offset, length) of its red, green and blue fields. `None` for a
/// layout that is not one of those (the screen is left alone).
pub fn pack_pixel(rgb: [u8; 3], bpp: u32, red: (u32, u32), green: (u32, u32), blue: (u32, u32)) -> Option<u32> {
    if !(bpp == 32 || bpp == 16) || [red, green, blue].iter().any(|(o, l)| *l == 0 || *l > 8 || o + l > bpp) {
        return None;
    }
    let f = |v: u8, (o, l): (u32, u32)| ((v as u32) >> (8 - l)) << o;
    Some(f(rgb[0], red) | f(rgb[1], green) | f(rgb[2], blue))
}

/// The disk a `/dev/...` partition or disk node belongs to: `/dev/sda2` -> `sda`, `/dev/nvme0n1p3` -> `nvme0n1`, `/dev/mmcblk0p2` -> `mmcblk0`.
pub fn disk_of(dev: &str) -> String {
    let n = dev.strip_prefix("/dev/").unwrap_or(dev);
    let digits_off = n.trim_end_matches(|c: char| c.is_ascii_digit());
    if (n.starts_with("nvme") || n.starts_with("mmcblk")) && digits_off.ends_with('p') && digits_off.len() > 1 {
        return digits_off[..digits_off.len() - 1].to_string();
    }
    if n.starts_with("nvme") || n.starts_with("mmcblk") {
        return n.to_string(); // the whole disk
    }
    digits_off.to_string()
}

/// The order the first stage looks at block devices in: sticks and virtual disks (`sd*`, `vd*`) first, the machine's own disks (nvme, mmc and
/// the rest) after them, each group by name.
///
/// WHY (2026-12-02): the first boot volume found decides which data volume is used (`pick_data`). In plain name order `nvme0n1p1` came before
/// `sda2`, so a stick booted on a MacBook Pro that had an older IYAKKI install on its own disk signed in against the Mac's data instead of the
/// stick's (accounts and passwords of the other volume). The stick the machine started from is a `sd` disk, so it is looked at first. To
/// remove: put the sort back and delete this function and its test.
pub fn scan_order(mut names: Vec<String>) -> Vec<String> {
    let stick_like = |n: &str| n.starts_with("sd") || n.starts_with("vd");
    names.sort_by(|a, b| (!stick_like(a)).cmp(&!stick_like(b)).then_with(|| a.cmp(b)));
    names
}

/// Which of the data volumes found is this system's: the one the person chose, else the one on the disk the boot volume is on. With a
/// boot volume found and no data volume on its disk the answer is `None`: it does not take another disk's. With no boot volume (a
/// data-only drive) the first one.
pub fn pick_data(boot: Option<&str>, candidates: &[String], choice: Option<&str>) -> Option<String> {
    if let Some(c) = choice {
        return candidates.iter().find(|d| d.as_str() == c).cloned();
    }
    match boot {
        Some(b) => candidates.iter().find(|d| disk_of(d) == disk_of(b)).cloned(),
        None => candidates.first().cloned(),
    }
}

/// The lines the first stage logs about its data choice (KI-3941): which data volume it took and why (the boot choice is `boot_lines`).
/// `boots`/`datas`: every boot volume and every IYAKKI-DATA volume seen.
pub fn choice_lines(boot: Option<&str>, data: Option<&str>, _boots: &[String], datas: &[String], choice: Option<&str>) -> Vec<String> {
    let mut out = Vec::new();
    let name = |d: &str| d.trim_start_matches("/dev/").to_string();
    out.push(match (data, boot, choice) {
        (Some(d), _, Some(c)) => format!("data: {} because the person chose it (iyakki.data={c})", name(d)),
        (Some(d), Some(b), None) => format!("data: {} because it is on the same disk ({}) as the boot volume {}", name(d), disk_of(b), name(b)),
        (Some(d), None, None) => format!("data: {} because no boot volume was found and it is the first data volume", name(d)),
        (None, Some(b), _) => {
            let others: Vec<String> = datas.iter().filter(|d| disk_of(d) != disk_of(b)).map(|d| name(d)).collect();
            if others.is_empty() {
                format!("data: none because the boot disk {} has no data volume yet", disk_of(b))
            } else {
                format!("data: none because the boot disk {} has no data volume; {} left alone (another disk's volume is not taken without iyakki.data=)", disk_of(b), others.join(", "))
            }
        }
        (None, None, _) => "data: none because no volume was found".to_string(),
    });
    out
}

// ---- Which disk did the firmware start from (KI-3941) ------------------------------------------------------------------------------
// The loader puts `iyakki.bootpart=<partuuid>` on the command line (GPT: the partition's GUID; MBR: `<disk signature>-<partition number>`,
// how Linux names it). The first stage finds the boot volume whose PARTUUID it is. udev is not running here, so the PARTUUID is worked out
// in-process: the partition number from sysfs, the signature or the GPT entry from the disk's first sectors.

/// How long a named boot partition may stay missing before the first stage settles for the first boot volume in name order (a USB stick
/// shows up seconds after the internal disk).
pub const BOOTPART_GRACE_MS: u64 = 15_000;

/// The PARTUUID of a partition (`/dev/sda1`), as Linux prints it (lower case). `sysfs` is the folder that holds `class/block/<name>/partition`
/// (`/sys`); `read(device, byte_offset, length)` reads from a whole disk (`/dev/sda`) and gives nothing when it cannot. `None` for a whole disk,
/// a disk without a partition table or with an MBR signature of 0 (those name nothing).
pub fn partuuid_of(dev: &str, sysfs: &std::path::Path, read: &dyn Fn(&str, u64, usize) -> Vec<u8>) -> Option<String> {
    let name = dev.strip_prefix("/dev/").unwrap_or(dev);
    let block = sysfs.join("class/block");
    let number: u32 = std::fs::read_to_string(block.join(name).join("partition")).ok()?.trim().parse().ok().filter(|n| *n >= 1)?;
    let disk = format!("/dev/{}", disk_of(name));
    let s0 = read(&disk, 0, 512);
    if s0.len() < 512 || s0[510] != 0x55 || s0[511] != 0xAA {
        return None;
    }
    let protective = (0..4).any(|i| s0[446 + 16 * i + 4] == 0xEE);
    if !protective {
        let sig = u32::from_le_bytes([s0[440], s0[441], s0[442], s0[443]]);
        return (sig != 0 && number <= 255).then(|| format!("{sig:08x}-{number:02x}"));
    }
    let sector: u64 = std::fs::read_to_string(block.join(disk_of(name)).join("queue/logical_block_size")).ok().and_then(|t| t.trim().parse().ok()).filter(|s| matches!(*s, 512 | 4096)).unwrap_or(512);
    let h = read(&disk, sector, 92);
    if h.len() < 92 || &h[0..8] != b"EFI PART" {
        return None;
    }
    let le64 = |b: &[u8]| u64::from_le_bytes(b.try_into().unwrap_or([0; 8]));
    let le32 = |b: &[u8]| u32::from_le_bytes(b.try_into().unwrap_or([0; 4]));
    let (lba, count, size) = (le64(&h[72..80]), le32(&h[80..84]) as u64, le32(&h[84..88]) as u64);
    if !(128..=4096).contains(&size) || number as u64 > count {
        return None;
    }
    let e = read(&disk, lba.checked_mul(sector)?.checked_add((number as u64 - 1) * size)?, size as usize);
    if e.len() < 32 || e[0..16].iter().all(|b| *b == 0) {
        return None; // an unused entry
    }
    let g = &e[16..32];
    Some(format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        g[3], g[2], g[1], g[0], g[5], g[4], g[7], g[6], g[8], g[9], g[10], g[11], g[12], g[13], g[14], g[15]
    ))
}

/// The partition the loader named, as a PARTUUID in lower case: a GUID or `<8 hex>-<2 hex>`; `None` for anything else.
pub fn bootpart_text(v: &str) -> Option<String> {
    let v = v.to_ascii_lowercase();
    let hex = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_hexdigit());
    let g: Vec<&str> = v.split('-').collect();
    let guid = g.len() == 5 && [8usize, 4, 4, 4, 12].iter().zip(&g).all(|(n, s)| hex(s, *n));
    let mbr = g.len() == 2 && hex(g[0], 8) && hex(g[1], 2);
    (guid || mbr).then_some(v)
}

/// What the first stage decided about the boot volume.
#[derive(Debug, PartialEq, Eq, Clone)]
pub enum BootPick {
    /// The boot volume whose PARTUUID the loader named: exactly the disk the firmware started from.
    Loader { dev: String, partuuid: String },
    /// The loader named a partition and no boot volume seen carries it (yet). `first`: the first boot volume in the scan order.
    NoMatch { partuuid: String, first: Option<String> },
    /// The loader named nothing: the first boot volume in the scan order (today's rule; a guess when more than one disk has one).
    Order { dev: String },
    None,
}

impl BootPick {
    /// The boot volume to use when nothing more is waited for.
    pub fn dev(&self) -> Option<&str> {
        match self {
            BootPick::Loader { dev, .. } | BootPick::Order { dev } => Some(dev),
            BootPick::NoMatch { first, .. } => first.as_deref(),
            BootPick::None => None,
        }
    }
}

/// Take the boot volume of `boots` (in scan order). With `bootpart` (from `iyakki.bootpart=`) exactly the volume whose PARTUUID (`uuid_of`)
/// matches; without it the first.
pub fn pick_boot(boots: &[String], bootpart: Option<&str>, uuid_of: &dyn Fn(&str) -> Option<String>) -> BootPick {
    match bootpart {
        Some(want) => {
            let want = want.to_ascii_lowercase();
            match boots.iter().find(|b| uuid_of(b).is_some_and(|u| u == want)) {
                Some(b) => BootPick::Loader { dev: b.clone(), partuuid: want },
                None => BootPick::NoMatch { partuuid: want, first: boots.first().cloned() },
            }
        }
        None => match boots.first() {
            Some(b) => BootPick::Order { dev: b.clone() },
            None => BootPick::None,
        },
    }
}

/// True while a named boot partition is missing and the grace has not run out: the volume must not be settled yet.
pub fn bootpart_still_waiting(pick: &BootPick, since_start_ms: u64) -> bool {
    matches!(pick, BootPick::NoMatch { .. }) && since_start_ms < BOOTPART_GRACE_MS
}

/// The lines logged about the boot choice (the data lines are `choice_lines`). `uuid_of` names the volumes that share the chosen one's PARTUUID.
pub fn boot_lines(pick: &BootPick, boots: &[String], uuid_of: &dyn Fn(&str) -> Option<String>) -> Vec<String> {
    let name = |d: &str| d.trim_start_matches("/dev/").to_string();
    let mut out = Vec::new();
    match pick {
        BootPick::Loader { dev, partuuid } => {
            out.push(format!("boot volume {} because the loader started from it (partuuid {partuuid})", name(dev)));
            let others: Vec<&String> = boots.iter().filter(|b| *b != dev).collect();
            let same: Vec<String> = others.iter().filter(|b| uuid_of(b).as_deref() == Some(partuuid.as_str())).map(|b| b.to_string()).collect();
            if !same.is_empty() {
                out.push(format!("{} has the same partuuid {partuuid}: two disks written from one image carry one id, the first was taken; write the sticks again with a current writer to give each its own", same.join(", ")));
            }
            let left: Vec<String> = others.iter().filter(|b| !same.contains(b)).map(|b| name(b)).collect();
            if !left.is_empty() {
                out.push(format!("other boot volumes seen: {} left alone", left.join(", ")));
            }
        }
        BootPick::NoMatch { partuuid, first } => out.push(format!(
            "the loader started from partuuid {partuuid} but no boot volume has it (boot volumes: {}); {}",
            if boots.is_empty() { "none".to_string() } else { boots.iter().map(|b| name(b)).collect::<Vec<_>>().join(", ") },
            match first {
                Some(f) => format!("falling back to the first in name order, {}", name(f)),
                None => "none to fall back to".to_string(),
            }
        )),
        BootPick::Order { dev } => {
            let mut disks: Vec<String> = boots.iter().map(|b| disk_of(b)).collect();
            disks.dedup();
            if disks.len() > 1 {
                out.push(format!("boot volumes on more than one disk ({}): the first stage cannot tell which one the computer started from and uses {dev}", boots.join(", ")));
                out.push("uses the first in name order; start from the stick through the firmware boot menu".to_string());
            }
        }
        BootPick::None => {}
    }
    out
}

// ---- One look at the block devices (KI-7650: the choice of volumes, testable without a kernel) -------------------------------------------
// `main.rs` calls this with `/sys` and a device read that never hangs; a test calls it with a made-up sysfs folder and disk image files,
// so "which volumes does a stick made by the installer start with, alone and beside another IYAKKI disk" is checked on the real bytes.

/// What one look at the block devices found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scan {
    /// The boot volume to use (`/dev/sda2`): the one the loader started from, else the first in the scan order.
    pub boot: Option<String>,
    /// This system's data volume: the person's choice, else the one on the boot volume's disk. Never another disk's.
    pub data: Option<String>,
    /// One line per block device looked at (`sda2 512 MB FAT "IYAKKI-BOOT"`).
    pub report: Vec<String>,
    /// Every boot volume and every IYAKKI-DATA volume seen, in the scan order.
    pub boots: Vec<String>,
    pub datas: Vec<String>,
    pub pick: BootPick,
}

/// Look at every block device under `sysfs` (`/sys`: `class/block/<name>/size`, `partition`) once. `read(device, byte offset, length)` reads
/// from `/dev/<name>` and gives nothing when it cannot. `internal`: the machine's own disks (nvme, mmc) are looked at too (see `main.rs`).
/// `choice`: `iyakki.data=`; `bootpart`: `iyakki.bootpart=`.
pub fn scan_volumes(sysfs: &std::path::Path, read: &dyn Fn(&str, u64, usize) -> Vec<u8>, internal: bool, choice: Option<&str>, bootpart: Option<&str>) -> Scan {
    let mut boots: Vec<String> = Vec::new();
    let mut datas: Vec<String> = Vec::new();
    let mut report = Vec::new();
    let block = sysfs.join("class/block");
    let names: Vec<String> = std::fs::read_dir(&block).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    // sticks before the machine's own disks (`scan_order`): without a loader-named partition the first boot volume found decides
    for n in scan_order(names) {
        // nvme: the internal disk of a Mac sits behind its T2 chip, where a read can stall for a long time, and a read stuck in the kernel
        // would also stop the final exec; the stick is a `sd` (USB, SATA) or `vd` (virtual) disk
        if ["loop", "ram", "zram", "dm-", "sr", "fd"].iter().any(|p| n.starts_with(p)) || (!internal && ["nvme", "mmcblk"].iter().any(|p| n.starts_with(p))) {
            continue;
        }
        let dev = format!("/dev/{n}");
        let sectors: u64 = std::fs::read_to_string(block.join(&n).join("size")).ok().and_then(|t| t.trim().parse().ok()).unwrap_or(0);
        let mut what = String::new();
        let sector0 = read(&dev, 0, 512);
        if let Some(l) = fat32_label(&sector0) {
            // the label of the boot sector, else the volume-label entry of the root directory (some formatters write only one of them)
            let mut shown = format!("FAT {l:?}");
            let mut is_boot = is_boot_label(&l);
            if !is_boot {
                if let Some((off, len)) = fat32_root_dir(&sector0) {
                    if let Some(rl) = fat_label_in_root(&read(&dev, off, len)) {
                        shown = format!("FAT {l:?} (root directory label {rl:?})");
                        is_boot = is_boot_label(&rl);
                    }
                }
            }
            what = shown;
            if is_boot {
                boots.push(dev.clone());
            }
        }
        if let Some(l) = ext4_label(&read(&dev, 1024, 1024)) {
            what = format!("ext {l:?}");
            if l == DATA_LABEL {
                datas.push(dev.clone());
            }
        }
        if what.is_empty() {
            what = if sector0.is_empty() { "unreadable".to_string() } else { "no known file system".to_string() };
        }
        report.push(format!("{n} {} {what}", human_size(sectors)));
    }
    // the boot volume: exactly the one the loader started from (`iyakki.bootpart=`), else the first in the scan order (KI-3941);
    // this system's own data volume (the person's choice, else the one on the boot volume's disk), not the first one found
    let pick = pick_boot(&boots, bootpart, &|d| partuuid_of(d, sysfs, read));
    let boot = pick.dev().map(|d| d.to_string());
    let data = pick_data(boot.as_deref(), &datas, choice);
    Scan { boot, data, report, boots, datas, pick }
}

// ---- The install record (owner guidance 2026-12-10) ---------------------------------------------------------------------------------
// The installer writes `boot/iyakki-disk.txt` on the boot volume of the disk it makes: which partition of THIS disk is its data volume
// (PARTUUID, number, label) and where the system is. The first stage reads it once the boot volume is mounted and takes exactly that
// data partition, so it does not have to guess. Without the record (a stick written from an image, an older install) the rule stays
// "the data volume on the boot volume's own disk, never another disk's". `iyakki_usb::install::disk_record_text` writes the same
// text (a test there parses it with this code).

/// The record's place on the boot volume.
pub const DISK_RECORD: &str = "boot/iyakki-disk.txt";
/// Its first line.
pub const DISK_RECORD_MAGIC: &str = "iyakki-disk-record 1";

/// What the installer wrote down about the disk it made.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DiskRecord {
    /// The data partition's PARTUUID (lower case), its number on the disk and its label.
    pub data_partuuid: Option<String>,
    pub data_partition: Option<u32>,
    pub data_label: Option<String>,
    /// Where the system is on the boot volume (`boot/root.sfs`, `boot/initrd`, `boot/layers.json`), its size and, when the installer
    /// copied it, its SHA-256 and version.
    pub system: Option<String>,
    pub system_bytes: Option<u64>,
    pub system_sha256: Option<String>,
    pub system_id: Option<String>,
}

impl DiskRecord {
    /// `None` unless the text starts with [`DISK_RECORD_MAGIC`]. Unknown lines are ignored; a PARTUUID that is not one is dropped.
    pub fn parse(text: &str) -> Option<DiskRecord> {
        let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#'));
        if lines.next()? != DISK_RECORD_MAGIC {
            return None;
        }
        let mut r = DiskRecord::default();
        for l in lines {
            let Some((k, v)) = l.split_once('=') else { continue };
            let v = v.trim();
            match k.trim() {
                "data-partuuid" => r.data_partuuid = bootpart_text(v),
                "data-partition" => r.data_partition = v.parse().ok().filter(|n| *n >= 1),
                "data-label" => r.data_label = Some(v.to_string()).filter(|v| !v.is_empty() && v.len() <= 32),
                "system" => r.system = Some(v.to_string()).filter(|v| !v.is_empty() && v.len() <= 200 && !v.contains("..")),
                "system-bytes" => r.system_bytes = v.parse().ok(),
                "system-sha256" => r.system_sha256 = Some(v.to_ascii_lowercase()).filter(|v| v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit())),
                "system-id" => r.system_id = Some(v.to_string()).filter(|v| valid_id(v)),
                _ => {}
            }
        }
        Some(r)
    }
}

/// The data volume once the boot volume's install record is known. `scan_data`: what the scan chose (the data volume on the boot
/// volume's disk, or the person's `iyakki.data=` choice when `choice` is set); `datas`: every IYAKKI-DATA volume seen. Returns the
/// volume to use and a line for the log when the record had a say. The record only ever names a partition of the boot volume's own
/// disk: a volume of another disk is never taken through it.
pub fn data_by_record(rec: Option<&DiskRecord>, boot: Option<&str>, scan_data: Option<&str>, datas: &[String], choice: bool, uuid_of: &dyn Fn(&str) -> Option<String>) -> (Option<String>, Option<String>) {
    let (Some(want), Some(b), false) = (rec.and_then(|r| r.data_partuuid.as_deref()), boot, choice) else { return (scan_data.map(str::to_string), None) };
    let name = |d: &str| d.trim_start_matches("/dev/").to_string();
    match datas.iter().find(|d| disk_of(d) == disk_of(b) && uuid_of(d).as_deref() == Some(want)) {
        Some(d) => (Some(d.clone()), Some(format!("data: {} because the install record on the boot volume names it (partuuid {want})", name(d)))),
        None => match scan_data {
            Some(d) => (Some(d.to_string()), Some(format!("the install record names data partition {want}, which is not a data volume on the boot disk {}; using {} of the same disk", disk_of(b), name(d)))),
            None => (None, Some(format!("the install record names data partition {want}: it is not a data volume yet (the first start makes it); no other disk's volume is taken"))),
        },
    }
}

// ---- What the failure screen may promise (KI-7651) ---------------------------------------------------------------------------------
// The old text always said "The next start uses the full boot by itself (the entry named IYAKKI)". That is only true where something
// reads the failure marker and a full RAM disk exists: GRUB's menu with `boot/initrd` beside `boot/initrd-lean`, or a Raspberry Pi volume
// with a full `initrd`. A drive that starts through the IYAKKI loader alone and holds only the small RAM disk (every lean image since the
// GRUB removal of 2026-12-02, and every disk installed from one) has no such fallback: the HP stick of 2026-12-10 printed the promise
// and then restarted into the same failure every 30 s.

/// What a failed fast start can fall back to on this boot volume.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Fallback {
    /// GRUB's menu reads the failure marker and a full RAM disk is on the volume: the next start is the full boot.
    GrubFull,
    /// A Raspberry Pi volume with a full RAM disk: `iyakki-boot.txt` is rewritten to it.
    PiFull,
    /// Nothing: the next start is this same fast start again.
    None,
}

/// Decide the fallback from what is on the boot volume. `boot_up`: the boot volume is mounted; `grub_cfg`: `boot/grub/grub.cfg` exists;
/// `lean_named`: `boot/initrd-lean` exists (so `boot/initrd` is the FULL RAM disk); `full`: `boot/initrd` exists; `pi`: the Pi's
/// `iyakki-boot.txt` exists; `pi_full`: the Pi volume's `initrd` exists.
pub fn fallback_of(boot_up: bool, grub_cfg: bool, lean_named: bool, full: bool, pi: bool, pi_full: bool) -> Fallback {
    if !boot_up {
        Fallback::None
    } else if pi {
        if pi_full { Fallback::PiFull } else { Fallback::None }
    } else if grub_cfg && lean_named && full {
        Fallback::GrubFull
    } else {
        Fallback::None
    }
}

/// The lines a person reads when the fast start cannot start: what is wrong, what the next start will do (only what is true for this
/// drive), and when the machine restarts.
pub fn failure_lines(why: &str, fallback: Fallback, restart_secs: u64) -> Vec<String> {
    let next = match fallback {
        Fallback::GrubFull => "Only a small log (boot/stage1.log) was written to the drive. The next start uses the full boot by itself (the entry named IYAKKI); it does not use the lean files.".to_string(),
        Fallback::PiFull => "Only a small log (boot/stage1.log) was written to the drive. The next start reads the full RAM disk by itself.".to_string(),
        Fallback::None => "Only a small log (boot/stage1.log) was written to the drive. This drive has no other way to start, so the next start will stop here again until the drive is made again or repaired: restarting does not fix it.".to_string(),
    };
    vec![
        format!("The fast start (lean boot) cannot start: {why}"),
        next,
        format!("This machine restarts by itself in {restart_secs} seconds. To look around instead, add iyakki.stage1=shell to the entry's command line."),
    ]
}

/// Said with "no usable system root" when the boot volume is fine, holds no system image and its disk has no data volume: that is exactly
/// what "Install to disk" made from a running lean stick before 2026-12-10 (KI-7650), so the person is told what to do about it.
pub const NO_SYSTEM_HINT: &str = "If this drive was made with \"Install to disk\" from a running IYAKKI stick: that installer copied the start files but not the system itself. Make the drive again with a current IYAKKI (Settings, Install to disk).";

/// Which source this first stage was built from: `iyakki-stage1-source-id=<16 hex digits>`, a hash of the crate's `src/*.rs` and `Cargo.toml`
/// worked out by `build.rs`. `dist/buildroot/stage1-fresh.sh` works out the same hash from the source tree and refuses to pack a program
/// that does not carry it (KI-7652: the image of 2026-12-08 carried a first stage older than 2026-12-04, which did not know
/// `iyakki.bootpart=`). The line is also logged at every start, so `boot/stage1.log` says which first stage ran.
pub const SOURCE_ID_LINE: &str = concat!("iyakki-stage1-source-id=", env!("IYAKKI_STAGE1_SOURCE_ID"));

// ---- Raspberry Pi boot volumes (F-ARM-11; docs/development/RASPBERRY-PI-PLAN.md section 1.3) -----------------------------------
// A Pi has no GRUB. The firmware reads `config.txt` from the boot volume, which ends by including `iyakki-boot.txt`; that one line names
// the RAM disk. When a fast start fails the first stage rewrites it to the full RAM disk (what GRUB's `iyakki-lean-failed` check does on a
// PC), so the next start takes the fallback by itself. The `board` file says which Pi the volume was made for.

/// The file the Pi firmware includes: which RAM disk the next start reads.
pub const PI_BOOT_TXT: &str = "iyakki-boot.txt";
/// The marker of a failed fast start on a Pi boot volume (at the root: there is no `boot/grub` there).
pub const PI_LEAN_FAILED: &str = "iyakki-lean-failed";
/// The `board` file text of a Raspberry Pi 5 boot volume.
pub const PI5_BOARD: &str = "rpi5";

/// The text of `iyakki-boot.txt` for the lean (`true`) or the full RAM disk. `iyakki_usb::rpiboot::iyakki_boot_txt` writes the same text when
/// the volume is made (a test there compares the two).
pub fn pi_boot_txt(lean: bool) -> String {
    format!(
        "# IYAKKI: which RAM disk the next start reads (written by the first stage after a failed fast start and by the running system when the fast tree is ready)\ninitramfs {} followkernel\n",
        if lean { "initrd-lean" } else { "initrd" }
    )
}

/// Which RAM disk an `iyakki-boot.txt` names: `Some(true)` lean, `Some(false)` full, `None` anything else.
pub fn pi_boot_txt_is_lean(text: &str) -> Option<bool> {
    let line = text.lines().map(str::trim).find(|l| l.starts_with("initramfs "))?;
    match line.split_whitespace().nth(1)? {
        "initrd-lean" => Some(true),
        "initrd" => Some(false),
        _ => None,
    }
}

/// The new text of `iyakki-boot.txt` after a failed fast start: the full RAM disk, but only when one exists on the volume (without it the
/// lean files stay: there is nothing to fall back to, and a start that cannot find its RAM disk would be worse). `None` leaves the file alone
/// (already full, unreadable, or no fallback). Lines other than the `initramfs` line are kept.
pub fn pi_boot_txt_after_failure(current: &str, full_present: bool) -> Option<String> {
    if !full_present || pi_boot_txt_is_lean(current) != Some(true) {
        return None;
    }
    let mut out: Vec<String> = current.lines().map(|l| if l.trim_start().starts_with("initramfs ") { "initramfs initrd followkernel".to_string() } else { l.to_string() }).collect();
    out.push(String::new());
    Some(out.join("\n"))
}

/// The board a device-tree model string names (`/proc/device-tree/model`, a NUL-terminated text): `rpi5` for the Pi 5, Pi 500 and Compute
/// Module 5 (all BCM2712), `rpi4` for Pi 4, 400 and CM4, `rpi3` for Pi 3 and Zero 2 W, `rpi-other` for any other Raspberry Pi, `None` when it
/// is not a Raspberry Pi at all (QEMU's virt machine, a PC).
pub fn board_of_model(model: &str) -> Option<&'static str> {
    let m = model.trim_matches(|c: char| c == '\0' || c.is_whitespace());
    let rest = m.strip_prefix("Raspberry Pi")?.trim_start();
    Some(if rest.starts_with("5 ") || rest.starts_with("500") || rest.starts_with("Compute Module 5") {
        "rpi5"
    } else if rest.starts_with("4 ") || rest.starts_with("400") || rest.starts_with("Compute Module 4") {
        "rpi4"
    } else if rest.starts_with("3 ") || rest.starts_with("Zero 2") {
        "rpi3"
    } else {
        "rpi-other"
    })
}

/// A volume made for one board must not start on another (plan 1.5, safeguard 5): `Err(message)` when the boot volume's `board` file and the
/// running Raspberry Pi differ. A volume without a `board` file (every PC image) and a machine that is not a Pi (QEMU, which is how the same
/// userspace is tested) are accepted.
pub fn board_check(board_file: Option<&str>, model: Option<&str>) -> Result<(), String> {
    let want = match board_file.map(str::trim).filter(|b| !b.is_empty()) {
        Some(b) => b,
        None => return Ok(()),
    };
    let Some(have) = model.and_then(board_of_model) else { return Ok(()) };
    if have == want {
        return Ok(());
    }
    let name = model.unwrap_or("").trim_matches(|c: char| c == '\0' || c.is_whitespace());
    Err(format!("this drive was made for a {want} board, and this computer is a {name} ({have}). Use the drive made for this board; nothing was changed"))
}

#[cfg(test)]
mod scan_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_blank_second_partition_of_a_first_start_is_not_waited_for() {
        let r = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let first = r(&["sda 8.0 GB no known file system", "sda1 414 MB FAT \"IYAKKI-BOOT\"", "sda2 1 MB no known file system"]);
        assert!(blank_data_partition_follows("/dev/sda1", &first));
        assert!(blank_data_partition_follows("sda1", &first));
        // a data volume that is already there, a big partition without a file system, an unreadable one, another disk's blank partition
        assert!(!blank_data_partition_follows("/dev/sda1", &r(&["sda1 414 MB FAT \"IYAKKI-BOOT\"", "sda2 29.4 GB ext \"IYAKKI-DATA\""])));
        assert!(!blank_data_partition_follows("/dev/sda1", &r(&["sda2 29.4 GB no known file system"])));
        assert!(!blank_data_partition_follows("/dev/sda1", &r(&["sda2 1 MB unreadable"])));
        assert!(!blank_data_partition_follows("/dev/sda1", &r(&["sdb2 1 MB no known file system"])));
        assert!(!blank_data_partition_follows("/dev/sda1", &[]), "no sibling listed yet: keep waiting");
        assert!(blank_data_partition_follows("/dev/nvme0n1p1", &r(&["nvme0n1p2 1 MB no known file system"])));
        assert!(!blank_data_partition_follows("/dev/sda", &first), "a whole disk has no next partition");
    }

    #[test]
    fn a_volume_that_needs_its_journal_replayed_is_recognised_from_the_superblock() {
        let mut sb = vec![0u8; 1024];
        sb[56] = 0x53;
        sb[57] = 0xEF;
        assert!(!ext4_needs_recovery(&sb), "clean");
        sb[0x60] = 0x04 | 0x40; // needs_recovery plus another incompat bit (extents)
        assert!(ext4_needs_recovery(&sb));
        sb[0x60] = 0x40;
        assert!(!ext4_needs_recovery(&sb), "extents alone is not recovery");
        sb[0x60] = 0x04;
        sb[56] = 0;
        assert!(!ext4_needs_recovery(&sb), "not an ext superblock");
        assert!(!ext4_needs_recovery(&[0x53, 0xEF]) && !ext4_needs_recovery(&[]));
        assert!(RECOVERY_NOTICE.contains("data volume") && RECOVERY_NOTICE.contains("unclean"));
        assert!(recovery_progress(15).contains("15 s"));
    }

    #[test]
    fn the_scan_looks_at_a_stick_before_a_machines_own_disk_so_the_boot_volume_it_finds_first_is_the_stick_s() {
        // found 2026-12-02: a stick booted on a MacBook Pro signed in against the Mac's own IYAKKI-DATA. The scan went through the block
        // devices in plain name order, so `nvme0n1p1` (the Mac's old IYAKKI-BOOT) came before `sda2` (the stick's) and the first boot
        // volume found decided which data volume was used.
        let names: Vec<String> = ["nvme0n1p1", "nvme0n1p2", "sda2", "sda3", "loop3", "mmcblk0p1", "vda1"].iter().map(|s| s.to_string()).collect();
        let order = scan_order(names);
        assert_eq!(order, ["sda2", "sda3", "vda1", "loop3", "mmcblk0p1", "nvme0n1p1", "nvme0n1p2"], "sd and vd disks first, the machine's own disks last, each group by name");
        assert_eq!(scan_order(Vec::new()), Vec::<String>::new());
    }

    #[test]
    fn the_first_screen_is_grubs_gradient_in_the_framebuffers_own_pixel_format() {
        assert_eq!(bg_colour(0, 1080), [7, 14, 28]);
        assert_eq!(bg_colour(1079, 1080), [3, 5, 12]);
        assert_eq!(bg_colour(5000, 1080), [3, 5, 12], "past the end stays at the last row");
        assert_eq!(bg_colour(0, 0), [7, 14, 28]);
        // XRGB8888 (red at 16, green at 8, blue at 0) and RGB565
        assert_eq!(pack_pixel([7, 14, 28], 32, (16, 8), (8, 8), (0, 8)), Some(0x070e1c));
        assert_eq!(pack_pixel([255, 255, 255], 16, (11, 5), (5, 6), (0, 5)), Some(0xffff));
        assert_eq!(pack_pixel([1, 2, 3], 24, (16, 8), (8, 8), (0, 8)), None, "24 bits is left alone");
        assert_eq!(pack_pixel([1, 2, 3], 32, (16, 0), (8, 8), (0, 8)), None);
    }

    #[test]
    fn a_system_takes_its_own_data_volume_not_the_first_one_found() {
        assert_eq!(disk_of("/dev/sda2"), "sda");
        assert_eq!(disk_of("/dev/nvme0n1p3"), "nvme0n1");
        assert_eq!(disk_of("/dev/mmcblk0p2"), "mmcblk0");
        assert_eq!(disk_of("/dev/vdb12"), "vdb");
        let both = vec!["/dev/nvme0n1p2".to_string(), "/dev/sda3".to_string()];
        assert_eq!(pick_data(Some("/dev/sda2"), &both, None).as_deref(), Some("/dev/sda3"), "the stick's own, though nvme sorts first");
        assert_eq!(pick_data(Some("/dev/nvme0n1p1"), &both, None).as_deref(), Some("/dev/nvme0n1p2"));
        assert_eq!(pick_data(Some("/dev/sdb1"), &both, None), None, "no volume on its own disk: none of the others");
        assert_eq!(pick_data(Some("/dev/sda2"), &both, Some("/dev/nvme0n1p2")).as_deref(), Some("/dev/nvme0n1p2"), "the person's choice wins");
        assert_eq!(pick_data(Some("/dev/sda2"), &both, Some("/dev/sdz9")), None);
        assert_eq!(pick_data(None, &both, None).as_deref(), Some("/dev/nvme0n1p2"));
    }

    #[test]
    fn the_data_choice_is_logged_with_its_reason() {
        let v = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let l = choice_lines(Some("/dev/sda1"), Some("/dev/sda2"), &v(&["/dev/sda1"]), &v(&["/dev/sda2"]), None);
        assert_eq!(l, ["data: sda2 because it is on the same disk (sda) as the boot volume sda1"]);
        // the stick has no data volume yet, another stick has one: not taken, and the line names it
        let l = choice_lines(Some("/dev/sda1"), None, &v(&["/dev/sda1"]), &v(&["/dev/sdb2"]), None);
        assert_eq!(l.len(), 1);
        assert!(l[0].starts_with("data: none because the boot disk sda has no data volume") && l[0].contains("sdb2 left alone"), "{l:?}");
        // two sticks with a boot volume each: the ambiguity is said by `boot_lines` now, the data line stays one line
        let l = choice_lines(Some("/dev/sda1"), Some("/dev/sda2"), &v(&["/dev/sda1", "/dev/sdb1"]), &v(&["/dev/sda2", "/dev/sdb2"]), None);
        assert_eq!(l.len(), 1);
        // one disk with several volumes is not an ambiguity
        assert_eq!(choice_lines(Some("/dev/sda1"), None, &v(&["/dev/sda1", "/dev/sda3"]), &v(&[]), None).len(), 1);
        assert_eq!(choice_lines(None, None, &v(&[]), &v(&[]), None), ["data: none because no volume was found"]);
        assert!(choice_lines(Some("/dev/sda1"), Some("/dev/sdb2"), &v(&["/dev/sda1"]), &v(&["/dev/sdb2"]), Some("/dev/sdb2"))[0].contains("the person chose it"));
    }


    // ---- KI-3941: which disk did the firmware start from (the loader's `iyakki.bootpart=`) ----

    /// A fake disk: sector 0 with an MBR (signature, one partition type) or a protective MBR plus a GPT of the given partition GUIDs.
    fn fake_mbr(sig: u32, ptype: u8) -> Vec<u8> {
        let mut d = vec![0u8; 4096];
        d[440..444].copy_from_slice(&sig.to_le_bytes());
        d[446 + 4] = ptype;
        d[510] = 0x55;
        d[511] = 0xAA;
        d
    }
    fn fake_gpt(guids: &[[u8; 16]]) -> Vec<u8> {
        let mut d = fake_mbr(0, 0xEE);
        d[512..520].copy_from_slice(b"EFI PART");
        d[512 + 72..512 + 80].copy_from_slice(&2u64.to_le_bytes()); // entries at LBA 2
        d[512 + 80..512 + 84].copy_from_slice(&(guids.len() as u32).to_le_bytes());
        d[512 + 84..512 + 88].copy_from_slice(&128u32.to_le_bytes());
        for (i, g) in guids.iter().enumerate() {
            let o = 1024 + i * 128;
            d[o] = 0xAF; // a type GUID that is not all zero
            d[o + 16..o + 32].copy_from_slice(g);
        }
        d
    }
    /// A fake sysfs with the given block devices (name, partition number or None for a whole disk) and a reader over fake disk contents.
    fn fake_sysfs(tag: &str, devs: &[(&str, Option<u32>)]) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!("iyakki-stage1-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for (n, part) in devs {
            let d = root.join("class/block").join(n);
            std::fs::create_dir_all(&d).unwrap();
            if let Some(p) = part {
                std::fs::write(d.join("partition"), format!("{p}\n")).unwrap();
            }
        }
        root
    }
    fn reader(disks: Vec<(&'static str, Vec<u8>)>) -> impl Fn(&str, u64, usize) -> Vec<u8> {
        move |dev: &str, off: u64, len: usize| {
            let Some((_, bytes)) = disks.iter().find(|(n, _)| *n == dev) else { return Vec::new() };
            let off = off as usize;
            if off + len > bytes.len() { Vec::new() } else { bytes[off..off + len].to_vec() }
        }
    }

    #[test]
    fn the_partuuid_of_an_mbr_partition_is_the_disk_signature_and_the_partition_number_as_linux_names_it() {
        let sys = fake_sysfs("mbr", &[("sda", None), ("sda1", Some(1)), ("sda2", Some(2)), ("sdb", None), ("sdb1", Some(1))]);
        let rd = reader(vec![("/dev/sda", fake_mbr(0x1a2b3c4d, 0x0c)), ("/dev/sdb", fake_mbr(0x41465300, 0x0c))]);
        assert_eq!(partuuid_of("/dev/sda1", &sys, &rd).as_deref(), Some("1a2b3c4d-01"));
        assert_eq!(partuuid_of("/dev/sda2", &sys, &rd).as_deref(), Some("1a2b3c4d-02"));
        assert_eq!(partuuid_of("/dev/sdb1", &sys, &rd).as_deref(), Some("41465300-01"));
        assert_eq!(partuuid_of("/dev/sda", &sys, &rd), None, "a whole disk has no partition number");
        assert_eq!(partuuid_of("/dev/sdz1", &sys, &rd), None, "a device that is not there");
        // a disk whose signature is 0 names nothing; a sector 0 without the 55 AA mark is not an MBR; an unreadable disk gives nothing
        let rd0 = reader(vec![("/dev/sda", fake_mbr(0, 0x0c)), ("/dev/sdb", vec![0u8; 4096])]);
        assert_eq!(partuuid_of("/dev/sda1", &sys, &rd0), None);
        assert_eq!(partuuid_of("/dev/sdb1", &sys, &rd0), None);
        assert_eq!(partuuid_of("/dev/sda1", &sys, &reader(vec![])), None);
        let _ = std::fs::remove_dir_all(&sys);
    }

    #[test]
    fn the_partuuid_of_a_gpt_partition_is_its_unique_guid_read_from_the_table() {
        let sys = fake_sysfs("gpt", &[("nvme0n1", None), ("nvme0n1p1", Some(1)), ("nvme0n1p2", Some(2))]);
        // the GUID 7c8130a9-2b0d-4e7d-b116-8210629a84ab as the table stores it (first three groups little endian)
        let g1 = [0xa9, 0x30, 0x81, 0x7c, 0x0d, 0x2b, 0x7d, 0x4e, 0xb1, 0x16, 0x82, 0x10, 0x62, 0x9a, 0x84, 0xab];
        let g2 = [1u8; 16];
        let rd = reader(vec![("/dev/nvme0n1", fake_gpt(&[g1, g2]))]);
        assert_eq!(partuuid_of("/dev/nvme0n1p1", &sys, &rd).as_deref(), Some("7c8130a9-2b0d-4e7d-b116-8210629a84ab"));
        assert_eq!(partuuid_of("/dev/nvme0n1p2", &sys, &rd).as_deref(), Some("01010101-0101-0101-0101-010101010101"));
        let sys3 = fake_sysfs("gpt3", &[("nvme0n1", None), ("nvme0n1p3", Some(3))]);
        assert_eq!(partuuid_of("/dev/nvme0n1p3", &sys3, &rd), None, "a partition number past the table");
        let _ = std::fs::remove_dir_all(&sys);
        let _ = std::fs::remove_dir_all(&sys3);
    }

    fn two_disks(tag: &str, internal_gpt: bool) -> (std::path::PathBuf, impl Fn(&str, u64, usize) -> Vec<u8>, Vec<String>) {
        let sys = fake_sysfs(tag, &[("nvme0n1", None), ("nvme0n1p1", Some(1)), ("sda", None), ("sda1", Some(1))]);
        let internal = if internal_gpt { fake_gpt(&[[0x22; 16]]) } else { fake_mbr(0x41465300, 0x0c) };
        let rd = reader(vec![("/dev/nvme0n1", internal), ("/dev/sda", fake_mbr(0x6f1d02c9, 0x0c))]);
        // the scan order puts the stick first
        (sys, rd, vec!["/dev/sda1".to_string(), "/dev/nvme0n1p1".to_string()])
    }

    #[test]
    fn the_boot_volume_is_the_one_the_loader_started_from_not_the_first_in_name_order() {
        for internal_gpt in [false, true] {
            let (sys, rd, boots) = two_disks(if internal_gpt { "pick-gpt" } else { "pick-mbr" }, internal_gpt);
            let uuid = |d: &str| partuuid_of(d, &sys, &rd);
            let nvme = if internal_gpt { "22222222-2222-2222-2222-222222222222" } else { "41465300-01" };
            // the loader started from the stick: the stick, though it is listed second here and `nvme0n1p1` sorts first in plain name order
            let boots_nvme_first = vec![boots[1].clone(), boots[0].clone()];
            assert_eq!(pick_boot(&boots_nvme_first, Some("6f1d02c9-01"), &uuid), BootPick::Loader { dev: "/dev/sda1".into(), partuuid: "6f1d02c9-01".into() });
            // the loader started from the internal disk: the internal disk
            assert_eq!(pick_boot(&boots, Some(nvme), &uuid), BootPick::Loader { dev: "/dev/nvme0n1p1".into(), partuuid: nvme.into() });
            // upper case in the command line is the same name
            assert_eq!(pick_boot(&boots, Some("6F1D02C9-01"), &uuid), BootPick::Loader { dev: "/dev/sda1".into(), partuuid: "6f1d02c9-01".into() });
            // the loader named a partition no boot volume has: nothing is guessed, the caller decides (wait, then fall back)
            assert_eq!(pick_boot(&boots, Some("deadbeef-01"), &uuid), BootPick::NoMatch { partuuid: "deadbeef-01".into(), first: Some("/dev/sda1".into()) });
            // no name from the loader: today's rule, the first in the order the scan gave
            assert_eq!(pick_boot(&boots, None, &uuid), BootPick::Order { dev: "/dev/sda1".into() });
            assert_eq!(pick_boot(&[], None, &uuid), BootPick::None);
            assert_eq!(pick_boot(&[], Some("deadbeef-01"), &uuid), BootPick::NoMatch { partuuid: "deadbeef-01".into(), first: None });
            let _ = std::fs::remove_dir_all(&sys);
        }
    }

    #[test]
    fn two_stick_ids_from_one_image_would_clash_so_only_a_distinct_partuuid_picks() {
        // two boot volumes with the SAME partuuid (two sticks written from one image before the writer stamped ids): the first of them, and
        // the pick says it is the loader's (the log line shows the id; the person sees the writer's remedy in the docs)
        let sys = fake_sysfs("clash", &[("sda", None), ("sda1", Some(1)), ("sdb", None), ("sdb1", Some(1))]);
        let rd = reader(vec![("/dev/sda", fake_mbr(0x41465300, 0x0c)), ("/dev/sdb", fake_mbr(0x41465300, 0x0c))]);
        let boots = vec!["/dev/sda1".to_string(), "/dev/sdb1".to_string()];
        let pick = pick_boot(&boots, Some("41465300-01"), &|d| partuuid_of(d, &sys, &rd));
        assert_eq!(pick, BootPick::Loader { dev: "/dev/sda1".into(), partuuid: "41465300-01".into() });
        assert!(boot_lines(&pick, &boots, &|d| partuuid_of(d, &sys, &rd)).iter().any(|l| l.contains("same partuuid") && l.contains("/dev/sdb1")), "the clash is said");
        let _ = std::fs::remove_dir_all(&sys);
    }

    #[test]
    fn the_boot_choice_is_logged_with_its_reason() {
        let v = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let none = |_: &str| None;
        let boots = v(&["/dev/sda1", "/dev/nvme0n1p1"]);
        let l = boot_lines(&BootPick::Loader { dev: "/dev/sda1".into(), partuuid: "6f1d02c9-01".into() }, &boots, &none);
        assert_eq!(l[0], "boot volume sda1 because the loader started from it (partuuid 6f1d02c9-01)");
        assert!(l.iter().any(|x| x.contains("nvme0n1p1") && x.contains("left alone")), "{l:?}");
        let l = boot_lines(&BootPick::NoMatch { partuuid: "deadbeef-01".into(), first: Some("/dev/sda1".into()) }, &boots, &none);
        assert!(l[0].contains("deadbeef-01") && l[0].contains("no boot volume has it"), "{l:?}");
        // no name from the loader and more than one disk: today's line and the second, clearly worded one
        let l = boot_lines(&BootPick::Order { dev: "/dev/sda1".into() }, &boots, &none);
        assert!(l.iter().any(|x| x.contains("cannot tell which one the computer started from and uses /dev/sda1")), "{l:?}");
        assert!(l.iter().any(|x| x == "uses the first in name order; start from the stick through the firmware boot menu"), "{l:?}");
        // one disk: nothing to say
        assert!(boot_lines(&BootPick::Order { dev: "/dev/sda1".into() }, &v(&["/dev/sda1", "/dev/sda3"]), &none).is_empty());
        assert!(boot_lines(&BootPick::None, &[], &none).is_empty());
    }

    #[test]
    fn a_named_boot_partition_that_is_not_there_yet_is_waited_for_then_given_up() {
        // the stick shows up after the internal disk was read: do not take the internal volume at once
        let no_match = BootPick::NoMatch { partuuid: "6f1d02c9-01".into(), first: Some("/dev/nvme0n1p1".into()) };
        assert!(bootpart_still_waiting(&no_match, 0));
        assert!(bootpart_still_waiting(&no_match, BOOTPART_GRACE_MS - 1));
        assert!(!bootpart_still_waiting(&no_match, BOOTPART_GRACE_MS), "after the grace the fall back is taken (and logged)");
        let named = BootPick::NoMatch { partuuid: "6f1d02c9-01".into(), first: None };
        assert!(bootpart_still_waiting(&named, 100));
        assert!(!bootpart_still_waiting(&BootPick::Loader { dev: "/dev/sda1".into(), partuuid: "x".into() }, 0));
        assert!(!bootpart_still_waiting(&BootPick::Order { dev: "/dev/sda1".into() }, 0));
        assert!(!bootpart_still_waiting(&BootPick::None, 0));
    }

    #[test]
    fn the_command_line_names_the_boot_partition_in_either_form() {
        assert_eq!(options("quiet iyakki.bootpart=41465300-01 x").bootpart.as_deref(), Some("41465300-01"));
        assert_eq!(options("iyakki.bootpart=7C8130A9-2B0D-4E7D-B116-8210629A84AB").bootpart.as_deref(), Some("7c8130a9-2b0d-4e7d-b116-8210629a84ab"));
        assert_eq!(options("iyakki.bootpart=whatever").bootpart, None, "not a partuuid: ignored, the old rule applies");
        assert_eq!(options("iyakki.bootpart=").bootpart, None);
        assert_eq!(options("quiet").bootpart, None);
    }

    #[test]
    fn labels_are_read_from_the_first_sectors() {
        let mut s = vec![0u8; 512];
        s[82..90].copy_from_slice(b"FAT32   ");
        s[71..82].copy_from_slice(b"IYAKKI-BOOT");
        s[11..13].copy_from_slice(&512u16.to_le_bytes());
        s[13] = 8;
        s[36] = 1;
        s[510] = 0x55;
        s[511] = 0xAA;
        assert_eq!(fat32_label(&s).as_deref(), Some(BOOT_LABEL));
        s[511] = 0;
        assert_eq!(fat32_label(&s), None);
        let mut e = vec![0u8; 1024];
        e[56] = 0x53;
        e[57] = 0xEF;
        e[120..131].copy_from_slice(b"IYAKKI-DATA");
        assert_eq!(ext4_label(&e).as_deref(), Some(DATA_LABEL));
        e[57] = 0;
        assert_eq!(ext4_label(&e), None);
        assert_eq!(ext4_label(&[0; 10]), None);
    }

    #[test]
    fn fat_labels_are_found_whatever_the_formatter_did() {
        let mut s = vec![0u8; 512];
        s[510] = 0x55;
        s[511] = 0xAA;
        s[11..13].copy_from_slice(&512u16.to_le_bytes());
        s[13] = 8;
        s[36] = 1; // FAT32: sectors per FAT in the 32-bit field
        s[71..82].copy_from_slice(b"IYAKKI-BOOT");
        // type text empty (some formatters): still FAT32
        assert_eq!(fat32_label(&s).as_deref(), Some("IYAKKI-BOOT"));
        s[82..90].copy_from_slice(b"FAT32   ");
        assert_eq!(fat32_label(&s).as_deref(), Some("IYAKKI-BOOT"));
        s[82..90].copy_from_slice(b"NTFS    ");
        assert_eq!(fat32_label(&s), None);
        // lower case and padding
        s[82..90].copy_from_slice(b"FAT32   ");
        s[71..82].copy_from_slice(b"iyakki-boot");
        assert!(is_boot_label(&fat32_label(&s).unwrap()));
        // FAT16 (small volume): label at 43, type text at 54, sectors per FAT in the 16-bit field
        let mut f = vec![0u8; 512];
        f[510] = 0x55;
        f[511] = 0xAA;
        f[11..13].copy_from_slice(&512u16.to_le_bytes());
        f[13] = 4;
        f[22] = 100;
        f[43..54].copy_from_slice(b"IYAKKI-BOOT");
        f[54..62].copy_from_slice(b"FAT16   ");
        assert_eq!(fat32_label(&f).as_deref(), Some("IYAKKI-BOOT"));
        // a label that exists only as a root directory entry (the boot sector says NO NAME)
        s[71..82].copy_from_slice(b"NO NAME    ");
        assert_eq!(fat32_label(&s).as_deref(), Some("NO NAME"));
        s[14] = 32;
        s[16] = 2;
        s[44] = 2;
        assert_eq!(fat32_root_dir(&s), Some(((32 + 2) * 512, 4096)));
        let mut dir = vec![0u8; 128];
        dir[..11].copy_from_slice(b"BOOT       ");
        dir[11] = 0x10;
        dir[32] = 0x41;
        dir[32 + 11] = 0x0F; // a long-name entry is not the label
        dir[64..75].copy_from_slice(b"IYAKKI-BOOT");
        dir[64 + 11] = 0x08;
        assert_eq!(fat_label_in_root(&dir).as_deref(), Some("IYAKKI-BOOT"));
        assert_eq!(fat_label_in_root(&[0u8; 64]), None);
        assert_eq!(fat32_label(&[0u8; 512]), None);
    }

    #[test]
    fn pointer_files_are_parsed_strictly() {
        assert_eq!(Pointer::parse("0.1.0-alpha.2\nsize=123\n"), Some(Pointer { id: "0.1.0-alpha.2".into(), size: Some(123) }));
        assert_eq!(Pointer::parse("a1\n"), Some(Pointer { id: "a1".into(), size: None }));
        for bad in ["", "\n", "../etc", "a/b", "a b", "..", ".", &"x".repeat(65)] {
            assert_eq!(Pointer::parse(bad), None, "{bad:?}");
        }
        assert_eq!(Pointer::parse("a1\nsize=oops").unwrap().size, None);
    }

    #[test]
    fn roots_are_tried_current_then_previous_then_the_seed() {
        let cur = Pointer { id: "n2".into(), size: Some(10) };
        let prev = Pointer { id: "n1".into(), size: None };
        let kinds = |p: &str| match p {
            "iyakki/root/n2" => Some(Kind::Image),
            "iyakki/root/n1" => Some(Kind::Tree),
            _ => None,
        };
        let c = candidates(Some(&cur), Some(&prev), &kinds, true);
        assert_eq!(c.iter().map(|c| c.path.as_str()).collect::<Vec<_>>(), ["iyakki/root/n2/root.sfs", "iyakki/root/n1/tree", "boot/root.sfs"]);
        assert_eq!(c[0].size, Some(10));
        assert_eq!(c[2].volume, Volume::Boot);
        // a pointer to something that is not there is skipped; the same id twice is tried once; no seed, no candidate
        assert_eq!(candidates(Some(&Pointer { id: "gone".into(), size: None }), None, &kinds, false), vec![]);
        assert_eq!(candidates(Some(&cur), Some(&cur), &kinds, false).len(), 1);
        assert_eq!(candidates(None, None, &kinds, true).len(), 1);
    }

    #[test]
    fn the_wait_for_a_late_usb_disk_is_bounded_and_ends_clearly() {
        // nothing yet: keep looking (a USB SSD shows up 0.5 to 3 s in) until 60 s, then give up (the message and restart)
        assert_eq!(wait_decision(false, false, None, 0), Wait::Keep);
        assert_eq!(wait_decision(false, false, None, 3_000), Wait::Keep);
        assert_eq!(wait_decision(false, false, None, 40_000), Wait::Keep);
        assert_eq!(wait_decision(false, false, None, 60_000), Wait::Keep);
        assert_eq!(wait_decision(false, false, None, 60_001), Wait::GiveUp);
        // both there: go at once
        assert_eq!(wait_decision(true, true, Some(0), 1_400), Wait::Go);
        // only one: the other gets 3 s from the moment the first appeared, then the first is used alone (the root decides what is usable)
        assert_eq!(wait_decision(true, false, Some(0), 1_400), Wait::Keep);
        assert_eq!(wait_decision(true, false, Some(2_999), 4_400), Wait::Keep);
        assert_eq!(wait_decision(false, true, Some(3_000), 4_400), Wait::Go);
        // a stick that appears at the very end is still used
        assert_eq!(wait_decision(true, false, Some(0), 60_500), Wait::Go);
    }

    #[test]
    fn the_log_on_the_stick_stays_bounded_and_keeps_whole_lines() {
        assert_eq!(bounded_log("a\n", "b\n", 100), "a\nb\n");
        let old = "l1\nl2\nl3\n".repeat(10);
        let out = bounded_log(&old, "new line\n", 40);
        assert!(out.len() <= 40 && out.ends_with("new line\n") && out.starts_with('l') && out.lines().all(|l| l == "l1" || l == "l2" || l == "l3" || l == "new line"));
        assert_eq!(kmsg_line("6,339,5140900,-;stage1: started\n SUBSYSTEM=x\n").as_deref(), Some("[    5.140900] stage1: started"));
        assert_eq!(kmsg_line("garbage"), None);
        assert_eq!(human_size(4096), "2 MB");
        assert_eq!(human_size(1 << 31), "1024.0 GB");
    }

    #[test]
    fn overlay_and_cmdline() {
        assert_eq!(overlay_options("/l", "/u", "/w"), "lowerdir=/l,upperdir=/u,workdir=/w");
        assert_eq!(options("quiet iyakki.stage1=shell iyakki.root=boot"), Options { shell: true, boot_only: true, previous: false, data: None, ram: false, bootpart: None });
        assert_eq!(options("quiet iyakki.root=previous"), Options { previous: true, ..Options::default() });
        assert_eq!(options("iyakki.data=/dev/sdb2").data.as_deref(), Some("/dev/sdb2"));
        assert_eq!(options("iyakki.data=ram").data, None, "ram is not a partition");
        assert_eq!(options("quiet"), Options::default());
    }

    fn layer_txt(id: &str, base: &str, entries: &[&str]) -> String {
        format!("iyakki-patch-layer 1\nid={id}\nbase={base}\n{}\n", entries.join("\n"))
    }

    /// A data volume as a map: file texts and entry sizes.
    fn vol(files: &[(&str, String)], sizes: &[(&str, u64)]) -> (std::collections::HashMap<String, String>, std::collections::HashMap<String, u64>) {
        (files.iter().map(|(k, v)| (k.to_string(), v.clone())).collect(), sizes.iter().map(|(k, v)| (k.to_string(), *v)).collect())
    }

    #[test]
    fn no_patches_dir_means_no_layers_and_the_old_overlay() {
        let (f, s) = vol(&[], &[]);
        let p = plan_patches("", 0, Some("n1"), &|x| f.get(x).cloned(), &|x| s.get(x).copied());
        assert_eq!(p, PatchPlan::default());
        assert_eq!(overlay_options_patched(&[], "/lower", "/u", "/w"), overlay_options("/lower", "/u", "/w"));
        // an active file naming nothing usable
        assert!(parse_active("../x\n a b\n").is_empty());
    }

    #[test]
    fn a_valid_patch_layer_goes_over_the_root_newest_first() {
        let (f, s) = vol(
            &[
                ("iyakki/patches/p2/layer.txt", layer_txt("p2", "*", &["file 12 /usr/bin/kubectl", "del 0 /etc/old.conf"])),
                ("iyakki/patches/p1/layer.txt", layer_txt("p1", "n1", &["file 5 /etc/asound.conf", "link 0 /usr/bin/x"])),
            ],
            &[("iyakki/patches/p2/layer/usr/bin/kubectl", 12), ("iyakki/patches/p2/layer/etc/old.conf", 0), ("iyakki/patches/p1/layer/etc/asound.conf", 5), ("iyakki/patches/p1/layer/usr/bin/x", 9)],
        );
        let p = plan_patches("p2\np1\np2\n", 0, Some("n1"), &|x| f.get(x).cloned(), &|x| s.get(x).copied());
        assert_eq!(p.layers, ["iyakki/patches/p2/layer", "iyakki/patches/p1/layer"]);
        assert!(p.skipped.is_empty() && !p.guard);
        let full: Vec<String> = p.layers.iter().map(|l| format!("/s/data/{l}")).collect();
        assert_eq!(overlay_options_patched(&full, "/lower", "/u", "/w"), "lowerdir=/s/data/iyakki/patches/p2/layer:/s/data/iyakki/patches/p1/layer:/lower,upperdir=/u,workdir=/w");
        // a patch made for another root (a newer tree replaced it) is skipped, one for any root is kept
        let p = plan_patches("p2\np1", 0, Some("n2"), &|x| f.get(x).cloned(), &|x| s.get(x).copied());
        assert_eq!(p.layers, ["iyakki/patches/p2/layer"]);
        assert!(p.skipped[0].1.contains("obsolete"));
        // the seed root has no id: only patches for any root
        assert_eq!(plan_patches("p2\np1", 0, None, &|x| f.get(x).cloned(), &|x| s.get(x).copied()).layers.len(), 1);
        assert_eq!(root_id_of("iyakki/root/n1/tree"), Some("n1"));
        assert_eq!(root_id_of("boot/root.sfs"), None);
    }

    #[test]
    fn a_corrupt_or_incomplete_patch_is_skipped_not_fatal() {
        let (f, s) = vol(
            &[
                ("iyakki/patches/good/layer.txt", layer_txt("good", "*", &["file 3 /etc/a"])),
                ("iyakki/patches/bad/layer.txt", "garbage {".to_string()),
                ("iyakki/patches/short/layer.txt", layer_txt("short", "*", &["file 100 /etc/b"])),
                ("iyakki/patches/other/layer.txt", layer_txt("not-other", "*", &[])),
                ("iyakki/patches/evil/layer.txt", layer_txt("evil", "*", &["file 1 /../../etc/shadow"])),
            ],
            &[("iyakki/patches/good/layer/etc/a", 3), ("iyakki/patches/short/layer/etc/b", 99)],
        );
        let p = plan_patches("bad\nshort\ngone\nother\nevil\ngood", 0, Some("n1"), &|x| f.get(x).cloned(), &|x| s.get(x).copied());
        assert_eq!(p.layers, ["iyakki/patches/good/layer"]);
        assert_eq!(p.skipped.iter().map(|(i, _)| i.as_str()).collect::<Vec<_>>(), ["bad", "short", "gone", "other", "evil"]);
        assert!(p.skipped[1].1.contains("wrong size"));
        assert_eq!(parse_layer_info("iyakki-patch-layer 2\nid=a\nbase=*\n"), None);
        assert_eq!(parse_layer_info("iyakki-patch-layer 1\nid=a\n"), None);
        assert_eq!(parse_layer_info("iyakki-patch-layer 1\nid=a\nbase=*\nfile x /a\n"), None);
        assert_eq!(parse_layer_info("iyakki-patch-layer 1\nid=a\nbase=*\nfile 1 /a,b\n"), None);
    }

    #[test]
    fn repeated_failed_starts_switch_the_patches_off() {
        let (f, s) = vol(&[("iyakki/patches/p/layer.txt", layer_txt("p", "*", &["file 1 /etc/a"]))], &[("iyakki/patches/p/layer/etc/a", 1)]);
        let go = |n| plan_patches("p", n, Some("n1"), &|x| f.get(x).cloned(), &|x| s.get(x).copied());
        assert_eq!(go(0).layers.len(), 1);
        assert_eq!(go(PATCH_GUARD_MAX - 1).layers.len(), 1);
        let g = go(PATCH_GUARD_MAX);
        assert!(g.guard && g.layers.is_empty() && g.skipped.len() == 1);
        assert!(go(99).guard);
        assert_eq!((parse_count("2\n"), parse_count("x"), parse_count("")), (2, 0, 0));
    }

    #[test]
    fn a_failed_fast_start_on_a_pi_switches_the_ram_disk_file_to_the_full_one_only_when_there_is_one() {
        let lean = pi_boot_txt(true);
        assert_eq!(pi_boot_txt_is_lean(&lean), Some(true));
        assert_eq!(pi_boot_txt_is_lean(&pi_boot_txt(false)), Some(false));
        assert_eq!(pi_boot_txt_is_lean("# nothing\n"), None);
        assert_eq!(pi_boot_txt_is_lean("initramfs other followkernel\n"), None);
        let after = pi_boot_txt_after_failure(&lean, true).expect("a fallback exists");
        assert_eq!(pi_boot_txt_is_lean(&after), Some(false));
        assert!(after.starts_with("# IYAKKI"), "the comment line is kept");
        assert_eq!(after.matches("initramfs").count(), 1, "one directive");
        assert_eq!(pi_boot_txt_after_failure(&lean, false), None, "no full RAM disk on the volume: keep the lean one");
        assert_eq!(pi_boot_txt_after_failure(&after, true), None, "already full: nothing to write (no write on every start)");
        assert_eq!(pi_boot_txt_after_failure("garbage", true), None, "an unreadable file is left alone");
        // a person's extra line survives
        let extra = format!("{lean}arm_boost=1\n");
        let r = pi_boot_txt_after_failure(&extra, true).unwrap();
        assert!(r.contains("arm_boost=1") && r.contains("initramfs initrd followkernel"));
    }

    #[test]
    fn the_board_is_read_from_the_device_tree_model_and_a_volume_for_another_pi_is_refused() {
        assert_eq!(board_of_model("Raspberry Pi 5 Model B Rev 1.0\0"), Some("rpi5"));
        assert_eq!(board_of_model("Raspberry Pi 500 Rev 1.0"), Some("rpi5"));
        assert_eq!(board_of_model("Raspberry Pi Compute Module 5 Rev 1.0"), Some("rpi5"));
        assert_eq!(board_of_model("Raspberry Pi 4 Model B Rev 1.5"), Some("rpi4"));
        assert_eq!(board_of_model("Raspberry Pi 3 Model B Plus Rev 1.3"), Some("rpi3"));
        assert_eq!(board_of_model("Raspberry Pi Zero 2 W Rev 1.0"), Some("rpi3"));
        assert_eq!(board_of_model("Raspberry Pi Model B Rev 2"), Some("rpi-other"));
        assert_eq!(board_of_model("linux,dummy-virt"), None, "QEMU's virt machine is not a Pi");
        assert_eq!(board_of_model(""), None);
        let pi5 = Some("Raspberry Pi 5 Model B Rev 1.0\0");
        assert_eq!(board_check(Some("rpi5\n"), pi5), Ok(()));
        assert_eq!(board_check(None, pi5), Ok(()), "a PC image has no board file");
        assert_eq!(board_check(Some("rpi5"), Some("linux,dummy-virt")), Ok(()), "the same userspace boots in QEMU");
        assert_eq!(board_check(Some("rpi5"), None), Ok(()), "no model readable: do not refuse");
        assert_eq!(board_check(Some(""), pi5), Ok(()));
        let e = board_check(Some("rpi3"), pi5).unwrap_err();
        assert!(e.contains("made for a rpi3 board") && e.contains("Raspberry Pi 5 Model B") && e.contains("nothing was changed"), "{e}");
        assert!(!e.contains('\0'), "the NUL of the device tree text is not shown");
        assert_eq!(PI5_BOARD, "rpi5");
    }

    // F-SDK-2426: a network boot has no card, so the root is the full RAM disk itself.
    #[test]
    fn with_no_card_the_root_is_taken_from_the_full_ram_disk() {
        // the command line word asks for it from the start: no 10 s wait for a drive that cannot exist
        assert!(options("console=ttyAMA10 iyakki.root=ram").ram);
        assert!(!options("console=ttyAMA10").ram);
        assert_eq!(ram_root(true, false, false, true), RamRoot::UseRamDisk, "asked for, nothing to wait for");
        assert_eq!(ram_root(true, true, true, true), RamRoot::UseRamDisk, "asked for: even a card that is there is not read");
        // not asked for: only the last resort, when no volume appeared AND the RAM disk holds a whole system
        assert_eq!(ram_root(false, false, false, true), RamRoot::UseRamDisk, "no card found, a full RAM disk: use it");
        assert_eq!(ram_root(false, true, false, true), RamRoot::NoRamRoot, "a card volume was found: the card path decides");
        assert_eq!(ram_root(false, false, true, true), RamRoot::NoRamRoot);
        assert_eq!(ram_root(false, false, false, false), RamRoot::NoRamRoot, "the lean RAM disk has no system: the old failure message stays");
        // asked for but the RAM disk is the lean one: say that exactly, never fall through to waiting for a card
        assert_eq!(ram_root(true, false, false, false), RamRoot::AskedButLean);
        // the wait loop is skipped only when the word was given
        assert!(skip_wait_for_card(&options("iyakki.root=ram")));
        assert!(!skip_wait_for_card(&options("iyakki.root=boot")));
        assert_eq!(options("iyakki.root=ram iyakki.stage1=shell").shell, true, "other words still work beside it");
    }
    // F-SDK-2426 (test-phase 2026-12-08): every combination of the four facts, and the words that must not be taken for the one word.
    #[test]
    fn the_ram_root_decision_is_right_for_all_sixteen_combinations_and_only_the_exact_word_asks_for_it() {
        for bits in 0..16u8 {
            let (asked, boot, data, has) = (bits & 1 != 0, bits & 2 != 0, bits & 4 != 0, bits & 8 != 0);
            let want = if asked && has {
                RamRoot::UseRamDisk
            } else if asked {
                RamRoot::AskedButLean
            } else if has && !boot && !data {
                RamRoot::UseRamDisk
            } else {
                RamRoot::NoRamRoot
            };
            assert_eq!(ram_root(asked, boot, data, has), want, "asked={asked} boot={boot} data={data} ram_has_system={has}");
        }
        for not_the_word in ["iyakki.root=ramdisk", "iyakki.root=RAM", "xiyakki.root=ram", "iyakki.root=ra", "root=ram", "iyakki.root=ram,boot"] {
            assert!(!options(not_the_word).ram, "{not_the_word}");
            assert!(!skip_wait_for_card(&options(not_the_word)), "{not_the_word}: the card is still waited for");
        }
        // the word anywhere in a long line, and asking for RAM does not clear the other words (the decision, not the parsing, lets RAM win)
        let o = options("console=ttyAMA10,115200 quiet iyakki.root=ram iyakki.root=boot iyakki.data=/dev/sdb2 iyakki.stage1=shell");
        assert!(o.ram && o.boot_only && o.shell && o.data.as_deref() == Some("/dev/sdb2"));
        assert_eq!(ram_root(o.ram, true, true, true), RamRoot::UseRamDisk, "RAM wins over a card that is there");
        assert_eq!(options(""), Options::default());
    }

}
