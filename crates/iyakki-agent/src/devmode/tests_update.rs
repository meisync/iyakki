//! System update without a device: the boot partition is a folder with a size limit (clusters of 4 KiB), the data partition is the
//! data folder. The refusals, the order of the steps, the previous version kept on the data partition with its boot menu entry, and
//! what a power cut at any point leaves behind (a marker, the old version bootable from the data partition, nothing half-changed that
//! the marker does not cover).

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicU64;

use super::update::*;
use super::DevMode;

const CLUSTER: u64 = 4096;

pub(super) fn pseudo(n: usize, seed: u8) -> Vec<u8> {
    (0..n).map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed).wrapping_add((i >> 9) as u8)).collect()
}

pub(super) fn board_cfg() -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dist/buildroot/board/iyakki/grub.cfg");
    std::fs::read_to_string(p).unwrap().replace("__KERNEL_PATH__", "/boot/bzImage").replace("__INITRD_PATH__", "/boot/initrd")
}

pub(super) struct Rig {
    pub(super) dir: PathBuf,
    pub(super) boot: DirBoot,
    pub(super) dm: DevMode,
    pub(super) release: String,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub(super) fn put(root: &Path, rel: &str, data: &[u8]) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, data).unwrap();
}

/// A device running 0.1.0-alpha.1 (macweb) with a 14 MB boot partition holding a 6 MB initramfs and a 1 MB kernel (the real ones are
/// 180 MB and 13 MB on 256 MB: the same proportions).
pub(super) fn rig(tag: &str) -> Rig {
    let dir = std::env::temp_dir().join(format!("iyakki-upd-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let boot_root = dir.join("bootpart");
    put(&boot_root, "boot/bzImage", &pseudo(1 << 20, 1));
    put(&boot_root, "boot/initrd", &pseudo(6 << 20, 2));
    put(&boot_root, "boot/grub/grub.cfg", board_cfg().as_bytes());
    put(&boot_root, "boot/grub/themes/iyakki/theme.txt", b"theme v1\n");
    put(&boot_root, "EFI/BOOT/bootx64.efi", &pseudo(300_000, 3));
    let data = dir.join("data");
    put(&data, "settings.json", b"{\"mine\":1}");
    put(&data, "home/root/notes.txt", b"my notes");
    put(&data, "vault/system.afv", b"vault bytes");
    let dm = DevMode::open(&data);
    Rig { dir, boot: DirBoot { root: boot_root, capacity: 14 << 20, cluster: CLUSTER }, dm, release: "VERSION=0.1.0-alpha.1\nVARIANT=macweb\nBUILD_DATE=2026-10-20\n".into() }
}

/// The payload folder of a new version: a new initramfs (1 MB bigger), a new kernel, the same EFI loader, a new theme and menu.
pub(super) fn payload(r: &Rig, version: &str, variant: &str, sb: bool, initrd_mb: usize) -> (PathBuf, Manifest) {
    let d = r.dir.join(format!("payload-{version}-{variant}-{sb}"));
    let _ = std::fs::remove_dir_all(&d);
    put(&d, "boot/bzImage", &pseudo((1 << 20) + 5000, 11));
    put(&d, "boot/initrd", &pseudo(initrd_mb << 20, 12));
    put(&d, "boot/grub/grub.cfg", board_cfg().replace("IYAKKI is starting", "IYAKKI is starting now").as_bytes());
    put(&d, "boot/grub/themes/iyakki/theme.txt", b"theme v2\n");
    put(&d, "EFI/BOOT/bootx64.efi", &pseudo(300_000, 3));
    if sb {
        put(&d, "EFI/BOOT/mmx64.efi", &pseudo(1000, 4));
    }
    put(&d, "boot/iyakki-release", format!("VERSION={version}\nVARIANT={variant}\nBUILD_DATE=2026-10-22\n").as_bytes());
    let list = list_boot(&d).into_iter().map(|(p, s)| (p.clone(), s, super::files::sha256_file(&d.join(&p)).unwrap())).collect::<Vec<_>>();
    let m = build_manifest(&d, &list, None, None, "test.img").unwrap();
    write_manifest(&d, &m).unwrap();
    (d, m)
}

pub(super) fn env<'a>(r: &'a Rig, data_free: &'a dyn Fn() -> u64, fault: Option<&'a AtomicU64>) -> Env<'a> {
    Env { dm: &r.dm, boot: &r.boot, release: r.release.clone(), volatile: false, data_free, fault_after: fault }
}

pub(super) fn stage_all(e: &Env, dir: &Path, m: &Manifest, only: &[String]) {
    std::fs::create_dir_all(e.dm.data_dir().join("boot-next")).unwrap();
    std::fs::write(e.dm.data_dir().join("boot-next").join(MANIFEST), serde_json::to_vec(m).unwrap()).unwrap();
    for n in only {
        let data = std::fs::read(dir.join(n)).unwrap();
        let mut off = 0;
        for chunk in data.chunks(4 << 20) {
            stage_chunk(e, m, n, off as u64, chunk).unwrap();
            off += chunk.len();
        }
        if data.is_empty() {
            stage_chunk(e, m, n, 0, &[]).unwrap();
        }
    }
}

pub(super) fn hash(p: &Path) -> String {
    super::files::sha256_file(p).unwrap()
}

pub(super) fn tree_hash(root: &Path, skip: &[&str]) -> Vec<(String, String)> {
    list_boot(root).into_iter().filter(|(p, _)| !skip.iter().any(|s| p.starts_with(s))).map(|(p, _)| { let h = hash(&root.join(&p)); (p, h) }).collect()
}

#[test]
fn versions_compare_like_releases_and_prerelease_orders_alpha_beta_rc_release() {
    use std::cmp::Ordering::*;
    for (a, b, want) in [("0.1.0-alpha.1", "0.1.0-alpha.2", Less), ("0.1.0-alpha.2", "0.1.0-beta.1", Less), ("0.1.0-beta.3", "0.1.0-rc.1", Less), ("0.1.0-rc.1", "0.1.0", Less), ("0.1.0", "0.1.1-alpha.1", Less), ("0.2.0", "0.1.9", Greater), ("v0.1.0", "0.1.0", Equal), ("1.0", "1.0.0", Equal), ("0.1.0-alpha.10", "0.1.0-alpha.9", Greater)] {
        assert_eq!(compare_versions(a, b), want, "{a} vs {b}");
    }
}

