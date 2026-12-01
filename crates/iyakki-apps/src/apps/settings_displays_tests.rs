//! Settings -> Displays: the resolutions an output offers (distinct, biggest first), the rule for when exactly one display is
//! driven by the framebuffer, and the page's starting state. Pure functions only; the display hub is not touched.

use super::*;
use crate::display::outputs::{OutView, Status};

fn out(connected: bool) -> OutView {
    OutView { name: "HDMI-A-1".into(), connected, ..Default::default() }
}

#[test]
fn the_resolutions_of_an_output_are_distinct_and_the_biggest_comes_first() {
    let modes = [(1920, 1080, 60), (1280, 720, 60), (1920, 1080, 50), (1024, 768, 60)];
    assert_eq!(sizes(&modes), vec![(1920, 1080), (1280, 720), (1024, 768)]);
}

#[test]
fn a_resolution_is_ordered_by_its_pixel_count_not_by_its_width() {
    // 1280x1024 is 1_310_720 pixels; 1366x768 is 1_049_088: the taller one is bigger although narrower
    let modes = [(1366, 768, 60), (1280, 1024, 60)];
    assert_eq!(sizes(&modes), vec![(1280, 1024), (1366, 768)]);
}

#[test]
fn exactly_one_connected_display_that_the_shell_does_not_drive_is_the_framebuffer_case() {
    let st = Status { kms: false, outputs: vec![out(true), out(false)], ..Default::default() };
    assert!(SettingsApp::disp_single_fb(&st));
}

#[test]
fn the_framebuffer_case_needs_one_display_and_no_kms_driver() {
    let driven = Status { kms: true, outputs: vec![out(true)], ..Default::default() };
    assert!(!SettingsApp::disp_single_fb(&driven));
    let two = Status { kms: false, outputs: vec![out(true), out(true)], ..Default::default() };
    assert!(!SettingsApp::disp_single_fb(&two));
    let none = Status { kms: false, outputs: vec![out(false)], ..Default::default() };
    assert!(!SettingsApp::disp_single_fb(&none));
}

#[test]
fn the_page_starts_with_nothing_taken_and_no_monitors_looked_at() {
    let p = DispPanel::default();
    assert!(!p.started);
    assert_eq!(p.touch_sel, 0);
    assert!(p.mons.is_empty());
    assert!(!p.mons_looked);
    assert_eq!(p.draft, p.base);
}
