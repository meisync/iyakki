//! Moved out of `iyakki_agent::fwpack` (F-SPLIT-03, bucket b0); the agent re-exports it.


use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use iyakki_drivers::pack::{self, sha256_hex};
use iyakki_drivers::{apply, b64};

/// The pinned table (`dist/release/pin-firmware.sh` writes it; `dist/buildroot/board/iyakki/restricted-firmware.sh` reads it too).
pub const TABLE: &str = include_str!("../../../dist/buildroot/board/iyakki/restricted-firmware.table");

/// Free space wanted on the data volume (the biggest pack is 3 MB; the rest is room to work).
pub const NEEDED_FREE: u64 = 64 << 20;

/// Hosts the downloads may come from (https only, redirects included).
pub const HOSTS: [&str; 1] = ["git.kernel.org"];

/// The words the job prints first.
pub const NOTICE: &str = "These files are third-party firmware under the vendor's own licence. They are downloaded from the upstream linux-firmware repository for you, stay on this machine and are not part of any IYAKKI image.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub path: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct PackFiles {
    pub id: String,
    /// Licence texts (they travel with the files).
    pub docs: Vec<Entry>,
    pub files: Vec<Entry>,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Table {
    pub commit: String,
    pub base: String,
    pub packs: Vec<PackFiles>,
    /// Addresses that are not `base/path?id=commit`: file path (the name it gets in the pack) -> its whole https address. Empty for the
    /// linux-firmware table; the Raspberry Pi pins (`fwrpi5::table`) name every file's own repository and commit here.
    pub urls: std::collections::BTreeMap<String, String>,
    /// What the pins are called in the job's log and in the pack's version ("linux-firmware" when empty).
    pub label: String,
}

impl Table {
    pub fn pack(&self, id: &str) -> Option<&PackFiles> {
        self.packs.iter().find(|p| p.id == id)
    }

    /// The address of a file at the pinned commit.
    pub fn url(&self, path: &str) -> String {
        match self.urls.get(path) {
            Some(u) => u.clone(),
            None => format!("{}/{}?id={}", self.base, path, self.commit),
        }
    }

    /// The name of the source of these pins, for the log and the pack's version.
    pub fn source_label(&self) -> &str {
        if self.label.is_empty() { "linux-firmware" } else { &self.label }
    }
}

pub fn valid_hex(s: &str, n: usize) -> bool {
    s.len() == n && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Read a table text. Strict: a malformed line is an error (a bad pin must never be half used).
pub fn parse_table(text: &str) -> Result<Table, String> {
    let mut t = Table::default();
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let w: Vec<&str> = line.split_whitespace().collect();
        let bad = |why: &str| format!("restricted-firmware table, line {}: {why}", n + 1);
        match w.as_slice() {
            ["commit", c] if valid_hex(c, 40) => t.commit = c.to_string(),
            ["base", b] if b.starts_with("https://") => t.base = b.trim_end_matches('/').to_string(),
            ["pack", id] if pack::valid_module_name(id) => t.packs.push(PackFiles { id: id.to_string(), ..Default::default() }),
            [kind @ ("doc" | "file"), size, sha, path] => {
                let size: u64 = size.parse().map_err(|_| bad("the size is not a number"))?;
                if !valid_hex(sha, 64) || size == 0 || !pack::safe_rel_path(path) {
                    return Err(bad("a size, a sha256 or a path is not valid"));
                }
                let p = t.packs.last_mut().ok_or_else(|| bad("a file before any pack"))?;
                let e = Entry { path: path.to_string(), size, sha256: sha.to_string() };
                if *kind == "doc" { p.docs.push(e) } else { p.files.push(e) }
            }
            _ => return Err(bad("not understood")),
        }
    }
    if t.commit.is_empty() || t.base.is_empty() || t.packs.is_empty() || t.packs.iter().any(|p| p.files.is_empty() || p.docs.is_empty()) {
        return Err("restricted-firmware table: a commit, a base address, and for every pack its files and licence texts are required".into());
    }
    Ok(t)
}

/// The built-in table (checked at first use; the tests check it too).
pub fn table() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| parse_table(TABLE).expect("the pinned firmware table is valid"))
}

/// The pinned table a pack's files and licence texts are in: the linux-firmware one, or the Raspberry Pi's (`fwrpi5.rs`).
pub fn table_for(def: &Def) -> &'static Table {
    match def.source {
        Source::LinuxFirmware => table(),
        Source::Rpi5 => crate::fwrpi5::table(),
    }
}

/// PCI or USB ids: (vendor, devices). A device list is exact.
pub type Ids = &'static [(u16, &'static [u16])];

