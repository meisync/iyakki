//! Touch screens on an extended desktop: the raw range onto the owner display's rectangle, the owner rules, the kept choice, the
//! calibration, rotation, several fingers, a touch that stays with its display, unplugging and the log line.

use super::*;

fn edp() -> OutRect {
    OutRect { name: "eDP-1".into(), x: 0, y: 0, w: 2560, h: 1600, internal: true, rot: Rot::R0 }
}
fn dp4() -> OutRect {
    OutRect { name: "DP-4".into(), x: 2560, y: 0, w: 1920, h: 1080, internal: false, rot: Rot::R0 }
}
fn usb_dev() -> TouchDev {
    TouchDev { key: "27c0:0859@usb-0000:00:14.0-3.3/input0".into(), id: "27c0:0859".into(), name: "TouchScreen".into(), usb: true, mt: true, x: (0, 32767), y: (0, 32767) }
}

#[test]
fn the_raw_range_lands_in_the_rectangle_of_its_display() {
    let d = usb_dev();
    assert_eq!(map_point(&d, &dp4(), 0, 0), (2560, 0));
    assert_eq!(map_point(&d, &dp4(), 32767, 32767), (2560 + 1919, 1079));
    let mid = map_point(&d, &dp4(), 16384, 16384);
    assert!((mid.0 - (2560 + 960)).abs() <= 1 && (mid.1 - 540).abs() <= 1, "{mid:?}");
    // the built-in panel keeps the left part
    assert_eq!(map_point(&d, &edp(), 32767, 32767), (2559, 1599));
    // a range that does not start at 0 and values outside it
    let d2 = TouchDev { x: (100, 4195), y: (50, 2099), ..usb_dev() };
    assert_eq!(map_point(&d2, &dp4(), 100, 50), (2560, 0));
    assert_eq!(map_point(&d2, &dp4(), 4195, 2099), (2560 + 1919, 1079));
    assert_eq!(map_point(&d2, &dp4(), 9999, -5), (2560 + 1919, 0), "clamped to the display");
}

#[test]
fn rotation_turns_the_touch_with_the_picture() {
    let d = usb_dev();
    let r = |rot| OutRect { rot, w: 1080, h: 1920, ..dp4() };
    // the panel's own top-left corner
    assert_eq!(map_point(&d, &r(Rot::R0), 0, 0), (2560, 0));
    assert_eq!(map_point(&d, &r(Rot::R90), 0, 0), (2560 + 1079, 0), "top-left goes to top-right");
    assert_eq!(map_point(&d, &r(Rot::R180), 0, 0), (2560 + 1079, 1919));
    assert_eq!(map_point(&d, &r(Rot::R270), 0, 0), (2560, 1919), "top-left goes to bottom-left");
}

#[test]
fn the_owner_rules() {
    let both = [edp(), dp4()];
    let m = resolve(&usb_dev(), &both, &[]);
    assert_eq!((m.display, m.how.as_str()), (Some(1), "auto: only external display"));
    // a built-in (not USB) panel is the built-in display's
    let built_in = TouchDev { usb: false, ..usb_dev() };
    assert_eq!(resolve(&built_in, &both, &[]).display, Some(0));
    // one display: that one
    assert_eq!(resolve(&usb_dev(), &[edp()], &[]), Mapping { display: Some(0), how: "auto: only display".into() });
    // two external displays and an eDP: ask for the calibration, use the first external meanwhile
    let hdmi = OutRect { name: "HDMI-A-1".into(), x: 4480, ..dp4() };
    let three = [edp(), dp4(), hdmi.clone()];
    let m = resolve(&usb_dev(), &three, &[]);
    assert_eq!(m.display, Some(1));
    assert!(m.how.contains("calibration"), "{}", m.how);
    // nothing connected: no display, no panic
    assert_eq!(resolve(&usb_dev(), &[], &[]).display, None);
    // the saved choice wins, by device key; another device is not affected
    let saved = vec![(usb_dev().key, "HDMI-A-1".to_string())];
    assert_eq!(resolve(&usb_dev(), &three, &saved), Mapping { display: Some(2), how: "saved choice".into() });
    let other = TouchDev { key: "1111:2222@usb-x".into(), id: "1111:2222".into(), ..usb_dev() };
    assert_eq!(resolve(&other, &three, &saved).display, Some(1));
    // the saved display was unplugged: back to the rule, said so
    let m = resolve(&usb_dev(), &both, &saved);
    assert_eq!(m.display, Some(1));
    assert!(m.how.contains("HDMI-A-1 is not connected"), "{}", m.how);
}

