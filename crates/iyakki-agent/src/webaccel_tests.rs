use super::*;
use iyakki_shared::webaccel::{COMPOSITING, VIDEO};

fn root(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("iyakki-agentaccel-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn pci(root: &Path, addr: &str, vendor: &str, driver: Option<&str>, render: Option<&str>) {
    let d = root.join("sys/bus/pci/devices").join(addr);
    std::fs::create_dir_all(d.join("drm")).unwrap();
    std::fs::write(d.join("class"), "0x030000\n").unwrap();
    std::fs::write(d.join("vendor"), format!("{vendor}\n")).unwrap();
    std::fs::write(d.join("device"), "0x1681\n").unwrap();
    if let Some(drv) = driver {
        let t = root.join("sys/bus/pci/drivers").join(drv);
        std::fs::create_dir_all(&t).unwrap();
        std::os::unix::fs::symlink(&t, d.join("driver")).unwrap();
    }
    if let Some(r) = render {
        std::fs::create_dir_all(d.join("drm").join(r)).unwrap();
    }
}

fn touch(root: &Path, rel: &str) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, b"x").unwrap();
}

#[test]
fn a_real_card_with_its_driver_and_the_libraries_turns_the_parts_on_and_video_needs_its_own_driver() {
    let r = root("on");
    pci(&r, "0000:01:00.0", "0x1002", Some("amdgpu"), Some("renderD128"));
    touch(&r, "usr/lib/libEGL.so.1");
    touch(&r, "usr/lib/libGLESv2.so.2");
    let m = machine_from(&r, false);
    assert!(m.node_usable, "{}", m.node_reason);
    assert!(!m.va_driver);
    touch(&r, "usr/lib/dri/radeonsi_drv_video.so");
    assert!(!machine_from(&r, false).va_driver, "the driver alone is not enough");
    touch(&r, "usr/lib/gstreamer-1.0/libgstva.so");
    assert!(machine_from(&r, false).va_driver);
    let data = r.join("data");
    let p = plan_for(&data, &r, "ann", "a.example.org", false);
    assert!(p.item(COMPOSITING).unwrap().on && p.item(VIDEO).unwrap().on);
    let _ = std::fs::remove_dir_all(&r);
}

#[test]
fn a_missing_library_a_missing_driver_and_a_virtual_display_are_named() {
    let r = root("off");
    assert!(machine_from(&r, false).node_reason.contains("no graphics card"));
    pci(&r, "0000:00:02.0", "0x8086", None, None);
    assert!(machine_from(&r, false).node_reason.contains("driver is not loaded"));
    let r2 = root("nolib");
    pci(&r2, "0000:00:02.0", "0x8086", Some("i915"), Some("renderD128"));
    assert!(machine_from(&r2, false).node_reason.contains("not installed"));
    let r3 = root("virt");
    pci(&r3, "0000:00:02.0", "0x1af4", Some("virtio-pci"), Some("renderD128"));
    touch(&r3, "usr/lib/libEGL.so.1");
    touch(&r3, "usr/lib/libGLESv2.so.2");
    assert!(!machine_from(&r3, false).node_usable);
    for d in [r, r2, r3] {
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[test]
fn the_persons_file_changes_the_plan_for_that_person_and_site_only() {
    let r = root("pol");
    pci(&r, "0000:01:00.0", "0x10de", Some("nvidia"), Some("renderD128"));
    touch(&r, "usr/lib/libEGL.so.1");
    touch(&r, "usr/lib/libGLESv2.so.2");
    let data = r.join("data");
    let mut pol = iyakki_shared::webaccel::Policy::default();
    pol.set_site_off("ann", "slow.example.org", true).unwrap();
    iyakki_shared::webaccel::save(&data.join("web-profile"), &pol).unwrap();
    assert!(!plan_for(&data, &r, "ann", "www.slow.example.org", false).item(COMPOSITING).unwrap().on);
    assert!(plan_for(&data, &r, "ann", "other.example.org", false).item(COMPOSITING).unwrap().on);
    assert!(plan_for(&data, &r, "bob", "www.slow.example.org", false).item(COMPOSITING).unwrap().on);
    assert_eq!(user_of_profile(&data.join("web-profile/ann")), "ann");
    let _ = std::fs::remove_dir_all(&r);
}

#[test]
fn the_machines_parts_are_told_one_line_each_for_settings_and_a_machine_without_a_card_says_why_in_every_line() {
    let r = root("lines-on");
    pci(&r, "0000:01:00.0", "0x1002", Some("amdgpu"), Some("renderD128"));
    touch(&r, "usr/lib/libEGL.so.1");
    touch(&r, "usr/lib/libGLESv2.so.2");
    let on = part_lines(&r, false);
    assert_eq!(on.len(), 4, "{on:?}");
    assert!(on.iter().any(|l| l == "compositing: on"), "{on:?}");
    assert!(on.iter().any(|l| l.starts_with("video decoding: off")), "video needs its own driver: {on:?}");
    let none = root("lines-off");
    let off = part_lines(&none, false);
    assert_eq!(off.len(), 4, "{off:?}");
    assert!(off.iter().all(|l| l.contains(": off, ") && l.contains("no graphics card")), "{off:?}");
    // the person's own switches are not in these lines: they are the machine's facts
    assert!(part_lines(&r, true).iter().all(|l| l.contains(": off, ")), "the safe graphics mode turns every part off");
    for d in [r, none] {
        let _ = std::fs::remove_dir_all(&d);
    }
}

/// F-BROX-24 on the REAL machine the test runs on (its own `/sys` and library folders, nothing faked): the facts it reads and the plan
/// built from them agree on every machine, whatever card it has (a Mac or a container has none, a PC has one).
#[test]
fn the_real_machine_gives_a_plan_that_agrees_with_what_it_found() {
    let m = machine_from(Path::new("/"), false);
    let known = ["no graphics card found (a virtual display draws on the processor)", "no render node: the graphics driver is not loaded", "the graphics libraries (EGL and OpenGL ES) are not installed"];
    assert_eq!(m.node_usable, m.node_reason.is_empty(), "{m:?}");
    assert!(m.node_usable || known.contains(&m.node_reason.as_str()), "an unknown reason: {m:?}");
    if !Path::new("/sys/bus/pci/devices").exists() {
        assert_eq!(m.node_reason, known[0], "a machine with no PCI list in /sys has no card to use");
    }
    let verdict = iyakki_shared::webaccel::Verdict { allowed: true, why: String::new() };
    let plan = iyakki_shared::webaccel::plan(&m, &verdict);
    assert_eq!(plan.items.len(), 4, "{plan:?}");
    for n in ["compositing", "rasterisation", "WebGL and canvas", "video decoding"] {
        assert!(plan.item(n).is_some(), "no line for {n}: {plan:?}");
    }
    if m.node_usable {
        for n in ["compositing", "rasterisation", "WebGL and canvas"] {
            assert!(plan.item(n).unwrap().on, "{n} is on where a card, its driver and the libraries are there");
        }
        assert_eq!(plan.item("video decoding").unwrap().on, m.va_driver, "video follows the VA-API driver alone");
    } else {
        for it in &plan.items {
            assert!(!it.on && it.reason == m.node_reason, "{it:?} must be off with the machine's own reason");
        }
        assert!(plan.env.is_empty(), "no start variables when nothing is on: {:?}", plan.env);
    }
    // the person's software mode turns every part off on the same machine, with its own reason
    let soft = iyakki_shared::webaccel::plan(&machine_from(Path::new("/"), true), &verdict);
    assert!(soft.items.iter().all(|i| !i.on && i.reason.contains("software")), "{soft:?}");
}
