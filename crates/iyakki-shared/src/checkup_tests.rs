use super::*;
use std::collections::HashSet;

#[test]
fn outcome_words() {
    assert_eq!(Outcome::Pending.word(), "Not done yet");
    assert_eq!(Outcome::Pass.word(), "Pass");
    assert_eq!(Outcome::Fail.word(), "Fail");
    assert_eq!(Outcome::Skipped.word(), "Skipped");
}

#[test]
fn step_ids_are_unique_and_cover_all() {
    let ids: HashSet<&str> = StepId::ALL.iter().map(|s| s.id()).collect();
    assert_eq!(ids.len(), 14);
    assert_eq!(ids.len(), StepId::ALL.len());
}

#[test]
fn step_id_names() {
    assert_eq!(StepId::Display.id(), "display");
    assert_eq!(StepId::Wifi.id(), "wifi");
    assert_eq!(StepId::Usb.id(), "usb");
}

#[test]
fn step_titles() {
    assert_eq!(StepId::Display.title(), "Screen");
    assert_eq!(StepId::Pointer.title(), "Mouse or touch pad");
    assert_eq!(StepId::Gpu.title(), "Graphics card for models");
}

#[test]
fn only_looking_steps_ask_the_person() {
    assert!(StepId::Display.asks_the_person());
    assert!(StepId::Speaker.asks_the_person());
    assert!(!StepId::Network.asks_the_person());
    assert!(!StepId::Camera.asks_the_person());
}

#[test]
fn only_mic_and_camera_are_captures() {
    assert!(StepId::Microphone.is_capture());
    assert!(StepId::Camera.is_capture());
    assert!(!StepId::Speaker.is_capture());
    let captures = StepId::ALL.iter().filter(|s| s.is_capture()).count();
    assert_eq!(captures, 2);
}

#[test]
fn pending_result_has_no_note_or_fix() {
    let r = StepResult::pending(StepId::Touch);
    assert_eq!(r.id, StepId::Touch);
    assert_eq!(r.outcome, Outcome::Pending);
    assert_eq!(r.note, "");
    assert_eq!(r.advice, "");
    assert!(r.fix.is_none());
    assert!(r.doctor.is_none());
}

#[test]
fn skipped_result_says_skipped() {
    let r = skipped(StepId::Usb);
    assert_eq!(r.outcome, Outcome::Skipped);
    assert_eq!(r.note, "You skipped this step.");
    assert_eq!(r.id, StepId::Usb);
}

#[test]
fn res_keeps_fields_as_given() {
    let r = res(StepId::Wifi, Outcome::Fail, "no radio", "plug one in", None, Some("wifi-rule"));
    assert_eq!(r.outcome, Outcome::Fail);
    assert_eq!(r.note, "no radio");
    assert_eq!(r.advice, "plug one in");
    assert_eq!(r.doctor, Some("wifi-rule"));
}

#[test]
fn open_builds_a_settings_fix() {
    let fix = open("Open Wi-Fi", "wifi").unwrap();
    assert_eq!(fix.label, "Open Wi-Fi");
}

#[test]
fn summary_counts_each_outcome() {
    let results = vec![
        res(StepId::Display, Outcome::Pass, "", "", None, None),
        res(StepId::Touch, Outcome::Fail, "", "", None, None),
        skipped(StepId::Speaker),
        StepResult::pending(StepId::Usb),
    ];
    assert_eq!(summary(&results), "1 passed, 1 failed, 1 skipped, 1 not done yet");
}

#[test]
fn summary_of_nothing_is_all_zero() {
    assert_eq!(summary(&[]), "0 passed, 0 failed, 0 skipped, 0 not done yet");
}

#[test]
fn report_lines_show_summary_note_and_advice_on_failure() {
    let results = vec![
        StepResult::pending(StepId::Display),
        res(StepId::Touch, Outcome::Fail, "no touch", "Plug it in", None, Some("touch-rule")),
    ];
    assert_eq!(
        report_lines(&results),
        vec![
            "0 passed, 1 failed, 0 skipped, 1 not done yet".to_string(),
            "Screen: Not done yet".to_string(),
            "Touch screen: Fail - no touch".to_string(),
            "  advice: Plug it in".to_string(),
            "  DOCTOR rule: touch-rule".to_string(),
        ]
    );
}

#[test]
fn report_lines_hide_advice_for_a_pass() {
    let results = vec![res(StepId::Keyboard, Outcome::Pass, "", "ignored advice", None, None)];
    assert_eq!(report_lines(&results), vec!["1 passed, 0 failed, 0 skipped, 0 not done yet".to_string(), "Keyboard: Pass".to_string()]);
}

#[test]
fn level_of_empty_is_zero() {
    assert_eq!(level_of(&[]), 0.0);
}

#[test]
fn level_of_full_scale_is_one() {
    assert_eq!(level_of(&[i16::MAX]), 1.0);
}

