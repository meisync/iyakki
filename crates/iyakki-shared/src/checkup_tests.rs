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
