//! The Raspberry Pi 5 Wi-Fi and Bluetooth firmware as a Quick install item (`fw-rpi5`, Setup, Hardware): the pins, the rules that decide when
//! the card is shown, and the model-named copies of the files. The job itself is the generic restricted-firmware job
//! (`fwpack::run_inner`, the Def with `Source::Rpi5`): licence first, accept, download, size and SHA-256 of every file, driver pack on the
//! data volume, a restart wanted, never taken by itself; `iyakki quick-install fw-rpi5 --remove` and the card's Remove take it away.
//!
//! * Nothing here is a firmware file. The files are fetched at the person's click from two Raspberry Pi repositories at pinned commits
//!   (the Wi-Fi image, calibration text and CLM blob from `RPi-Distro/firmware-nonfree`, the Bluetooth patch from `RPi-Distro/bluez-firmware`).
//! * The pins are a second copy of the ones in `iyakki-usb` (`rpifirmware.rs`, used by `iyakki-usb rpi firmware fetch` for a card written on
//!   another computer). The base layer cannot name iyakki-usb, so a test in iyakki-agent (`fwrpi5_tests.rs`) ties the two copies: a drift fails it.
//! * Variants: the kernel asks first for `brcm/brcmfmac43455-sdio.raspberrypi,5-model-b.{bin,txt,clm_blob}` and `brcm/BCM4345C0.raspberrypi,5-model-b.hcd`
//!   and falls back to the plain names (proved on a real Pi 5 on 2026-12-02). The driver pack rules allow a comma in a file name (`pack::safe_rel_path`;
//!   only the developer-mode patch rules refuse it), so the same verified bytes are also installed under the model-named names: the board's
//!   own file wins whatever the fallback does.
//! * Shown only on a Pi 5 (the device-tree model) and only when the kernel log asks for a missing Wi-Fi or Bluetooth file, or the pack is
//!   installed (so it can be removed). The board model alone is not enough: a Pi 5 that already has the files shows nothing.
//!
//! To remove the item: delete this file, its `pub mod` line, the sixth entry of `fwpack::DEFS` with `Source::Rpi5`, `Item::FwRpi5` and the lines that name it.

use crate::fwpack::{Entry, PackFiles, Table};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::OnceLock;

/// `RPi-Distro/firmware-nonfree` at the commit that was hashed (2026-11-21; trixie).
pub const NONFREE_COMMIT: &str = "5d2295b633d94641253e16ba90fc847436fc9d4a";
/// `RPi-Distro/bluez-firmware` at the commit that was hashed (2026-12-02; 1.2-13+rpt3).
pub const BLUEZ_COMMIT: &str = "924fde7d1f0613d796e4512ac44ac33e4b91c4e3";
const HOST: &str = "https://raw.githubusercontent.com/";
const NONFREE: &str = "RPi-Distro/firmware-nonfree";
const BLUEZ: &str = "RPi-Distro/bluez-firmware";

/// The name the kernel puts between the file name and its extension for the Pi 5 (the first string of the device tree's `compatible`).
pub const MODEL_NAME: &str = "raspberrypi,5-model-b";

/// (name in the pack, repository, path in that repository, size, SHA-256); the licence texts first.
const DOCS: [(&str, &str, &str, u64, &str); 2] = [
    ("LICENCE.cypress.wifi.copyright", NONFREE, "debian/copyright", 430_523, "07082fd0bb65e32c73af39a2292dd6c83f169be7427d338ba1fe34f9b86c0e30"),
    ("LICENCE.cypress.bluetooth.copyright", BLUEZ, "debian/copyright", 33_108, "5f6acad870790f7e23150a30cab85c643f926266bf16e6a63acbde4257b957d4"),
];
const FILES: [(&str, &str, &str, u64, &str); 4] = [
    ("brcm/brcmfmac43455-sdio.bin", NONFREE, "debian/added-firmware/cypress/cyfmac43455-sdio-standard.bin", 609_309, "d608f866582519c0a28d86db43040f4f1b98dd1d153e72e9752586546b4a36c3"),
    ("brcm/brcmfmac43455-sdio.clm_blob", NONFREE, "debian/added-firmware/cypress/cyfmac43455-sdio.clm_blob", 2_676, "9823842cae9fb9a5dd1e5fb31f595516ec7deee341354bef30bb3026eee29cc1"),
    ("brcm/brcmfmac43455-sdio.txt", NONFREE, "debian/added-firmware/brcm/brcmfmac43455-sdio.txt", 2_074, "ca709be81a78bdb6932936374f39943acbd7af07fae6151011127599a3ce9e3d"),
    ("brcm/BCM4345C0.hcd", BLUEZ, "debian/firmware/broadcom/BCM4345C0.hcd", 63_806, "51c45e77ddad91a19e96dc8fb75295b2087c279940df2634b23baf71b6dea42c"),
];

