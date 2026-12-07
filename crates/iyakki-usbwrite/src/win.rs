//! Windows side of the lean writer (F-SDK-9982): the disks are `\\.\PhysicalDriveN`, their facts come from
//! DeviceIoControl (storage property: bus type and removable flag; drive geometry: size; drive layout: partitions;
//! volume disk extents: which volume sits on which disk), volumes are released with FSCTL_LOCK_VOLUME and
//! FSCTL_DISMOUNT_VOLUME and the final flush is FlushFileBuffers.
//!
//! This file is portable on purpose: the judging of a disk, the name handling and the parsers of the byte blocks
//! Windows returns compile and run on every system, so the unit tests on Linux use fixture structs and
//! hand-built byte blocks. Only `winsys.rs` (behind `cfg(windows)`) calls the real system, through a [`Source`].
//!
//! Every fact is optional in spirit: when a safety fact cannot be read the disk is treated as the worse case
//! (not removable, system volume unknown means refused), never the other way round.

use crate::{Disk, Partition, Platform, Refusal};
use std::path::PathBuf;

/// The bus a disk sits on (STORAGE_BUS_TYPE).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Bus {
    Usb,
    Sd,
    Mmc,
    Sata,
    Ata,
    Scsi,
    Sas,
    Nvme,
    Raid,
    Iscsi,
    Virtual,
    FileBackedVirtual,
    Spaces,
    Other(u32),
}

impl Bus {
    pub fn from_code(c: u32) -> Bus {
        match c {
            7 => Bus::Usb,
            12 => Bus::Sd,
            13 => Bus::Mmc,
            11 => Bus::Sata,
            3 => Bus::Ata,
            1 => Bus::Scsi,
            10 => Bus::Sas,
            17 => Bus::Nvme,
            8 => Bus::Raid,
            9 => Bus::Iscsi,
            14 => Bus::Virtual,
            15 => Bus::FileBackedVirtual,
            16 => Bus::Spaces,
            o => Bus::Other(o),
        }
    }
    /// A disk made of software, a network or a file: never a stick.
    pub fn is_virtual(self) -> bool {
        matches!(self, Bus::Virtual | Bus::FileBackedVirtual | Bus::Spaces | Bus::Iscsi)
    }
    /// The buses a stick or a card in a reader shows up on.
    pub fn is_external_kind(self) -> bool {
        matches!(self, Bus::Usb | Bus::Sd | Bus::Mmc)
    }
}

/// One volume that has an extent on the disk.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct VolumeFacts {
    /// `\\?\Volume{GUID}\`
    pub guid_path: String,
    /// `E:` and so on (mount points that are drive letters).
    pub letters: Vec<String>,
    pub label: String,
    /// The volume Windows itself is installed on (the folder GetWindowsDirectory names).
    pub holds_windows: bool,
    /// The volume holds pagefile.sys, swapfile.sys or hiberfil.sys.
    pub holds_paging: bool,
}

/// One partition in the layout of the disk.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LayoutPart {
    pub number: u32,
    pub bytes: u64,
    /// MBR active flag (the partition the machine boots from) or GPT type EFI System Partition.
    pub boot: bool,
}

/// Everything known about one disk when it is judged.
#[derive(Debug, Clone, PartialEq)]
pub struct DiskFacts {
    pub number: u32,
    pub bus: Bus,
    pub removable_media: bool,
    pub bytes: u64,
    pub model: String,
    pub partitions: Vec<LayoutPart>,
    pub volumes: Vec<VolumeFacts>,
    /// The drive layout could not be read (so a boot partition cannot be excluded).
    pub layout_unknown: bool,
}

/// Where the Windows facts come from: the real system (`winsys.rs`) or a fake in the tests.
pub trait Source {
    /// The numbers N of `\\.\PhysicalDriveN` that exist.
    fn disk_numbers(&self) -> Vec<u32>;
    fn facts(&self, number: u32) -> Option<DiskFacts>;
    /// Lock and dismount every volume of the disk and keep the locks until the program ends.
    fn lock_and_dismount(&self, number: u32) -> Result<(), String>;
}

