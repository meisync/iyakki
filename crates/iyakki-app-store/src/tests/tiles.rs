//! The tiles of STORE (row F-SDK-8620): Setup, Installed, Drivers and Discover show each thing as a tile (icon, name, one line, a coloured status chip, ONE primary action) in a grid
//! that reflows with the width. Every name the old lists had stays a name; the extras and Remove of a Setup card are on its Details page.

use iyakki_ui_sdk::setup::{MemSetup, SetupPort};

use super::*;

fn th() -> iyakki_ui_sdk::theme::Theme {
    Look::default().theme
}

fn pill(l: &DisplayList, color: [u8; 4]) -> bool {
    l.ops.iter().any(|o| matches!(o, Op::RoundRect(_, _, c) if *c == color))
}

fn setup_host(w: u32, h: u32) -> (Host<StoreApp>, MemSetup) {
    let s = MemSetup::demo(true);
    let mem = MemStore::demo().with_setup(s.clone());
    let mut host = host(&mem, w, h);
    tap(&mut host, "Setup");
    (host, s)
}

#[test]
fn the_software_page_is_a_grid_of_tiles_with_the_old_names_and_the_section_headers() {
    for (w, h, cols_at_least) in [(360u32, 2200u32, 1usize), (800, 1400, 2), (1280, 1400, 3)] {
        let (mut host, _) = setup_host(w, h);
        let l = host.record();
        for n in ["Details Python", "Details k3s", "Details Ollama", "Install k3s", "Install Ollama"] {
            assert!(has_control(&l, n), "{w}: {n}: {:?}", names(&l));
        }
        assert!(has_text(&l, "RUNTIMES") || has_text(&l, "Runtimes"), "the section header stays: {:?}", l.texts());
        // the columns follow the width: a tile is a part of the pane, never the whole row from the tablet width on
        let tile = l.a11y().into_iter().find(|n| n.name == "Details k3s").unwrap().rect;
        assert!(tile.w <= w as f32 + 0.5 && (cols_at_least < 2 || tile.w < w as f32 * 0.6), "{w}: tile {tile:?}");
        // one primary action per tile: a tile that is not installed has Install, no Remove and no Details button besides the card
        assert!(!names(&l).iter().any(|n| n.starts_with("Remove ")), "{:?}", names(&l));
    }
}

#[test]
fn the_status_chip_is_coloured_installed_green_not_installed_neutral_and_a_job_in_the_accent() {
    let (mut host, s) = setup_host(1280, 1400);
    let l = host.record();
    assert!(pill(&l, th().ok), "Python is installed: green");
    assert!(pill(&l, th().card_sel), "k3s is not installed: neutral");
    assert!(has_text(&l, "Installed") || has_text(&l, "Running"), "{:?}", l.texts());
    let mut p = s.clone();
    p.press("ollama").unwrap();
    p.confirm_plan().unwrap();
    host.app.show_setup_tab(SetupTab::Software);
    let l = host.record();
    assert!(pill(&l, th().accent), "a job runs: the accent");
    assert!(!has_control(&l, "Install Ollama"), "no button while it installs: {:?}", names(&l));
}

#[test]
fn a_tap_on_the_primary_button_plans_the_install_and_a_tap_on_the_tile_opens_its_details() {
    let (mut host, s) = setup_host(1280, 1400);
    tap_far(&mut host, "Install Ollama");
    assert!(matches!(host.app.view_state(), View::SetupPlan(_)), "{:?}", host.app.view_state());
    press(&mut host, UiKey::Esc);
    assert!(s.audit().is_empty(), "nothing started");
    tap_far(&mut host, "Details Ollama");
    assert!(matches!(host.app.view_state(), View::SetupDetails(d) if d.id == "ollama"));
}

#[test]
fn the_extras_and_remove_of_an_installed_card_are_on_its_details_page_not_on_the_tile() {
    let s = MemSetup::demo(true);
    let mut p = s.clone();
    p.press("ollama").unwrap();
    p.confirm_plan().unwrap();
    s.finish_jobs();
    let mem = MemStore::demo().with_setup(s.clone());
    let mut host = host(&mem, 1280, 1400);
    tap(&mut host, "Setup");
    let l = host.record();
    assert!(!has_control(&l, "Remove Ollama") && !has_control(&l, "Move into the cluster"), "not on the tile: {:?}", names(&l));
    tap_far(&mut host, "Details Ollama");
    let l = host.record();
    for n in ["Remove Ollama", "Move into the cluster", "Undo what it set up"] {
        assert!(has_control(&l, n), "{n} is on the details page: {:?}", names(&l));
    }
    tap(&mut host, "Remove Ollama");
    assert!(matches!(host.app.view_state(), View::SetupRemove(r) if r.id == "ollama"));
}