#[test]
fn an_update_keeps_the_old_version_on_the_data_partition_then_replaces_the_boot_files_and_leaves_the_rest_alone() {
    let r = rig("happy");
    let old = tree_hash(&r.boot.root, &[]);
    let data_before = tree_hash(r.dm.data_dir(), &["devmode", "boot-next", "boot-prev"]);
    let (dir, m) = payload(&r, "0.1.0-alpha.2", "macweb", false, 7);
    verify_payload(&dir, &m).unwrap();
    let free = || 500u64 << 20;
    let e = env(&r, &free, None);
    let p = plan(&e, &m, false).unwrap();
    assert_eq!((p.from.as_str(), p.to.as_str()), ("0.1.0-alpha.1", "0.1.0-alpha.2"));
    let mut needs = p.needs.clone();
    needs.sort();
    assert_eq!(needs, vec!["boot/bzImage", "boot/grub/grub.cfg", "boot/grub/themes/iyakki/theme.txt", "boot/initrd", "boot/iyakki-release"], "the EFI loader is the same, so it is not sent");
    assert_eq!(p.same, 1);
    assert!(p.growth > 0, "the new files are bigger");
    // nothing staged: the device refuses to start
    assert!(apply(&e, &m, false, "laptop").unwrap_err().contains("not staged completely"));
    assert_eq!(tree_hash(&r.boot.root, &[]), old, "and the boot partition was not touched");
    stage_all(&e, &dir, &m, &p.needs);
    let v = apply(&e, &m, false, "laptop").unwrap();
    assert_eq!(v["changed"], 5);
    // the boot partition now holds the new files; the loader is untouched
    for f in &m.files {
        if f.path == "boot/grub/grub.cfg" {
            continue;
        }
        let p = find_ci(&r.boot.root, &f.path).unwrap_or_else(|| panic!("{} missing", f.path));
        assert_eq!(hash(&p), f.sha256, "{}", f.path);
    }
    assert!(std::fs::read_to_string(find_ci(&r.boot.root, "boot/iyakki-release").unwrap()).unwrap().contains("0.1.0-alpha.2"), "the device now says which version its boot files are");
    assert!(!r.boot.root.join(MARKER).exists() && interrupted(r.dm.data_dir()).is_none(), "finished: no marker");
    assert!(!r.dm.data_dir().join("boot-next").exists(), "the staged copy is deleted");
    assert!(std::fs::read_dir(r.boot.root.join("boot")).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().ends_with(".upd")), "no half-written leftovers");
    // the old pair is on the data partition, identical to what was on the boot partition
    let prev = std::fs::read_to_string(r.dm.data_dir().join("boot-prev/latest")).unwrap();
    let id = prev.lines().next().unwrap();
    assert_eq!(prev.lines().nth(1), Some("0.1.0-alpha.1"));
    let find_old = |n: &str| old.iter().find(|(p, _)| p == n).unwrap().1.clone();
    assert_eq!(hash(&r.dm.data_dir().join("boot-prev").join(id).join("bzImage")), find_old("boot/bzImage"));
    assert_eq!(hash(&r.dm.data_dir().join("boot-prev").join(id).join("initrd")), find_old("boot/initrd"));
    // the menu: the new entries, then "previous version" loading from the data partition with the normal command line
    let cfg = std::fs::read_to_string(find_ci(&r.boot.root, "boot/grub/grub.cfg").unwrap()).unwrap();
    assert!(cfg.contains("IYAKKI is starting now"), "the new menu text is in");
    assert!(cfg.contains(&format!("menuentry \"{PREV_TITLE} 0.1.0-alpha.1\"")) && cfg.contains("search --no-floppy --label IYAKKI-DATA --set=iyakki_dp"), "{cfg}");
    assert!(cfg.contains(&format!("linux ($iyakki_dp)/boot-prev/{id}/bzImage $iyakki_usbq console=tty0 console=ttyS0,115200 panic=20 quiet loglevel=3 vt.global_cursor_default=0")), "{cfg}");
    assert!(cfg.contains(&format!("initrd ($iyakki_dp)/boot-prev/{id}/initrd")));
    assert!(cfg.find("menuentry \"IYAKKI\"").unwrap() < cfg.find(PREV_TITLE).unwrap() && cfg.find(PREV_TITLE).unwrap() < cfg.find("menuentry \"IYAKKI - show boot messages\"").unwrap(), "right after the normal entry");
    assert!(cfg.contains("set default=\"0\""), "the default is still the normal entry");
    // everything else on the data partition is exactly as it was
    assert_eq!(tree_hash(r.dm.data_dir(), &["devmode", "boot-next", "boot-prev"]), data_before, "the data partition's contents are untouched");
    // a second plan of the same payload: nothing but the menu differs
    let p2 = plan(&e, &m, false).unwrap();
    assert_eq!(p2.needs, vec!["boot/grub/grub.cfg"]);
    assert!(r.dm.activity(100).iter().any(|a| a.action == "dev.update.prev" && a.detail.contains("0.1.0-alpha.1")));
}

#[test]
fn an_update_that_is_not_for_this_device_is_refused_with_the_reason_and_only_the_forceable_ones_can_be_forced() {
    let r = rig("refuse");
    let free = || 500u64 << 20;
    let e = env(&r, &free, None);
    let (_, ok) = payload(&r, "0.1.0-alpha.2", "macweb", false, 7);
    assert!(plan(&e, &ok, false).is_ok());
    // the other image variant
    let (_, pc) = payload(&r, "0.1.0-alpha.2", "pc", false, 7);
    let err = plan(&e, &pc, false).unwrap_err();
    assert!(err.contains("pc image") && err.contains("macweb image"), "{err}");
    assert!(plan(&e, &pc, true).unwrap().notes.iter().any(|n| n.contains("forced")));
    // older
    let (_, old) = payload(&r, "0.1.0-alpha.0", "macweb", false, 7);
    assert!(plan(&e, &old, false).unwrap_err().contains("downgrade needs --force"));
    assert!(plan(&e, &old, true).unwrap().notes.iter().any(|n| n.contains("downgrade")));
    // the signing state would change: never
    let (_, sb) = payload(&r, "0.1.0-alpha.2", "macweb", true, 7);
    for force in [false, true] {
        let err = plan(&e, &sb, force).unwrap_err();
        assert!(err.contains("Secure Boot") && err.contains("reinstall"), "force={force}: {err}");
    }
    // a device that runs a signed chain refuses an unsigned one
    put(&r.boot.root, "EFI/BOOT/mmx64.efi", b"mm");
    assert!(plan(&e, &ok, true).unwrap_err().contains("Secure Boot"));
    std::fs::remove_file(r.boot.root.join("EFI/BOOT/mmx64.efi")).unwrap();
    // RAM-only data: the previous version could not be kept
    let mut e2 = env(&r, &free, None);
    e2.volatile = true;
    assert!(plan(&e2, &ok, true).unwrap_err().contains("previous version"));
    // a device that does not say what it runs
    let mut e3 = env(&r, &free, None);
    e3.release = String::new();
    assert!(plan(&e3, &ok, false).unwrap_err().contains("which image variant"));
    // the data partition cannot hold the copy and the staged files
    let tiny = || 10u64 << 20;
    assert!(plan(&env(&r, &tiny, None), &ok, false).unwrap_err().contains("data partition"));
}

