//! The touch facts: bus kind, names, the file, the lines `dev info` shows and the `Touch screen:` line of Settings (KI-4045).

use super::*;

fn elan() -> TouchFact {
    TouchFact { name: "ELAN2513:00 04F3:42B4".into(), id: "04f3:42b4".into(), bus: "I2C".into(), display: Some("eDP-1".into()), how: "auto: built-in panel".into(), events: 120, opened_unix: 1_000, last_event_unix: Some(1_090) }
}

#[test]
fn the_bus_comes_from_the_usb_flag_and_the_port_path() {
    assert_eq!(bus_kind(true, "27c0:0859@usb-0000:00:14.0-3.3/input0"), "USB");
    assert_eq!(bus_kind(false, "27c0:0859@usb-0000:00:14.0-3.3/input0"), "USB");
    assert_eq!(bus_kind(false, "04f3:42b4@i2c-ELAN2513:00"), "I2C");
    assert_eq!(bus_kind(false, "1111:2222@/dev/input/event9"), "other");
}

#[test]
fn the_short_name_drops_the_instance_and_the_vendor_product_the_kernel_adds() {
    assert_eq!(short_name("ELAN2513:00 04F3:42B4"), "ELAN2513");
    assert_eq!(short_name("TouchScreen"), "TouchScreen");
    assert_eq!(short_name("wch.cn TouchScreen"), "wch.cn TouchScreen");
}

#[test]
fn the_report_survives_its_file_and_a_missing_file_is_none() {
    let dir = std::env::temp_dir().join(format!("iyakki-touchfacts-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let file = dir.join("ui/touch-devices.json");
    assert!(read(&file).is_none());
    let r = TouchReport { written_unix: 1_100, devices: vec![elan()], ..Default::default() };
    write(&file, &r).unwrap();
    assert_eq!(read(&file), Some(r));
    assert!(!file.with_extension("tmp").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dev_info_lines_say_plainly_when_nothing_was_found_or_nothing_was_reported() {
    let none = TouchReport { written_unix: 1_000, devices: vec![], ..Default::default() };
    let l = lines(Some(&none), 1_030);
    assert_eq!(l.len(), 1);
    assert!(l[0].starts_with("no touch device found by the shell"), "{l:?}");
    let l = lines(None, 1_030);
    assert!(l[0].starts_with("no report from the shell"), "{l:?}");
}

#[test]
fn a_device_line_names_bus_display_events_and_the_age_of_the_last_one() {
    let r = TouchReport { written_unix: 1_100, devices: vec![elan()], ..Default::default() };
    let l = lines(Some(&r), 1_100);
    assert_eq!(l, vec!["04f3:42b4 ELAN2513:00 04F3:42B4 (I2C) -> eDP-1 (auto: built-in panel) · 120 events in 1 min · last event 10 s ago".to_string()]);
    let mut silent = elan();
    silent.events = 0;
    silent.last_event_unix = None;
    silent.display = None;
    let l = lines(Some(&TouchReport { written_unix: 1_100, devices: vec![silent], ..Default::default() }), 1_100);
    assert!(l[0].contains("-> no display") && l[0].contains("0 events") && l[0].contains("last event never"), "{l:?}");
}

#[test]
fn the_json_has_found_reported_and_the_ages() {
    let v = to_json(None, 5);
    assert_eq!((v["reported"].as_bool(), v["found"].as_bool()), (Some(false), Some(false)));
    let v = to_json(Some(&TouchReport { written_unix: 1_100, devices: vec![elan()], ..Default::default() }), 1_100);
    assert_eq!((v["reported"].as_bool(), v["found"].as_bool()), (Some(true), Some(true)));
    assert_eq!(v["devices"][0]["bus"], "I2C");
    assert_eq!(v["devices"][0]["events"], 120);
    assert_eq!(v["devices"][0]["last_event_secs_ago"], 10);
    assert_eq!(v["devices"][0]["display"], "eDP-1");
}

#[test]
fn settings_names_a_built_in_i2c_touch_screen_instead_of_saying_no_usb_screen() {
    let r = TouchReport { written_unix: 1_100, devices: vec![elan()], ..Default::default() };
    assert_eq!(settings_line(&[], Some(&r)), "built-in ELAN2513 (I2C), mapped to eDP-1");
    // a USB panel and a built-in one together
    let both = settings_line(&["TouchScreen".to_string()], Some(&r));
    assert!(both.starts_with("1 found (TouchScreen)") && both.ends_with("built-in ELAN2513 (I2C), mapped to eDP-1"), "{both}");
    // nothing at all, said plainly, and not as a USB-only claim
    assert_eq!(settings_line(&[], Some(&TouchReport::default())), "none: the shell found no touch device (USB or built-in)");
    assert!(settings_line(&[], None).contains("has not reported"));
}

// ---- KI-4045, framebuffer lane: say which step fails

#[test]
fn a_device_that_gets_no_events_or_no_display_says_so_in_words() {
    let mut silent = elan();
    silent.events = 0;
    silent.last_event_unix = None;
    let l = lines(Some(&TouchReport { written_unix: 1_100, devices: vec![silent.clone()], ..Default::default() }), 1_100);
    assert!(l[0].contains("opened, but no event has arrived"), "step 2: opened, 0 events: {l:?}");
    silent.events = 5;
    silent.last_event_unix = Some(1_099);
    silent.display = None;
    let l = lines(Some(&TouchReport { written_unix: 1_100, devices: vec![silent], ..Default::default() }), 1_100);
    assert!(l[0].contains("events arrive but no display owns this device: they are dropped"), "step 3: events, no display: {l:?}");
    let l = lines(Some(&TouchReport { written_unix: 1_100, devices: vec![elan()], ..Default::default() }), 1_100);
    assert!(!l[0].contains("dropped") && !l[0].contains("no event has arrived"), "a working device has no complaint: {l:?}");
}

#[test]
fn nodes_that_could_not_be_opened_are_listed_with_the_error() {
    let r = TouchReport { written_unix: 1_000, devices: vec![], problems: vec!["/dev/input/event6: not opened: Permission denied (os error 13)".into()] };
    let l = lines(Some(&r), 1_000);
    assert!(l[0].starts_with("no touch device found by the shell"), "{l:?}");
    assert!(l.iter().any(|x| x.contains("/dev/input/event6") && x.contains("Permission denied")), "step 1: not opened: {l:?}");
    let v = to_json(Some(&r), 1_000);
    assert_eq!(v["problems"][0], "/dev/input/event6: not opened: Permission denied (os error 13)");
}

#[test]
fn a_report_written_before_problems_existed_still_reads() {
    let old = r#"{"written_unix":5,"devices":[]}"#;
    let r: TouchReport = serde_json::from_str(old).unwrap();
    assert!(r.problems.is_empty());
}
