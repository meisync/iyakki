use super::*;

const GSP: &str = "nvidia/595.99.02/gsp_ga10x.bin";

fn tmp(tag: &str) -> PathBuf {
    let p = PathBuf::from(std::env::var("TMPDIR").unwrap_or_else(|_| "/tmp".into())).join(format!("iyakki-fwneed-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn put(p: &Path) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, b"x").unwrap();
}

fn asked(names: &[(&str, &str)]) -> Vec<(String, String)> {
    names.iter().map(|(n, d)| (n.to_string(), d.to_string())).collect()
}

#[test]
fn a_gsp_file_of_nvidias_own_package_is_told_from_the_ones_nouveau_loads() {
    assert_eq!(nvidia_driver_version(GSP), Some("595.99.02"));
    assert_eq!(nvidia_driver_version("nvidia/570.86.16/gsp_tu10x.bin"), Some("570.86.16"));
    // nouveau's files are files of linux-firmware
    assert_eq!(nvidia_driver_version("nvidia/ad102/gsp/gsp-535.113.01.bin"), None);
    assert_eq!(nvidia_driver_version("nvidia/tu102/gsp/booter_load-535.113.01.bin"), None);
    assert_eq!(nvidia_driver_version("nvidia/595.99.02/other.bin"), None);
    assert_eq!(nvidia_driver_version("amdgpu/gc_11_0_1_pfp.bin"), None);
    assert_eq!(nvidia_driver_version("nvidia/./gsp_x.bin"), None);
}

#[test]
fn the_kernels_search_folders_are_the_set_path_first_then_the_two_of_the_image() {
    let root = Path::new("/r");
    assert_eq!(search_dirs(root, "\n"), [root.join("lib/firmware/updates"), root.join("lib/firmware")]);
    assert_eq!(search_dirs(root, "/var/lib/iyakki/gpu/nvidia/595.99.02/stage/firmware\n")[0], root.join("var/lib/iyakki/gpu/nvidia/595.99.02/stage/firmware"));
}

#[test]
fn the_lenovo_case_the_file_is_staged_but_the_kernel_does_not_look_there() {
    // 2026-12-19, lenovo-105: the stage holds gsp_ga10x.bin, the firmware_class path is empty after a restart, the install never finished
    let root = tmp("staged");
    let stage = root.join("var/lib/iyakki/gpu/nvidia/595.99.02/stage/firmware");
    put(&stage.join(GSP));
    let dirs = search_dirs(&root, "\n");
    let g = gaps(&asked(&[(GSP, "nvidia"), (GSP, "nvidia")]), &dirs, &|_| false, &|v| root.join("var/lib/iyakki/gpu/nvidia").join(v).join("stage/firmware"));
    assert_eq!(g.len(), 1, "each file once: {g:?}");
    assert_eq!(g[0].source, Source::NvidiaDriver { version: "595.99.02".into() });
    assert_eq!(g[0].staged_at.as_deref(), Some(stage.join(GSP).as_path()));
    assert_eq!(g[0].store_item(), Some("gpu-nvidia"));
    let s = g[0].sentence();
    assert!(s.contains(GSP) && s.contains("is on this computer") && s.contains("NVIDIA GPU driver (CUDA)") && s.contains("press Install") && s.contains("nothing is downloaded again"), "{s}");
    // once the kernel is told where the file is, it is not a gap any more although the early log line stays
    let dirs = search_dirs(&root, "/var/lib/iyakki/gpu/nvidia/595.99.02/stage/firmware\n");
    assert!(gaps(&asked(&[(GSP, "nvidia")]), &dirs, &|_| false, &|v| root.join("var/lib/iyakki/gpu/nvidia").join(v).join("stage/firmware")).is_empty());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_gsp_file_that_was_never_downloaded_points_at_the_nvidia_item_and_says_who_downloads() {
    let root = tmp("absent");
    let g = gaps(&asked(&[(GSP, "nvidia")]), &search_dirs(&root, ""), &|_| false, &|v| root.join("gpu").join(v));
    assert_eq!(g.len(), 1);
    assert_eq!(g[0].staged_at, None);
    let s = g[0].sentence();
    assert!(s.starts_with("GPU firmware nvidia/595.99.02/gsp_ga10x.bin missing:"), "{s}");
    assert!(s.contains("Store, Setup, NVIDIA GPU driver (CUDA)") && s.contains("at your click") && s.contains("not with IYAKKI"), "{s}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_file_of_linux_firmware_points_at_hardware_firmware_and_an_unknown_one_says_so() {
    let root = tmp("release");
    let stage = |v: &str| root.join("gpu").join(v);
    let g = gaps(&asked(&[("amdgpu/gc_11_0_1_pfp.bin", "amdgpu"), ("iwlwifi-cc-a0-77.ucode", "iwlwifi"), ("vendor/odd.bin", "")]), &search_dirs(&root, ""), &|n| n != "vendor/odd.bin", &stage);
    assert_eq!(g.iter().map(|x| x.store_item()).collect::<Vec<_>>(), [Some("fw-hardware"), Some("fw-hardware"), None]);
    assert!(g[0].is_gpu() && !g[1].is_gpu());
    assert!(g[0].sentence().starts_with("GPU firmware amdgpu/gc_11_0_1_pfp.bin missing: install it from Store, Setup, Hardware firmware"), "{}", g[0].sentence());
    assert!(g[1].sentence().starts_with("firmware iwlwifi-cc-a0-77.ucode missing: install it from Store, Setup, Hardware firmware"), "{}", g[1].sentence());
    assert!(g[2].sentence().contains("neither linux-firmware") && g[2].sentence().contains("vendor/odd.bin"), "{}", g[2].sentence());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_file_that_is_in_the_image_or_was_installed_compressed_is_not_a_gap() {
    let root = tmp("present");
    put(&root.join("lib/firmware/amdgpu/gc_11_0_1_pfp.bin.zst"));
    put(&root.join("lib/firmware/updates/rtl_nic/rtl8125b-2.fw"));
    let dirs = search_dirs(&root, "");
    assert!(loadable("amdgpu/gc_11_0_1_pfp.bin", &dirs) && loadable("rtl_nic/rtl8125b-2.fw", &dirs) && !loadable("rtl_nic/other.fw", &dirs));
    assert!(gaps(&asked(&[("amdgpu/gc_11_0_1_pfp.bin", "amdgpu"), ("rtl_nic/rtl8125b-2.fw", "r8169")]), &dirs, &|_| true, &|v| root.join(v)).is_empty());
    // a family of versions is served by any version the kernel finds (it prints no line for the one it loads)
    assert!(!family_loadable("iwlwifi-cc-a0-*.ucode", &dirs));
    put(&root.join("lib/firmware/iwlwifi-cc-a0-72.ucode.zst"));
    assert!(family_loadable("iwlwifi-cc-a0-*.ucode", &dirs) && !family_loadable("iwlwifi-so-a0-*.ucode", &dirs) && family_loadable("rtl_nic/rtl8125b-*.fw", &dirs));
    // a path the kernel was given that is already inside the root is taken as it is
    let inside = root.join("data/stage/firmware");
    assert_eq!(search_dirs(&root, &format!("{}\n", inside.display()))[0], inside);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_hardware_firmware_list_names_the_other_item_and_does_not_end_with_no_missing_firmware() {
    let l = not_in_release_line(GSP);
    assert!(l.contains(GSP) && l.contains("NVIDIA GPU driver (CUDA)") && l.contains("gpu-nvidia") && !l.contains("nothing to download"), "{l}");
    assert!(not_in_release_line("vendor/odd.bin").contains("nothing to download"));
    assert_eq!(nothing_from_release_line(&[]), "No missing firmware file was found in the kernel log.");
    let end = nothing_from_release_line(&[GSP.to_string()]);
    assert!(!end.contains("No missing firmware") && end.contains("1 firmware file(s)") && end.contains("another Store item"), "{end}");
    let end = nothing_from_release_line(&[GSP.to_string(), "vendor/odd.bin".to_string()]);
    assert!(end.contains("2 firmware file(s)") && end.contains("not in it"), "{end}");
}

#[test]
fn the_plan_of_the_hardware_firmware_item_prints_the_route_for_a_file_of_nvidias_package() {
    let plan = crate::fwextra::Plan { unknown: vec![GSP.to_string(), "vendor/odd.bin".to_string()], ..Default::default() };
    let lines = plan.lines();
    assert!(lines.iter().any(|l| l.contains(GSP) && l.contains("NVIDIA GPU driver (CUDA)")), "{lines:?}");
    assert!(lines.iter().any(|l| l.contains("vendor/odd.bin") && l.contains("nothing to download")), "{lines:?}");
}

#[test]
fn the_log_counts_only_after_the_last_install_marker() {
    let early = "[    4.1] nvidia 0000:02:00.0: Direct firmware load for nvidia/595.99.02/gsp_ga10x.bin failed with error -2\n";
    let marker = format!("[  300.0] {INSTALL_MARKER}: /var/lib/iyakki/gpu/nvidia/595.99.02/stage/firmware\n");
    let late = "[  310.0] nvidia 0000:02:00.0: Direct firmware load for nvidia/595.99.02/gsp_ga10x.bin failed with error -2\n";
    // nothing marked: the whole log
    assert_eq!(after_last_marker(early), early);
    // marked after the early line: the line is history now
    let log = format!("{early}{marker}");
    assert!(!after_last_marker(&log).contains("Direct firmware load"), "{:?}", after_last_marker(&log));
    // a failure after the marker still counts, and only the last marker matters
    let log = format!("{early}{marker}{late}{marker}{late}");
    assert_eq!(after_last_marker(&log), late);
    assert!(is_marker(&marker) && !is_marker(early));
}