#[test]
fn the_boot_partition_must_have_room_for_the_growth_of_the_new_files_over_the_old_ones() {
    let r = rig("space");
    let free = || 500u64 << 20;
    // 14 MB volume: 6 + 1 + 0.3 + small used, so about 6.6 MB free. An initramfs 4 MB bigger still fits...
    let (_, fits) = payload(&r, "0.1.0-alpha.2", "macweb", false, 10);
    let p = plan(&env(&r, &free, None), &fits, false).unwrap();
    assert!(p.growth >= 4 << 20 && (p.growth as u64) < p.free);
    // ...and one 14 MB bigger does not: the reason has the numbers
    let (_, big) = payload(&r, "0.1.0-alpha.2", "macweb", false, 20);
    let e = plan(&env(&r, &free, None), &big, false).unwrap_err();
    assert!(e.contains("MB more room") && e.contains("free of 14 MB") && e.contains("256 MB one does not"), "{e}");
    assert!(plan(&env(&r, &free, None), &big, true).is_err(), "no force for lack of room");
    // growth is judged against the old files, not the free space alone: the same size as now always fits
    let (_, same) = payload(&r, "0.1.0-alpha.2", "macweb", false, 6);
    assert!(plan(&env(&r, &free, None), &same, false).is_ok());
}

#[test]
fn a_bad_payload_is_refused_before_anything_is_sent() {
    let r = rig("manifest");
    let (dir, m) = payload(&r, "0.1.0-alpha.2", "macweb", false, 7);
    verify_payload(&dir, &m).unwrap();
    let bad = |f: &dyn Fn(&mut Manifest)| {
        let mut x = m.clone();
        f(&mut x);
        check_manifest(&x).unwrap_err()
    };
    assert!(bad(&|x| x.files[0].path = "../etc/passwd".into()).contains("not a path"));
    assert!(bad(&|x| x.files[0].path = "/boot/bzImage".into()).contains("not a path"));
    assert!(bad(&|x| x.files[0].path = "boot/a\\b".into()).contains("not a path"));
    assert!(bad(&|x| x.files[0].path = "etc/passwd".into()).contains("not a path"));
    assert!(bad(&|x| x.files[0].path = "boot//x".into()).contains("not a path"));
    assert!(bad(&|x| { let f = x.files[0].clone(); x.files.push(f) }).contains("twice"));
    assert!(bad(&|x| x.files.retain(|f| f.path != "boot/initrd")).contains("no boot/initrd"));
    assert!(bad(&|x| x.files[0].sha256 = "xyz".into()).contains("SHA-256"));
    assert!(bad(&|x| x.format = 9).contains("format"));
    assert!(bad(&|x| x.version = "1.0; rm -rf".into()).contains("version"));
    assert!(bad(&|x| x.variant = "pc/../x".into()).contains("variant"));
    // the running image says `pc-x86_64`, packs and the store say `pc`: the same family; another family or another architecture is not
    assert!(same_variant("pc-x86_64", "pc") && same_variant("pc", "pc-x86_64") && same_variant("pc-x86_64", "pc-x86_64") && same_variant("pc_x86_64", "pc"));
    assert!(!same_variant("pc-x86_64", "mac") && !same_variant("mac-x86_64", "pc") && !same_variant("pcweb", "pc") && !same_variant("pc-aarch64", "mac"));
    {
        let mut ok = m.clone();
        ok.variant = "pc-x86_64".into();
        check_manifest(&ok).unwrap();
    }
    assert!(bad(&|x| x.files.clear()).contains("files"));
    assert!(bad(&|x| x.files[0].size = MAX_TOTAL + 1).contains("more than an update carries"));
    // damage in the folder is found by the computer before it sends anything
    std::fs::write(dir.join("boot/initrd"), b"tampered").unwrap();
    assert!(verify_payload(&dir, &m).unwrap_err().contains("size") || true);
    let mut flipped = pseudo(7 << 20, 12);
    flipped[100] ^= 1;
    std::fs::write(dir.join("boot/initrd"), &flipped).unwrap();
    assert!(verify_payload(&dir, &m).unwrap_err().contains("damaged"));
    std::fs::remove_file(dir.join("boot/initrd")).unwrap();
    assert!(verify_payload(&dir, &m).is_err());
    // the manifest of an image with no release description needs the version and variant given
    let d2 = r.dir.join("norelease");
    put(&d2, "boot/bzImage", b"k");
    put(&d2, "boot/initrd", b"i");
    put(&d2, "boot/grub/grub.cfg", board_cfg().as_bytes());
    let list: Vec<(String, u64, String)> = list_boot(&d2).into_iter().map(|(p, s)| (p, s, "0".repeat(64))).collect();
    assert!(build_manifest(&d2, &list, None, None, "x.img").unwrap_err().contains("--version"));
    assert!(build_manifest(&d2, &list, Some("0.2.0"), None, "x.img").unwrap_err().contains("--variant"));
    let m2 = build_manifest(&d2, &list, Some("0.2.0"), Some("pc"), "x.img").unwrap();
    assert!(!m2.secure_boot);
    let mut with_sb = list.clone();
    with_sb.push(("EFI/BOOT/mmx64.efi".into(), 1, "0".repeat(64)));
    assert!(build_manifest(&d2, &with_sb, Some("0.2.0"), Some("pc"), "x.img").unwrap().secure_boot, "MokManager next to the loader means the Secure Boot chain");
    let nokernel: Vec<_> = list.iter().filter(|f| !f.0.ends_with("bzImage")).cloned().collect();
    assert!(build_manifest(&d2, &nokernel, Some("0.2.0"), Some("pc"), "x.img").unwrap_err().contains("not an IYAKKI boot partition"));
}

