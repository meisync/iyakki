//! The People pages as cards and grouped rows (owner 2026-12-06): plain settings are rows in one rounded group (a toggle, a drop-down with its value, a
//! chevron to a sub-page), things with a state (a Matrix account, a tenant member, a namespace) are cards with one main button, a switch where it fits and a
//! "More" menu; at three sizes and text 1x and 3x with nothing overlapping.

use super::kit_tests::*;
use super::ports::*;
use crate::announce::AnnouncePanel;
use crate::cards::{menu_name, switch_name};
use crate::cloud::CloudPanel;
use crate::cloudroles::CloudRolesPanel;
use crate::matrix::MatrixPanel;
use crate::notifs::NotifsPanel;
use iyakki_settings_panel::{Open, SettingsPanel};
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::list::Op;

const SIZES3: [(u32, u32); 3] = [(1280, 720), (800, 480), (360, 740)];

fn role_of(h: &mut H<impl SettingsPanel>, name: &str) -> Option<Role> {
    h.record().ops.iter().find_map(|o| if let Op::Hit(_, x) = o { (x.name == name).then_some(x.role) } else { None })
}

fn audited(a: &[(String, String)], action: &str, detail: &str) -> bool {
    a.iter().any(|(x, d)| x == action && d == detail)
}

// ---- Cloud mode and Announce: rows in a group --------------------------------------------------------------------------------------------------

#[test]
fn cloud_mode_is_rows_in_one_group_a_mode_drop_down_a_switch_and_the_facts_as_grey_lines() {
    let m = MemCloud::new(true);
    let mut h = host(CloudPanel::new(Box::new(m.clone())), TALL);
    let l = h.record();
    assert!(has_text(&l, "Mode") && has_text(&l, "Automatic") && has_text(&l, "Desktop (cloud mode is off)") && has_text(&l, "iyakki.mode=cloud"), "{:?}", l.texts());
    assert_eq!(role_of(&mut h, "Show all AI tools"), Some(Role::Switch));
    assert!(!has_text(&l, "Boot parameter"), "no label of its own: it is the grey line of the Mode row");
    // F-SDK-9811: the Mode row opens its options under it (Automatic, On, Off); one is picked and the row closes
    tap(&mut h, "Mode");
    let l = h.record();
    for o in ["Automatic", "On", "Off"] {
        assert!(action_of(&l, o).is_some(), "{o}: {:?}", names(&l));
    }
    assert_eq!(m.setting(), "Automatic", "opening the row changes nothing");
    tap(&mut h, "Off");
    assert_eq!(m.setting(), "Off", "the option picked is the mode, whatever the one before was");
    assert!(audited(&m.audited(), "settings.cloud", "Off"));
    assert!(action_of(&h.record(), "On").is_none(), "the options closed");
    tap(&mut h, "Mode");
    tap(&mut h, "On");
    assert_eq!(m.setting(), "On");
    tap(&mut h, "Show all AI tools");
    assert!(m.show_ai() && audited(&m.audited(), "settings.show_all_ai", "on"));
}

#[test]
fn announce_is_one_toggle_row_with_what_it_reveals_and_a_user_cannot_change_it() {
    let m = MemAnnounce::new(true);
    let mut h = host(AnnouncePanel::new(Box::new(m.clone())), TALL);
    assert_eq!(role_of(&mut h, "Announce this device"), Some(Role::Switch));
    assert!(has_text(&h.record(), "iyakki-1a2b3c.local"));
    tap(&mut h, "Announce this device");
    assert!(!m.is_on() && audited(&m.audited(), "settings.announce_name", "off"));
    let m = MemAnnounce::new(false);
    let mut h = host(AnnouncePanel::new(Box::new(m.clone())), TALL);
    tap(&mut h, "Announce this device");
    assert!(m.is_on() && audited(&m.audited(), "settings.denied", "Announce"));
}

// ---- Notifications: a drop-down per source -----------------------------------------------------------------------------------------------------

#[test]
fn each_notification_source_is_a_drop_down_row_with_its_level_shown_and_the_options_open_under_it() {
    let m = MemNotifs::new(false);
    let mut h = host(NotifsPanel::new(Box::new(m.clone())), TALL);
    let l = h.record();
    assert!(has_text(&l, "New devices on the network") && has_text(&l, "Finished assistant runs and jobs") && has_text(&l, "Show"), "{:?}", l.texts());
    assert!(!names(&l).iter().any(|n| n == "Next level"), "no row of letter-like buttons");
    tap(&mut h, "Finished assistant runs and jobs");
    let l = h.record();
    for o in ["Show", "Quiet (panel only)", "Off"] {
        assert!(action_of(&l, o).is_some(), "{o}: {:?}", names(&l));
    }
    tap(&mut h, "Quiet (panel only)");
    assert_eq!(m.level("runs"), Level::Quiet);
    assert_eq!(m.level("scan"), Level::Show, "only that source changed");
    assert!(audited(&m.audited(), "settings.notifications", "runs quiet"));
}