pub struct Def {
    /// The id in the table.
    pub table_id: &'static str,
    /// The id of the driver pack (and of the Setup item, `iyakki quick-install <this>`).
    pub pack_id: &'static str,
    pub title: &'static str,
    pub vendor: &'static str,
    /// The short licence statement shown before the person accepts (the full texts are downloaded with the files and kept next to them).
    pub licence_note: &'static str,
    /// SPDX-style id recorded with the pack.
    pub licence_id: &'static str,
    pub pci: Ids,
    pub usb: Ids,
    /// Drivers loaded again after the files are in place.
    pub reload: &'static [&'static str],
    /// What the machine does without these files, per chip (from the Linux drivers' behaviour; not tested on devices).
    pub without: &'static str,
    /// What the pack is for, one plain sentence.
    pub about: &'static str,
    /// Where the files come from: the linux-firmware table, or the Raspberry Pi vendor repositories (`fwrpi5.rs`).
    pub source: Source,
}

/// Where a pack's pinned files come from. `LinuxFirmware`: the table of `restricted-firmware.table` (git.kernel.org). `Rpi5`: the pins
/// of the Raspberry Pi 5 Wi-Fi and Bluetooth chip (`fwrpi5::table`, two RPi-Distro repositories on raw.githubusercontent.com); that pack
/// is found by the board's model name, not by PCI or USB ids, and always ends with a restart wanted (the chip loads its firmware at start).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    LinuxFirmware,
    Rpi5,
}

