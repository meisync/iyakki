//! A stick written from the lean image has a 1 MiB second partition and free space behind it; this module turns it into the data volume once.
//!
//! WHY here (2026-12-04, KI-3940): the release lean image carried a blank (all zero) second partition instead of the installer's marker, so
//! nothing ever formatted it and the stick forgot everything. The marker, its stretch to the end of the disk ([`crate::grow_pending`]) and the
//! formatting ([`crate::format_pending`]) already exist for installed disks; this module only recognises the blank image layout, very exactly,
//! and stamps the marker into it. It never edits the partition table and never touches partition 1.

use super::Roots;

/// 1 GiB in sectors: the least free room after the image for the stretch to be worth doing.
pub const MIN_FREE_SECTORS: u64 = 2_097_152;

#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Stamp the marker; the partition is `sectors` long.
    Adopt { start: u64, sectors: u64 },
    Refuse(String),
}

/// Is the disk a stick: it says it is removable, or it sits on a USB bus (sysfs path with a `usbN` component). Many sticks, USB SSDs and
/// QEMU's usb-storage report `removable=0`; an internal disk is neither.
fn is_external(roots: &Roots, disk: &super::BlockDev) -> bool {
    disk.removable
        || std::fs::canonicalize(roots.sys_block.join(&disk.name))
            .map(|p| p.components().any(|c| c.as_os_str().to_str().is_some_and(|c| c.strip_prefix("usb").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())))))
            .unwrap_or(false)
}