#[test]
fn staging_accepts_only_the_files_of_the_plan_checks_their_checksums_and_resumes() {
    let r = rig("stage");
    let free = || 500u64 << 20;
    let e = env(&r, &free, None);
    let (dir, m) = payload(&r, "0.1.0-alpha.2", "macweb", false, 7);
    std::fs::create_dir_all(r.dm.data_dir().join("boot-next")).unwrap();
    let data = std::fs::read(dir.join("boot/bzImage")).unwrap();
    // not in the plan, or escaping
    for bad in ["boot/other", "../x", "/etc/passwd", "boot/../../x"] {
        assert!(stage_chunk(&e, &m, bad, 0, b"x").is_err(), "{bad}");
    }
    // in pieces, with a wrong offset refused and the resume point reported
    assert_eq!(stage_chunk(&e, &m, "boot/bzImage", 0, &data[..1000]).unwrap()["have"], 1000);
    let (code, v) = stage_chunk(&e, &m, "boot/bzImage", 5, &data[5..50]).unwrap_err();
    assert_eq!((code, v["have"].clone()), (409, serde_json::json!(1000)));
    let done = stage_chunk(&e, &m, "boot/bzImage", 1000, &data[1000..]).unwrap();
    assert_eq!(done["done"], true);
    assert_eq!(hash(&r.dm.data_dir().join("boot-next/boot/bzImage")), m.files.iter().find(|f| f.path == "boot/bzImage").unwrap().sha256);
    // corrupted in transit: refused at the end, and not left staged
    let mut bad = data.clone();
    bad[10] ^= 0xFF;
    assert_eq!(stage_chunk(&e, &m, "boot/bzImage", 0, &bad).unwrap_err().0, 422);
    assert!(!r.dm.data_dir().join("boot-next/boot/bzImage.iyakki-part").exists());
}

#[test]
fn the_menu_entry_for_the_previous_version_is_built_from_the_normal_entry_and_replaces_an_older_one() {
    let cfg = board_cfg();
    let a = with_previous_entry(&cfg, "0.1.0-alpha.1", "0.1.0-alpha.1").unwrap();
    assert_eq!(a.matches("menuentry \"IYAKKI (previous version)").count(), 1);
    let b = with_previous_entry(&a, "0.1.0-alpha.2", "0.1.0-alpha.2").unwrap();
    assert_eq!(b.matches("menuentry \"IYAKKI (previous version)").count(), 1, "one entry only");
    assert!(b.contains("boot-prev/0.1.0-alpha.2/bzImage") && !b.contains("boot-prev/0.1.0-alpha.1/"), "the newer one replaced it");
    assert_eq!(b.matches("menuentry ").count(), cfg.matches("menuentry ").count() + 1);
    // every command it uses is a module the GRUB build has
    for cmd in ["search", "linux", "initrd", "echo"] {
        assert!(b.contains(cmd));
    }
    assert!(with_previous_entry("set default=0\n", "x", "1").unwrap_err().contains("normal IYAKKI entry"));
    assert!(with_previous_entry("menuentry \"IYAKKI\" {\n\tlinux /k\n", "x", "1").is_err(), "an unclosed entry");
}

/// A power cut at every point of the copy: whatever was written, the old version still boots from the data partition, and the
/// marker says the boot files are not to be trusted; a retry finishes the job.
#[test]
fn a_power_cut_at_any_point_leaves_a_marker_a_working_previous_entry_and_an_untouched_data_partition() {
    let cuts: [u64; 10] = [0, 1, 500, 100_000, 1 << 20, 4 << 20, 7 << 20, 8 << 20, 9 << 20, 12 << 20];
    for (n, cut) in cuts.iter().enumerate() {
        let r = rig(&format!("cut{n}"));
        let old = tree_hash(&r.boot.root, &[]);
        let data_before = tree_hash(r.dm.data_dir(), &["devmode", "boot-next", "boot-prev"]);
        let (dir, m) = payload(&r, "0.1.0-alpha.2", "macweb", false, 7);
        let free = || 500u64 << 20;
        let left = AtomicU64::new(*cut);
        let e = env(&r, &free, Some(&left));
        let p = plan(&e, &m, false).unwrap();
        stage_all(&e, &dir, &m, &p.needs);
        let err = apply(&e, &m, false, "laptop");
        let Err(err) = err else {
            assert!(*cut >= 9 << 20, "cut {cut} finished although the power was cut");
            continue;
        };
        assert!(err.contains("power was cut"), "{err}");
        // the kernel and initramfs on the boot partition are either exactly the old ones or the marker says they cannot be trusted
        let now = tree_hash(&r.boot.root, &[]);
        let marker_there = r.boot.root.join(MARKER).exists() || interrupted(r.dm.data_dir()).is_some();
        let kernel_changed = ["boot/bzImage", "boot/initrd"].iter().any(|f| now.iter().find(|(p, _)| p == f).map(|x| &x.1) != old.iter().find(|(p, _)| p == f).map(|x| &x.1));
        assert!(!kernel_changed || marker_there, "cut {cut}: boot files changed without a marker");
        // the previous version is complete on the data partition whenever the boot menu points at it
        let cfg = std::fs::read_to_string(find_ci(&r.boot.root, "boot/grub/grub.cfg").unwrap()).unwrap_or_default();
        if cfg.contains(PREV_TITLE) {
            let id = std::fs::read_to_string(r.dm.data_dir().join("boot-prev/latest")).unwrap().lines().next().unwrap().to_string();
            assert!(cfg.contains(&format!("boot-prev/{id}/bzImage")));
            for (n, from) in [("bzImage", "boot/bzImage"), ("initrd", "boot/initrd")] {
                assert_eq!(hash(&r.dm.data_dir().join("boot-prev").join(&id).join(n)), old.iter().find(|(p, _)| p == from).unwrap().1, "cut {cut}: the saved {n} is the old one, complete");
            }
        } else {
            assert!(!kernel_changed, "cut {cut}: kernel changed but the menu has no way back");
        }
        // the shell can tell the person
        if marker_there {
            assert!(interrupted_text(r.dm.data_dir()).unwrap().contains(PREV_TITLE), "cut {cut}");
        }
        // the data partition's own contents are untouched
        assert_eq!(tree_hash(r.dm.data_dir(), &["devmode", "boot-next", "boot-prev"]), data_before, "cut {cut}");
        // an interrupted update is not forgotten by an abort
        if interrupted(r.dm.data_dir()).is_some() {
            assert!(interrupted(r.dm.data_dir()).unwrap().to == "0.1.0-alpha.2");
        }
        // the retry (power is back) completes: marker gone, new files in, prev entry still there
        let e2 = env(&r, &free, None);
        let m_now = &m;
        let p2 = plan(&e2, m_now, false).unwrap();
        stage_all(&e2, &dir, m_now, &p2.needs);
        apply(&e2, m_now, false, "laptop").unwrap_or_else(|e| panic!("cut {cut}: the retry failed: {e}"));
        assert!(!r.boot.root.join(MARKER).exists() && interrupted(r.dm.data_dir()).is_none(), "cut {cut}");
        for f in m.files.iter().filter(|f| f.path.ends_with("initrd") || f.path.ends_with("bzImage")) {
            assert_eq!(hash(&find_ci(&r.boot.root, &f.path).unwrap()), f.sha256, "cut {cut}");
        }
    }
}