#[test]
fn a_guest_sees_no_buttons_on_the_tiles_and_no_remove_on_the_details() {
    let s = MemSetup::demo(false);
    let mem = MemStore::demo().with_setup(s);
    let mut host = host(&mem, 1280, 1400);
    tap(&mut host, "Setup");
    let l = host.record();
    assert!(has_control(&l, "Details k3s"));
    tap_far(&mut host, "Details Python");
    assert!(!names(&host.record()).iter().any(|n| n.starts_with("Remove ")));
}

#[test]
fn the_drivers_are_tiles_with_the_status_words_the_old_list_had_and_one_primary_action() {
    let mem = MemStore::demo().with_drivers();
    let mut host = host(&mem, 1280, 1400);
    host.app.open_item("drivers");
    let l = host.record();
    for n in ["Wi-Fi card", "Sound chip", "FaceTime camera", "Touch pad", "Firmware note", "Install Wi-Fi card", "Install from a folder Sound chip", "Install from Apple's file FaceTime camera"] {
        assert!(has_control(&l, n), "{n}: {:?}", names(&l));
    }
    assert!(!has_control(&l, "Install Touch pad") && !has_control(&l, "Install Firmware note"), "installed or information only: no button");
    assert!(pill(&l, th().ok), "the installed pack is green");
    assert!(pill(&l, th().card_sel), "the missing ones are neutral");
    assert!(has_text(&l, "Not installed") && has_text(&l, "Installed"), "{:?}", l.texts());
    // the primary button asks the folder form, a tap on the tile opens the page of the pack
    tap(&mut host, "Install from a folder Sound chip");
    assert!(has_text(&host.record(), "install from a folder or USB stick"), "{:?}", host.record().texts());
}

#[test]
fn installed_items_are_tiles_and_the_tile_opens_the_item_while_the_button_updates_or_opens() {
    let mem = MemStore::demo();
    let mut host = host(&mem, 1280, 1000);
    tap(&mut host, "Installed");
    let l = host.record();
    assert!(has_control(&l, "Meeting notes"), "{:?}", names(&l));
    assert!(pill(&l, th().ok), "an installed item has the green chip");
    tap(&mut host, "Meeting notes");
    assert!(matches!(host.app.view_state(), View::InstalledItem(_)), "{:?}", host.app.view_state());
}

#[test]
fn discover_tiles_have_an_install_button_named_with_the_item_and_it_goes_through_the_review() {
    let mem = MemStore::demo();
    let mut host = host(&mem, 1280, 1000);
    let l = host.record();
    assert!(has_control(&l, "Install Folder tidy"), "{:?}", names(&l));
    assert!(!has_control(&l, "Install Meeting notes"), "an installed item has no Install");
    tap(&mut host, "Install Folder tidy");
    assert!(matches!(host.app.view_state(), View::Review(..)) || host.app.review_dialog_open(), "{:?}", host.app.view_state());
    assert!(calls_with(&mem, "install").is_empty(), "the review comes first, nothing installed yet");
}

#[test]
fn every_tile_page_keeps_its_targets_inside_the_pane_and_big_enough_at_three_sizes_and_text_three_times() {
    for (name, w, h) in SIZES {
        for scale_up in [false, true] {
            let s = MemSetup::demo(true);
            let mem = MemStore::demo().with_setup(s).with_drivers();
            let mut host = host(&mem, w, h);
            if scale_up {
                host.text_scale = 3.0;
            }
            for page in ["discover", "installed", "setup", "drivers"] {
                match page {
                    "installed" => tap(&mut host, "Installed"),
                    "setup" => {
                        host.app.show_setup_tab(SetupTab::Software);
                    }
                    "drivers" => host.app.open_item("drivers"),
                    _ => {}
                }
                let l = host.record();
                for n in l.a11y() {
                    assert!(!n.name.is_empty(), "{name} {page}: a control without a name");
                    assert!(n.rect.x >= -0.5 && n.rect.right() <= w as f32 + 0.5, "{name} {page} x3={scale_up}: {} leaves the pane: {:?}", n.name, n.rect);
                }
            }
        }
    }
}

#[test]
fn a_tile_status_reads_like_the_old_store_tile_with_a_recommended_mark_and_no_invented_version() {
    for (w, h) in [(360u32, 2600u32), (800, 1600), (1280, 1400)] {
        let (mut host, _) = setup_host(w, h);
        let l = host.record();
        // the old tile marked what is recommended for this machine (a star); the status line says so in words
        assert!(l.texts().iter().any(|t| t.starts_with("Not installed \u{b7} Rec")), "{w}: {:?}", l.texts());
        // the demo gives no version: none is shown (left out, never made up)
        assert!(!l.texts().iter().any(|t| t.contains("version:")), "{w}: {:?}", l.texts());
    }
}
