//! The Hands-off page on the in-memory port (F-IDE-105), written first (docs/development/TDD-RULE.md): the person's workspaces are listed by name, a tap
//! opens the Hands-off view of that workspace, EVERY change asks (nothing is written before Allow, a Deny writes nothing), the core's refusals show in words,
//! a failure to list says so, and the page draws at five sizes.

use super::kit_tests::*;
use crate::handsoff::HandsOffPanel;
use crate::ports::*;
use iyakki_settings_panel::SettingsPanel;
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::event::UiKey;

type H = iyakki_ui_sdk::host::Host<PanelApp<HandsOffPanel>>;

fn page(admin: bool, trusted: bool) -> (MemHandsOffPage, H) {
    let m = MemHandsOffPage::new(admin, trusted, &["GITEA_TOKEN", "NPM_TOKEN"]);
    m.add_workspace("shop", "/work/shop");
    m.add_workspace("docs", "/work/docs");
    let h = host(HandsOffPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

#[test]
fn the_panel_is_an_administrator_page_of_the_developer_group_with_its_search_words() {
    let p = HandsOffPanel::new(Box::new(MemHandsOffPage::new(true, true, &[])));
    assert_eq!((p.id(), p.port(), p.title().as_str(), p.area(), p.group()), ("handsoff", "HandsOffPagePort", "Hands-off", "developer", "Developer"));
    assert!(p.gate().admin_only && !p.gate().hidden_in_cloud, "only an administrator sees it; it is not a hardware page");
    assert!(p.keywords().contains("hands-off") && p.keywords().contains("unattended") && p.keywords().contains("namespace"));
    assert!(p.tool_specs().is_empty(), "the chat tools are the core's handsoff_status and handsoff_set");
}

#[test]
fn the_persons_workspaces_are_listed_by_name_and_a_tap_opens_the_hands_off_view_of_that_workspace_only() {
    let (m, mut h) = page(true, true);
    let l = h.record();
    assert!(has_text(&l, "Every change asks you first"));
    assert!(action_of(&l, "shop").is_some() && action_of(&l, "docs").is_some(), "{:?}", names(&l));
    assert!(m.opened().is_empty(), "listing opens nothing");
    tap(&mut h, "docs");
    assert_eq!(h.app.p.open_name(), Some("docs"));
    assert_eq!(m.opened(), vec!["/work/docs".to_string()], "the port of the chosen folder, not another");
    let l = h.record();
    assert!(has_text(&l, "Hands-off for this workspace") && has_text(&l, "Workspace: docs"), "{:?}", names(&l));
    assert!(action_of(&l, "All workspaces").is_some());
    // back to the list with the button, then the other workspace with the keys
    tap(&mut h, "All workspaces");
    assert_eq!(h.app.p.open_name(), None);
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.p.open_name(), Some("docs"), "Down chooses the second, Enter opens it");
    assert!(matches!(press(&mut h, UiKey::Esc), Flow::Stay), "Esc goes back to the list first");
    assert_eq!(h.app.p.open_name(), None);
    assert!(matches!(press(&mut h, UiKey::Esc), Flow::Back), "and leaves the page from the list");
}

#[test]
fn every_change_asks_first_a_deny_writes_nothing_and_only_allow_changes_that_workspace() {
    let (m, mut h) = page(true, true);
    tap(&mut h, "shop");
    tap(&mut h, "Switch on");
    tap(&mut h, "Apply");
    let l = h.record();
    assert!(has_text(&l, "Allow") && has_text(&l, "Deny"), "the question is a card: {:?}", names(&l));
    assert!(!m.state_of("/work/shop").unwrap().on, "the question wrote nothing");
    tap(&mut h, "Deny");
    assert!(!m.state_of("/work/shop").unwrap().on, "a Deny wrote nothing");
    tap(&mut h, "Apply");
    tap(&mut h, "Allow");
    assert!(m.state_of("/work/shop").unwrap().on, "the yes switched it on");
    assert!(!m.state_of("/work/docs").unwrap().on, "the other workspace is untouched");
    assert!(has_text(&h.record(), "Now: on"));
}

#[test]
fn a_person_who_may_not_change_it_or_a_computer_that_is_not_trusted_is_told_in_words_and_nothing_changes() {
    let (m, mut h) = page(false, true);
    tap(&mut h, "shop");
    let l = h.record();
    assert!(has_text(&l, "Only an administrator can change this."), "{:?}", names(&l));
    assert!(action_of(&l, "Apply").is_none(), "no control that would change something");
    assert!(!m.state_of("/work/shop").unwrap().on);
    let (m, mut h) = page(true, false);
    tap(&mut h, "shop");
    assert!(has_text(&h.record(), "not a trusted dev computer"));
    tap(&mut h, "Switch on");
    tap(&mut h, "Apply");
    assert!(has_text(&h.record(), "trusted dev computer"), "the core's refusal is shown");
    assert!(!m.state_of("/work/shop").unwrap().on);
}

#[test]
fn a_list_that_cannot_be_read_and_an_empty_list_each_say_so_in_words() {
    let m = MemHandsOffPage::new(true, true, &[]);
    m.add_workspace("shop", "/work/shop");
    m.fail_listing_with(Some("the core keeps no workspace list for this account"));
    let mut h = host(HandsOffPanel::new(Box::new(m)), TALL);
    assert!(has_text(&h.record(), "the core keeps no workspace list"));
    let mut h = host(HandsOffPanel::new(Box::new(MemHandsOffPage::new(true, true, &[]))), TALL);
    assert!(has_text(&h.record(), "No workspace of yours is listed yet"));
}

#[test]
fn the_page_holds_at_five_sizes_with_targets_a_finger_can_press() {
    for (w, hh) in SIZES {
        let m = MemHandsOffPage::new(true, true, &["GITEA_TOKEN"]);
        m.add_workspace("shop", "/work/shop");
        let mut h = host(HandsOffPanel::new(Box::new(m)), (w, hh));
        assert!(big_enough(&h.record()), "{w}x{hh} list");
        tap(&mut h, "shop");
        assert!(big_enough(&h.record()), "{w}x{hh} view");
    }
}

#[test]
fn the_workspaces_are_cards_with_an_open_button_and_fit_three_sizes_and_text_1x_and_3x() {
    for size in [(1280u32, 720u32), (800, 480), (360, 740)] {
        for scale in [1.0f32, 3.0] {
            let (_m, mut h) = page(true, true);
            h.text_scale = scale;
            h.resize(size.0 as f32, size.1 as f32);
            let l = h.record();
            assert!(action_starting(&l, "Open (").is_some(), "{size:?}: {:?}", names(&l));
            iyakki_settings_panel::cardcheck::assert_laid_out(&l, size, "handsoff", 100);
        }
    }
}
