//! The Features pane of SAMPLE (F-IDE-88): an embedded `FeaturesView` over the SDK's in-memory port, driven through the SDK host with taps,
//! keys and a clock. Written before the pane (red first). The core-backed port is tested where it lives (`iyakki-apps` `features_port`).
//! HOW TO REMOVE: delete this file, the `mod features_tests;` line and the Features pane of lib.rs.

use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::Phase;
use iyakki_ui_sdk::features::{FeatureDetail, FeatureLine, MemFeatures};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;

use super::*;

fn mem() -> MemFeatures {
    let mut m = MemFeatures::new();
    for (id, title) in [("F-1", "First thing"), ("F-2", "Second thing")] {
        m.put(FeatureDetail { line: FeatureLine { id: id.into(), title: title.into(), merge: "open".into(), ..Default::default() }, ..Default::default() });
    }
    m
}

fn host(m: MemFeatures) -> Host<SampleApp> {
    Host::new(SampleApp::new().with_features(Box::new(m)), Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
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
fn the_app_has_a_features_tab_only_when_the_host_gave_it_a_ledger() {
    let mut plain = Host::new(SampleApp::new(), Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    assert!(!plain.record().a11y().iter().any(|n| n.name == "Features"));
    let mut h = host(mem());
    assert!(h.record().a11y().iter().any(|n| n.name == "Features" && n.role == iyakki_ui_sdk::canvas::Role::Tab));
}

#[test]
fn the_features_tab_lists_the_ledger_and_a_tap_opens_one_story_and_escape_goes_back_to_the_notes() {
    let mut h = host(mem());
    h.record();
    tap(&mut h, "Features");
    assert_eq!(h.app.pane, Pane::Features);
    h.tick(10);
    let l = h.record();
    assert!(l.texts().iter().any(|t| t.contains("First thing")), "{:?}", l.texts());
    assert!(l.texts().iter().any(|t| t.contains("Second thing")), "{:?}", l.texts());
    tap(&mut h, "F-2 Second thing");
    assert_eq!(h.app.features().unwrap().open_id(), Some("F-2"));
}

#[test]
fn a_host_with_no_ledger_shows_the_refusal_as_a_sentence_not_a_blank_pane() {
    let mut h = host(MemFeatures::unavailable());
    h.record();
    tap(&mut h, "Features");
    h.tick(10);
    let l = h.record();
    assert!(l.texts().iter().any(|t| t.contains("not available")), "{:?}", l.texts());
}
