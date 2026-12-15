//! The remembered live-view yes (owner decision 2026-12-03 night, row F-SDK-9980), over the real `AgentCameras` and the real hub with the in-house
//! fake RTSP camera on the loopback address (the rig of `embedcameras_tests.rs`). Written before the code (docs/development/TDD-RULE.md).
//! WHAT: a yes with "Allow and remember until I sign out" is kept in the core's approvals file for the person and the Cameras app; the next
//! open skips the card. WHY: the owner asked why the card comes at every open. HOW to remove: delete this file and its `mod` line.

use super::*;

/// The core's data folder of the rig (where the approvals file lives).
fn data_of(r: &Rig) -> PathBuf {
    r.dir.join("data")
}

/// The card of the whole view that `open` queued, as (call, whether it offers to remember).
fn view_card_of(r: &Rig, user: &str, view: &str) -> Option<(String, bool)> {
    r.cams.events(user, view).into_iter().find_map(|e| match e {
        CamEvent::Approval { call, action: CamAction::View, remember, .. } => Some((call, remember)),
        _ => None,
    })
}

/// Open as `app` and say "Allow and remember until I sign out".
fn open_and_remember(r: &Rig, user: &str, app: &str) -> String {
    let v = r.cams.open(user, app, &spec(&[&r.id])).unwrap();
    let (call, offered) = view_card_of(r, user, &v.id).expect("the first open asks");
    assert!(offered, "the card offers the second choice");
    r.cams.decide_remember(user, &v.id, &call).unwrap();
    v.id
}

fn audit_lines(r: &Rig) -> Vec<String> {
    r.audit.lock().unwrap().clone()
}

fn awaiting(r: &Rig, user: &str, view: &str) -> bool {
    matches!(r.cams.state(user, view).unwrap().phase, ViewPhase::AwaitingConsent { .. })
}

#[test]
fn the_first_open_asks_and_offers_to_remember_only_to_the_cameras_app_and_a_remembered_yes_is_kept_in_the_approvals_and_audited() {
    let (r, _) = rig("rem1", false);
    // D-CAM-CONSENT-ALL-1212: another app's card offers the answers too, and its yes is its own: it never makes the Cameras app's
    let v = r.cams.open("amy", "sample", &spec(&[&r.id])).unwrap();
    let (call, offered) = view_card_of(&r, "amy", &v.id).unwrap();
    assert!(offered, "the card of another app offers the answers");
    r.cams.decide_remember("amy", &v.id, &call).unwrap();
    assert!(crate::accessbroker::held_list(&data_of(&r)).iter().all(|h| h.installation != "sdk/user/amy/cameras"), "the Cameras app holds nothing");
    r.cams.close("amy", &v.id);
    r.cams.forget_remembered("amy");
    // the Cameras app: the card offers it, a yes with it opens the view and keeps one approval
    let view = open_and_remember(&r, "amy", "cameras");
    assert!(r.cams.state("amy", &view).unwrap().indicator, "the view is open and the sign is on");
    let held = crate::accessbroker::held_list(&data_of(&r));
    let h = held.iter().find(|h| h.installation == "sdk/user/amy/cameras").expect("one approval of the person and the app");
    assert_eq!((h.app.as_str(), h.who.as_str(), h.holds.clone()), ("cameras", "amy", vec!["cameras.view".to_string()]));
    assert_eq!(h.lines.get("cameras.view").map(String::as_str), Some("see live pictures of your cameras until you sign out"));
    let a = audit_lines(&r);
    assert!(a.contains(&"amy|cameras.consent|cameras allowed".to_string()), "{a:?}");
    assert!(a.contains(&"amy|cameras.remember|cameras made".to_string()), "{a:?}");
}

