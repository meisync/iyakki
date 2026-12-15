//! The x86-64 kernel must see the disks of current laptops without a BIOS change: NVMe, SATA, USB storage and the Intel VMD bridge
//! ("Intel RST/VMD" or RAID mode on HP, Dell and Lenovo Intel laptops since the 11th generation hides the NVMe disk from a kernel
//! without `CONFIG_VMD`; the installed system then stops at "still waiting for the IYAKKI drive"). Built in, not modules: stage 1 finds
//! the volumes before any module is loaded.

use std::path::Path;

fn fragment(rel: &str) -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

#[test]
fn the_x86_kernel_builds_in_nvme_sata_usb_storage_and_the_intel_vmd_bridge() {
    let t = fragment("dist/buildroot/board/iyakki/linux.fragment");
    for want in ["CONFIG_BLK_DEV_NVME=y", "CONFIG_SATA_AHCI=y", "CONFIG_USB_STORAGE=y", "CONFIG_USB_UAS=y", "CONFIG_VMD=y"] {
        assert!(t.lines().any(|l| l == want), "linux.fragment lacks {want}");
    }
    assert!(!t.lines().any(|l| l == "CONFIG_VMD=m" || l == "# CONFIG_VMD is not set"), "VMD must be built in");
}

#[test]
fn the_hardware_guide_tells_the_person_about_vmd_only_as_a_fallback() {
    // the guide must not send people to the BIOS first: the driver is in the kernel, AHCI is the fallback for an older image
    let d = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/HARDWARE.md")).unwrap();
    assert!(d.contains("VMD"), "docs/HARDWARE.md says nothing about Intel VMD");
    assert!(d.contains("vmd driver") || d.contains("VMD driver"), "docs/HARDWARE.md must say the VMD driver is built in");
}

#[test]
fn the_x86_kernel_builds_in_dm_crypt_with_xts_aes_ni_and_loop_for_encrypted_homes() {
    // F-STORE-05: a container file is attached to a loop device and mapped through dm-crypt (aes-xts-plain64) at sign-in. Built in, not
    // modules: nothing may depend on a module being loaded at that moment. The Mac variant includes this fragment, and the pc image takes
    // its kernel from the mac build (repack --kernel-from target/buildroot-mac), so one fragment covers every x86-64 image.
    let t = fragment("dist/buildroot/board/iyakki/linux.fragment");
    for want in ["CONFIG_MD=y", "CONFIG_BLK_DEV_DM=y", "CONFIG_DM_CRYPT=y", "CONFIG_BLK_DEV_LOOP=y", "CONFIG_CRYPTO_XTS=y", "CONFIG_CRYPTO_AES_NI_INTEL=y"] {
        assert!(t.lines().any(|l| l == want), "linux.fragment lacks {want}");
    }
    assert!(!t.lines().any(|l| l.starts_with("CONFIG_DM_CRYPT=m") || l.starts_with("CONFIG_CRYPTO_XTS=m")), "must be built in");
}

#[test]
fn the_data_volume_is_ext4_and_the_evaluation_note_says_why() {
    // F-STORE-07: ext4 stays; F2FS and Btrfs were evaluated on paper (docs/STORAGE-FILESYSTEM-EVALUATION.md). Adding either driver to the
    // kernel is a decision that must update that note, so this test fails until both change together.
    let t = fragment("dist/buildroot/board/iyakki/linux.fragment");
    assert!(t.lines().any(|l| l == "CONFIG_EXT4_FS=y"), "the data volume is ext4: it must be built in");
    let note = fragment("docs/STORAGE-FILESYSTEM-EVALUATION.md");
    for want in ["## Decision", "stays **ext4**", "F2FS", "Btrfs", "## What would reopen it", "Nothing here\nwas run"] {
        assert!(note.contains(want), "the evaluation note lacks `{want}`");
    }
    let other = |k: &str| t.lines().any(|l| l.starts_with(k) && (l.ends_with("=y") || l.ends_with("=m")));
    let others = other("CONFIG_F2FS_FS") || other("CONFIG_BTRFS_FS");
    assert!(!others || note.contains("kernel carries"), "F2FS or Btrfs is in the kernel but the note does not say how the decision changed");
}

#[test]
fn the_x86_kernel_has_btrfs_with_zstd_so_a_compressed_app_folder_can_be_mounted() {
    // F-SDK-9901 (F-APPFS-06): an app whose manifest asks for the compressed storage mode gets a container file formatted btrfs and mounted with
    // `compress=zstd`. btrfs may be a module (the core loads it before the mount, as for the compressed build volume) or built in, but it must
    // be present, and the zstd codec the mount option needs must be built in so the mount never waits on a second module. To remove: delete this
    // test together with the compressed storage mode.
    let t = fragment("dist/buildroot/board/iyakki/linux.fragment");
    assert!(
        t.lines().any(|l| l == "CONFIG_BTRFS_FS=y" || l == "CONFIG_BTRFS_FS=m"),
        "linux.fragment has no btrfs: a compressed app folder cannot be mounted"
    );
    for want in ["CONFIG_ZSTD_COMPRESS=y", "CONFIG_ZSTD_DECOMPRESS=y"] {
        assert!(t.lines().any(|l| l == want), "linux.fragment lacks {want}: btrfs would have no zstd to compress with");
    }
    assert!(!t.lines().any(|l| l == "# CONFIG_BTRFS_FS is not set"), "btrfs must not be switched off");
}

#[test]
fn nfs_9p_and_autofs_are_modules_and_iso9660_stays_built_in_because_stage_1_reads_the_media_before_any_module() {
    // F-SDK-7413 (the last slice): "all fs modules" (owner 2026-11-30). The network and share file systems are loaded by the core when a mount of that type is asked for
    // (an installed machine that never mounts one never loads them). iso9660 and vfat/ext4 are what stage 1 reads the media with, so they stay built in. To remove: this test
    // and the lines it names in linux.fragment.
    let t = fragment("dist/buildroot/board/iyakki/linux.fragment");
    for want in ["CONFIG_NFS_FS=m", "CONFIG_NFS_V4=m", "CONFIG_AUTOFS_FS=m", "CONFIG_9P_FS=m", "CONFIG_NET_9P=m", "CONFIG_NET_9P_VIRTIO=m"] {
        assert!(t.lines().any(|l| l == want), "linux.fragment lacks {want}");
        let off = want.replace("=m", "=y");
        assert!(!t.lines().any(|l| l == off), "{off} would build it into the kernel image again");
    }
    for keep in ["CONFIG_ISO9660_FS=y", "CONFIG_EXT4_FS=y", "CONFIG_VFAT_FS=y"] {
        assert!(t.lines().any(|l| l == keep), "linux.fragment must keep {keep}: stage 1 reads the media and the volumes with it before a module is loaded");
    }
}
