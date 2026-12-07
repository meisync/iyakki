//! Tests of the browser's chrome geometry and words: the tab strip, the address bar, the hint and error cards, the overview grid,
//! the developer chip and the words for a failed page. Only the layout maths is checked; nothing is drawn.

use super::*;
use crate::ui::{ERR, MUTED};

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

#[test]
fn a_certificate_failure_names_the_site_and_warns_not_to_continue() {
    let (title, body) = explain_failure("example.test", "x509: certificate signed by unknown authority");
    assert_eq!(title, "The certificate of example.test cannot be trusted");
    assert!(body.starts_with("The connection is not private"));
}

#[test]
fn a_tls_failure_without_a_host_says_this_site() {
    let (title, _) = explain_failure("", "tls: handshake failure");
    assert_eq!(title, "The certificate of this site cannot be trusted");
}

#[test]
fn an_unreachable_network_says_the_device_is_offline() {
    let (title, _) = explain_failure("example.test", "dial tcp: network is unreachable");
    assert_eq!(title, "You are offline");
}

#[test]
fn a_timeout_is_matched_whatever_the_case_of_the_detail() {
    let (title, _) = explain_failure("example.test", "Request TIMED OUT");
    assert_eq!(title, "example.test took too long to answer");
}

#[test]
fn any_other_failure_says_the_site_cannot_be_reached() {
    let (title, body) = explain_failure("example.test", "connection refused");
    assert_eq!(title, "Can't reach example.test");
    assert!(body.contains("did not answer"));
}

#[test]
fn the_developer_chip_is_quiet_when_nothing_is_wrong() {
    let accent = [1, 2, 3, 4];
    assert_eq!(dev_color(false, 0, 0, true, accent), (MUTED, false));
    assert_eq!(dev_color(false, 3, 2, false, accent), (MUTED, false));
}

#[test]
fn the_developer_chip_turns_red_for_errors_and_amber_for_failures_while_collecting() {
    let accent = [1, 2, 3, 4];
    assert_eq!(dev_color(false, 0, 2, true, accent), (ERR, true));
    assert_eq!(dev_color(false, 1, 0, true, accent), (AMBER, true));
}

#[test]
fn the_developer_chip_takes_the_accent_while_open() {
    let accent = [1, 2, 3, 4];
    assert_eq!(dev_color(true, 5, 5, true, accent), (accent, true));
}

#[test]
fn the_developer_chip_text_counts_problems_only_while_collecting() {
    assert_eq!(dev_text(false, 2, 1, true), "</> 3");
    assert_eq!(dev_text(false, 2, 1, false), "</>");
    assert_eq!(dev_text(false, 0, 0, true), "</>");
    assert_eq!(dev_text(true, 2, 1, true), "</> Esc");
}

#[test]
fn the_address_bar_puts_nav_buttons_first_and_the_field_after_them() {
    let b = BarIn { cap_w: 0.0, lock_w: 0.0, star: false, go_w: 0.0, chips: vec![] };
    let g = bar_layout(0.0, 0.0, 1000.0, 1.0, &b);
    assert!(close(g.nav[0].x, 12.0));
    assert!(close(g.nav[3].x, 144.0));
    assert!(g.cap.is_none());
    assert!(close(g.field.x, 194.0));
    assert!(close(g.field.w, 794.0));
    assert!(close(g.go.x, 941.0));
    assert_eq!(g.inset, (0.0, 54.0));
}

#[test]
fn the_hint_card_sits_centred_with_stop_and_retry_on_its_right() {
    let g = hint_layout(R::new(0.0, 0.0, 800.0, 100.0), 1.0, 80.0, 90.0);
    assert!(close(g.card.x, 70.0));
    assert!(close(g.card.w, 660.0));
    assert!(close(g.retry.x, 630.0));
    assert!(close(g.stop.x, 542.0));
    assert!(close(g.text.x, 86.0));
    assert!(close(g.text.w, 444.0));
}

#[test]
fn an_empty_tab_strip_has_only_the_new_tab_button_and_the_overview_button() {
    let area = R::new(0.0, 0.0, 600.0, 40.0);
    let g = strip_layout(area, 1.0, &[], 0, &|_| 50.0, 0.0);
    assert!(g.tabs.is_empty());
    assert!(g.chips.is_empty());
    assert!(close(g.overview.x, 556.0));
    assert!(close(g.plus.x, 12.0));
}

#[test]
fn a_single_active_tab_takes_the_room_up_to_its_cap_and_keeps_its_close_button() {
    let area = R::new(0.0, 0.0, 600.0, 40.0);
    let g = strip_layout(area, 1.0, &[StripItem::Tab(0)], 0, &|_| 50.0, 0.0);
    assert_eq!(g.tabs.len(), 1);
    assert!(close(g.tabs[0].tab.w, 217.0));
    assert!(close(g.tabs[0].close.x, 200.0));
}

#[test]
fn the_overview_with_no_pages_has_no_cards_and_a_panel_inside_the_view() {
    let ov = overview_layout(R::new(0.0, 0.0, 800.0, 600.0), 1.0, &[]);
    assert!(ov.cards.is_empty());
    assert!(ov.headers.is_empty());
    assert!(close(ov.panel.x, 12.0));
    assert!(close(ov.panel.w, 776.0));
}

#[test]
fn overview_cards_fill_the_row_and_wrap_to_the_next_line() {
    let order = [(0usize, None), (1usize, None)];
    let ov = overview_layout(R::new(0.0, 0.0, 800.0, 600.0), 1.0, &order);
    assert_eq!(ov.cards.len(), 2);
    assert!(close(ov.cards[0].card.x, 28.0));
    assert!(close(ov.cards[0].card.y, 78.0));
    assert_eq!(ov.cards[1].idx, 1);
    assert!(ov.cards[1].card.x > ov.cards[0].card.x);
    assert!(close(ov.cards[1].card.y, ov.cards[0].card.y));
}

#[test]
fn a_group_header_is_placed_above_its_first_card() {
    let order = [(0usize, Some(5u32)), (1usize, Some(5u32))];
    let ov = overview_layout(R::new(0.0, 0.0, 800.0, 600.0), 1.0, &order);
    assert_eq!(ov.headers.len(), 1);
    assert_eq!(ov.headers[0].0, 5);
    assert!(close(ov.headers[0].1.y, 78.0));
    assert!(close(ov.cards[0].card.y, 110.0));
}
