//! The U-Boot button of the Raspberry Pi 5 loader variant (F-BOOTARM-06; the variant is F-BOOTARM-04, docs/BOARD-RPI5-LOADER.md step 0).
//!
//! U-Boot is GPL-2.0-or-later and is NEVER shipped: this file only knows where the person's click fetches it from and how to check it.
//! The flow is the one of `rpifirmware` (licence shown first, nothing downloaded without the acceptance, size and SHA-256 of every file,
//! everything deleted on one wrong byte) with one more step, because the vendor's file is inside a Debian package: the package (an `ar`
//! archive) holds `data.tar.xz`, which holds `usr/lib/u-boot/rpi_arm64/u-boot.bin`. The extraction is in-house (`ar` here, the xz reader of
//! `iyakki-archive`, a one-file tar reader here), so no program has to be installed, and the extracted file is checked against its own
//! pinned size and SHA-256 as well.
//!
//! The pin is a copy of `RPI5_UBOOT` in `iyakki-boot/crates/board-cfg` (that crate lives in another repository and cannot be a dependency);
//! a test compares the two when the submodule is checked out, so they cannot drift apart unseen. To remove: delete this file, its line in
//! lib.rs, the `uboot` branch in `rpifirmware::run_rpi`, the `rpi5-uboot` row of `legal/downloads.txt` and the dependency on iyakki-archive.

use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::fetch::Opener;
use crate::rpifirmware::{get_file, PackFile};

/// What the person's click fetches: the pinned Debian package and its licence text, and the file inside the package.
pub struct Pin {
    pub package_url: &'static str,
    pub package_size: u64,
    pub package_sha256: &'static str,
    pub licence_url: &'static str,
    pub licence_size: u64,
    pub licence_sha256: &'static str,
    pub inner_path: &'static str,
    pub inner_size: u64,
    pub inner_sha256: &'static str,
}

/// Pinned 2026-11-24 (the package was downloaded once and hashed; its checksum equals the Debian trixie `Packages` index).
pub const RPI5_UBOOT: Pin = Pin {
    package_url: "https://deb.debian.org/debian/pool/main/u/u-boot/u-boot-rpi_2025.01-3+deb13u1_arm64.deb",
    package_size: 540_796,
    package_sha256: "c9e1aa3a17ccc1ff85858ace8cc43c917d1e0f70f04258438f1ae9b84b8b8c72",
    licence_url: "https://sources.debian.org/data/main/u/u-boot/2025.01-3+deb13u1/debian/copyright",
    licence_size: 906_557,
    licence_sha256: "303b441e3c744e78b8fdbf7388a869de978cf88afbf683ae02cdbecdc7f9efb3",
    inner_path: "./usr/lib/u-boot/rpi_arm64/u-boot.bin",
    inner_size: 681_256,
    inner_sha256: "ec5a73ac3f8774445260d50acb60c43e581a2bc7036c2c8b3c8760f80f0fdffb",
};

/// The most the unpacked tar may be: the package's data is a few MB; more than this is not the file that was pinned.
const MAX_TAR: u64 = 64 << 20;

/// The text shown before anything is downloaded.
pub fn consent_text(pin: &Pin) -> String {
    format!(
        "U-Boot for the Raspberry Pi 5 loader variant (u-boot.bin)\nFrom: Debian trixie package u-boot-rpi 2025.01-3+deb13u1 (arm64)\nDownload: {} ({} bytes, sha256 {})\nFile used: {} ({} bytes, sha256 {})\nLicence: GPL-2.0-or-later and others; the licence text of this exact version ({} bytes) is downloaded first and kept next to the file. Not yet read by a person at the project: read it before you accept.\nIYAKKI does not ship this file. It is downloaded from Debian's servers only when you accept, checked against the sizes and checksums above, and deleted if one byte is wrong.\n",
        pin.package_url, pin.package_size, &pin.package_sha256[..16], pin.inner_path, pin.inner_size, &pin.inner_sha256[..16], pin.licence_size
    )
}

/// The data of the member of an `ar` archive whose name starts with `prefix` (GNU ar writes `data.tar.xz/`).
pub fn ar_member<'a>(ar: &'a [u8], prefix: &str) -> Result<&'a [u8], String> {
    if ar.len() < 8 || &ar[..8] != b"!<arch>\n" {
        return Err("the package is not an ar archive".into());
    }
    let mut i = 8usize;
    while i + 60 <= ar.len() {
        let h = &ar[i..i + 60];
        if &h[58..60] != b"`\n" {
            return Err("an ar member header is damaged".into());
        }
        let name = String::from_utf8_lossy(&h[..16]).trim().to_string();
        let size: usize = String::from_utf8_lossy(&h[48..58]).trim().parse().map_err(|_| "an ar member has no size".to_string())?;
        let start = i + 60;
        let end = start.checked_add(size).filter(|e| *e <= ar.len()).ok_or("an ar member runs past the end of the package")?;
        if name.starts_with(prefix) {
            return Ok(&ar[start..end]);
        }
        i = end + (size & 1); // members start on even offsets
    }
    Err(format!("the package has no member called {prefix}*"))
}