pub const DEFS: [Def; 6] = [
    Def {
        table_id: "qualcomm-bt",
        pack_id: "fw-qualcomm-bt",
        title: "Qualcomm Bluetooth firmware",
        vendor: "Qualcomm Technologies",
        licence_note: "LICENSE.qcom (Qualcomm Technologies): the files may only be used with Qualcomm chipsets; you may not subject them to any third-party licence terms (for example open-source terms); the agreement text must accompany the files (it is kept next to them). IYAKKI is not sure it may redistribute them, so they are not in the images.",
        licence_id: "LicenseRef-Qualcomm-LICENSE-qcom",
        pci: &[(0x17cb, &[0x1101, 0x1103, 0x1107])],
        usb: &[(0x0cf3, &[0xe007, 0xe009, 0xe010, 0xe300, 0xe360])],
        reload: &["btusb", "hci_uart"],
        without: "Bluetooth of these Qualcomm chips (WCN3950, WCN3988, QCA6390, WCN7850, QCA6698) does not work: the controller cannot be set up without its patch file. Wi-Fi is not affected.",
        about: "Bluetooth patch files for newer Qualcomm laptop chips (QCA6390, WCN6855/WCN7850 combo cards and similar).",
        source: Source::LinuxFirmware,
    },
    Def {
        table_id: "realtek-net",
        pack_id: "fw-realtek-net",
        title: "Realtek network firmware",
        vendor: "Realtek",
        licence_note: "LICENSE.r8169 (Realtek): permission to distribute the firmware data in hexadecimal or equivalent format, provided the copyright notice accompanies it. The wording is old and short; IYAKKI is not sure it may put the files in its images, so they are not there.",
        licence_id: "LicenseRef-Realtek-r8169",
        pci: &[(0x10ec, &[0x8136, 0x8161, 0x8162, 0x8167, 0x8168, 0x8169, 0x8125, 0x8126, 0x8127, 0x2502, 0x2600, 0x3000])],
        usb: &[],
        reload: &["r8169"],
        without: "The r8169 driver starts without the files (the kernel logs \"unable to load firmware patch\") and the port normally comes up; what is missing are Realtek's fixes for the chip, which on some boards (RTL8168 e/f/g/h, RTL8125/8126/8127, RTL8105/8106/8107, RTL8411, RTL8402) means dropped links, a lower speed or higher power use. USB adapters (RTL8153/RTL8156, r8152) are not affected: their files stay in the images.",
        about: "PCIe Gigabit and 2.5/5/10 Gigabit Realtek Ethernet chips (RTL8111/8168, RTL8125 and relatives, often on desktop boards and docks).",
        source: Source::LinuxFirmware,
    },
    Def {
        table_id: "broadcom-net",
        pack_id: "fw-broadcom-net",
        title: "Broadcom Tigon3 network firmware",
        vendor: "Broadcom",
        licence_note: "LICENCE.tigon, LICENCE.bnx2, LICENCE.bnx2x (Broadcom): firmware data derived from proprietary unpublished source code; permission to distribute it in hexadecimal or equivalent format, provided the copyright notice accompanies it. The wording is old and short; IYAKKI is not sure it may put the files in its images, so they are not there.",
        licence_id: "LicenseRef-Broadcom-hex-format",
        pci: &[
            (0x14e4, &[
                0x1644, 0x1645, 0x1646, 0x1647, 0x1648, 0x164d, 0x1653, 0x1654, 0x1655, 0x1656, 0x1657, 0x165a, 0x165b, 0x165c, 0x165d, 0x165e, 0x165f, 0x1673, 0x1674, 0x1677, 0x1678, 0x1679, 0x167a, 0x167b, 0x167d, 0x167e,
                0x167f, 0x1680, 0x1681, 0x1682, 0x1684, 0x1686, 0x1687, 0x1688, 0x1689, 0x1690, 0x1691, 0x1692, 0x1693, 0x1694, 0x1696, 0x169a, 0x169b, 0x169c, 0x169d, 0x16a6, 0x16a7, 0x16a8, 0x16c6, 0x16c7, 0x16dd, 0x16f3,
                0x16f7, 0x16fd, 0x16fe, 0x170d, 0x170e, 0x1712, 0x1713,
                // NetXtreme II (bnx2)
                0x1639, 0x163a, 0x163b, 0x163c, 0x164a, 0x164c, 0x16aa, 0x16ac,
                // NetXtreme II 10 Gigabit (bnx2x)
                0x164e, 0x164f, 0x1650, 0x1662, 0x1663, 0x168a, 0x168d, 0x168e, 0x16a1, 0x16a2, 0x16a4, 0x16ad, 0x16af,
            ]),
        ],
        usb: &[],
        reload: &["tg3", "bnx2", "bnx2x"],
        without: "Tigon3 (tg3: BCM5700 to BCM57xx, also the BCM57766 of the Mac mini 2014): the port works, with reduced function: TCP segmentation offload off on the oldest chips and Energy-Efficient Ethernet off on the BCM57766 (the kernel logs \"TSO capability disabled\" or \"EEE capability disabled\"). NetXtreme II (bnx2) and NetXtreme II 10 Gigabit (bnx2x, server cards): the driver cannot start without its file, so the port stays down: you need the pack, or a USB Ethernet adapter, to get online.",
        about: "Broadcom wired network chips: Tigon3 (tg3), NetXtreme II (bnx2) and NetXtreme II 10 Gigabit (bnx2x).",
        source: Source::LinuxFirmware,
    },
    Def {
        table_id: "atheros-carl9170",
        pack_id: "fw-atheros-carl9170",
        title: "Atheros AR9170 USB Wi-Fi firmware",
        vendor: "the carl9170fw project (GPLv2 or later)",
        licence_note: "GPL-2.0 or later (the carl9170fw project; WHENCE names it: carl9170fw, linuxwireless.org). The licence needs the corresponding source to be offered with the binary; linux-firmware holds only the binary, so IYAKKI does not ship it. You receive the binary from the upstream repository; the source is the carl9170fw project.",
        licence_id: "GPL-2.0-or-later",
        pci: &[],
        usb: &[(0x0cf3, &[0x9170, 0x1001, 0x1002]), (0x057c, &[0x8401, 0x8402]), (0x0471, &[0x485b]), (0x0846, &[0x9010, 0x9001]), (0x07d1, &[0x3c10])],
        reload: &["carl9170"],
        without: "The old AR9170 USB Wi-Fi adapters (AR9170 based, 802.11n draft sticks) do not work: the carl9170 driver needs the file. Adapters with the AR9271 chip (ath9k_htc) are not affected.",
        about: "Old Atheros AR9170 USB Wi-Fi sticks (carl9170 driver).",
        source: Source::LinuxFirmware,
    },
    Def {
        table_id: "mediatek",
        pack_id: "fw-mediatek",
        title: "MediaTek Wi-Fi and Bluetooth firmware",
        vendor: "MediaTek",
        licence_note: "LICENCE.mediatek (MediaTek Inc.): permission to use and redistribute the firmware files with devices containing MediaTek chipsets, but not as part of the Linux kernel or in any other form that would put the files under the GNU General Public License. It is not an open-source licence, so IYAKKI does not ship these files in its images; they are downloaded for you from the upstream linux-firmware repository at your click.",
        licence_id: "LicenseRef-MediaTek-linux-firmware",
        pci: &[(0x14c3, &[0x7961, 0x7922, 0x0608, 0x0616, 0x7920, 0x7925, 0x0717, 0x7615, 0x7663, 0x7611, 0x7610, 0x7630, 0x7650, 0x7662, 0x7612, 0x7602])],
        usb: &[(0x0e8d, &[0x7961, 0x7925])],
        reload: &["mt7921e", "mt7925e", "mt7921u", "btusb"],
        without: "Wi-Fi of these MediaTek cards (MT7921, MT7922, MT7925 and the older MT76xx) does not work: the driver finds the card but cannot start it without its firmware files, so there is no Wi-Fi interface. The Bluetooth of the same cards does not work either. Ethernet is not affected.",
        about: "Wi-Fi and Bluetooth firmware for MediaTek cards, common in recent laptops (for example the MT7921, MT7922 and MT7925 Wi-Fi 6/6E/7 cards).",
        source: Source::LinuxFirmware,
    },
    Def {
        table_id: "rpi5",
        pack_id: "fw-rpi5",
        title: "Raspberry Pi 5 Wi-Fi and Bluetooth firmware",
        vendor: "Cypress Semiconductor (Infineon), packaged by Raspberry Pi Ltd",
        licence_note: "Binary files under the Cypress redistribution licence (the 'binary-redist-Cypress' text in the debian/copyright of Raspberry Pi's firmware-nonfree repository for the Wi-Fi files, and the 'CYPRESS WIRELESS CONNECTIVITY DEVICES DRIVER END USER LICENSE AGREEMENT' in the debian/copyright of its bluez-firmware repository for the Bluetooth patch): use is limited to Cypress/Broadcom chips, which is the chip on this board. Both licence texts are downloaded with the files and kept next to them. Not yet read by a person at the project: read them before you accept. IYAKKI does not ship these files.",
        licence_id: "LicenseRef-Cypress-binary-redist",
        pci: &[],
        usb: &[],
        reload: &[],
        without: "The board's Wi-Fi does not start (the brcmfmac driver logs \"Direct firmware load for brcm/brcmfmac43455-sdio... failed\") and its Bluetooth stays in ROM state (\"hci0: Opcode 0x1003 failed: -38\"). A wired network or a USB adapter still works.",
        about: "The Wi-Fi and Bluetooth firmware of the Raspberry Pi 5's own chip (Cypress CYW43455): four files from Raspberry Pi's repositories, also under the Pi's model name. A restart finishes it.",
        source: Source::Rpi5,
    },
];

