//! Tests of the colour and size rules of the canvas drawing: the colour of a category, of a port and of a run state, the text
//! scale, and the two reserved picture areas. Nothing is drawn.

use super::*;
use iyakki_flow::model::NodeState;
use iyakki_uikit::fx::{AMBER, CYAN};
use iyakki_uikit::gfx::rgb;
use iyakki_uikit::ui::{ERR, OK};

#[test]
fn each_category_has_its_own_colour_and_an_unknown_one_is_grey() {
    assert_eq!(category_color("Control"), rgb(140, 160, 210));
    assert_eq!(category_color("Call"), rgb(70, 225, 255));
    assert_eq!(category_color("Human"), rgb(255, 120, 200));
    assert_eq!(category_color("Browser"), rgb(110, 200, 190));
    assert_eq!(category_color("Nothing"), rgb(170, 175, 200));
}

#[test]
fn the_good_and_bad_ports_are_coloured_and_other_port_names_are_violet() {
    assert_eq!(port_color("out"), CYAN);
    assert_eq!(port_color("approved"), CYAN);
    assert_eq!(port_color("true"), OK);
    assert_eq!(port_color("false"), AMBER);
    assert_eq!(port_color("error"), ERR);
    assert_eq!(port_color("rejected"), ERR);
    assert_eq!(port_color("some_case"), rgb(190, 150, 255));
}

#[test]
fn a_run_state_has_its_colour_on_the_canvas() {
    assert_eq!(state_color(NodeState::Succeeded), OK);
    assert_eq!(state_color(NodeState::Failed), ERR);
    assert_eq!(state_color(NodeState::Pending), rgb(110, 120, 150));
    assert_eq!(state_color(NodeState::Skipped), rgb(80, 88, 112));
    assert_eq!(state_color(NodeState::Cancelled), rgb(150, 100, 110));
}

#[test]
fn the_text_boost_grows_with_the_scale_and_stops_at_1_15() {
    assert_eq!(text_boost(1.0), 1.0);
    assert_eq!(text_boost(0.5), 1.0);
    assert_eq!(text_boost(2.0), 1.15);
}

#[test]
fn the_card_name_size_is_eleven_and_a_half_at_normal_zoom_and_never_below_ten() {
    assert_eq!(card_text_size(1.0, 1.0), 11.5);
    assert_eq!(card_text_size(1.0, 0.5), 10.0);
}

