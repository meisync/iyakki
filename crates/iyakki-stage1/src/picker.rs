//! F-BOOT-50: the first stage lists what it found instead of guessing. Pure parts only (the system calls are in `main.rs`).

use crate::BootPick;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum DiskKind {
    Usb,
    Nvme,
    Sata,
    SdCard,
    Virtual,
    Other,
}

#[derive(Debug, PartialEq, Eq, Clone)]
pub struct Release {
    pub version: String,
    pub variant: Option<String>,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Role {
    Boot,
    Data,
}

/// One volume found, with everything the list shows.
#[derive(Debug, PartialEq, Eq, Clone)]
pub struct Found {
    pub dev: String,
    pub role: Role,
    pub label: String,
    pub partuuid: Option<String>,
    pub disk: String,
    pub kind: DiskKind,
    pub removable: bool,
    pub model: String,
    pub sectors: u64,
    pub release: Option<Release>,
}

#[derive(Debug, PartialEq, Eq, Clone)]
pub struct Row {
    pub found: Found,
    pub started_from: bool,
    pub taken: bool,
}

#[derive(Debug, PartialEq, Eq, Clone)]
pub struct Listing {
    pub boots: Vec<Row>,
    pub datas: Vec<Row>,
    /// The boot volume is certain (the loader named it); false when it is a guess by name order, or when more than one boot volume carries the
    /// loader's id (two sticks written from one image share an MBR disk id: the loader's id names both).
    pub certain: bool,
    /// Two or more boot volumes carry the id the loader named: the first stage cannot tell which one the firmware started from.
    pub same_id: bool,
    pub hold_ms: u64,
}

pub const HOLD_SURE_MS: u64 = 3_000;
pub const HOLD_GUESS_MS: u64 = 8_000;

/// The disk type from the name and the kernel's device path (`readlink /sys/class/block/<disk>`): `/usb` in the path is a USB disk, `/ata`
/// a SATA disk, `/virtio` a virtual one. Without a path nothing is claimed beyond what the name says (nvme, mmcblk, vd).
pub fn disk_kind(disk: &str, device_link: &str) -> DiskKind {
    if disk.starts_with("nvme") {
        DiskKind::Nvme
    } else if disk.starts_with("mmcblk") {
        DiskKind::SdCard
    } else if disk.starts_with("vd") || device_link.contains("/virtio") {
        DiskKind::Virtual
    } else if device_link.contains("/usb") {
        DiskKind::Usb
    } else if device_link.contains("/ata") {
        DiskKind::Sata
    } else {
        DiskKind::Other
    }
}

/// How the list names a disk type.
pub fn kind_words(kind: DiskKind, removable: bool) -> &'static str {
    match (kind, removable) {
        (DiskKind::Usb, true) => "USB stick",
        (DiskKind::Usb, false) => "USB disk",
        (DiskKind::Nvme, _) => "internal NVMe disk",
        (DiskKind::Sata, _) => "internal SATA disk",
        (DiskKind::SdCard, _) => "SD card or eMMC",
        (DiskKind::Virtual, _) => "virtual disk",
        (DiskKind::Other, true) => "removable disk",
        (DiskKind::Other, false) => "disk of unknown type",
    }
}

/// Keep only plain characters of a text read from a disk that may not be ours: it is written on the screen.
fn plain(s: &str, extra: &str) -> String {
    s.chars().filter(|c| c.is_ascii_alphanumeric() || extra.contains(*c)).collect()
}

/// `boot/iyakki-release` (`VERSION=`, `VARIANT=` lines). No version, no release.
pub fn parse_release(text: &str) -> Option<Release> {
    let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)).map(|v| plain(v.trim(), ".+_~-")).filter(|v| !v.is_empty());
    Some(Release { version: get("VERSION=")?, variant: get("VARIANT=") })
}

/// Everything the list shows about one volume. `sys(disk, what)` reads the kernel's view of a whole disk: `what` is `link` (the device path),
/// `removable`, `model` or `vendor`. `release_text` is `boot/iyakki-release` when it was read from a boot volume.
pub fn describe(dev: &str, role: Role, label: &str, sectors: u64, partuuid: Option<String>, sys: &dyn Fn(&str, &str) -> Option<String>, release_text: Option<&str>) -> Found {
    let disk = crate::disk_of(dev);
    let kind = disk_kind(&disk, &sys(&disk, "link").unwrap_or_default());
    let removable = sys(&disk, "removable").is_some_and(|t| t.trim() == "1");
    let words = |w: &str| plain(&sys(&disk, w).unwrap_or_default(), " ._+-/");
    let (vendor, model) = (words("vendor"), words("model"));
    let model = [vendor.trim(), model.trim()].iter().filter(|s| !s.is_empty() && **s != "ATA").copied().collect::<Vec<_>>().join(" ");
    Found {
        dev: dev.to_string(),
        role,
        label: plain(label, "-_ "),
        partuuid,
        disk,
        kind,
        removable,
        model,
        sectors,
        release: release_text.and_then(parse_release),
    }
}