pub fn def_for_pack(pack_id: &str) -> Option<&'static Def> {
    DEFS.iter().find(|d| d.pack_id == pack_id)
}

impl Def {
    pub fn files(&self) -> &'static PackFiles {
        table_for(self).pack(self.table_id).expect("every pack of DEFS is in its table")
    }

    /// Bytes of all files (what a download is).
    pub fn total_bytes(&self) -> u64 {
        let f = self.files();
        f.files.iter().chain(&f.docs).map(|e| e.size).sum()
    }

    pub fn from_item_id(id: &str) -> Option<&'static Def> {
        def_for_pack(id)
    }
}

pub fn hex16(s: &str) -> Option<u16> {
    u16::from_str_radix(s.trim().trim_start_matches("0x"), 16).ok()
}

pub fn listed(ids: Ids, vendor: u16, device: u16) -> bool {
    ids.iter().any(|(v, ds)| *v == vendor && ds.contains(&device))
}

pub fn sys_read(d: &Path, f: &str) -> Option<u16> {
    hex16(&std::fs::read_to_string(d.join(f)).ok()?)
}

/// Devices of the pack found under a `/sys` folder: the folders of their sysfs entries.
pub fn devices_in(sys: &Path, def: &Def) -> Vec<PathBuf> {
    let mut v = Vec::new();
    for e in std::fs::read_dir(sys.join("bus/pci/devices")).into_iter().flatten().flatten() {
        let d = e.path();
        if let (Some(ven), Some(dev)) = (sys_read(&d, "vendor"), sys_read(&d, "device")) {
            if listed(def.pci, ven, dev) {
                v.push(d);
            }
        }
    }
    for e in std::fs::read_dir(sys.join("bus/usb/devices")).into_iter().flatten().flatten() {
        let d = e.path();
        if let (Some(ven), Some(prod)) = (sys_read(&d, "idVendor"), sys_read(&d, "idProduct")) {
            if listed(def.usb, ven, prod) {
                v.push(d);
            }
        }
    }
    v.sort();
    v
}

/// Is hardware of this pack on the machine?
pub fn present_in(sys: &Path, def: &Def) -> bool {
    // the Raspberry Pi 5's chip is on the SDIO bus, not PCI or USB: the board's device-tree model is the hardware fact
    if def.source == Source::Rpi5 {
        return crate::fwrpi5::is_pi5(sys);
    }
    !devices_in(sys, def).is_empty()
}

/// The packs whose hardware is on the machine.
pub fn detect(sys: &Path) -> Vec<&'static Def> {
    DEFS.iter().filter(|d| present_in(sys, d)).collect()
}

/// Has a device of the pack a driver bound? `None` when no device of the pack is there. A USB device counts as bound when one of its interfaces is.
pub fn bound_in(sys: &Path, def: &Def) -> Option<bool> {
    let devs = devices_in(sys, def);
    if devs.is_empty() {
        return None;
    }
    let bound = |d: &Path| -> bool {
        if d.join("driver").exists() {
            return true;
        }
        let name = d.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        std::fs::read_dir(d).into_iter().flatten().flatten().any(|e| e.file_name().to_string_lossy().starts_with(&format!("{name}:")) && e.path().join("driver").exists())
    };
    Some(devs.iter().any(|d| bound(d)))
}

