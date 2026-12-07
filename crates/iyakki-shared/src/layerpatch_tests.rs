use super::*;
use crate::layerrecord::{LayerFile, LayerRecord, PreviousRecord, Range, Ver, Via, SCHEMA};
use std::collections::BTreeMap;

fn full(short: &str) -> String {
    format!("{short}{}", "0".repeat(33))
}

fn rec(layer: &str, commit: &str, profile: &str) -> LayerRecord {
    LayerRecord {
        layer: layer.into(),
        version: "0.1.0-alpha.14".into(),
        commit: commit.into(),
        commit_full: full(commit),
        tree_clean: true,
        profile: profile.into(),
        target: "x86_64-unknown-linux-musl".into(),
        built: 1_764_547_200,
        host_class: "build-amd".into(),
        sha256: format!("{commit:0<64}"),
        provides: BTreeMap::new(),
        requires: BTreeMap::new(),
        via: Via::Image,
        previous: None,
        extra: BTreeMap::new(),
    }
}

fn file(layers: Vec<LayerRecord>) -> LayerFile {
    LayerFile { schema: SCHEMA, layers, extra: BTreeMap::new() }
}

fn device() -> LayerFile {
    let mut core = rec("core", "1a2b3c4", "release");
    core.provides.insert("core-contract".into(), Ver::parse("3").unwrap());
    let mut ui = rec("ui", "1a2b3c4", "release");
    ui.requires.insert("core-contract".into(), Range::parse("3..3").unwrap());
    file(vec![rec("base", "1a2b3c4", "release"), core, ui])
}

fn claim_for(installed: &LayerFile, layer: &str) -> PatchClaim {
    let cur = installed.layers.iter().find(|l| l.layer == layer).unwrap();
    let mut r = cur.clone();
    r.sha256 = "f".repeat(64);
    PatchClaim { record: r, base: Some(PreviousRecord { version: cur.version.clone(), commit: cur.commit_full.clone(), sha256: cur.sha256.clone() }), override_reason: None }
}

#[test]
fn a_patch_built_against_the_record_on_the_device_is_accepted() {
    let d = device();
    assert_eq!(check_patch(Some(&d), &claim_for(&d, "core")), Verdict::Ok);
}

#[test]
fn a_different_base_commit_is_refused_and_the_commit_is_named() {
    let d = device();
    let mut c = claim_for(&d, "core");
    c.base.as_mut().unwrap().commit = full("9f8e7d6");
    let Verdict::Refuse(why) = check_patch(Some(&d), &c) else { panic!("expected a refusal") };
    let all = why.join(" | ");
    assert!(all.contains("commit"), "{all}");
    assert!(all.contains("1a2b3c4") && all.contains("9f8e7d6"), "names both commits: {all}");
}

#[test]
fn a_different_base_hash_alone_is_refused_and_names_the_hash_field() {
    let d = device();
    let mut c = claim_for(&d, "core");
    c.base.as_mut().unwrap().sha256 = "e".repeat(64);
    let Verdict::Refuse(why) = check_patch(Some(&d), &c) else { panic!("expected a refusal") };
    assert!(why.iter().any(|w| w.contains("sha256")), "{why:?}");
}

#[test]
fn a_different_base_version_is_refused_and_names_the_version_field() {
    let d = device();
    let mut c = claim_for(&d, "core");
    c.base.as_mut().unwrap().version = "0.1.0-alpha.12".into();
    let Verdict::Refuse(why) = check_patch(Some(&d), &c) else { panic!("expected a refusal") };
    assert!(why.iter().any(|w| w.contains("version") && w.contains("alpha.12") && w.contains("alpha.14")), "{why:?}");
}

#[test]
fn a_requires_that_the_other_layers_do_not_meet_is_refused_naming_the_provider() {
    let d = device();
    let mut c = claim_for(&d, "core");
    c.record.provides.insert("core-contract".into(), Ver::parse("4").unwrap());
    let Verdict::Refuse(why) = check_patch(Some(&d), &c) else { panic!("expected a refusal") };
    assert!(why.iter().any(|w| w.contains("ui requires core-contract 3..3") && w.contains("core provides 4")), "{why:?}");
}

