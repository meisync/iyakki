//! The system update on a boot volume WITHOUT GRUB (owner decision 2026-12-02: GRUB is removed from the UEFI images, the boot loader
//! `iyakki-boot` is the only boot path). No `boot/grub/` at all: no menu file, no environment block. The loader keeps its own counter
//! and its own "previous version" copy, so the update must work without writing, reading back or counting a GRUB menu.
//! Remove these tests together with the GRUB code paths they cover (see the comments in update.rs and bootcount.rs).

use std::path::PathBuf;
use std::sync::atomic::AtomicU64;

use super::bootcount::*;
use super::tests_update::*;
use super::update::*;

/// A volume as the new images have it: the loader, no GRUB.
fn nogrub_rig(tag: &str) -> Rig {
    let mut r = rig(tag);
    r.boot.capacity = 60 << 20; // room for the loader's copy of the previous version
    put(&r.boot.root, "EFI/iyakki-boot/loader.efi", &pseudo(5000, 9));
    std::fs::remove_dir_all(r.boot.root.join("boot/grub")).unwrap();
    r
}

/// A pack of the new images: no `boot/grub/` in it.
fn nogrub_payload(r: &Rig, version: &str) -> (PathBuf, Manifest) {
    let (d, _) = payload(r, version, "macweb", false, 7);
    std::fs::remove_dir_all(d.join("boot/grub")).unwrap();
    let list = list_boot(&d).into_iter().filter(|(p, _)| p.starts_with("boot/") || p.starts_with("EFI/")).map(|(p, s)| (p.clone(), s, super::files::sha256_file(&d.join(&p)).unwrap())).collect::<Vec<_>>();
    let m = build_manifest(&d, &list, None, None, "test.img").unwrap();
    write_manifest(&d, &m).unwrap();
    (d, m)
}

#[test]
fn a_pack_and_a_volume_without_grub_update_the_kernel_and_the_loader_copy_and_write_no_menu() {
    let r = nogrub_rig("ng-apply");
    let old_bz = hash(&r.boot.root.join("boot/bzImage"));
    let (dir, m) = nogrub_payload(&r, "0.1.0-alpha.2");
    check_manifest(&m).unwrap();
    let free = || 500u64 << 20;
    let e = env(&r, &free, None);
    let p = plan(&e, &m, false).unwrap();
    assert!(!p.needs.iter().any(|n| n.contains("grub")), "{:?}", p.needs);
    stage_all(&e, &dir, &m, &p.needs);
    let v = apply(&e, &m, false, "laptop").unwrap();
    assert_eq!(v["done"], true, "{v}");
    assert!(v.get("previous_entry").is_none(), "previous_entry is said only when it is true: {v}");
    assert_ne!(hash(&r.boot.root.join("boot/bzImage")), old_bz, "the kernel was replaced");
    assert!(!r.boot.root.join("boot/grub").exists(), "no menu, no environment block was created");
    let prev = r.boot.root.join(LOADER_PREV_DIR);
    assert_eq!(hash(&prev.join("bzImage")), old_bz, "the loader's copy of the previous version");
    assert!(prev.join("set-plain").exists());
    assert!(!r.boot.root.join(MARKER).exists(), "finished: no marker left");
}

#[test]
fn a_volume_with_grub_still_refuses_a_pack_without_a_menu() {
    let r = rig("ng-grubstays");
    let (_dir, m) = nogrub_payload(&r, "0.1.0-alpha.2");
    let free = || 500u64 << 20;
    let e = env(&r, &free, None);
    let err = plan(&e, &m, false).unwrap_err();
    assert!(err.contains("boot/grub/grub.cfg"), "{err}");
}

#[test]
fn the_boot_counter_on_a_volume_without_a_menu_is_the_loaders_and_arming_is_a_clean_no_op() {
    let r = nogrub_rig("ng-counter");
    arm(&r.boot.root).unwrap();
    assert_eq!(read_state(&r.boot.root), State::Idle);
    assert!(!mark_good(&r.boot.root).unwrap());
    assert!(!r.boot.root.join("boot/grub").exists(), "no second counter was invented");
}

#[test]
fn an_interrupted_update_without_grub_names_the_loaders_menu_not_grubs() {
    let r = nogrub_rig("ng-cut");
    let (dir, m) = nogrub_payload(&r, "0.1.0-alpha.2");
    let free = || 500u64 << 20;
    let left = AtomicU64::new(1 << 20);
    let e = env(&r, &free, Some(&left));
    let p = plan(&e, &m, false).unwrap();
    stage_all(&e, &dir, &m, &p.needs);
    let err = apply(&e, &m, false, "laptop").unwrap_err();
    assert!(err.contains("power was cut"), "{err}");
    let said = interrupted_text(r.dm.data_dir()).expect("an unfinished update is told");
    assert!(said.contains("boot loader's menu") && !said.contains("GRUB") && !said.to_lowercase().contains("boot menu"), "{said}");
    let refused = discard_staged(&e).unwrap_err();
    assert!(refused.contains("boot loader's menu"), "{refused}");
}

// ---- rollback and install through the update centre (GRUB removal, owner decision 2026-12-02) ----

fn nogrub_centre(r: &Rig) -> super::centre::Centre {
    let key = ed25519_dalek::SigningKey::from_bytes(&[7u8; 32]);
    super::centre::Centre::new(r.dm.data_dir(), Box::new(DirBoot { root: r.boot.root.clone(), capacity: 60 << 20, cluster: 4096 }), r.release.clone(), false, Some(key.verifying_key())).with_data_free(500 << 20)
}

#[test]
fn install_and_rollback_on_a_volume_without_grub_use_the_loaders_copy_and_name_its_menu() {
    let r = nogrub_rig("ng-roll");
    let key = ed25519_dalek::SigningKey::from_bytes(&[7u8; 32]);
    let c = nogrub_centre(&r);
    let old_bz = hash(&r.boot.root.join("boot/bzImage"));
    let (dir, _) = nogrub_payload(&r, "0.1.0-alpha.2");
    super::centre::sign_pack(&dir, &key).unwrap();
    let found = super::centre::read_pack(&dir, c.key()).unwrap();
    let said = c.install(&found, false, "admin").unwrap();
    assert!(said.contains("loader") && !said.contains("boot menu"), "{said}");
    assert!(!r.boot.root.join("boot/grub").exists(), "install wrote no menu");
    assert_ne!(hash(&r.boot.root.join("boot/bzImage")), old_bz);
    // the data volume's own copy of the version just left is what a rollback restores
    let said = c.rollback("admin").unwrap();
    assert_eq!(hash(&r.boot.root.join("boot/bzImage")), old_bz, "the old kernel is back");
    assert!(!r.boot.root.join("boot/grub").exists(), "rollback read, copied and wrote no menu");
    assert!(said.contains("loader") && !said.contains("boot menu"), "{said}");
    assert!(said.contains("by itself"), "{said}");
}