#[test]
fn the_camera_row_is_a_switch_and_matrix_is_a_chevron_to_its_page() {
    let m = MemNotifs::new(false);
    let mut h = host(NotifsPanel::new(Box::new(m.clone())), TALL);
    assert_eq!(role_of(&mut h, "Describe camera alerts"), Some(Role::Switch));
    tap(&mut h, "Describe camera alerts");
    assert!(m.cam() && audited(&m.audited(), "settings.cameras.vision", "on"));
    tap(&mut h, "Matrix account");
    assert_eq!(h.app.p.take_open(), Some(Open::Tab("matrix".into())));
}

// ---- Matrix: one card ---------------------------------------------------------------------------------------------------------------------------

#[test]
fn matrix_is_one_card_with_a_main_button_a_switch_for_the_copy_and_the_rest_in_the_menu() {
    let m = MemMatrix::with_account(true);
    let mut h = host(MatrixPanel::new(Box::new(m.clone())), TALL);
    let l = h.record();
    assert!(has_text(&l, "Home") && has_text(&l, "@alice:fake.test"), "{:?}", l.texts());
    assert!(action_of(&l, "Test message (Home)").is_some() && action_of(&l, &switch_name("Home")).is_some() && action_of(&l, &menu_name("Home")).is_some(), "{:?}", names(&l));
    assert!(!has_text(&l, "t sends a test message"), "no key letters in the words");
    tap(&mut h, &menu_name("Home"));
    let l = h.record();
    for n in ["Matrix account... (Home)", "Room in or out of the copy (Home)", "Remove Matrix account (Home)", "Notifications (Home)"] {
        assert!(action_of(&l, n).is_some(), "{n}: {:?}", names(&l));
    }
    tap(&mut h, "Test message (Home)");
    assert!(m.calls().iter().any(|c| c.contains("test")), "{:?}", m.calls());
}

#[test]
fn without_an_account_the_matrix_card_offers_one_button_to_connect() {
    let mut h = host(MatrixPanel::new(Box::new(MemMatrix::new(true))), TALL);
    let l = h.record();
    assert!(has_text(&l, "Not set up"), "{:?}", l.texts());
    assert!(action_of(&l, "Connect a Matrix account (Matrix)").is_some());
    tap(&mut h, "Connect a Matrix account (Matrix)");
    assert!(h.app.p.modal_open());
}

// ---- Cloud access: a card per member and per namespace ------------------------------------------------------------------------------------------

#[test]
fn cloud_access_has_a_card_per_member_and_per_namespace_each_with_its_own_buttons() {
    let m = MemRoles::new(true);
    let mut h = host(CloudRolesPanel::new(Box::new(m.clone())), TALL);
    let l = h.record();
    for n in ["amy", "bob", "docs", "lab"] {
        assert!(action_of(&l, &menu_name(n)).is_some(), "{n}: {:?}", names(&l));
    }
    assert!(action_of(&l, "Join (lab)").is_some() && action_of(&l, "Join (docs)").is_none(), "only a namespace you are not in has Join");
    assert!(action_of(&l, "Add person").is_some() && action_of(&l, "New namespace").is_some());
    assert_eq!(role_of(&mut h, "Shared vault"), Some(Role::Button), "the shared vault is a chevron row");
    tap(&mut h, "Join (lab)");
    assert!(audited(&m.audited(), "settings.cloud_roles", "namespace lab: amy added as editor"));
    tap(&mut h, &menu_name("bob"));
    tap(&mut h, "Remove person (bob)");
    assert!(h.app.p.modal_open(), "removing asks first");
}

#[test]
fn every_people_page_fits_at_three_sizes_and_text_3x() {
    for size in SIZES3 {
        for scale in [1.0f32, 3.0] {
            let mut h = scaled(CloudPanel::new(Box::new(MemCloud::new(true))), size, scale);
            assert_laid_out(&mut h, size, "cloud");
            let mut h = scaled(AnnouncePanel::new(Box::new(MemAnnounce::new(true))), size, scale);
            assert_laid_out(&mut h, size, "announce");
            let mut h = scaled(NotifsPanel::new(Box::new(MemNotifs::new(false))), size, scale);
            assert_laid_out(&mut h, size, "notifications");
            tap(&mut h, "Finished assistant runs and jobs");
            assert_laid_out(&mut h, size, "notifications open");
            let mut h = scaled(MatrixPanel::new(Box::new(MemMatrix::with_account(true))), size, scale);
            assert_laid_out(&mut h, size, "matrix");
            tap(&mut h, &menu_name("Home"));
            assert_laid_out(&mut h, size, "matrix menu");
            let mut h = scaled(CloudRolesPanel::new(Box::new(MemRoles::new(true))), size, scale);
            assert_laid_out(&mut h, size, "cloud access");
            tap(&mut h, &menu_name("docs"));
            assert_laid_out(&mut h, size, "cloud access menu");
        }
    }
}
