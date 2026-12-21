//! D-CAM-WEBRTC-1216 (written first): Settings, Cameras: per camera "Use for Browser calls" (one at a time), "Share as live stream" (a switch per camera) and
//! "Always allow" / "Ask every time", with honest notes ("Engine not built here", "Stream sender not built yet"), accessible names that carry the camera's name,
//! audited changes, refusals shown and not audited, a camera that may only be watched has no share control, and the page draws at five sizes.

use super::kit_tests::*;
use crate::camwebrtc::CamWebrtcPanel;
use crate::ports::*;
use iyakki_settings_panel::SettingsPanel;
use iyakki_ui_sdk::host::Host;

fn page() -> (MemCamWebrtc, Host<PanelApp<CamWebrtcPanel>>) {
    let m = MemCamWebrtc::new();
    let h = host(CamWebrtcPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

fn said(h: &Host<PanelApp<CamWebrtcPanel>>) -> (bool, String) {
    h.app.p.status().cloned().expect("a status line")
}

#[test]
fn the_page_is_named_everyone_may_open_it_and_everything_starts_off_with_honest_notes() {
    let p = CamWebrtcPanel::new(Box::new(MemCamWebrtc::new()));
    assert!(!p.gate().admin_only, "a person sets their own");
    assert_eq!((p.id(), p.aliases(), p.title().as_str()), ("cameras", &["webcam", "webrtc"][..], "Cameras"));
    assert_eq!(p.summary().unwrap(), "no camera chosen for the Browser's calls");
    let (_m, mut h) = page();
    let l = h.record();
    assert!(has_text(&l, "Engine not built here"), "{:?}", names(&l));
    assert!(has_text(&l, "Stream sender not built yet"));
    assert!(has_text(&l, "Laptop camera") && has_text(&l, "Front door"));
    assert!(action_of(&l, "Use Laptop camera for Browser calls").is_some());
    assert!(action_of(&l, "Share Laptop camera as live stream").is_some());
    assert!(action_of(&l, "Share Front door as live stream").is_none(), "a camera that is only watched cannot be shared");
    assert!(action_of(&l, "Use Front door for Browser calls").is_some());
    assert!(big_enough(&l));
}

#[test]
fn choosing_the_browser_camera_is_a_radio_audited_by_names() {
    let (m, mut h) = page();
    tap(&mut h, "Use Laptop camera for Browser calls");
    assert_eq!(said(&h), (true, "Laptop camera is chosen for the Browser's calls. Engine not built here: pages cannot use it yet.".into()));
    assert_eq!(m.browser_camera(), Some("web".to_string()));
    tap(&mut h, "Use Front door for Browser calls");
    assert_eq!(m.browser_camera(), Some("door".to_string()), "one at a time");
    let l = h.record();
    assert!(action_of(&l, "Stop using Front door for Browser calls").is_some());
    assert!(action_of(&l, "Use Laptop camera for Browser calls").is_some());
    tap(&mut h, "Stop using Front door for Browser calls");
    assert_eq!(m.browser_camera(), None);
    let a = m.audited();
    assert_eq!(a[0], ("cameras.webrtc".to_string(), "browser_calls: Laptop camera".to_string()));
    assert_eq!(a.len(), 3, "{a:?}");
}

#[test]
fn the_share_switch_and_the_always_choice_toggle_per_camera_and_a_refusal_is_shown_and_not_audited() {
    let (m, mut h) = page();
    tap(&mut h, "Share Laptop camera as live stream");
    assert!(said(&h).1.contains("Stream sender not built yet"), "{:?}", said(&h));
    assert!(m.shared().contains(&"web".to_string()));
    assert!(action_of(&h.record(), "Stop sharing Laptop camera").is_some(), "the button now stops it");
    tap(&mut h, "Always allow Laptop camera");
    assert!(m.always().contains(&"web".to_string()));
    tap(&mut h, "Ask every time for Laptop camera");
    assert!(m.always().is_empty());
    tap(&mut h, "Stop sharing Laptop camera");
    assert!(m.shared().is_empty());
    let n = m.audited().len();
    m.refuse_next("The camera is gone.");
    tap(&mut h, "Use Laptop camera for Browser calls");
    assert_eq!(said(&h), (false, "The camera is gone.".into()));
    assert_eq!(m.audited().len(), n, "a refused change is not audited as done");
    assert_eq!(m.browser_camera(), None);
}

#[test]
fn the_page_has_a_read_tool_and_no_tool_that_changes_a_choice() {
    let mut p = CamWebrtcPanel::new(Box::new(MemCamWebrtc::new()));
    assert!(p.tool_specs().iter().all(|t| t.name == "camera_webrtc_status"), "changing goes through the core's own tool and its card");
    let s = p.run_tool("camera_webrtc_status", "{}").unwrap();
    assert!(s.contains("Laptop camera: off") && s.contains("Engine not built here"), "{s}");
    assert!(p.run_tool("camera_webrtc_set", "{}").is_err());
}

#[test]
fn the_page_draws_at_five_sizes_with_every_button_inside_and_big_enough() {
    for (w, hh) in SIZES {
        let mut h = host(CamWebrtcPanel::new(Box::new(MemCamWebrtc::new())), (w, hh));
        let l = h.record();
        assert!(big_enough(&l), "{w}x{hh}");
        assert!(has_text(&l, "Laptop camera"), "{w}x{hh}");
    }
}