/// `1`, `PhysicalDrive1`, `physicaldrive1`, `\\.\PhysicalDrive1` or `//./PhysicalDrive1` to `PhysicalDrive1`.
/// Anything else is returned as it is (and then refused as not a disk name).
pub fn normalise_name(name: &str) -> String {
    let t = name.trim();
    let t = t.strip_prefix("\\\\.\\").or_else(|| t.strip_prefix("//./")).unwrap_or(t);
    let numbered = |digits: &str| {
        let n = digits.trim_start_matches('0');
        format!("PhysicalDrive{}", if n.is_empty() { "0" } else { n })
    };
    if !t.is_empty() && t.chars().all(|c| c.is_ascii_digit()) {
        return numbered(t);
    }
    match t.get(..13) {
        Some(p) if p.eq_ignore_ascii_case("PhysicalDrive") && t.len() > 13 && t[13..].chars().all(|c| c.is_ascii_digit()) => numbered(&t[13..]),
        _ => t.to_string(),
    }
}

/// The number in `PhysicalDriveN`.
pub fn number_of(name: &str) -> Option<u32> {
    name.strip_prefix("PhysicalDrive")?.parse().ok()
}

/// What STORAGE_DEVICE_DESCRIPTOR says: removable flag, bus, vendor and product text.
#[derive(Debug, Clone, PartialEq)]
pub struct Descriptor {
    pub removable: bool,
    pub bus: Bus,
    pub model: String,
}

fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}
fn u64_at(b: &[u8], o: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(o..o + 8)?.try_into().ok()?))
}
fn c_text(b: &[u8], off: u32) -> String {
    if off == 0 {
        return String::new();
    }
    let s = b.get(off as usize..).unwrap_or(&[]);
    let end = s.iter().position(|&c| c == 0).unwrap_or(s.len());
    String::from_utf8_lossy(&s[..end]).trim().to_string()
}

/// Parse STORAGE_DEVICE_DESCRIPTOR (version, size, type, modifier, RemovableMedia at 10, offsets at 12.., BusType at 28).
pub fn parse_descriptor(b: &[u8]) -> Option<Descriptor> {
    if b.len() < 32 {
        return None;
    }
    let vendor = c_text(b, u32_at(b, 12)?);
    let product = c_text(b, u32_at(b, 16)?);
    let model = [vendor, product].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" ");
    Some(Descriptor { removable: b[10] != 0, bus: Bus::from_code(u32_at(b, 28)?), model })
}

/// Parse DRIVE_LAYOUT_INFORMATION_EX: 8 bytes style and count, a 40 byte union, then 144 byte PARTITION_INFORMATION_EX entries.
pub fn parse_layout(b: &[u8]) -> Option<Vec<LayoutPart>> {
    const EFI: [u8; 16] = [0x28, 0x73, 0x2a, 0xc1, 0x1f, 0xf8, 0xd2, 0x11, 0xba, 0x4b, 0x00, 0xa0, 0xc9, 0x3e, 0xc9, 0x3b];
    let style = u32_at(b, 0)?;
    let count = u32_at(b, 4)? as usize;
    let mut v = Vec::new();
    for i in 0..count.min(256) {
        let o = 48 + i * 144;
        let e = b.get(o..o + 144)?;
        let bytes = u64_at(e, 16)?;
        let number = u32_at(e, 24)?;
        if bytes == 0 {
            continue;
        }
        let boot = if style == 1 { e[32..48] == EFI } else { e[33] != 0 };
        v.push(LayoutPart { number, bytes, boot });
    }
    Some(v)
}

/// Parse VOLUME_DISK_EXTENTS: the disk numbers a volume sits on (count at 0, 24 byte extents from offset 8).
pub fn parse_extents(b: &[u8]) -> Vec<u32> {
    let n = u32_at(b, 0).unwrap_or(0) as usize;
    (0..n.min(64)).filter_map(|i| u32_at(b, 8 + i * 24)).collect()
}