/// The bytes of one regular file of a tar (not compressed); `./a/b` and `a/b` are the same name. Longer than `max` is refused.
pub fn tar_member(tar: &[u8], path: &str, max: u64) -> Result<Vec<u8>, String> {
    let want = path.trim_start_matches("./");
    let mut i = 0usize;
    while i + 512 <= tar.len() {
        let h = &tar[i..i + 512];
        if h.iter().all(|b| *b == 0) {
            break;
        }
        let name = String::from_utf8_lossy(&h[..h[..100].iter().position(|c| *c == 0).unwrap_or(100)]).into_owned();
        let size_txt = String::from_utf8_lossy(&h[124..136]).trim_matches(|c: char| c == '\0' || c == ' ').to_string();
        let size = u64::from_str_radix(&size_txt, 8).map_err(|_| "a tar header has no size".to_string())?;
        let start = i + 512;
        let end = start.checked_add(size as usize).filter(|e| *e <= tar.len()).ok_or("a tar entry runs past the end of the archive")?;
        if name.trim_start_matches("./") == want && (h[156] == b'0' || h[156] == 0) {
            if size > max {
                return Err(format!("{path} is {size} bytes, more than the limit of {max}"));
            }
            return Ok(tar[start..end].to_vec());
        }
        i = start + (size as usize).div_ceil(512) * 512;
    }
    Err(format!("the package does not hold {path}"))
}

fn hex(d: &[u8]) -> String {
    d.iter().map(|b| format!("{b:02x}")).collect()
}

/// From the bytes of the package to the checked `u-boot.bin`: `ar`, then xz, then the tar member, then the pinned size and SHA-256.
pub fn extract(deb: &[u8], pin: &Pin) -> Result<Vec<u8>, String> {
    let xz = ar_member(deb, "data.tar.xz")?;
    let mut tar = Vec::new();
    iyakki_archive::xz::decompress(xz, &mut tar, MAX_TAR)?;
    let bin = tar_member(&tar, pin.inner_path, pin.inner_size + 1)?;
    if bin.len() as u64 != pin.inner_size {
        return Err(format!("u-boot.bin is {} bytes; the pinned file is {} bytes; nothing was installed", bin.len(), pin.inner_size));
    }
    let got = hex(&Sha256::digest(&bin));
    if got != pin.inner_sha256 {
        return Err(format!("u-boot.bin does not match its pinned checksum\n  pinned {}\n  got    {got}", pin.inner_sha256));
    }
    Ok(bin)
}

