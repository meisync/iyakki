//! Tests of the battery indicator's pure parts: the toast words, the icon sizes, the fill colour and the popup state.
//! Nothing here reads a real battery: the environment is a folder that does not exist.

use super::*;
use crate::fx::AMBER;
use crate::ui::{ERR, OK};
use iyakki_battery::{Level, Presence, Reading, Status};

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

fn reading(percent: Option<f32>) -> Reading {
    let mut r = Reading::default();
    r.presence = Presence::Present;
    r.percent = percent;
    r
}

#[test]
fn toast_at_ten_percent_level_names_the_low_battery_and_rounds_the_percent() {
    let r = reading(Some(7.4));
    assert_eq!(toast_text(10, &r), "Battery low (7%). Plug in the power adapter soon.");
}

#[test]
fn toast_at_other_levels_says_the_level_and_leaves_out_an_unknown_percent() {
    let r = reading(None);
    assert_eq!(toast_text(20, &r), "Battery at 20%. Plug in when you can.");
}

#[test]
fn toast_percent_is_rounded_to_a_whole_number() {
    let r = reading(Some(84.6));
    assert_eq!(toast_text(20, &r), "Battery at 20% (85%). Plug in when you can.");
}

#[test]
fn icon_height_is_forty_two_percent_of_the_bar_with_a_floor_of_eight() {
    assert!(close(icon_height(50.0), 21.0));
    assert!(close(icon_height(10.0), 8.0));
}

#[test]
fn icon_width_is_body_plus_nub() {
    assert!(close(icon_width(10.0), 20.6));
}

#[test]
fn fill_colour_is_green_amber_or_red_by_level() {
    assert_eq!(fill_color(&reading(Some(50.0))), OK);
    assert_eq!(fill_color(&reading(Some(15.0))), AMBER);
    assert_eq!(fill_color(&reading(Some(5.0))), ERR);
}

#[test]
fn fill_colour_is_green_while_charging_even_when_low() {
    let mut r = reading(Some(5.0));
    r.status = Status::Charging;
    assert_eq!(fill_color(&r), OK);
}

#[test]
fn fill_colour_without_a_percent_follows_the_firmware_level() {
    let mut critical = reading(None);
    critical.level = Level::Critical;
    assert_eq!(fill_color(&critical), ERR);
    let mut low = reading(None);
    low.level = Level::Low;
    assert_eq!(fill_color(&low), AMBER);
}

#[test]
fn a_bar_without_a_battery_starts_closed_with_nothing_shown() {
    let bar = BatteryBar::with_env(BatteryEnv::at("/nonexistent-iyakki-battery-test"));
    assert!(!bar.shown());
    assert!(!bar.open);
    assert!(!bar.card_visible());
    assert!(!bar.counting_down());
    assert!(bar.anchor.is_none());
}

#[test]
fn toggle_does_nothing_without_a_battery_to_show() {
    let mut bar = BatteryBar::with_env(BatteryEnv::at("/nonexistent-iyakki-battery-test"));
    bar.toggle();
    assert!(!bar.open);
}

#[test]
fn toggle_opens_and_closes_the_popup_when_a_battery_is_shown() {
    let mut bar = BatteryBar::with_env(BatteryEnv::at("/nonexistent-iyakki-battery-test"));
    bar.reading = reading(Some(50.0));
    bar.toggle();
    assert!(bar.open);
    bar.toggle();
    assert!(!bar.open);
    bar.toggle();
    bar.close();
    assert!(!bar.open);
}

#[test]
fn the_plug_in_card_counts_as_a_card_until_dismissed() {
    let mut bar = BatteryBar::with_env(BatteryEnv::at("/nonexistent-iyakki-battery-test"));
    bar.plug_card = true;
    assert!(bar.card_visible());
    bar.dismiss_card();
    assert!(!bar.plug_card);
    assert!(!bar.card_visible());
}

#[test]
fn poll_on_a_machine_without_a_battery_reads_nothing_and_raises_no_alert() {
    let mut bar = BatteryBar::with_env(BatteryEnv::at("/nonexistent-iyakki-battery-test"));
    let alerts = bar.poll(0, true);
    assert!(alerts.is_empty());
    assert!(!bar.shown());
    assert_eq!(bar.reading.presence, Presence::None);
}

#[test]
fn set_env_asks_for_a_new_read_at_the_next_poll() {
    let mut bar = BatteryBar::with_env(BatteryEnv::at("/nonexistent-iyakki-battery-test"));
    bar.polled = true;
    bar.set_env(BatteryEnv::at("/nonexistent-iyakki-battery-other"));
    assert!(!bar.polled);
}

#[test]
fn the_popup_shows_only_for_a_battery_that_is_present() {
    let mut r = Reading::default();
    r.presence = Presence::NoDriver;
    assert!(r.shown());
    assert!(!r.readable());
}
