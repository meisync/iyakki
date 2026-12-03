//! STORE -> Setup, the picture: the grid of tiles for a content width (columns, tile width, gap), and the words a tile and its popup
//! say about an item's state and colour. Only the pure functions; nothing is drawn.

use super::*;

fn card(state: CardState, chip: &str, version: &str, running: Option<bool>, update: Option<&str>) -> Card {
    Card {
        item: Item::ALL[0],
        state,
        chip: chip.into(),
        act: Act::None,
        label: String::new(),
        reason: None,
        deps: None,
        notes: Vec::new(),
        blocked: false,
        kept: 0,
        running,
        version: version.into(),
        update: update.map(|u| u.into()),
    }
}

#[test]
fn a_wide_screen_gets_as_many_three_hundred_pixel_columns_as_fit_with_their_gaps() {
    // 1280 wide at scale 1: a gap of 12, each column at least 300 plus its gap; 4 columns fit (4 * 300 + 3 * 12 = 1236)
    let (cols, tile_w, gap) = grid(1280.0, 1.0);
    assert_eq!(cols, 4);
    assert_eq!(gap, 12.0);
    assert_eq!(tile_w, 311.0);
}

#[test]
fn a_phone_width_is_one_column_that_takes_the_whole_width() {
    assert_eq!(grid(300.0, 1.0), (1, 300.0, 12.0));
    // narrower than one column: still one column, never narrower than 40 pixels at scale 1
    assert_eq!(grid(100.0, 1.0), (1, 100.0, 12.0));
    assert_eq!(grid(20.0, 1.0), (1, 40.0, 12.0));
}

#[test]
fn the_grid_stops_at_six_columns_on_a_very_wide_page() {
    let (cols, tile_w, _) = grid(10000.0, 1.0);
    assert_eq!(cols, 6);
    assert!((tile_w - (10000.0 - 60.0) / 6.0).abs() < 1e-3);
}

#[test]
fn the_grid_scales_its_gap_and_its_minimum_width_with_the_scale() {
    // at scale 2 the gap is 24 and a column needs 600 plus the gap: 1280 fits 2 columns of (1280 - 24) / 2 = 628
    assert_eq!(grid(1280.0, 2.0), (2, 628.0, 24.0));
}

#[test]
fn an_installed_item_with_a_newer_version_says_update_to_in_amber() {
    let c = card(CardState::Installed, "Running", "1.31", Some(true), Some("1.38"));
    assert_eq!(status_text(&c), ("Update to 1.38".to_string(), AMBER));
}

#[test]
fn an_installed_running_item_says_its_chip_and_version_in_green() {
    let c = card(CardState::Installed, "Running", "1.31", Some(true), None);
    assert_eq!(status_text(&c), ("Running · 1.31".to_string(), OK));
}

#[test]
fn a_stopped_service_says_its_chip_in_amber_and_an_item_without_a_version_shows_only_the_chip() {
    let stopped = card(CardState::Installed, "Stopped", "1.31", Some(false), None);
    assert_eq!(status_text(&stopped), ("Stopped · 1.31".to_string(), AMBER));
    let plain = card(CardState::Installed, "Installed", "", None, None);
    assert_eq!(status_text(&plain), ("Installed".to_string(), OK));
}

#[test]
fn an_item_that_is_not_installed_shows_its_chip_in_the_colour_of_its_state() {
    let missing = card(CardState::Missing, "Not installed", "", None, None);
    assert_eq!(status_text(&missing), ("Not installed".to_string(), DIM));
    let failed = card(CardState::Failed, "Failed", "", None, None);
    assert_eq!(status_text(&failed), ("Failed".to_string(), ERR));
}

#[test]
fn the_popup_line_for_an_installed_running_item_has_the_version_and_running() {
    let c = card(CardState::Installed, "Running", "1.37", Some(true), None);
    assert_eq!(status_line(&c), ("Installed 1.37 · Running".to_string(), OK));
}

#[test]
fn the_popup_line_names_a_newer_version_and_keeps_the_amber_colour() {
    let c = card(CardState::Installed, "Running", "1.37", Some(true), Some("1.38"));
    assert_eq!(status_line(&c), ("Installed 1.37 · Running · Update available v1.38".to_string(), AMBER));
}

#[test]
fn the_popup_line_of_a_stopped_service_shows_its_chip_and_the_model_host_has_its_own_name() {
    let stopped = card(CardState::Installed, "Stopped", "1.37", Some(false), None);
    assert_eq!(status_line(&stopped), ("Installed 1.37 · Stopped".to_string(), AMBER));
    let mut host = card(CardState::Installed, "Ready", "", None, None);
    host.item = Item::MacHost;
    assert_eq!(status_line(&host), ("Model host added".to_string(), OK));
}