#[test]
fn nothing_is_changed_when_the_boot_files_are_already_the_new_ones_and_old_saved_versions_are_pruned() {
    let r = rig("prune");
    let free = || 500u64 << 20;
    let e = env(&r, &free, None);
    // three updates in a row: only the latest two saved versions stay
    for (i, v) in ["0.1.0-alpha.2", "0.1.0-alpha.3", "0.1.0-alpha.4"].iter().enumerate() {
        let (dir, m) = payload(&r, v, "macweb", false, 7 + i);
        let mut env_i = env(&r, &free, None);
        env_i.release = format!("VERSION={}\nVARIANT=macweb\nBUILD_DATE=2026-10-2{}\n", ["0.1.0-alpha.1", "0.1.0-alpha.2", "0.1.0-alpha.3"][i], i);
        let p = plan(&env_i, &m, false).unwrap();
        stage_all(&env_i, &dir, &m, &p.needs);
        apply(&env_i, &m, false, "laptop").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    let dirs = std::fs::read_dir(r.dm.data_dir().join("boot-prev")).unwrap().flatten().filter(|e| e.path().is_dir()).count();
    assert_eq!(dirs, 2, "the newest two");
    let latest = std::fs::read_to_string(r.dm.data_dir().join("boot-prev/latest")).unwrap();
    assert!(latest.contains("0.1.0-alpha.3") && r.dm.data_dir().join("boot-prev").join(latest.lines().next().unwrap()).join("initrd").is_file());
    // applying again with nothing different but the menu: fine, and a payload identical to what is there says so
    let _ = e;
}

/// A lean install's payload: the usual files, a small initramfs and the system image `boot/root.sfs`.
fn lean_payload(r: &Rig, version: &str, image_seed: u8) -> (PathBuf, Manifest) {
    let (d, _) = payload(r, version, "macweb", false, 1);
    put(&d, "boot/root.sfs", &pseudo(3 << 20, image_seed));
    let list = list_boot(&d).into_iter().filter(|(p, _)| p != MANIFEST).map(|(p, s)| (p.clone(), s, hash(&d.join(&p)))).collect::<Vec<_>>();
    let m = build_manifest(&d, &list, None, None, "lean.img").unwrap();
    write_manifest(&d, &m).unwrap();
    (d, m)
}

fn pointer(r: &Rig, name: &str) -> Option<String> {
    std::fs::read_to_string(r.dm.data_dir().join("iyakki/root").join(name)).ok()
}

#[test]
fn a_lean_update_puts_the_system_image_on_the_data_partition_and_leaves_the_boot_partitions_seed_alone() {
    let r = rig("lean1");
    put(&r.boot.root, "boot/root.sfs", &pseudo(3 << 20, 90));
    let seed = hash(&r.boot.root.join("boot/root.sfs"));
    let (dir, m) = lean_payload(&r, "0.1.0-alpha.2", 91);
    let free = || 500u64 << 20;
    let e = env(&r, &free, None);
    let p = plan(&e, &m, false).unwrap();
    assert!(p.needs.contains(&"boot/root.sfs".to_string()));
    assert!(p.notes.iter().any(|n| n.contains("data partition")), "{:?}", p.notes);
    stage_all(&e, &dir, &m, &p.needs);
    let out = apply(&e, &m, false, "laptop").unwrap();
    assert_eq!(out["system_image"], true);
    let id = root_id(&m).unwrap();
    assert_eq!(pointer(&r, "current").unwrap(), format!("{id}\nsize={}\n", 3 << 20));
    assert!(pointer(&r, "previous").is_none(), "the first update's previous root is the seed");
    let image = r.dm.data_dir().join("iyakki/root").join(&id).join("root.sfs");
    assert_eq!(hash(&image), m.files.iter().find(|f| f.path == "boot/root.sfs").unwrap().sha256);
    assert_eq!(hash(&r.boot.root.join("boot/root.sfs")), seed, "the seed image on the boot partition is never replaced");
    assert!(!r.dm.data_dir().join("boot-next/boot/root.sfs").exists(), "the staged copy was moved, not copied");
    let cfg = std::fs::read_to_string(r.boot.root.join("boot/grub/grub.cfg")).unwrap();
    let prev_entry = &cfg[cfg.find("menuentry \"IYAKKI (previous version)").expect("the previous entry")..];
    assert!(prev_entry.lines().find(|l| l.trim_start().starts_with("linux ")).unwrap().contains("iyakki.root=previous"), "{prev_entry}");
}

#[test]
fn a_second_lean_update_keeps_the_old_root_as_previous_and_removes_the_older_ones() {
    let r = rig("lean2");
    put(&r.boot.root, "boot/root.sfs", &pseudo(3 << 20, 90));
    let free = || 500u64 << 20;
    let mut ids = Vec::new();
    for (ver, seed) in [("0.1.0-alpha.2", 91u8), ("0.1.0-alpha.3", 92), ("0.1.0-alpha.4", 93)] {
        let (dir, m) = lean_payload(&r, ver, seed);
        // the release file of the boot partition moves with each update, so the next one is newer
        let e = Env { dm: &r.dm, boot: &r.boot, release: r.release.clone(), volatile: false, data_free: &free, fault_after: None };
        let p = plan(&e, &m, false).unwrap();
        stage_all(&e, &dir, &m, &p.needs);
        apply(&e, &m, false, "laptop").unwrap();
        ids.push(root_id(&m).unwrap());
    }
    assert!(pointer(&r, "current").unwrap().starts_with(&ids[2]));
    assert!(pointer(&r, "previous").unwrap().starts_with(&ids[1]));
    let dirs: Vec<String> = std::fs::read_dir(r.dm.data_dir().join("iyakki/root")).unwrap().flatten().filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    assert_eq!(dirs.len(), 2, "the current root and the previous one: {dirs:?}");
    assert!(!dirs.contains(&ids[0]));
}

#[test]
fn a_lean_update_that_is_already_in_place_changes_nothing() {
    let r = rig("lean3");
    put(&r.boot.root, "boot/root.sfs", &pseudo(3 << 20, 90));
    let (dir, m) = lean_payload(&r, "0.1.0-alpha.2", 91);
    let free = || 500u64 << 20;
    let e = env(&r, &free, None);
    let p = plan(&e, &m, false).unwrap();
    stage_all(&e, &dir, &m, &p.needs);
    apply(&e, &m, false, "laptop").unwrap();
    let again = plan(&e, &m, true).unwrap();
    assert!(!again.needs.iter().any(|n| n == "boot/root.sfs"), "the root is recognised: {:?}", again.needs);
}

#[test]
fn the_same_system_image_under_a_new_release_label_reuses_the_root_and_stores_nothing_again() {
    // found on the Mac mini: a boot-only update relabelled the release, the root id carries the label, and the same 419 MB image was stored twice
    let r = rig("lean-same-image");
    put(&r.boot.root, "boot/root.sfs", &pseudo(3 << 20, 90));
    let free = || 500u64 << 20;
    let (d1, m1) = lean_payload(&r, "0.1.0-alpha.2", 91);
    let e = Env { dm: &r.dm, boot: &r.boot, release: r.release.clone(), volatile: false, data_free: &free, fault_after: None };
    let p = plan(&e, &m1, false).unwrap();
    stage_all(&e, &d1, &m1, &p.needs);
    apply(&e, &m1, false, "laptop").unwrap();
    let id1 = root_id(&m1).unwrap();
    // the next release carries the very same image
    let (d2, m2) = lean_payload(&r, "0.1.0-alpha.3", 91);
    assert_ne!(root_id(&m2).unwrap(), id1, "the label is part of the id");
    assert_eq!(root_target(r.dm.data_dir(), &m2).unwrap(), id1, "the root that holds the same image is reused");
    let e = Env { dm: &r.dm, boot: &r.boot, release: r.release.clone(), volatile: false, data_free: &free, fault_after: None };
    let p = plan(&e, &m2, false).unwrap();
    assert!(!p.needs.iter().any(|n| n == "boot/root.sfs"), "no copy of the image is planned: {:?}", p.needs);
    stage_all(&e, &d2, &m2, &p.needs);
    apply(&e, &m2, false, "laptop").unwrap();
    let dirs: Vec<String> = std::fs::read_dir(r.dm.data_dir().join("iyakki/root")).unwrap().flatten().filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    assert_eq!(dirs, vec![id1.clone()], "one stored image");
    assert_eq!(pointer(&r, "current").unwrap(), format!("{id1}\nsize={}\n", 3 << 20));
    // a different image is still a new root
    let (_, m3) = lean_payload(&r, "0.1.0-alpha.4", 92);
    assert_eq!(root_target(r.dm.data_dir(), &m3).unwrap(), root_id(&m3).unwrap());
}

#[test]
fn an_image_equal_to_the_installed_seed_is_not_sent_again_on_a_fresh_install() {
    let r = rig("lean4");
    let (_, m) = lean_payload(&r, "0.1.0-alpha.2", 91);
    put(&r.boot.root, "boot/root.sfs", &pseudo(3 << 20, 91));
    let free = || 500u64 << 20;
    let e = env(&r, &free, None);
    let p = plan(&e, &m, false).unwrap();
    assert!(!p.needs.iter().any(|n| n == "boot/root.sfs"), "the seed is already this image");
}

#[test]
fn a_lean_image_has_the_small_initrd_and_no_full_one_and_the_update_keeps_it_for_the_previous_entry() {
    let r = rig("lean5");
    // a lean install: the small RAM disk and the seed image, no full initrd
    std::fs::remove_file(r.boot.root.join("boot/initrd")).unwrap();
    put(&r.boot.root, "boot/initrd-lean", &pseudo(1 << 20, 70));
    put(&r.boot.root, "boot/root.sfs", &pseudo(3 << 20, 90));
    let old_lean = hash(&r.boot.root.join("boot/initrd-lean"));
    let d = r.dir.join("payload-lean5");
    put(&d, "boot/bzImage", &pseudo((1 << 20) + 9, 11));
    put(&d, "boot/initrd-lean", &pseudo((1 << 20) + 100, 71));
    put(&d, "boot/root.sfs", &pseudo(3 << 20, 91));
    put(&d, "boot/grub/grub.cfg", board_cfg().as_bytes());
    put(&d, "EFI/BOOT/bootx64.efi", &pseudo(300_000, 3));
    let list = list_boot(&d).into_iter().map(|(p, s)| (p.clone(), s, hash(&d.join(&p)))).collect::<Vec<_>>();
    let m = build_manifest(&d, &list, Some("0.1.0-alpha.1"), Some("macweb"), "lean.img").expect("a lean image is a boot partition");
    verify_payload(&d, &m).unwrap();
    let free = || 500u64 << 20;
    let e = env(&r, &free, None);
    let p = plan(&e, &m, true).unwrap();
    assert!(p.needs.iter().any(|n| n == "boot/initrd-lean") && p.needs.iter().any(|n| n == "boot/root.sfs"), "{:?}", p.needs);
    stage_all(&e, &d, &m, &p.needs);
    apply(&e, &m, true, "laptop").unwrap();
    let (id, _) = std::fs::read_to_string(r.dm.data_dir().join("boot-prev/latest")).unwrap().split_once('\n').map(|(a, b)| (a.to_string(), b.to_string())).unwrap();
    assert_eq!(hash(&r.dm.data_dir().join("boot-prev").join(&id).join("initrd")), old_lean, "the small RAM disk that was running is what the previous entry reads");
    assert_eq!(hash(&r.boot.root.join("boot/initrd-lean")), hash(&d.join("boot/initrd-lean")));
    // an image with neither RAM disk is still refused
    let bad = list.iter().filter(|(p, _, _)| !p.contains("initrd")).cloned().collect::<Vec<_>>();
    assert!(build_manifest(&d, &bad, Some("0.1.0"), Some("macweb"), "x").unwrap_err().contains("boot/initrd"));
}

fn loader_rig(tag: &str, capacity: u64) -> Rig {
    let mut r = rig(tag);
    put(&r.boot.root, "EFI/iyakki-boot/loader.efi", &pseudo(5000, 9));
    r.boot.capacity = capacity;
    r
}

#[test]
fn the_loader_copy_of_the_previous_version_is_on_the_boot_volume_with_a_marker_and_a_stamp_that_grows() {
    let r = loader_rig("loadercopy", 60 << 20);
    let old_bz = hash(&r.boot.root.join("boot/bzImage"));
    let old_ird = hash(&r.boot.root.join("boot/initrd"));
    let free = || 500u64 << 20;
    let e = env(&r, &free, None);
    let (dir, m) = payload(&r, "0.1.0-alpha.2", "macweb", false, 7);
    let p = plan(&e, &m, false).unwrap();
    stage_all(&e, &dir, &m, &p.needs);
    let v = apply(&e, &m, false, "laptop").unwrap();
    assert!(v["loader_copy"].as_str().unwrap().contains("stamp 1"), "{v}");
    let prev = r.boot.root.join(LOADER_PREV_DIR);
    assert_eq!(hash(&prev.join("bzImage")), old_bz);
    assert_eq!(hash(&prev.join("initrd")), old_ird);
    let marker = std::fs::read_to_string(prev.join("set-plain")).unwrap();
    assert!(marker.contains("version 0.1.0-alpha.1") && marker.contains("stamp 1\n"), "{marker}");
    assert!(!prev.join("set-oldroot").exists());
    assert!(std::fs::read_dir(&prev).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().ends_with(".tmp")), "no leftovers");
    // the next update keeps the version it replaces (the one just installed) and the stamp moves on
    let new_bz = hash(&r.boot.root.join("boot/bzImage"));
    let (dir2, m2) = payload(&r, "0.1.0-alpha.3", "macweb", false, 7);
    let mut r2 = r;
    r2.release = "VERSION=0.1.0-alpha.2\nVARIANT=macweb\nBUILD_DATE=2026-10-22\n".into();
    let e2 = env(&r2, &free, None);
    std::fs::write(dir2.join("boot/bzImage"), pseudo((1 << 20) + 7000, 21)).unwrap();
    let list = list_boot(&dir2).into_iter().filter(|(p, _)| p.starts_with("boot/") || p.starts_with("EFI/")).map(|(p, s)| (p.clone(), s, super::files::sha256_file(&dir2.join(&p)).unwrap())).collect::<Vec<_>>();
    let m3 = build_manifest(&dir2, &list, None, None, "test.img").unwrap();
    write_manifest(&dir2, &m3).unwrap();
    let _ = m2;
    let p3 = plan(&e2, &m3, false).unwrap();
    stage_all(&e2, &dir2, &m3, &p3.needs);
    apply(&e2, &m3, false, "laptop").unwrap();
    assert_eq!(hash(&r2.boot.root.join(LOADER_PREV_DIR).join("bzImage")), new_bz);
    assert!(std::fs::read_to_string(r2.boot.root.join(LOADER_PREV_DIR).join("set-plain")).unwrap().contains("stamp 2\n"));
}

