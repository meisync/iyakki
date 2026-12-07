//! The Map pane of SAMPLE (F-SDK-9945): an embedded `FeatureMapView` over the SDK's in-memory port, driven through the SDK host with taps and keys.
//! Written before the pane (red first). The core-backed port is tested where it lives (`iyakki-apps` `features_port`).
//! HOW TO REMOVE: delete this file, the `mod featuremap_tests;` line and the Map pane of lib.rs.

use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::Phase;
use iyakki_ui_sdk::features::{FeatureGroup, MemFeatures};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;

use super::*;

fn mem() -> MemFeatures {
    let mut m = MemFeatures::new();
    let g = |group, id: &str, title: &str, w: &[&str]| FeatureGroup { group, id: id.into(), status: "planned".into(), title: title.into(), waits_for: w.iter().map(|s| s.to_string()).collect() };
    m.set_groups(vec![g(1, "F-M-01", "First thing", &[]), g(1, "F-M-02", "Second thing", &["F-M-01 (planned)"]), g(2, "F-M-03", "Alone", &[])]);
    m
}

fn host(m: MemFeatures) -> Host<SampleApp> {
    Host::new(SampleApp::new().with_feature_map(Box::new(m)), Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn centre(l: &DisplayList, name: &str) -> (f32, f32) {
    l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { hit.name.starts_with(name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control named {name}: {:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>()))
}

fn tap(h: &mut Host<SampleApp>, name: &str) {
    let l = h.record();
    let (x, y) = centre(&l, name);
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

#[test]
fn the_app_has_a_map_tab_only_when_the_host_gave_it_a_port() {
    let mut plain = Host::new(SampleApp::new(), Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    assert!(!plain.record().a11y().iter().any(|n| n.name == "Map"));
    let mut h = host(mem());
    assert!(h.record().a11y().iter().any(|n| n.name == "Map" && n.role == iyakki_ui_sdk::canvas::Role::Tab));
}

#[test]
fn the_map_tab_shows_the_groups_a_tap_on_a_row_selects_it_and_escape_goes_back_to_the_notes() {
    let mut h = host(mem());
    h.record();
    tap(&mut h, "Map");
    assert_eq!(h.app.pane, Pane::Map);
    h.tick(10);
    let l = h.record();
    assert!(l.texts().iter().any(|t| t.contains("Group 1 (2 rows)")), "{:?}", l.texts());
    assert!(l.texts().iter().any(|t| t.contains("F-M-03")), "{:?}", l.texts());
    assert!(h.app.feature_map().unwrap().cursor_to("F-M-02"));
    h.event(&UiEvent::Key(UiKey::Enter));
    assert_eq!(h.app.feature_map().unwrap().selected().as_deref(), Some("F-M-02"));
    h.event(&UiEvent::Key(UiKey::Esc));
    assert_eq!(h.app.pane, Pane::Notes);
}

#[test]
fn a_host_with_no_feature_file_shows_the_sentence_not_a_blank_pane() {
    let mut h = host(MemFeatures::unavailable());
    h.record();
    tap(&mut h, "Map");
    h.tick(10);
    let l = h.record();
    assert!(l.texts().iter().any(|t| t.contains("not available")), "{:?}", l.texts());
}