/// Where the job keeps its files on the data volume.
pub fn work_dir(data: &Path, def: &Def) -> PathBuf {
    data.join("fwpack").join(def.pack_id)
}

pub fn result_path(data: &Path, def: &Def) -> PathBuf {
    work_dir(data, def).join("last.json")
}

pub fn accepted_path(data: &Path, def: &Def) -> PathBuf {
    work_dir(data, def).join("accepted.json")
}

/// What the person accepted: the digest names the exact licence texts (their paths, sizes and SHA-256 in the pinned table), so a
/// new pin with other texts asks again.
pub fn licence_digest(def: &Def) -> String {
    licence_digest_in(table_for(def), def)
}

pub fn licence_digest_in(t: &Table, def: &Def) -> String {
    let mut s = format!("commit {}\n", t.commit);
    for e in &t.pack(def.table_id).map(|p| p.docs.clone()).unwrap_or_default() {
        s.push_str(&format!("{} {} {}\n", e.path, e.size, e.sha256));
        // a text with its own address (the Raspberry Pi pins) is named by it too: another commit is another pin
        if let Some(u) = t.urls.get(&e.path) {
            s.push_str(&format!("{u}\n"));
        }
    }
    sha256_hex(s.as_bytes())
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Acceptance {
    pub by: String,
    pub at: i64,
    pub licence_sha256: String,
    pub commit: String,
}

/// Record that `by` read the licence and accepts it for this pack. The Setup tile also writes the audit log line.
pub fn accept(data: &Path, def: &Def, by: &str, now: i64) -> Result<(), String> {
    accept_in(table_for(def), data, def, by, now)
}

pub fn accept_in(t: &Table, data: &Path, def: &Def, by: &str, now: i64) -> Result<(), String> {
    let a = Acceptance { by: by.to_string(), at: now, licence_sha256: licence_digest_in(t, def), commit: t.commit.clone() };
    std::fs::create_dir_all(work_dir(data, def)).map_err(|e| format!("{}: {e}", work_dir(data, def).display()))?;
    std::fs::write(accepted_path(data, def), serde_json::to_string_pretty(&a).unwrap_or_default()).map_err(|e| e.to_string())
}

/// The acceptance on record, when it is for the licence texts of the current pin.
pub fn accepted(data: &Path, def: &Def) -> Option<Acceptance> {
    accepted_in(table_for(def), data, def)
}

pub fn accepted_in(t: &Table, data: &Path, def: &Def) -> Option<Acceptance> {
    let a: Acceptance = serde_json::from_str(&std::fs::read_to_string(accepted_path(data, def)).ok()?).ok()?;
    (a.licence_sha256 == licence_digest_in(t, def)).then_some(a)
}

/// A driver module as the kernel shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModState {
    Absent,
    Loaded,
    /// Built into the kernel: it reads firmware only when it probes a device, at start.
    Builtin,
}

/// Everything the job does to the world.
pub trait Env {
    fn say(&mut self, line: &str);
    fn hardware_present(&self, def: &Def) -> bool;
    fn free_bytes(&self, dir: &Path) -> Option<u64>;
    fn data_in_memory(&self) -> bool;
    /// Fetch `url` into `dest`, resuming the bytes already there; `want` is the size it must have. The caller checks the SHA-256.
    fn fetch(&mut self, url: &str, want: u64, dest: &Path) -> Result<(), String>;
    fn install(&mut self, def: &Def, version: &str, source: &str, p: &pack::Pack) -> Result<apply::Report, String>;
    fn module_state(&self, name: &str) -> ModState;
    /// `Some(false)`: a device of the pack is there and no driver is bound to it.
    fn device_bound(&self, def: &Def) -> Option<bool>;
    fn now(&self) -> i64;
}

/// The plain result of a run, also written to `last.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Outcome {
    pub at: i64,
    pub installed: bool,
    pub files: usize,
    /// "download" or "folder".
    pub source: String,
    pub reboot_needed: bool,
    pub headline: String,
    pub lines: Vec<String>,
}

pub fn read_outcome(data: &Path, def: &Def) -> Option<Outcome> {
    serde_json::from_str(&std::fs::read_to_string(result_path(data, def)).ok()?).ok()
}

pub fn write_outcome(data: &Path, def: &Def, o: &Outcome) {
    let _ = std::fs::create_dir_all(work_dir(data, def));
    let _ = std::fs::write(result_path(data, def), serde_json::to_string_pretty(o).unwrap_or_default());
}

/// A restart is still wanted: the run said so and the machine has not started since (`uptime` in seconds).
pub fn reboot_pending(o: &Outcome, now: i64, uptime: i64) -> bool {
    o.installed && o.reboot_needed && o.at > now - uptime
}

pub fn download_dir(data: &Path, def: &Def) -> PathBuf {
    work_dir(data, def).join("download")
}