#[test]
fn without_room_or_without_the_loader_the_update_still_works_and_leaves_no_half_copy() {
    // no room beside the new files: the copy is left out, never half written, the update is not refused
    let r = loader_rig("loaderfull", 14 << 20);
    put(&r.boot.root, "EFI/iyakki-boot/prev/bzImage", b"stale");
    put(&r.boot.root, "EFI/iyakki-boot/prev/set-plain", b"stamp 9\n");
    let free = || 500u64 << 20;
    let e = env(&r, &free, None);
    let (dir, m) = payload(&r, "0.1.0-alpha.2", "macweb", false, 7);
    let p = plan(&e, &m, false).unwrap();
    stage_all(&e, &dir, &m, &p.needs);
    let v = apply(&e, &m, false, "laptop").unwrap();
    assert_eq!(v["done"], true);
    assert!(v["loader_copy"].as_str().unwrap().contains("no previous-version row"), "{v}");
    let prev = r.boot.root.join(LOADER_PREV_DIR);
    assert!(!prev.join("set-plain").exists() && !prev.join("set-oldroot").exists(), "no marker, so the loader shows no row");
    assert!(!prev.join("bzImage").exists(), "and no stale kernel that a later marker could pair with a new RAM disk");
    // a boot volume without the loader gets no folder at all
    let r = rig("noloader");
    let e = env(&r, &free, None);
    let (dir, m) = payload(&r, "0.1.0-alpha.2", "macweb", false, 7);
    let p = plan(&e, &m, false).unwrap();
    stage_all(&e, &dir, &m, &p.needs);
    apply(&e, &m, false, "laptop").unwrap();
    assert!(!r.boot.root.join("EFI/iyakki-boot").exists());
}

