//! D-CAM-CONSENT-ALL-1212 (written first): the Camera privacy page lists the kept camera yes answers in small rows with a Revoke button on each row, revokes by
//! app through the port, audits by names, shows a refusal and does not audit it as done, and draws at five sizes.

use super::kit_tests::*;
use crate::camprivacy::CamPrivacyPanel;
use crate::ports::*;
use iyakki_settings_panel::SettingsPanel;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;

fn page() -> (MemCamPrivacy, Host<PanelApp<CamPrivacyPanel>>) {
    let m = MemCamPrivacy::new();
    let h = host(CamPrivacyPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

fn said(h: &Host<PanelApp<CamPrivacyPanel>>) -> (bool, String) {
    h.app.p.status().cloned().expect("a status line")
}

#[test]
fn every_kept_yes_is_a_row_with_the_app_the_cameras_and_how_long_and_a_revoke_button_each() {
    let p = CamPrivacyPanel::new(Box::new(MemCamPrivacy::new()));
    assert!(!p.gate().admin_only, "a person sees and takes back their own");
    assert_eq!((p.id(), p.aliases(), p.title().as_str()), ("cameraprivacy", &["privacy"][..], "Camera privacy"));
    assert_eq!(p.summary().unwrap(), "2 app(s) with a kept yes");
    let (_m, mut h) = page();
    let l = h.record();
    assert!(has_text(&l, "stereo: Front door, Yard (always)"));
    assert!(has_text(&l, "cameras: Front door (this session)"));
    let revokes = names(&l).iter().filter(|n| n.as_str() == "Revoke").count();
    assert_eq!(revokes, 2, "one Revoke button per row");
    assert!(big_enough(&l), "every button is a target a finger can hit");
}

#[test]
fn revoking_a_row_takes_that_app_back_audits_by_names_and_leaves_the_other() {
    let (m, mut h) = page();
    let l = h.record();
    let first = l.ops.iter().find_map(|o| if let iyakki_ui_sdk::list::Op::Hit(_, hit) = o { (hit.name == "Revoke").then_some(hit.action) } else { None }).unwrap();
    h.event(&UiEvent::Action(first));
    assert_eq!(said(&h), (true, "stereo was taken back. It asks again the next time it wants to show your cameras.".into()));
    assert_eq!(m.rows_now().len(), 1);
    assert_eq!(m.rows_now()[0].app, "cameras");
    assert_eq!(m.audited(), vec![("cameras.consent.revoke".to_string(), "stereo".to_string())]);
    // the key does the same for the chosen row
    key(&mut h, 'r');
    assert!(m.rows_now().is_empty());
    assert!(has_text(&h.record(), "No app has a kept yes"));
}

#[test]
fn a_refusal_is_shown_and_not_audited_and_the_page_has_no_way_to_add_a_yes() {
    let (m, mut h) = page();
    m.refuse_next("That app holds no kept camera yes.");
    press(&mut h, UiKey::Delete);
    assert_eq!(said(&h), (false, "That app holds no kept camera yes.".into()));
    assert!(m.audited().is_empty(), "a refused revoke is not audited as done");
    assert_eq!(m.rows_now().len(), 2);
    let p = CamPrivacyPanel::new(Box::new(MemCamPrivacy::new()));
    assert!(p.tool_specs().iter().all(|t| t.name == "camera_consent_status" || t.name == "camera_consent_revoke"), "no tool adds or widens");
}

#[test]
fn the_page_draws_at_five_sizes_with_every_button_inside_and_big_enough() {
    for (w, hh) in SIZES {
        let m = MemCamPrivacy::new();
        let mut h = host(CamPrivacyPanel::new(Box::new(m)), (w, hh));
        let l = h.record();
        assert!(big_enough(&l), "{w}x{hh}");
        assert!(has_text(&l, "stereo"), "{w}x{hh}");
    }
}

#[test]
fn the_read_tool_runs_on_the_page_and_names_the_apps() {
    let mut p = CamPrivacyPanel::new(Box::new(MemCamPrivacy::new()));
    assert!(p.run_tool("camera_consent_status", "{}").unwrap().contains("stereo: Front door, Yard (always)"));
    assert!(p.run_tool("camera_consent_revoke", "{}").is_err(), "the changing tool goes through the core's own tool and its card");
}