#[test]
fn the_display_goes_away_and_the_device_falls_back() {
    let d = usb_dev();
    let m = resolve(&d, &[edp(), dp4()], &[]);
    assert_eq!(m.display, Some(1));
    // DP-4 unplugged: only the built-in display is left, the device follows it
    let m = resolve(&d, &[edp()], &[]);
    assert_eq!((m.display, m.how.as_str()), (Some(0), "auto: only display"));
}

#[test]
fn the_calibration_learns_a_display_per_device_and_keeps_it() {
    let dir = std::env::temp_dir().join(format!("iyakki-touchmap-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let mut m = TouchMap::default();
    m.load(&dir);
    m.start_calibration(vec!["eDP-1".into(), "DP-4".into()], 0);
    assert_eq!(m.calibrating(), Some("eDP-1"));
    // time passes with no tap: on to the next display
    m.tick(STEP_MS - 1);
    assert_eq!(m.calibrating(), Some("eDP-1"));
    m.tick(STEP_MS);
    assert_eq!(m.calibrating(), Some("DP-4"));
    // the finger of the external monitor taps while DP-4 is asked
    let key = usb_dev().key;
    assert_eq!(m.tap(&key, STEP_MS + 5), Some((key.clone(), "DP-4".to_string())));
    assert_eq!(m.calibrating(), None, "the last display was asked");
    // kept in the file and read back by a fresh map
    let mut again = TouchMap::default();
    again.load(&dir);
    assert_eq!(again.saved(), &[(key.clone(), "DP-4".to_string())]);
    assert_eq!(resolve(&usb_dev(), &[edp(), dp4()], again.saved()).how, "saved choice");
    // a device is placed once per run; Esc skips a display; a second run replaces the old answer
    m.start_calibration(vec!["eDP-1".into(), "DP-4".into()], 100);
    assert_eq!(m.tap(&key, 101), Some((key.clone(), "eDP-1".to_string())));
    assert_eq!(m.calibrating(), Some("DP-4"));
    assert_eq!(m.tap(&key, 102), None, "the same device does not also take the next display");
    m.skip_calibration(103);
    assert_eq!(m.calibrating(), None);
    assert_eq!(m.saved(), &[(key.clone(), "eDP-1".to_string())]);
    // an explicit choice from Settings, and "Match automatically" forgets it
    m.set_choice(&key, Some("DP-4"));
    assert_eq!(m.saved().len(), 1);
    m.set_choice(&key, None);
    assert!(m.saved().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_developer_log_line_names_the_device_the_display_and_the_reason() {
    let _guard = SHARED_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let line = DevLine { key: usb_dev().key, id: "27c0:0859".into(), name: "TouchScreen".into(), display: Some("DP-4".into()), how: "auto: only external display".into(), saved: None };
    assert_eq!(line.log_line(), "touch: 27c0:0859 TouchScreen -> DP-4 (auto: only external display)");
    // refresh() computes the same line from the real rule and publishes it for Settings
    let mut logged = Vec::new();
    let dev = std::sync::Arc::new(TouchDev { key: "test-refresh@x".into(), id: "27c0:0859".into(), name: "TouchScreen".into(), ..usb_dev() });
    let targets = refresh(&[dev], &[edp(), dp4()], &mut logged);
    assert_eq!(logged, vec![("test-refresh@x".to_string(), "touch: 27c0:0859 TouchScreen -> DP-4 (auto: only external display)".to_string())]);
    assert_eq!(targets[0].1.as_ref().map(|o| o.name.as_str()), Some("DP-4"));
    // the device is unplugged: forgotten
    let _ = refresh(&[], &[edp(), dp4()], &mut logged);
    assert!(logged.is_empty());
}

#[test]
fn the_plan_of_the_two_displays_gives_the_rectangles() {
    use crate::dispdev::outputs::{Plan, Planned};
    let mode = |w: u16, h: u16| crate::dispdev::kms::ModeInfo::make(w, h, 60, true);
    let plan = Plan {
        outputs: vec![
            Planned { name: "eDP-1".into(), connector: 1, crtc: 1, mode: mode(2560, 1600), x: 0, y: 0 },
            Planned { name: "DP-4".into(), connector: 2, crtc: 2, mode: mode(1920, 1080), x: 2560, y: 0 },
        ],
        ..Default::default()
    };
    let outs = outs_of_plan(&plan);
    assert_eq!(outs, vec![edp(), dp4()]);
    assert_eq!(resolve(&usb_dev(), &outs, &[]).display, Some(1));
}

/// F-CORE-23: the kept choices of alpha.7 (`tests/compat/alpha7/touch-map-v0.json`, written by hand from the documented shape) are read, a
/// later field is ignored, and a damaged file keeps nothing.
#[test]
fn the_kept_touch_choices_of_alpha7_are_read_and_a_later_field_or_a_damaged_file_is_handled() {
    let d = std::env::temp_dir().join(format!("iyakki-compat-touch-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let golden = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/compat/alpha7/touch-map-v0.json")).unwrap();
    std::fs::write(d.join("touch-map.json"), golden).unwrap();
    let mut m = TouchMap::default();
    m.load(&d);
    assert_eq!(m.saved(), [("27c0:0859".to_string(), "DP-4".to_string()), ("04f3:2a1b".to_string(), "eDP-1".to_string())]);
    // a choice added now goes on top of the old ones
    m.set_choice("1111:2222", Some("HDMI-1"));
    let mut again = TouchMap::default();
    again.load(&d);
    assert_eq!(again.saved().len(), 3);
    // a field a later release adds is ignored (and dropped by the next save: pattern A, finding F-9)
    std::fs::write(d.join("touch-map.json"), r#"{"saved":[["27c0:0859","DP-4"]],"future":{"a":1}}"#).unwrap();
    again.load(&d);
    assert_eq!(again.saved().len(), 1);
    again.set_choice("27c0:0859", None);
    assert!(!std::fs::read_to_string(d.join("touch-map.json")).unwrap().contains("future"));
    // damaged: nothing is kept, no panic
    for bad in ["{ cut", "[1]", "", r#"{"saved":[["only-one"]]}"#] {
        std::fs::write(d.join("touch-map.json"), bad).unwrap();
        again.load(&d);
        assert!(again.saved().is_empty(), "{bad:?}");
    }
    let _ = std::fs::remove_dir_all(&d);
}

fn elan_dev() -> TouchDev {
    TouchDev { key: "04f3:42b4@i2c-ELAN2513:00".into(), id: "04f3:42b4".into(), name: "ELAN2513:00 04F3:42B4".into(), usb: false, mt: true, x: (0, 4095), y: (0, 4095) }
}

#[test]
fn the_report_counts_events_per_device_and_forgets_a_device_that_left() {
    let _guard = SHARED_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let dev = std::sync::Arc::new(elan_dev());
    let mut logged = Vec::new();
    let before = crate::touchfacts::unix_now();
    let _ = refresh(&[dev.clone()], &[edp()], &mut logged);
    let r = shared().report(2_000);
    assert_eq!(r.devices.len(), 1);
    let d = &r.devices[0];
    assert_eq!((d.bus.as_str(), d.display.as_deref(), d.events, d.last_event_unix), ("I2C", Some("eDP-1"), 0, None));
    let opened = d.opened_unix;
    assert!((before..=crate::touchfacts::unix_now()).contains(&opened), "the report remembers when the shell first saw the device");
    shared().note_events(&dev.key, 3, 2_005);
    shared().note_events(&dev.key, 2, 2_007);
    shared().note_events("unknown@x", 9, 2_008); // a device the shell does not hold is not counted
    let r = shared().report(2_010);
    assert_eq!((r.devices[0].events, r.devices[0].last_event_unix, r.devices[0].opened_unix), (5, Some(2_007), opened));
    // seen again with the same key (a refresh for a changed display): the count goes on
    let _ = refresh(&[dev], &[edp(), dp4()], &mut logged);
    assert_eq!(shared().report(2_011).devices[0].events, 5);
    // unplugged: gone from the report, and a report with no device is a report all the same
    let _ = refresh(&[], &[edp()], &mut logged);
    assert!(shared().report(2_012).devices.is_empty());
}

#[test]
fn publishing_writes_on_change_at_most_every_two_seconds_and_still_now_and_then() {
    let _guard = SHARED_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let dir = std::env::temp_dir().join(format!("iyakki-touchpub-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let file = dir.join("touch-devices.json");
    let dev = std::sync::Arc::new(elan_dev());
    let mut logged = Vec::new();
    let _ = refresh(&[], &[edp()], &mut logged);
    let mut m = shared();
    m.reset_publishing();
    // nothing found is published too: "no touch device" is an answer
    assert_eq!(m.publish_to(&file, 0, 100), Ok(true));
    assert!(crate::touchfacts::read(&file).unwrap().devices.is_empty());
    assert_eq!(m.publish_to(&file, 1_000, 101), Ok(false), "too soon");
    assert_eq!(m.publish_to(&file, 5_000, 105), Ok(false), "nothing changed");
    drop(m);
    let _ = refresh(&[dev.clone()], &[edp()], &mut logged);
    let mut m = shared();
    m.note_events(&dev.key, 1, 106);
    assert_eq!(m.publish_to(&file, 5_500, 106), Ok(true), "a device and an event");
    assert_eq!(crate::touchfacts::read(&file).unwrap().devices[0].events, 1);
    assert_eq!(m.publish_to(&file, 40_000, 140), Ok(true), "unchanged for 30 s: written again so its age stays true");
    assert_eq!(crate::touchfacts::read(&file).unwrap().written_unix, 140);
    // a folder that cannot be made is an error that is returned, never swallowed
    let blocked = file.join("under-a-file/x.json");
    assert!(m.publish_to(&blocked, 100_000, 200).is_err());
    drop(m);
    let _ = refresh(&[], &[edp()], &mut logged);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_node_that_would_not_open_is_in_the_report_until_it_opens() {
    let _guard = SHARED_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut logged = Vec::new();
    let _ = refresh(&[], &[edp()], &mut logged);
    shared().note_problem("/dev/input/event6", "Permission denied (os error 13)");
    shared().note_problem("/dev/input/event6", "Permission denied (os error 13)");
    let r = shared().report(10);
    assert_eq!(r.problems, vec!["/dev/input/event6: not opened: Permission denied (os error 13)".to_string()], "once, not twice");
    let mut m = shared();
    m.reset_publishing();
    let dir = std::env::temp_dir().join(format!("iyakki-touchprob-{}", std::process::id()));
    let file = dir.join("t.json");
    assert_eq!(m.publish_to(&file, 0, 100), Ok(true));
    assert_eq!(crate::touchfacts::read(&file).unwrap().problems.len(), 1, "the file carries it");
    m.clear_problem("/dev/input/event6");
    assert!(m.report(11).problems.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}