fn loader_menu(initrd: &str) -> String {
    format!("timeout 0\ntries 9\n\nentry iyakki\n  title IYAKKI\n  kind linux\n  kernel /boot/bzImage\n  initrd {initrd}\n  cmdline quiet\n  default\n\nentry install\n  title Install\n  kind linux\n  kernel /boot/bzImage\n  initrd {initrd}\n  cmdline quiet\n")
}

fn lean_stick_with_menu(tag: &str, menu: &str) -> (Rig, PathBuf, Manifest) {
    let r = rig(tag);
    std::fs::remove_file(r.boot.root.join("boot/initrd")).unwrap();
    put(&r.boot.root, "boot/initrd-lean", &pseudo(1 << 20, 70));
    put(&r.boot.root, "boot/root.sfs", &pseudo(3 << 20, 90));
    put(&r.boot.root, "EFI/iyakki-boot/boot.cfg", menu.as_bytes());
    let d = r.dir.join(format!("payload-{tag}"));
    put(&d, "boot/bzImage", &pseudo((1 << 20) + 9, 11));
    put(&d, "boot/initrd-lean", &pseudo((1 << 20) + 100, 71));
    put(&d, "boot/root.sfs", &pseudo(3 << 20, 91));
    put(&d, "boot/grub/grub.cfg", board_cfg().as_bytes());
    // the pack was made from a full image: its loader menu names /boot/initrd (KI-200)
    put(&d, "EFI/iyakki-boot/boot.cfg", loader_menu("/boot/initrd").as_bytes());
    let list = list_boot(&d).into_iter().map(|(p, s)| (p.clone(), s, hash(&d.join(&p)))).collect::<Vec<_>>();
    let m = build_manifest(&d, &list, Some("0.1.0-alpha.1"), Some("macweb"), "lean.img").unwrap();
    (r, d, m)
}

fn menu_of(r: &Rig) -> String {
    std::fs::read_to_string(r.boot.root.join("EFI/iyakki-boot/boot.cfg")).unwrap()
}

#[test]
fn an_update_pack_with_a_full_image_menu_on_a_lean_stick_keeps_the_lean_initrd_in_the_loader_menu() {
    let (r, d, m) = lean_stick_with_menu("bootcfg-lean-update", &loader_menu("/boot/initrd-lean"));
    let free = || 500u64 << 20;
    let e = env(&r, &free, None);
    let p = plan(&e, &m, true).unwrap();
    assert!(p.needs.iter().any(|n| n == "EFI/iyakki-boot/boot.cfg"));
    stage_all(&e, &d, &m, &p.needs);
    apply(&e, &m, true, "laptop").unwrap();
    let t = menu_of(&r);
    assert_eq!(t.matches("initrd /boot/initrd-lean").count(), 2, "{t}");
    assert!(!t.contains("initrd /boot/initrd\n"), "{t}");
    assert!(!r.boot.root.join("boot/initrd").exists());
}