/// Pure decision from the first sector of the disk (`part2_zero`: every byte of partition 2 is zero; `removable`: a removable or USB disk).
pub fn judge(sector0: &[u8], disk_sectors: u64, removable: bool, part2_zero: bool) -> Verdict {
    let no = |why: &str| Verdict::Refuse(why.to_string());
    if !removable {
        return no("the boot disk is neither removable nor on a USB bus");
    }
    if sector0.len() < 512 || sector0[510..512] != [0x55, 0xAA] {
        return no("the disk has no MBR");
    }
    let entry = |i: usize| {
        let e = 446 + 16 * i;
        let u = |o: usize| u32::from_le_bytes([sector0[e + o], sector0[e + o + 1], sector0[e + o + 2], sector0[e + o + 3]]) as u64;
        (sector0[e + 4], u(8), u(12))
    };
    if (0..4).any(|i| entry(i).0 == 0xEE) {
        return no("the disk has a GPT");
    }
    let used: Vec<usize> = (0..4).filter(|i| entry(*i).0 != 0).collect();
    if used != [0, 1] {
        return no("the disk does not have exactly the image's two partitions");
    }
    let ((k1, s1, n1), (k2, s2, n2)) = (entry(0), entry(1));
    if !matches!(k1, 0x01 | 0x04 | 0x06 | 0x0B | 0x0C | 0x0E | 0xEF) || s1 == 0 || n1 == 0 {
        return no("partition 1 is not a FAT volume");
    }
    if k2 != 0x83 {
        return no("partition 2 is not a Linux partition");
    }
    if n2 == 0 || n2 > 2048 {
        return no("partition 2 is bigger than the 1 MiB marker");
    }
    if s2 < s1 + n1 {
        return no("partition 2 does not follow partition 1");
    }
    if !part2_zero {
        return no("partition 2 is not blank");
    }
    if disk_sectors < s2 + n2 + MIN_FREE_SECTORS {
        return no("less than 1 GiB is free behind the image");
    }
    Verdict::Adopt { start: s2, sectors: n2 }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Adoption {
    /// The marker was written into this partition (`sda2`).
    Stamped(String),
    /// Nothing to do: no known boot disk, the data volume or the marker is already there, no second partition.
    NotNeeded,
    /// The disk looks like the image's (or is the boot disk with a blank second partition) but something is unexpected: nothing was written.
    Refused(String),
}

/// On the boot disk (removable, MBR, the image's own two partitions, the second one blank): stamp the pending marker, so that the existing first
/// start steps (stretch, format, mount) take over. Writes 20 bytes at the start of partition 2 and nothing else.
pub fn adopt_blank_marker(roots: &Roots) -> Adoption {
    use std::io::{Read, Write};
    let devs = super::list(roots);
    let Some(bd) = super::boot_disk(roots, &devs) else { return Adoption::NotNeeded };
    let Some(disk) = devs.iter().find(|d| d.parent.is_none() && d.name == bd) else { return Adoption::NotNeeded };
    let p2name = super::partition_name(&bd, 2);
    let Some(p2) = devs.iter().find(|d| d.name == p2name && d.parent.as_deref() == Some(bd.as_str())) else { return Adoption::NotNeeded };
    if p2.content != super::Content::Empty {
        return Adoption::NotNeeded; // the marker, a data volume or anything else: not ours to stamp
    }
    let refuse = |why: String| Adoption::Refused(format!("{p2name} on {bd}: {why}"));
    if p2.mounted_at.is_some() {
        return refuse("partition 2 is in use".into());
    }
    let mut s0 = vec![0u8; 512];
    if std::fs::File::open(&disk.path).and_then(|mut f| f.read_exact(&mut s0)).is_err() {
        return refuse("the partition table cannot be read".into());
    }
    // every byte of the (at most 1 MiB) partition, not only the first 64 KiB the probe looks at
    let zero = (|| -> std::io::Result<bool> {
        let mut f = std::fs::File::open(&p2.path)?;
        let mut buf = vec![0u8; 64 * 1024];
        let mut left = p2.size_bytes;
        while left > 0 {
            let n = buf.len().min(left as usize);
            f.read_exact(&mut buf[..n])?;
            if buf[..n].iter().any(|b| *b != 0) {
                return Ok(false);
            }
            left -= n as u64;
        }
        Ok(true)
    })();
    let Ok(zero) = zero else { return refuse("partition 2 cannot be read".into()) };
    match judge(&s0, disk.size_bytes / 512, is_external(roots, disk), zero) {
        Verdict::Refuse(why) => refuse(why),
        Verdict::Adopt { sectors, .. } => {
            if sectors * 512 != p2.size_bytes {
                return refuse("the kernel's size of partition 2 differs from the table's".into());
            }
            let w = std::fs::OpenOptions::new().write(true).open(&p2.path).and_then(|mut f| {
                f.write_all(&super::PENDING_MARKER[..])?;
                f.sync_all()
            });
            match w {
                Ok(()) => Adoption::Stamped(p2name),
                Err(e) => refuse(format!("the marker could not be written: {e}")),
            }
        }
    }
}

/// One line for the boot log: `data: <dev|none> because <reason>`. `chosen`: the volume that was mounted (or will be), `choice`: `iyakki.data=`.
pub fn data_reason(roots: &Roots, chosen: Option<&str>, choice: Option<&str>) -> String {
    let devs = super::list(roots);
    let datas: Vec<&super::BlockDev> = devs.iter().filter(|d| d.content == super::Content::Iyakki).collect();
    let bd = super::boot_disk(roots, &devs);
    let name = |c: &str| c.trim_start_matches("/dev/").to_string();
    if let Some(ch) = choice.filter(|c| !c.is_empty()) {
        return match chosen {
            Some(c) => format!("data: {} because the person chose it (iyakki.data={ch})", name(c)),
            None => format!("data: none because the chosen partition {ch} is not a free IYAKKI-DATA volume"),
        };
    }
    match (bd, chosen) {
        (Some(b), Some(c)) => format!("data: {} because it is on the same disk ({b}) as the boot volume", name(c)),
        (Some(b), None) => {
            let others: Vec<&str> = datas.iter().filter(|d| d.parent.as_deref() != Some(b.as_str())).map(|d| d.name.as_str()).collect();
            if others.is_empty() {
                format!("data: none because the boot disk {b} has no data volume")
            } else {
                format!("data: none because the boot disk {b} has no data volume; IYAKKI-DATA on {} left alone (another disk's volume is never taken without iyakki.data=)", others.join(", "))
            }
        }
        (None, Some(c)) => format!("data: {} because no boot disk is known and it is the only IYAKKI-DATA volume", name(c)),
        (None, None) => {
            let mut parents: Vec<&str> = datas.iter().filter_map(|d| d.parent.as_deref()).collect();
            parents.dedup();
            if parents.len() > 1 {
                format!("data: none because no boot disk is known and IYAKKI-DATA volumes were found on several disks ({}): not guessed", parents.join(", "))
            } else {
                "data: none because no IYAKKI-DATA volume was found".to_string()
            }
        }
    }
}

#[cfg(test)]
mod tests;