#[test]
fn a_remembered_yes_opens_at_once_without_a_card_and_says_so_in_the_audit_and_a_take_back_closes_the_next_open() {
    let (r, _) = rig("rem2", false);
    let first = open_and_remember(&r, "amy", "cameras");
    r.cams.close("amy", &first);
    // the next open: no card, the view is Open at once, the line names the grant
    let v = r.cams.open("amy", "cameras", &spec(&[&r.id])).unwrap();
    let st = r.cams.state("amy", &v.id).unwrap();
    assert_eq!(st.phase, ViewPhase::Open);
    assert!(st.indicator, "the red sign stays whenever a camera is open");
    assert!(r.cams.events("amy", &v.id).iter().all(|e| !matches!(e, CamEvent::Approval { .. })), "no card");
    assert!(audit_lines(&r).contains(&"amy|cameras.open|cameras: Front door (remembered yes)".to_string()), "{:?}", audit_lines(&r));
    wait_frame(&r, "amy", &v.id, &r.id, 0, FrameFormat::Rgba);
    r.cams.close("amy", &v.id);
    // Settings, Apps access (and the chat tool) take it back with this call: the very next open asks again
    assert_eq!(crate::accessbroker_revoke::revoke(&data_of(&r), "sdk/user/amy/cameras", "cameras.view"), Ok(true));
    let v2 = r.cams.open("amy", "cameras", &spec(&[&r.id])).unwrap();
    assert!(awaiting(&r, "amy", &v2.id), "the take-back closes the skip");
    assert!(view_card_of(&r, "amy", &v2.id).is_some(), "the card is back");
    r.cams.close("amy", &v2.id);
    // a new yes after a take-back works and is remembered again
    let v3 = open_and_remember(&r, "amy", "cameras");
    r.cams.close("amy", &v3);
    let v4 = r.cams.open("amy", "cameras", &spec(&[&r.id])).unwrap();
    assert_eq!(r.cams.state("amy", &v4.id).unwrap().phase, ViewPhase::Open);
}

#[test]
fn a_sign_out_forgets_the_yes_and_audits_it_and_a_time_limit_of_settings_ends_it() {
    let (r, _) = rig("rem3", false);
    let first = open_and_remember(&r, "amy", "cameras");
    r.cams.close("amy", &first);
    assert!(r.cams.forget_remembered("amy"), "there was a yes to forget");
    assert!(!r.cams.forget_remembered("amy"), "nothing left the second time");
    assert!(audit_lines(&r).contains(&"amy|cameras.remember|cameras taken back (signed out)".to_string()), "{:?}", audit_lines(&r));
    let v = r.cams.open("amy", "cameras", &spec(&[&r.id])).unwrap();
    assert!(awaiting(&r, "amy", &v.id), "after the sign-out the first open asks again");
    r.cams.close("amy", &v.id);
    // an end time set in Settings (the 'Time limit' button) ends it too
    let again = open_and_remember(&r, "amy", "cameras");
    r.cams.close("amy", &again);
    assert_eq!(crate::accessbroker_revoke::limit(&data_of(&r), "sdk/user/amy/cameras", "cameras.view", Some(1), 1), Ok(true), "an end time long past");
    let v = r.cams.open("amy", "cameras", &spec(&[&r.id])).unwrap();
    assert!(awaiting(&r, "amy", &v.id));
}

#[test]
fn a_remembered_yes_covers_no_snapshot_no_other_app_and_no_other_person() {
    let (r, _) = rig("rem4", false);
    let first = open_and_remember(&r, "amy", "cameras");
    wait_frame(&r, "amy", &first, &r.id, 0, FrameFormat::Rgba);
    // a snapshot still asks (every time), and asking to remember on it is refused and does not allow it
    let call = r.cams.snapshot("amy", &first, &r.id).unwrap();
    assert!(r.cams.decide_remember("amy", &first, &call).unwrap_err().contains("only the card of a live view"));
    assert!(files_under(&r.dir.join("home")).is_empty(), "nothing was saved without the person's plain yes");
    r.cams.decide("amy", &first, &call, true).unwrap();
    assert_eq!(files_under(&r.dir.join("home")).len(), 1, "one picture, after the plain yes");
    let call2 = r.cams.snapshot("amy", &first, &r.id).unwrap();
    assert_ne!(call, call2, "the second snapshot asks again");
    r.cams.close("amy", &first);
    // another app asking for the same camera still asks
    let other = r.cams.open("amy", "sample", &spec(&[&r.id])).unwrap();
    assert!(awaiting(&r, "amy", &other.id), "another app asks every time");
    // another person (on the camera's list) asks, and a name that only looks like the app is another app
    let bob = r.cams.open("bob", "cameras", &spec(&[&r.id])).unwrap();
    assert!(awaiting(&r, "bob", &bob.id), "the yes is the person's own");
    let lookalike = r.cams.open("amy", "cameras-2", &spec(&[&r.id])).unwrap();
    assert!(awaiting(&r, "amy", &lookalike.id));
    assert!(audit_lines(&r).iter().filter(|l| l.contains("|cameras.open|") || l.contains("|cameras.remember|") || l.contains("|cameras.consent|")).all(|l| !l.contains("pw-12345") && !l.contains("rtsp://")), "no password or address in the lines of this feature");
}