/// The licence first, then the package, into `out/rpi5-uboot/` (`LICENCE.u-boot.copyright`, `u-boot.bin`). `accepted` must be true. The package itself
/// is not kept. On any error everything this call wrote is deleted. Returns the paths written.
pub fn fetch(open: Opener, pin: &Pin, out: &Path, accepted: bool) -> Result<Vec<PathBuf>, String> {
    if !accepted {
        return Err("the licence was not accepted: nothing was downloaded".into());
    }
    let root = out.join("rpi5-uboot");
    let (lic_path, bin_path, pkg_path) = (root.join("LICENCE.u-boot.copyright"), root.join("u-boot.bin"), root.join("package.part.deb"));
    let cleanup = |e: String| {
        for p in [&lic_path, &bin_path, &pkg_path] {
            let _ = std::fs::remove_file(p);
        }
        e
    };
    let lic = PackFile { url_path: "", dest: "LICENCE.u-boot.copyright", size: pin.licence_size, sha256: pin.licence_sha256 };
    get_file(open, pin.licence_url, &lic, &lic_path).map_err(cleanup)?;
    let pkg = PackFile { url_path: "", dest: "u-boot-rpi.deb", size: pin.package_size, sha256: pin.package_sha256 };
    get_file(open, pin.package_url, &pkg, &pkg_path).map_err(cleanup)?;
    let deb = std::fs::read(&pkg_path).map_err(|e| cleanup(e.to_string()))?;
    let _ = std::fs::remove_file(&pkg_path);
    let bin = extract(&deb, pin).map_err(cleanup)?;
    std::fs::write(&bin_path, bin).map_err(|e| cleanup(format!("{}: {e}", bin_path.display())))?;
    Ok(vec![lic_path, bin_path])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fetch::Head;
    use iyakki_archive::archive::tests::make_tar;

    fn ar(members: &[(&str, &[u8])]) -> Vec<u8> {
        let mut v = b"!<arch>\n".to_vec();
        for (n, d) in members {
            v.extend_from_slice(format!("{:<16}{:<12}{:<6}{:<6}{:<8}{:<10}`\n", format!("{n}/"), 0, 0, 0, "100644", d.len()).as_bytes());
            v.extend_from_slice(d);
            if d.len() % 2 == 1 {
                v.push(b'\n');
            }
        }
        v
    }

    /// A made-up package whose u-boot.bin is `bin`, with a pin that describes it (real SHA-256 computed here).
    fn made_up(bin: &[u8]) -> (Vec<u8>, Pin) {
        fn leak(s: String) -> &'static str {
            Box::leak(s.into_boxed_str())
        }
        let sha = |b: &[u8]| -> &'static str { leak(hex(&Sha256::digest(b))) };
        let tar = make_tar(&[("./usr/", b'5', "", 0o755), ("./usr/lib/u-boot/rpi_arm64/u-boot.bin", b'0', std::str::from_utf8(bin).unwrap(), 0o644), ("./usr/share/doc/x", b'0', "other", 0o644)]);
        let deb = ar(&[("debian-binary", b"2.0\n"), ("control.tar.xz", b"ctl"), ("data.tar.xz", &iyakki_archive::xz::make_xz_stored(&tar))]);
        let lic = b"licence text";
        let pin = Pin {
            package_url: "https://example.invalid/u-boot.deb",
            package_size: deb.len() as u64,
            package_sha256: sha(&deb),
            licence_url: "https://example.invalid/copyright",
            licence_size: lic.len() as u64,
            licence_sha256: sha(lic),
            inner_path: "./usr/lib/u-boot/rpi_arm64/u-boot.bin",
            inner_size: bin.len() as u64,
            inner_sha256: sha(bin),
        };
        (deb, pin)
    }

    fn serve(deb: Vec<u8>) -> impl Fn(&str) -> Result<Head, String> {
        move |url: &str| {
            let (status, body) = match url {
                "https://example.invalid/u-boot.deb" => (200, deb.clone()),
                "https://example.invalid/copyright" => (200, b"licence text".to_vec()),
                _ => (404, Vec::new()),
            };
            Ok(Head { status, headers: vec![], body: Box::new(std::io::Cursor::new(body)) })
        }
    }

    fn scratch(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("iyakki-uboot-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn the_ar_reader_finds_members_by_prefix_and_refuses_damage() {
        let a = ar(&[("one", b"abc"), ("data.tar.xz", b"payload")]);
        assert_eq!(ar_member(&a, "data.tar").unwrap(), b"payload", "odd-sized members are padded to even offsets");
        assert!(ar_member(&a, "missing").unwrap_err().contains("no member"));
        assert!(ar_member(b"not an archive", "x").unwrap_err().contains("not an ar"));
        let mut cut = a.clone();
        cut.truncate(cut.len() - 3);
        assert!(ar_member(&cut, "data.tar").unwrap_err().contains("past the end"));
        let mut bad = a;
        bad[8 + 58] = b'x';
        assert!(ar_member(&bad, "data.tar").unwrap_err().contains("damaged"));
    }

    #[test]
    fn the_tar_reader_takes_one_regular_file_and_ignores_folders_and_the_dot_slash() {
        let t = make_tar(&[("./d/", b'5', "", 0o755), ("./d/f", b'0', "hello", 0o644), ("./d/g", b'0', "x", 0o644)]);
        assert_eq!(tar_member(&t, "./d/f", 100).unwrap(), b"hello");
        assert_eq!(tar_member(&t, "d/g", 100).unwrap(), b"x");
        assert!(tar_member(&t, "./d/", 100).is_err(), "a folder is not a file");
        assert!(tar_member(&t, "./d/none", 100).unwrap_err().contains("does not hold"));
        assert!(tar_member(&t, "./d/f", 3).unwrap_err().contains("limit"));
    }

    #[test]
    fn the_pin_is_the_boot_crates_pin_when_that_repository_is_checked_out() {
        // the board-cfg crate is in the iyakki-boot submodule: compare the texts, skip when it is not there (a fresh clone)
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../iyakki-boot/crates/board-cfg/src/lib.rs");
        let Ok(text) = std::fs::read_to_string(&src) else { return };
        for v in [RPI5_UBOOT.package_url, RPI5_UBOOT.package_sha256, RPI5_UBOOT.licence_url, RPI5_UBOOT.licence_sha256, RPI5_UBOOT.inner_path, RPI5_UBOOT.inner_sha256] {
            assert!(text.contains(&format!("\"{v}\"")), "board-cfg has no {v}: the two pins drifted");
        }
        for n in [RPI5_UBOOT.package_size, RPI5_UBOOT.licence_size, RPI5_UBOOT.inner_size] {
            let digits = n.to_string();
            let grouped: String = digits.chars().rev().collect::<Vec<_>>().chunks(3).map(|c| c.iter().collect::<String>()).collect::<Vec<_>>().join("_").chars().rev().collect();
            assert!(text.contains(&grouped), "board-cfg has no size {grouped}");
        }
    }

    #[test]
    fn the_download_inventory_has_a_download_only_row_with_the_packages_version() {
        let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../legal/downloads.txt")).expect("legal/downloads.txt");
        let row: Vec<&str> = text.lines().find(|l| l.starts_with("rpi5-uboot")).expect("a row for rpi5-uboot").split('|').map(str::trim).collect();
        assert_eq!(row[2], "download-only", "never shipped");
        assert!(row[1].starts_with("GPL"), "the licence is named");
        assert!(RPI5_UBOOT.package_url.contains(row[4]), "the row's version {} is in the package URL", row[4]);
        assert!(RPI5_UBOOT.licence_url.contains(row[4]), "and in the licence URL");
    }

    #[test]
    fn the_consent_text_shows_the_licence_the_sizes_and_that_nothing_is_shipped() {
        let t = consent_text(&RPI5_UBOOT);
        for w in ["GPL-2.0-or-later", "540796", "681256", "does not ship this file", "only when you accept", "Not yet read by a person"] {
            assert!(t.contains(w), "{w}");
        }
    }

    #[test]
    fn nothing_is_requested_without_the_acceptance() {
        let (deb, pin) = made_up(b"uboot-bytes");
        let hits = std::cell::Cell::new(0);
        let s = serve(deb);
        let counting = |u: &str| {
            hits.set(hits.get() + 1);
            s(u)
        };
        let out = scratch("noaccept");
        assert!(fetch(&counting, &pin, &out, false).unwrap_err().contains("not accepted"));
        assert_eq!(hits.get(), 0);
        assert!(!out.join("rpi5-uboot").exists());
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    fn an_accepted_fetch_writes_the_licence_and_the_checked_u_boot_and_keeps_no_package() {
        let (deb, pin) = made_up(b"uboot-bytes");
        let out = scratch("ok");
        let written = fetch(&serve(deb), &pin, &out, true).unwrap();
        assert_eq!(written.len(), 2);
        assert_eq!(std::fs::read(out.join("rpi5-uboot/u-boot.bin")).unwrap(), b"uboot-bytes");
        assert_eq!(std::fs::read(out.join("rpi5-uboot/LICENCE.u-boot.copyright")).unwrap(), b"licence text");
        let left: Vec<_> = std::fs::read_dir(out.join("rpi5-uboot")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(left.len(), 2, "no package and no .part file is left: {left:?}");
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    fn one_wrong_byte_anywhere_deletes_everything() {
        let (deb, pin) = made_up(b"uboot-bytes");
        // 1. the package altered after the pin was taken
        let mut bad = deb.clone();
        let n = bad.len() - 5;
        bad[n] ^= 1;
        let out = scratch("badpkg");
        let e = fetch(&serve(bad), &pin, &out, true).unwrap_err();
        assert!(e.contains("pinned checksum") || e.contains("bytes"), "{e}");
        assert!(!out.join("rpi5-uboot/u-boot.bin").exists() && !out.join("rpi5-uboot/LICENCE.u-boot.copyright").exists(), "the good licence is removed too");
        // 2. a package that is itself fine but whose inner file is not the pinned one
        let (deb2, mut pin2) = made_up(b"uboot-bytes");
        pin2.inner_sha256 = RPI5_UBOOT.inner_sha256;
        let e = fetch(&serve(deb2), &pin2, &out, true).unwrap_err();
        assert!(e.contains("u-boot.bin does not match"), "{e}");
        assert!(!out.join("rpi5-uboot/u-boot.bin").exists() && !out.join("rpi5-uboot/LICENCE.u-boot.copyright").exists());
        // 3. a wrong inner size
        let (deb3, mut pin3) = made_up(b"uboot-bytes");
        pin3.inner_size += 1;
        assert!(fetch(&serve(deb3), &pin3, &out, true).unwrap_err().contains("bytes"));
        let _ = std::fs::remove_dir_all(&out);
    }
}