/// Bytes kept between runs (the downloaded files).
pub fn leftovers(data: &Path, def: &Def) -> u64 {
    fn walk(d: &Path) -> u64 {
        std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| match e.metadata() {
            Ok(m) if m.is_dir() => walk(&e.path()),
            Ok(m) => m.len(),
            Err(_) => 0,
        }).sum()
    }
    walk(&download_dir(data, def))
}

pub fn delete_leftovers(data: &Path, def: &Def) -> u64 {
    let n = leftovers(data, def);
    let _ = std::fs::remove_dir_all(download_dir(data, def));
    n
}

pub fn note(env: &mut dyn Env, lines: &mut Vec<String>, l: String) {
    env.say(&l);
    lines.push(l);
}

/// The version recorded with the pack: the source's name and the first ten characters of its commit.
pub fn version_of(t: &Table) -> String {
    format!("{} {}", t.source_label(), &t.commit[..t.commit.len().min(10)])
}

pub fn version_for(commit: &str) -> String {
    format!("linux-firmware {}", &commit[..commit.len().min(10)])
}

/// The pack made of verified files and the licence texts (kept under `licences/<pack>/` next to the files).
pub fn build_pack(t: &Table, def: &Def, files: &[(String, Vec<u8>)], docs: &[(String, Vec<u8>)]) -> pack::Pack {
    let mut p = pack::Pack { v: 1, why: format!("{} {} Not part of any IYAKKI image: installed on the person's request from {} commit {}.", def.about, def.vendor, t.source_label(), &t.commit[..10]), reload: def.reload.iter().map(|s| s.to_string()).collect(), ..Default::default() };
    for (path, bytes) in files {
        p.files.push(pack::FwFile { path: path.clone(), data: b64::encode(bytes), sha256: sha256_hex(bytes) });
    }
    for (path, bytes) in docs {
        p.files.push(pack::FwFile { path: format!("licences/{}/{}", def.pack_id, path.replace('/', "-")), data: b64::encode(bytes), sha256: sha256_hex(bytes) });
    }
    p
}

/// The job against a given table (the tests use a small one with files they can make).
pub fn run_with(env: &mut dyn Env, t: &Table, data: &Path, def: &Def, force: bool, from: Option<&Path>) -> Result<Outcome, String> {
    let mut lines: Vec<String> = Vec::new();
    match run_inner(env, t, data, def, force, from, &mut lines) {
        Ok(o) => Ok(o),
        Err(e) => {
            let kept = leftovers(data, def);
            if kept > 0 {
                lines.push(format!("kept for a retry: {} KB in {} (the tile has Delete download)", kept >> 10, download_dir(data, def).display()));
            }
            let o = Outcome { at: env.now(), headline: format!("Not done: {e}"), lines, source: if from.is_some() { "folder".into() } else { "download".into() }, ..Default::default() };
            write_outcome(data, def, &o);
            Err(e)
        }
    }
}

pub fn check_entry(e: &Entry, bytes: &[u8]) -> Result<(), String> {
    if bytes.len() as u64 != e.size {
        return Err(format!("{} has {} bytes, not the expected {}", e.path, bytes.len(), e.size));
    }
    let got = sha256_hex(bytes);
    if got != e.sha256 {
        return Err(format!("{} has sha256 {got}, not the expected {}", e.path, e.sha256));
    }
    Ok(())
}