fn commit_of(repo: &str) -> &'static str {
    if repo == BLUEZ { BLUEZ_COMMIT } else { NONFREE_COMMIT }
}

/// The pins as a table the generic job reads: pack `rpi5`, the two licence texts, the four files, and the address of each.
pub fn table() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| {
        let mut urls = BTreeMap::new();
        let entry = |(dest, repo, path, size, sha): &(&str, &str, &str, u64, &str), urls: &mut BTreeMap<String, String>| {
            urls.insert(dest.to_string(), format!("{HOST}{repo}/{}/{path}", commit_of(repo)));
            Entry { path: dest.to_string(), size: *size, sha256: sha.to_string() }
        };
        let docs = DOCS.iter().map(|d| entry(d, &mut urls)).collect();
        let files = FILES.iter().map(|f| entry(f, &mut urls)).collect();
        Table {
            commit: NONFREE_COMMIT.into(),
            base: format!("{HOST}{NONFREE}/{NONFREE_COMMIT}"),
            packs: vec![PackFiles { id: "rpi5".into(), docs, files }],
            urls,
            label: "Raspberry Pi firmware".into(),
        }
    })
}

/// Is `url` one of the pinned files' addresses? https only, host `raw.githubusercontent.com`, one of the two repositories at its pinned commit
/// (a branch name, another commit or another repository is refused), no query or fragment, no `..`.
pub fn url_allowed(url: &str) -> bool {
    let Some(rest) = url.strip_prefix(HOST) else { return false };
    [(NONFREE, NONFREE_COMMIT), (BLUEZ, BLUEZ_COMMIT)].iter().any(|(repo, commit)| {
        rest.strip_prefix(&format!("{repo}/{commit}/")).is_some_and(|p| !p.is_empty() && !p.contains("..") && !p.contains(['?', '#', '\\']) && !p.starts_with('/'))
    })
}

/// The verified files under the names of this board too: the same bytes, `<plain name>` and `<name>.raspberrypi,5-model-b.<ext>`.
pub fn with_variants(files: Vec<(String, Vec<u8>)>) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::with_capacity(files.len() * 2);
    for (name, bytes) in files {
        let variant = name.starts_with("brcm/").then(|| name.rsplit_once('.')).flatten().map(|(stem, ext)| format!("{stem}.{MODEL_NAME}.{ext}"));
        out.push((name, bytes.clone()));
        if let Some(v) = variant {
            out.push((v, bytes));
        }
    }
    out
}

/// The kernel log asks for the board's Wi-Fi firmware and does not get it (`Direct firmware load for brcm/brcmfmac43455-sdio... failed`,
/// `firmware: failed to load ...`). Other chips (a Mac's `brcmfmac43602`) are other packs.
pub fn log_wants_wifi(kernel_log: &str) -> bool {
    kernel_log.lines().any(|l| l.contains("brcm/brcmfmac43455-sdio") && l.contains("failed"))
}

/// The board's own Bluetooth chip (`hci0`) stays in ROM state (`Opcode 0x1003 failed`); a USB dongle is `hci1` and up.
pub fn log_wants_bluetooth(kernel_log: &str) -> bool {
    kernel_log.lines().any(|l| l.contains("Bluetooth: hci0: Opcode 0x1003 failed"))
}

/// The device-tree model of this computer says Raspberry Pi 5 (the file under `<sys>/firmware/devicetree/base/model` ends with a NUL byte).
pub fn is_pi5(sys: &Path) -> bool {
    std::fs::read(sys.join("firmware/devicetree/base/model")).map(|b| String::from_utf8_lossy(&b).trim_matches(|c: char| c == '\0' || c.is_whitespace()).strip_prefix("Raspberry Pi 5").is_some_and(|rest| !rest.starts_with(|c: char| c.is_ascii_digit()))).unwrap_or(false)
}

/// Does the Setup page show the card? A Pi 5, and the log asks for a file or the pack is installed (so Remove stays reachable).
pub fn offered(sys: &Path, kernel_log: &str, installed: bool) -> bool {
    is_pi5(sys) && (installed || log_wants_wifi(kernel_log) || log_wants_bluetooth(kernel_log))
}

#[cfg(test)]
#[path = "fwrpi5_tests.rs"]
mod tests;