/// A disk as the shared rules see it.
pub fn to_disk(f: &DiskFacts) -> Disk {
    let name = format!("PhysicalDrive{}", f.number);
    let mut partitions: Vec<Partition> = f.partitions.iter().map(|p| Partition { name: format!("partition {}", p.number), bytes: p.bytes }).collect();
    partitions.sort_by(|a, b| a.name.cmp(&b.name));
    Disk {
        node: PathBuf::from(format!("\\\\.\\{name}")),
        name,
        bytes: f.bytes,
        model: if f.model.is_empty() { "unknown model".into() } else { f.model.clone() },
        removable: f.removable_media,
        usb: f.bus.is_external_kind(),
        partitions,
    }
}

/// The refusals that come from what Windows runs from or does with the disk.
pub fn host_refusals_of(f: &DiskFacts) -> Vec<Refusal> {
    let mut r = Vec::new();
    if f.bus.is_virtual() {
        r.push(Refusal::Virtual);
    }
    for v in &f.volumes {
        let shown = if v.letters.is_empty() { v.guid_path.clone() } else { v.letters.join(" ") };
        if v.holds_windows {
            r.push(Refusal::Mounted(format!("{shown}: Windows is installed on it")));
        } else if v.holds_paging {
            r.push(Refusal::Mounted(format!("{shown}: it holds the page file or hibernation file")));
        }
    }
    if f.partitions.iter().any(|p| p.boot) && !f.bus.is_external_kind() {
        r.push(Refusal::Mounted("a boot partition (EFI system or active) is on this disk".into()));
    }
    if f.layout_unknown && !f.bus.is_external_kind() {
        r.push(Refusal::InUse("the partition layout could not be read".into()));
    }
    r
}

/// The Windows platform over any [`Source`].
pub struct Windows<S: Source> {
    pub src: S,
}

impl<S: Source> Platform for Windows<S> {
    fn disk_names(&self) -> Vec<String> {
        let mut n = self.src.disk_numbers();
        n.sort();
        n.dedup();
        n.iter().map(|i| format!("PhysicalDrive{i}")).collect()
    }
    fn read_disk(&self, name: &str) -> Option<Disk> {
        let n = number_of(name)?;
        self.src.facts(n).map(|f| to_disk(&f))
    }
    fn host_refusals(&self, disk: &Disk) -> Vec<Refusal> {
        match number_of(&disk.name).and_then(|n| self.src.facts(n)) {
            Some(f) => host_refusals_of(&f),
            None => vec![Refusal::Virtual],
        }
    }
    fn mounted_volumes(&self, disk: &Disk) -> Vec<String> {
        let Some(f) = number_of(&disk.name).and_then(|n| self.src.facts(n)) else { return Vec::new() };
        f.volumes
            .iter()
            .map(|v| {
                let at = if v.letters.is_empty() { v.guid_path.clone() } else { v.letters.join(" ") };
                if v.label.is_empty() {
                    at
                } else {
                    format!("{} ({at})", v.label)
                }
            })
            .collect()
    }
    fn unmount(&self, disk: &Disk) -> Result<(), String> {
        let n = number_of(&disk.name).ok_or_else(|| format!("{} is not a disk name", disk.name))?;
        self.src.lock_and_dismount(n)
    }
    fn flush_device(&self, f: &std::fs::File) -> std::io::Result<()> {
        f.sync_all()
    }
    fn normalise(&self, name: &str) -> String {
        normalise_name(name)
    }
    fn example_name(&self) -> &'static str {
        "1"
    }
    fn needs_admin(&self) -> bool {
        true
    }
    fn admin_hint(&self) -> &'static str {
        "Open an Administrator Command Prompt (search for cmd, right-click it, Run as administrator) and run the same command again there."
    }
}