pub fn run_inner(env: &mut dyn Env, t: &Table, data: &Path, def: &Def, force: bool, from: Option<&Path>, lines: &mut Vec<String>) -> Result<Outcome, String> {
    let pf = t.pack(def.table_id).ok_or("this pack is not in the pinned table")?;
    note(env, lines, format!("[0/5] {} {NOTICE}", def.title));
    if !force && !env.hardware_present(def) {
        return Err(format!("no hardware of this pack ({}) was found on this computer; nothing was downloaded", def.about));
    }
    let Some(acc) = accepted_in(t, data, def) else {
        return Err(format!("the licence was not accepted: {} Nothing was downloaded or installed. Accept it on the tile (Store, Setup, Hardware) or with --accept-licence", def.licence_note));
    };
    note(env, lines, format!("licence accepted by {} (texts: {}; sha256 of the list {})", acc.by, pf.docs.iter().map(|d| d.path.as_str()).collect::<Vec<_>>().join(", "), &acc.licence_sha256[..16]));
    if env.data_in_memory() {
        return Err("the data volume is in memory (a live session): the firmware would be gone after a restart. Start from the installed system".into());
    }
    let dl = download_dir(data, def);
    std::fs::create_dir_all(&dl).map_err(|e| format!("{}: {e}", dl.display()))?;
    match env.free_bytes(data) {
        Some(f) if f < NEEDED_FREE => return Err(format!("the data volume has {} MB free; this needs about {} MB", f >> 20, NEEDED_FREE >> 20)),
        Some(f) => note(env, lines, format!("free space on the data volume: {} MB", f >> 20)),
        None => note(env, lines, "note: the free space of the data volume could not be read".into()),
    }

    // 1. get the bytes, every file checked against the pinned size and sha256
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut docs: Vec<(String, Vec<u8>)> = Vec::new();
    match from {
        None => {
            note(env, lines, format!("[1/5] downloading {} file(s) and {} licence text(s) ({} KB) from the {} repository, commit {}. A stopped download resumes", pf.files.len(), pf.docs.len(), (pf.files.iter().chain(&pf.docs).map(|e| e.size).sum::<u64>()) >> 10, t.source_label(), &t.commit[..10]));
            for (is_doc, e) in pf.docs.iter().map(|e| (true, e)).chain(pf.files.iter().map(|e| (false, e))) {
                let dest = dl.join(&e.path);
                if let Some(d) = dest.parent() {
                    std::fs::create_dir_all(d).map_err(|er| format!("{}: {er}", d.display()))?;
                }
                env.fetch(&t.url(&e.path), e.size, &dest)?;
                let bytes = std::fs::read(&dest).map_err(|er| format!("{}: {er}", dest.display()))?;
                if let Err(er) = check_entry(e, &bytes) {
                    let _ = std::fs::remove_file(&dest);
                    return Err(format!("{er}. The file was deleted; the upstream file may have changed or the download was damaged. Nothing was installed"));
                }
                if is_doc { docs.push((e.path.clone(), bytes)) } else { files.push((e.path.clone(), bytes)) }
            }
            note(env, lines, format!("  all {} downloaded files match the pinned checksums", files.len() + docs.len()));
        }
        Some(dir) => {
            note(env, lines, format!("[1/5] reading the files from {}", dir.display()));
            let find = |e: &Entry| -> Option<PathBuf> {
                let base = Path::new(&e.path).file_name()?;
                [dir.join(&e.path), dir.join(base), dir.join("linux-firmware").join(&e.path), dir.join("firmware").join(&e.path)].into_iter().find(|p| p.is_file())
            };
            for e in &pf.files {
                if let Some(p) = find(e) {
                    let bytes = std::fs::read(&p).map_err(|er| format!("{}: {er}", p.display()))?;
                    check_entry(e, &bytes).map_err(|er| format!("{}: {er}. Nothing was installed (only the exact files of the pinned linux-firmware release are accepted)", p.display()))?;
                    files.push((e.path.clone(), bytes));
                }
            }
            if files.is_empty() {
                return Err(format!("none of the {} files of this pack is in {}; nothing was installed. Make the folder with restricted-firmware.sh fetch on a computer that has network", pf.files.len(), dir.display()));
            }
            for e in &pf.docs {
                if let Some(p) = find(e) {
                    let bytes = std::fs::read(&p).map_err(|er| format!("{}: {er}", p.display()))?;
                    check_entry(e, &bytes).map_err(|er| format!("{}: {er}. Nothing was installed", p.display()))?;
                    docs.push((e.path.clone(), bytes));
                }
            }
            note(env, lines, format!("  {} of {} files found and checked; the rest is not needed or not on the stick", files.len(), pf.files.len()));
            if docs.len() < pf.docs.len() {
                note(env, lines, format!("  note: {} licence text(s) were not in the folder; the texts are named in the pinned table ({}) and stay on the vendor's repository", pf.docs.len() - docs.len(), pf.docs.iter().map(|d| d.path.as_str()).collect::<Vec<_>>().join(", ")));
            }
        }
    }

    // the Raspberry Pi 5 asks for its own model-named files first: the same checked bytes are also installed under those names
    let vendor_files = files.len();
    if def.source == Source::Rpi5 {
        files = crate::fwrpi5::with_variants(files);
        note(env, lines, format!("  {} vendor file(s) are also installed under the board's own names ({})", vendor_files, crate::fwrpi5::MODEL_NAME));
    }

    // 2. install as a driver pack, load the driver again
    note(env, lines, "[2/5] installing as a driver pack on the data volume (linked into /lib/firmware at every start)".into());
    let p = build_pack(t, def, &files, &docs);
    let host = if def.source == Source::Rpi5 { "raw.githubusercontent.com" } else { "git.kernel.org" };
    let source = if from.is_some() { format!("a folder, files checked against {} commit {}", t.source_label(), t.commit) } else { format!("{} commit {} ({host}), downloaded on request", t.source_label(), t.commit) };
    let rep = env.install(def, &version_of(t), &source, &p)?;
    for l in &rep.lines {
        note(env, lines, format!("  {l}"));
    }
    let _ = std::fs::remove_dir_all(&dl);

    // 3. does the machine need a restart?
    note(env, lines, "[3/5] checking whether the driver picked the files up".into());
    let mut why: Vec<String> = Vec::new();
    for m in def.reload {
        if env.module_state(m) == ModState::Builtin {
            why.push(format!("{m} is built into the kernel and reads its firmware only at start"));
        }
    }
    if rep.lines.iter().any(|l| l.contains("did not load")) {
        why.push("a driver did not load again".into());
    }
    if env.device_bound(def) == Some(false) {
        why.push("the device has no driver bound yet".into());
    }
    if def.source == Source::Rpi5 {
        // the chip is set up when the board starts (the Wi-Fi driver and the Bluetooth patch read their files then): a restart finishes it,
        // and the person chooses when; nothing here restarts the machine
        why.push("the board's Wi-Fi and Bluetooth chip loads its firmware only when the board starts".into());
    }
    note(env, lines, "[4/5] writing the result".into());
    let reboot = !why.is_empty();
    let headline = if reboot { format!("{} installed. Reboot to finish.", def.title) } else { format!("{} installed and the driver was loaded again.", def.title) };
    let mut all = lines.clone();
    for w in &why {
        all.push(format!("restart wanted: {w}"));
    }
    let o = Outcome { at: env.now(), installed: true, files: vendor_files, source: if from.is_some() { "folder".into() } else { "download".into() }, reboot_needed: reboot, headline, lines: all };
    write_outcome(data, def, &o);
    env.say(&format!("[5/5] done: {}", o.headline));
    Ok(o)
}