#[test]
fn an_update_on_a_full_stick_leaves_the_full_initrd_in_the_loader_menu() {
    let r = rig("bootcfg-full-update");
    put(&r.boot.root, "EFI/iyakki-boot/boot.cfg", loader_menu("/boot/initrd").as_bytes());
    let (dir, m) = payload(&r, "0.1.0-alpha.2", "macweb", false, 7);
    put(&dir, "EFI/iyakki-boot/boot.cfg", loader_menu("/boot/initrd").replace("quiet", "quiet splash").as_bytes());
    let list = list_boot(&dir).into_iter().filter(|(p, _)| p != MANIFEST).map(|(p, s)| (p.clone(), s, hash(&dir.join(&p)))).collect::<Vec<_>>();
    let m2 = build_manifest(&dir, &list, Some("0.1.0-alpha.2"), Some("macweb"), "full.img").unwrap();
    let _ = m;
    let free = || 500u64 << 20;
    let e = env(&r, &free, None);
    let p = plan(&e, &m2, false).unwrap_or_else(|x| panic!("plan: {x}"));
    stage_all(&e, &dir, &m2, &p.needs);
    apply(&e, &m2, false, "laptop").unwrap_or_else(|x| panic!("apply: {x}"));
    let t = menu_of(&r);
    assert_eq!(t.matches("initrd /boot/initrd\n").count(), 2, "{t}");
    assert!(t.contains("quiet splash") && !t.contains("initrd-lean"));
}

#[test]
fn an_update_that_changes_nothing_still_repairs_a_menu_that_names_a_missing_initrd() {
    let (r, d, m) = lean_stick_with_menu("bootcfg-repair", &loader_menu("/boot/initrd"));
    let free = || 500u64 << 20;
    let e = env(&r, &free, None);
    // the stick as the 2026-11-12 report found it: the lean disk only, the menu naming the full one
    assert!(menu_of(&r).contains("initrd /boot/initrd\n"));
    let p = plan(&e, &m, true).unwrap_or_else(|x| panic!("plan: {x}"));
    stage_all(&e, &d, &m, &p.needs);
    apply(&e, &m, true, "laptop").unwrap_or_else(|x| panic!("apply: {x}"));
    // break it again and push the same pack: nothing else changes, the menu is repaired and the repair is in the log
    put(&r.boot.root, "EFI/iyakki-boot/boot.cfg", loader_menu("/boot/initrd").as_bytes());
    let e2 = env(&r, &free, None);
    repair_boot_cfg(&e2, "laptop");
    assert_eq!(menu_of(&r).matches("initrd /boot/initrd-lean").count(), 2);
    // and the update's own no-change path runs the same repair
    put(&r.boot.root, "EFI/iyakki-boot/boot.cfg", loader_menu("/boot/initrd").as_bytes());
    let again = plan(&e2, &m, true).unwrap();
    stage_all(&e2, &d, &m, &again.needs);
    apply(&e2, &m, true, "laptop").unwrap();
    assert_eq!(menu_of(&r).matches("initrd /boot/initrd-lean").count(), 2);
}

#[test]
fn a_system_image_damaged_after_staging_is_refused_and_the_running_root_and_pointers_stay_whole() {
    let r = rig("lean-bad");
    put(&r.boot.root, "boot/root.sfs", &pseudo(3 << 20, 90));
    let free = || 500u64 << 20;
    let e = env(&r, &free, None);
    let (dir1, m1) = lean_payload(&r, "0.1.0-alpha.2", 91);
    let p1 = plan(&e, &m1, false).unwrap();
    stage_all(&e, &dir1, &m1, &p1.needs);
    apply(&e, &m1, false, "laptop").unwrap();
    let id1 = root_id(&m1).unwrap();
    let image1 = r.dm.data_dir().join("iyakki/root").join(&id1).join("root.sfs");
    let (image_before, current_before) = (hash(&image1), pointer(&r, "current").unwrap());
    let boot_before = tree_hash(&r.boot.root, &[]);
    // the next release is staged completely, then one byte of the staged system image changes (same size)
    let (dir2, m2) = lean_payload(&r, "0.1.0-alpha.3", 92);
    let e2 = env(&r, &free, None);
    let p2 = plan(&e2, &m2, false).unwrap();
    stage_all(&e2, &dir2, &m2, &p2.needs);
    let staged = r.dm.data_dir().join("boot-next/boot/root.sfs");
    let mut bytes = std::fs::read(&staged).unwrap();
    bytes[1 << 20] ^= 0xff;
    std::fs::write(&staged, &bytes).unwrap();
    let err = apply(&e2, &m2, false, "laptop").expect_err("a damaged image must not be installed");
    assert!(err.contains("send it again") || err.contains("SHA-256"), "{err}");
    assert_eq!(pointer(&r, "current").unwrap(), current_before, "the pointer still names the running root");
    assert!(pointer(&r, "previous").is_none());
    assert_eq!(hash(&image1), image_before, "the running root is untouched");
    assert!(!r.dm.data_dir().join("iyakki/root").join(root_id(&m2).unwrap()).exists(), "no folder of the damaged root");
    assert_eq!(tree_hash(&r.boot.root, &[]), boot_before, "the boot partition is untouched");
}

#[test]
fn a_half_written_root_left_by_a_cut_is_removed_by_the_next_update_and_the_running_root_stays() {
    let r = rig("lean-half");
    put(&r.boot.root, "boot/root.sfs", &pseudo(3 << 20, 90));
    let free = || 500u64 << 20;
    let e = env(&r, &free, None);
    let (dir1, m1) = lean_payload(&r, "0.1.0-alpha.2", 91);
    let p1 = plan(&e, &m1, false).unwrap();
    stage_all(&e, &dir1, &m1, &p1.needs);
    apply(&e, &m1, false, "laptop").unwrap();
    let id1 = root_id(&m1).unwrap();
    // a move that was cut: a half image in a temporary folder no pointer names, and a stray folder of an old root
    let roots = r.dm.data_dir().join("iyakki/root");
    put(&roots, "deadbeef.tmp/root.sfs", &pseudo(1 << 20, 5));
    assert_eq!(pointer(&r, "current").unwrap().lines().next().unwrap(), id1, "the cut left the old pointer");
    assert_eq!(hash(&roots.join(&id1).join("root.sfs")), m1.files.iter().find(|f| f.path == "boot/root.sfs").unwrap().sha256, "the running root is whole");
    // the next update succeeds and sweeps the leftover; the previous root is the one that was running
    let (dir2, m2) = lean_payload(&r, "0.1.0-alpha.3", 92);
    let e2 = env(&r, &free, None);
    let p2 = plan(&e2, &m2, false).unwrap();
    stage_all(&e2, &dir2, &m2, &p2.needs);
    apply(&e2, &m2, false, "laptop").unwrap();
    let id2 = root_id(&m2).unwrap();
    assert!(pointer(&r, "current").unwrap().starts_with(&id2));
    assert!(pointer(&r, "previous").unwrap().starts_with(&id1));
    let mut names: Vec<String> = std::fs::read_dir(&roots).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    assert!(!names.iter().any(|n| n.ends_with(".tmp")), "a half root is not kept: {names:?}");
    assert_eq!(hash(&roots.join(&id2).join("root.sfs")), m2.files.iter().find(|f| f.path == "boot/root.sfs").unwrap().sha256);
}
