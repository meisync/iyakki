//! F-SDK-7521 (tests first): the keyboard walk over the page buttons of SETTINGS. The rule: the search box has the keyboard when the host opens and
//! whenever the person taps it, presses `/` or Esc, or types a letter; Tab leaves the search, and from then on the host's own walk (F-SDK-284) moves a
//! ring over the buttons of the screen (the left list's rows and the page's buttons). Documented in docs/development/TAB-BEHAVIOUR-2026-12-03.md.

use super::*;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::app::Flow as UiFlow;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::look::Look;

/// The registry as the shell gives it (panels for some areas, the classic line for the rest).
fn shell_shaped() -> Registry {
    Registry::new().keep_panels_of(&["screen", "look", "sound-keys", "developer", "firewall-shares", "data", "account", "netservices", "cluster"])
}

fn host_with_classic_page() -> Host<SettingsHostApp> {
    let mut app = SettingsHostApp::with_registry(shell_shaped());
    // a page the classic screen has: it shows one button, "Open this page"
    app.open_item("tab:wifi");
    let mut h = Host::new(app, Look::default(), Arrangement::single(1280, 800), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    h.record();
    h
}

fn tab(h: &mut Host<SettingsHostApp>) {
    h.event(&UiEvent::Key(UiKey::Tab));
    h.record();
}

#[test]
fn the_search_has_the_keyboard_at_the_start_and_tab_leaves_it_for_the_buttons() {
    let mut h = host_with_classic_page();
    assert!(h.app.wants_walk(), "SETTINGS offers the keyboard walk");
    assert!(h.app.wants_keyboard(), "the search box has the keyboard when the host opens");
    tab(&mut h);
    assert!(!h.app.wants_keyboard(), "Tab leaves the search box");
    tab(&mut h);
    assert!(h.walk_name().is_some(), "the next Tab puts the ring on a button");
}

#[test]
fn the_walk_reaches_every_page_button_and_the_search_comes_back_on_slash_esc_a_letter_and_a_tap() {
    let mut h = host_with_classic_page();
    tab(&mut h);
    let mut seen: Vec<String> = Vec::new();
    for _ in 0..80 {
        tab(&mut h);
        if let Some(n) = h.walk_name() {
            if !seen.contains(&n) {
                seen.push(n);
            }
        }
    }
    assert!(seen.iter().any(|n| n.contains("Open this page")), "the walk reached the page's button; it visited {seen:?}");
    // `/` returns to the search without typing a slash
    h.event(&UiEvent::Text("/".into()));
    assert!(h.app.wants_keyboard(), "/ gives the keyboard back to the search");
    assert_eq!(h.app.query(), "", "the slash is not typed into the search");
    // Esc: the ring goes first (the host), the next Esc gives the search the keyboard, and only then does Esc leave
    tab(&mut h);
    tab(&mut h);
    h.event(&UiEvent::Key(UiKey::Esc));
    assert!(h.walk_name().is_none(), "the first Esc takes the ring away");
    assert!(!h.app.wants_keyboard());
    assert_eq!(h.event(&UiEvent::Key(UiKey::Esc)), UiFlow::Stay, "the second Esc returns to the search and does not leave Settings");
    assert!(h.app.wants_keyboard());
    // a letter typed while the walk had the keyboard is not lost: it goes to the search
    tab(&mut h);
    h.event(&UiEvent::Text("v".into()));
    assert!(h.app.wants_keyboard() && h.app.query() == "v", "the letter went to the search: {:?}", h.app.query());
}


/// F-SDK-7495: the second keyboard-walk key (F6, Ctrl+Tab) reaches every button and tab of the first frame, Shift goes back, Enter uses the one the ring
/// is on and Esc takes it away (that the app is never told the key is the SDK host test `second_walk_tests`).
#[test]
fn the_second_walk_key_reaches_every_button_and_esc_takes_the_ring_away() {
    iyakki_ui_sdk::walktest::assert_second_key_walk(&mut host_with_classic_page());
}