#[test]
fn a_new_layer_that_requires_something_nobody_provides_is_refused() {
    let d = device();
    let mut c = claim_for(&d, "ui");
    c.record.requires.insert("tile-abi".into(), Range::parse("1..1").unwrap());
    let Verdict::Refuse(why) = check_patch(Some(&d), &c) else { panic!("expected a refusal") };
    assert!(why.iter().any(|w| w.contains("tile-abi") && w.contains("nothing provides")), "{why:?}");
}

#[test]
fn another_profile_or_tree_asks_instead_of_refusing() {
    let d = device();
    let mut c = claim_for(&d, "core");
    c.record.profile = "device".into();
    let Verdict::Ask(why) = check_patch(Some(&d), &c) else { panic!("expected a question") };
    let all = why.join(" | ");
    assert!(all.contains("different profile or tree") && all.contains("may not boot") && all.contains("device"), "{all}");
    let mut c = claim_for(&d, "core");
    c.record.commit_full = full("beefcaf");
    c.record.commit = "beefcaf".into();
    assert!(matches!(check_patch(Some(&d), &c), Verdict::Ask(_)));
}

#[test]
fn an_override_reason_turns_a_question_into_a_pass_that_keeps_the_reason() {
    let d = device();
    let mut c = claim_for(&d, "core");
    c.record.profile = "device".into();
    c.override_reason = Some("testing the device profile on the Lenovo".into());
    match check_patch(Some(&d), &c) {
        Verdict::Overridden { asked, reason } => {
            assert!(asked.join(" ").contains("different profile or tree"));
            assert_eq!(reason, "testing the device profile on the Lenovo");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn an_override_never_turns_a_refusal_into_a_pass() {
    let d = device();
    let mut c = claim_for(&d, "core");
    c.base.as_mut().unwrap().commit = full("9f8e7d6");
    c.override_reason = Some("please".into());
    assert!(matches!(check_patch(Some(&d), &c), Verdict::Refuse(_)));
}

#[test]
fn a_layer_the_device_does_not_have_is_refused_by_name() {
    let d = device();
    let mut c = claim_for(&d, "core");
    c.record.layer = "gpu".into();
    let Verdict::Refuse(why) = check_patch(Some(&d), &c) else { panic!() };
    assert!(why[0].contains("no layer called gpu") && why[0].contains("base, core, ui"), "{why:?}");
}

#[test]
fn a_device_with_no_record_asks_because_the_base_cannot_be_checked() {
    let d = device();
    let c = claim_for(&d, "core");
    let Verdict::Ask(why) = check_patch(None, &c) else { panic!() };
    assert!(why.join(" ").contains("keeps no layer record"));
}

#[test]
fn a_patch_with_no_base_record_asks() {
    let d = device();
    let mut c = claim_for(&d, "core");
    c.base = None;
    let Verdict::Ask(why) = check_patch(Some(&d), &c) else { panic!() };
    assert!(why.join(" ").contains("does not say which record it was built against"));
}

#[test]
fn applying_replaces_the_record_sets_via_and_previous() {
    let d = device();
    let c = claim_for(&d, "core");
    let after = apply_claim(&d, &c, "push-apps-core-a");
    let core = after.layers.iter().find(|l| l.layer == "core").unwrap();
    assert_eq!(core.via, Via::Patch { name: "push-apps-core-a".into() });
    let prev = core.previous.as_ref().expect("the replaced record is kept");
    assert_eq!(prev.commit, full("1a2b3c4"));
    assert_eq!(prev.sha256, d.layers[1].sha256);
    assert_eq!(core.sha256, "f".repeat(64));
    assert_eq!(after.layers.len(), 3);
}

#[test]
fn a_patch_built_against_the_image_is_accepted_over_an_earlier_patch_of_the_same_layer() {
    let image = device();
    let first = claim_for(&image, "core");
    let installed = apply_claim(&image, &first, "push-apps-core-a");
    // the second push is built against the image again (the build host does not know about the first push)
    let second = claim_for(&image, "core");
    assert_eq!(check_patch_with_image(Some(&installed), Some(&image), &second), Verdict::Ok);
    // without the image to compare with, the same claim does not match the record the first push left
    assert!(matches!(check_patch(Some(&installed), &second), Verdict::Refuse(_)));
    // a base that matches neither is named against the image's record
    let mut bad = claim_for(&image, "core");
    bad.base.as_mut().unwrap().commit = full("0ddba11");
    let Verdict::Refuse(why) = check_patch_with_image(Some(&installed), Some(&image), &bad) else { panic!() };
    assert!(why.join(" ").contains("1a2b3c4"), "{why:?}");
}