/// The check right after a pack was written, before the job says "installed": the record is on the data volume, every file of the pack is
/// there with the SHA-256 of the bytes that were checked, and the firmware folder has an entry for it (the link, or the image's own copy).
/// `Ok` is the plain line for the log; a driver that has to load the files is a separate matter (the job says "restart wanted" for it).
pub fn verify_pack_files(fs: &apply::Fs, id: &str, p: &pack::Pack) -> Result<String, String> {
    let rec = apply::read_record(fs, id).ok_or_else(|| format!("verify failed: the record of the pack {id} was not written"))?;
    for f in &p.files {
        let want = pack::sha256_hex(&iyakki_drivers::b64::decode(&f.data).ok_or_else(|| format!("verify failed: {} is not valid data", f.path))?);
        let kept = fs.pack_dir(id).join("files").join(&f.path);
        let got = sha256_file(&kept).map_err(|e| format!("verify failed: {e}"))?;
        if got != want {
            return Err(format!("verify failed: {} on the data volume does not match the checked file (SHA-256 {}... instead of {}...)", f.path, &got[..12], &want[..12]));
        }
        if !rec.files.contains(&f.path) {
            return Err(format!("verify failed: {} is not in the pack's record", f.path));
        }
        if std::fs::metadata(fs.fw_root.join(&f.path)).is_err() {
            return Err(format!("verify failed: {} is not in the firmware folder ({})", f.path, fs.fw_root.display()));
        }
    }
    Ok(format!("verified: {} file(s) on the data volume match their SHA-256 and are in the firmware folder", p.files.len()))
}

/// [`apply::install_pack`] followed by [`verify_pack_files`]: a pack that was written but cannot be read back is a failed install.
pub fn install_checked(fs: &apply::Fs, run: &dyn iyakki_drivers::run::Runner, id: &str, version: &str, license: &str, source: &str, p: &pack::Pack) -> Result<apply::Report, String> {
    let mut rep = apply::install_pack(fs, run, id, version, license, source, "local", p)?;
    let line = verify_pack_files(fs, id, p)?;
    rep.lines.push(line);
    Ok(rep)
}

/// The pack record of an installed pack (even when turned off).
pub fn installed(data: &Path, def: &Def) -> Option<apply::Record> {
    let (fs, _) = apply::Fs::for_data(data);
    apply::read_record(&fs, def.pack_id)
}

/// Take the pack off the machine (the licence acceptance stays).
pub fn remove(data: &Path, def: &Def) -> Result<apply::Report, String> {
    let (fs, _) = apply::Fs::for_data(data);
    let r = apply::remove_pack(&fs, def.pack_id)?;
    let _ = std::fs::remove_file(result_path(data, def));
    Ok(r)
}

pub fn sha256_file(p: &Path) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    let mut f = std::fs::File::open(p).map_err(|e| format!("{}: {e}", p.display()))?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf).map_err(|e| format!("{}: {e}", p.display()))?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// The hash of a file on disk (used by tests and the folder checks).
pub fn file_sha256(p: &Path) -> Result<String, String> {
    sha256_file(p)
}

/// The state of a module under a `/sys` folder: a built-in module has `/sys/module/<name>` and no `initstate`.
pub fn module_state_in(sys: &Path, name: &str) -> ModState {
    let d = sys.join("module").join(name);
    if !d.is_dir() {
        ModState::Absent
    } else if d.join("initstate").exists() {
        ModState::Loaded
    } else {
        ModState::Builtin
    }
}

#[cfg(test)]
#[path = "fwpack_tests.rs"]
mod tests;