/// The list to show, or `None` when nothing is to be shown: with at most one boot volume and at most one data volume there is nothing to choose
/// from and the start is exactly what it was. `pick` is the first stage's boot decision, `data` the data volume it takes (both unchanged by
/// the list: the automatic choice stays, the list only says what it is). The order is the scan order (sticks first, then by name), whatever order
/// the volumes were found in.
pub fn listing(boots: Vec<Found>, datas: Vec<Found>, pick: &BootPick, data: Option<&str>) -> Option<Listing> {
    if boots.len() <= 1 && datas.len() <= 1 {
        return None;
    }
    let mut boots = boots;
    let mut datas = datas;
    let key = |f: &Found| (!(f.dev.starts_with("/dev/sd") || f.dev.starts_with("/dev/vd")), f.dev.clone());
    boots.sort_by_key(key);
    datas.sort_by_key(key);
    let taken_boot = pick.dev();
    let loader_dev = match pick {
        BootPick::Loader { dev, .. } => Some(dev.as_str()),
        _ => None,
    };
    // the loader's id on more than one boot volume: the id names none of them in particular (ids compared as the first stage does, in lower case)
    let same_id = match pick {
        BootPick::Loader { partuuid, .. } => boots.iter().filter(|f| f.partuuid.as_deref().is_some_and(|u| u.eq_ignore_ascii_case(partuuid))).count() > 1,
        _ => false,
    };
    let loader_dev = loader_dev.filter(|_| !same_id);
    let certain = loader_dev.is_some() || boots.len() <= 1;
    Some(Listing {
        boots: boots.into_iter().map(|f| Row { started_from: loader_dev == Some(f.dev.as_str()), taken: taken_boot == Some(f.dev.as_str()), found: f }).collect(),
        datas: datas.into_iter().map(|f| Row { started_from: false, taken: data == Some(f.dev.as_str()), found: f }).collect(),
        certain,
        same_id,
        hold_ms: if certain { HOLD_SURE_MS } else { HOLD_GUESS_MS },
    })
}

fn size_text(sectors: u64) -> String {
    crate::human_size(sectors)
}

fn row_lines(n: usize, r: &Row, system: Option<&Release>) -> [String; 2] {
    let f = &r.found;
    let name = f.dev.trim_start_matches("/dev/");
    let sys = match (&f.role, system) {
        (_, Some(rel)) => format!("IYAKKI {}{}", rel.version, rel.variant.as_ref().map(|v| format!(" ({v})")).unwrap_or_default()),
        (Role::Boot, None) => "IYAKKI, version not known".to_string(),
        (Role::Data, None) => "system not known".to_string(),
    };
    let mut marks = Vec::new();
    if r.started_from {
        marks.push("started from");
    }
    marks.push(if r.taken { "TAKEN" } else { "left alone" });
    let model = if f.model.is_empty() { String::new() } else { format!(", {}", f.model) };
    [
        format!("{} {n}. {name}: {sys} [{}]", if r.taken { ">" } else { " " }, marks.join(", ")),
        format!("      {}{model}, {}, label {}", kind_words(f.kind, f.removable), size_text(f.sectors), f.label),
    ]
}

/// The screen text. `remaining_s`: the seconds left before the start goes on with the choice marked TAKEN.
pub fn screen_lines(l: &Listing, remaining_s: Option<u64>) -> Vec<String> {
    let mut out = vec!["IYAKKI found more than one drive it could start from:".to_string(), String::new()];
    out.push("Boot volumes (the system):".to_string());
    for (i, r) in l.boots.iter().enumerate() {
        out.extend(row_lines(i + 1, r, r.found.release.as_ref()));
    }
    if !l.datas.is_empty() {
        out.push(String::new());
        out.push("Data volumes (the accounts and files):".to_string());
        for (i, r) in l.datas.iter().enumerate() {
            let system = l.boots.iter().find(|b| b.found.disk == r.found.disk).and_then(|b| b.found.release.as_ref());
            out.extend(row_lines(i + 1, r, system));
        }
        if l.datas.iter().all(|r| !r.taken) {
            out.push("There is no data volume on the boot disk, so none of these is taken.".to_string());
            out.push("(Another drive's data is never used without being asked.)".to_string());
        }
    }
    out.push(String::new());
    match l.boots.iter().find(|r| r.taken) {
        Some(t) if l.certain => out.push(format!("Starting the system on {}, the one the computer started from.", t.found.dev.trim_start_matches("/dev/"))),
        Some(t) => {
            if l.same_id {
                out.push("Two of these drives carry the same disk id (written from one image), so".to_string());
            }
            out.push("IYAKKI cannot tell which one the computer started from".to_string());
            out.push(format!("and takes {} (first in order), as before.", t.found.dev.trim_start_matches("/dev/")));
        }
        None => out.push("No boot volume is taken.".to_string()),
    }
    out.push("To start another one, choose it in the computer's boot menu".to_string());
    out.push("(the key that opens it depends on the computer).".to_string());
    if let Some(s) = remaining_s {
        out.push(format!("Starting in {s} s."));
    }
    out
}

#[cfg(test)]
#[path = "picker_tests.rs"]
mod picker_tests;