#[test]
fn voice_peak_is_largest_absolute_sample() {
    assert_eq!(voice_peak(&[1000, -3000, 200]), 3000);
    assert_eq!(voice_peak(&[]), 0);
}

#[test]
fn voice_peak_handles_minimum_sample() {
    assert_eq!(voice_peak(&[i16::MIN]), i16::MAX);
}

#[test]
fn picture_spread_of_flat_picture_is_zero() {
    let rgba = vec![90u8; 4 * 8];
    assert_eq!(picture_spread(&rgba), 0);
}

#[test]
fn picture_spread_of_black_and_white_samples() {
    // pixels 0 and 7 are sampled (every 7th pixel): black at 0, white at 7
    let mut rgba = vec![0u8; 4 * 8];
    for c in 0..4 {
        rgba[7 * 4 + c] = 255;
    }
    rgba[7 * 4 + 3] = 255;
    assert_eq!(picture_spread(&rgba), 255);
}

/// KI-9172: the core reads the machine and the UI program gets the reading over the socket, so the whole inventory must survive a round trip as it is.
#[test]
fn the_whole_inventory_survives_the_trip_over_the_socket() {
    let inv = Inventory {
        keyboards: 1,
        pointers: 2,
        touchscreens: 1,
        sound_cards: 2,
        sound_chosen: "hdmi".into(),
        sound_chosen_present: true,
        product: "Macmini7,1".into(),
        t2_mic_hidden: true,
        screens: vec![ScreenOut { name: "HDMI-A-2".into(), connected: true, current: Some((1920, 1080)) }],
        ethernet: vec![Adapter { name: "eth0".into(), up: true }],
        wifi: vec![Adapter { name: "wlan0".into(), up: false }],
        route: true,
        bluetooth: 1,
        bluetooth_blocked: true,
        wifi_blocked: true,
        power: PowerFacts { battery: true, no_driver: false, no_battery_note: String::new(), laptop: true, percent: Some(80), status: "Charging".into(), ac_online: Some(true), health_pct: Some(91) },
        k3s_gpu: K3sSees::Count(2),
        usb: vec![UsbDev { name: "Keyboard".into(), ..UsbDev::default() }],
        ..Inventory::default()
    };
    let wire = serde_json::to_string(&inv).unwrap();
    let back: Inventory = serde_json::from_str(&wire).unwrap();
    assert_eq!(format!("{inv:?}"), format!("{back:?}"));
    for k in [K3sSees::NotAsked, K3sSees::NoCluster("stopped".into()), K3sSees::Unreadable("no answer".into())] {
        let b: K3sSees = serde_json::from_str(&serde_json::to_string(&k).unwrap()).unwrap();
        assert_eq!(k, b);
    }
}

/// Found on the Mac mini 2012 (2026-12-12): a Bluetooth controller has a firmware-update interface (class fe, DFU) that no driver takes on purpose; the USB step
/// failed with "Plugged in, but nothing drives it: Bluetooth USB Host Controller". A driverless interface of class fe is not a missing driver; a driverless
/// interface of any other class still is.
#[test]
fn a_firmware_update_interface_without_a_driver_is_not_a_missing_driver() {
    let root = std::env::temp_dir().join(format!("iyakki-usb-dfu-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let devs = root.join("bus/usb/devices");
    let put = |rel: &str, v: &str| {
        let p = devs.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, format!("{v}\n")).unwrap();
    };
    for (n, vendor) in [("1-3", "05ac"), ("1-4", "1234")] {
        put(&format!("{n}/idVendor"), vendor);
        put(&format!("{n}/idProduct"), "8289");
        put(&format!("{n}/product"), "Controller");
        put(&format!("{n}/bDeviceClass"), "ef");
        put(&format!("{n}/speed"), "12");
        put(&format!("{n}:1.0/bInterfaceClass"), "e0");
        std::fs::create_dir_all(devs.join(format!("{n}:1.0/driver"))).unwrap();
        put(&format!("{n}:1.3/bInterfaceClass"), if n == "1-3" { "fe" } else { "ff" });
    }
    let usb = read_usb(&root);
    let by = |n: &str| usb.iter().find(|d| d.ids.starts_with(n)).unwrap().driverless;
    assert_eq!(by("05ac"), 0, "the DFU interface is not a missing driver");
    assert_eq!(by("1234"), 1, "a vendor interface without a driver still is");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn an_unanswered_microphone_card_gets_the_allow_hint_not_the_busy_device_hint_ki_12302() {
    let inv = Inventory::default();
    let r = microphone(&inv, &MicHeard::Failed("The microphone card has not been answered for this purpose yet.".into()), "Built-in");
    assert_eq!(r.outcome, Outcome::Fail);
    assert!(!r.advice.contains("Another program"), "{}", r.advice);
    assert!(r.advice.contains("Allow the microphone"), "{}", r.advice);
    // a real busy device keeps its hint
    let b = microphone(&inv, &MicHeard::Failed("device or resource busy".into()), "Built-in");
    assert!(b.advice.contains("Another program may be using it"));
}
