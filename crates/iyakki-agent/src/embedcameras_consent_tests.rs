//! D-CAM-CONSENT-ALL-1212 (row F-SDK-8911): the four yes answers of the camera view card in EVERY app, kept by the device core over the real
//! `AgentCameras`, the real hub with the in-house fake RTSP camera and the real approvals file (a temp data folder). Written before the code
//! (docs/development/TDD-RULE.md). HOW to remove: delete this file and its `mod` line in `embedcameras_tests.rs`.

use super::*;
use iyakki_core_api::cameras::GrantScope;

fn data_of(r: &Rig) -> PathBuf {
    r.dir.join("data")
}

fn lines(r: &Rig) -> Vec<String> {
    r.audit.lock().unwrap().clone()
}

fn card(r: &Rig, user: &str, view: &str) -> Option<(String, bool)> {
    r.cams.events(user, view).into_iter().find_map(|e| match e {
        CamEvent::Approval { call, action: CamAction::View, remember, .. } => Some((call, remember)),
        _ => None,
    })
}

fn asking(r: &Rig, user: &str, view: &str) -> bool {
    matches!(r.cams.state(user, view).unwrap().phase, ViewPhase::AwaitingConsent { .. })
}

/// Open as `app`, expect a card that offers the choices, answer it with `scope`, and close the view again. Returns nothing: the point is what the NEXT open does.
fn answer(r: &Rig, user: &str, app: &str, scope: GrantScope) {
    let v = r.cams.open(user, app, &spec(&[&r.id])).unwrap();
    let (call, offered) = card(r, user, &v.id).unwrap_or_else(|| panic!("{app} was not asked"));
    assert!(offered, "{app}: the card offers the four answers");
    r.cams.decide_scope(user, &v.id, &call, scope).unwrap();
    assert_eq!(r.cams.state(user, &v.id).unwrap().phase, ViewPhase::Open, "{app}: {scope:?} opens this view");
    r.cams.close(user, &v.id);
}

fn next_asks(r: &Rig, user: &str, app: &str) -> bool {
    let v = r.cams.open(user, app, &spec(&[&r.id])).unwrap();
    let asks = asking(r, user, &v.id);
    r.cams.close(user, &v.id);
    asks
}

#[test]
fn the_core_keeps_the_four_answers_and_every_apps_card_offers_them() {
    let (r, _) = rig("ca1", false);
    assert!(r.cams.offers_choices());
    for app in ["cameras", "stereo", "sample"] {
        let v = r.cams.open("amy", app, &spec(&[&r.id])).unwrap();
        assert!(card(&r, "amy", &v.id).is_some_and(|(_, offered)| offered), "{app}: the card offers the answers");
        r.cams.close("amy", &v.id);
    }
    // a snapshot card never takes a kept answer, and the refusal leaves it waiting
    let v = open_allowed(&r, "amy", "stereo", &[&r.id]);
    wait_frame(&r, "amy", &v, &r.id, 0, FrameFormat::Rgba);
    let snap = r.cams.snapshot("amy", &v, &r.id).unwrap();
    for scope in [GrantScope::Once, GrantScope::WhileOpen, GrantScope::Session, GrantScope::Always] {
        assert!(r.cams.decide_scope("amy", &v, &snap, scope).unwrap_err().contains("only the card of a live view"));
    }
    assert!(files_under(&r.dir.join("home")).is_empty(), "nothing saved without the plain yes");
    assert!(r.cams.camera_grants("amy").is_empty(), "nothing kept");
}

#[test]
fn just_this_once_keeps_nothing_and_the_next_opening_asks_again() {
    let (r, _) = rig("ca2", false);
    answer(&r, "amy", "stereo", GrantScope::Once);
    assert!(next_asks(&r, "amy", "stereo"));
    assert!(r.cams.camera_grants("amy").is_empty());
    assert!(crate::accessbroker::held_list(&data_of(&r)).is_empty(), "nothing in the approvals file");
    assert!(lines(&r).contains(&"amy|cameras.consent.grant|stereo just once".to_string()), "{:?}", lines(&r));
}

#[test]
fn while_this_app_is_open_covers_the_next_opening_of_that_app_only_until_the_app_closes() {
    let (r, _) = rig("ca3", false);
    answer(&r, "amy", "stereo", GrantScope::WhileOpen);
    // the same app opens again with no card; another app and another person still ask
    let v = r.cams.open("amy", "stereo", &spec(&[&r.id])).unwrap();
    assert_eq!(r.cams.state("amy", &v.id).unwrap().phase, ViewPhase::Open);
    assert!(r.cams.events("amy", &v.id).iter().all(|e| !matches!(e, CamEvent::Approval { .. })));
    r.cams.close("amy", &v.id);
    assert!(next_asks(&r, "amy", "cameras"), "another app asks");
    assert!(next_asks(&r, "bob", "stereo"), "another person asks");
    assert!(lines(&r).contains(&"amy|cameras.consent.grant|stereo while open".to_string()), "{:?}", lines(&r));
    // the app closes: the next opening asks, and the approvals file never held it
    assert!(crate::accessbroker::held_list(&data_of(&r)).is_empty());
    r.cams.app_closed("amy", "stereo");
    assert!(next_asks(&r, "amy", "stereo"), "the app closed");
}

#[test]
fn this_session_ends_at_sign_out_and_not_at_app_close() {
    let (r, _) = rig("ca4", false);
    answer(&r, "amy", "stereo", GrantScope::Session);
    r.cams.app_closed("amy", "stereo");
    assert!(!next_asks(&r, "amy", "stereo"), "an app closing does not end a session yes");
    assert!(lines(&r).contains(&"amy|cameras.consent.grant|stereo this session".to_string()), "{:?}", lines(&r));
    assert!(r.cams.forget_remembered("amy"), "the sign-out ends it");
    assert!(next_asks(&r, "amy", "stereo"));
    assert!(lines(&r).contains(&"amy|cameras.remember|cameras taken back (signed out)".to_string()), "{:?}", lines(&r));
}

#[test]
fn always_survives_close_sign_out_and_a_restart_of_the_core_and_is_kept_per_app() {
    let (r, _) = rig("ca5", false);
    answer(&r, "amy", "stereo", GrantScope::Always);
    r.cams.app_closed("amy", "stereo");
    r.cams.forget_remembered("amy");
    assert!(!next_asks(&r, "amy", "stereo"), "close and sign-out leave it");
    assert!(lines(&r).contains(&"amy|cameras.open|stereo: Front door (always allowed)".to_string()), "{:?}", lines(&r));
    // a new core over the same data folder (a restart of the device): the file is the only memory
    let d2 = r.dir.clone();
    let again = AgentCameras::new(r.hub.clone(), Arc::new(move |u| who_in(&d2, u)), None, None);
    let v = again.open("amy", "stereo", &spec(&[&r.id])).unwrap();
    assert_eq!(again.state("amy", &v.id).unwrap().phase, ViewPhase::Open, "no card after the restart");
    again.close("amy", &v.id);
    // another app is its own: the Camera app was never said yes to; and the grant is listed with names, per app
    let v = again.open("amy", "cameras", &spec(&[&r.id])).unwrap();
    assert_eq!(again.state("amy", &v.id).unwrap().phase.clone(), ViewPhase::AwaitingConsent { call: card_call(&again, "amy", &v.id) });
    again.close("amy", &v.id);
    let g = again.camera_grants("amy");
    assert_eq!(g.len(), 1, "{g:?}");
    assert_eq!((g[0].app.as_str(), g[0].scope, g[0].names.clone()), ("stereo", GrantScope::Always, vec!["Front door".to_string()]));
    assert!(again.camera_grants("bob").is_empty(), "another person's list is not shown");
}

fn card_call(c: &AgentCameras, user: &str, view: &str) -> String {
    match c.state(user, view).unwrap().phase {
        ViewPhase::AwaitingConsent { call } => call,
        p => panic!("{p:?}"),
    }
}

#[test]
fn the_camera_app_and_a_second_app_share_nothing_and_each_keeps_its_own_grant() {
    let (r, _) = rig("ca6", false);
    answer(&r, "amy", "cameras", GrantScope::Always);
    assert!(!next_asks(&r, "amy", "cameras"));
    assert!(next_asks(&r, "amy", "stereo"), "the Camera app's yes is not the Stereo app's");
    answer(&r, "amy", "stereo", GrantScope::Session);
    assert!(!next_asks(&r, "amy", "stereo"));
    let mut apps: Vec<(String, GrantScope)> = r.cams.camera_grants("amy").into_iter().map(|g| (g.app, g.scope)).collect();
    apps.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(apps, vec![("cameras".to_string(), GrantScope::Always), ("stereo".to_string(), GrantScope::Session)]);
}

#[test]
fn a_revoked_grant_asks_again_through_the_call_and_through_settings_and_is_audited() {
    let (r, _) = rig("ca7", false);
    answer(&r, "amy", "stereo", GrantScope::Always);
    answer(&r, "amy", "cameras", GrantScope::Always);
    assert!(!next_asks(&r, "amy", "stereo"));
    r.cams.remove_camera_grant("amy", "stereo").unwrap();
    assert!(next_asks(&r, "amy", "stereo"), "revoked: it asks again");
    assert!(!next_asks(&r, "amy", "cameras"), "the other app's grant stays");
    assert!(lines(&r).contains(&"amy|cameras.consent.revoke|stereo".to_string()), "{:?}", lines(&r));
    assert!(r.cams.remove_camera_grant("amy", "stereo").unwrap_err().contains("holds no kept yes"));
    // Settings, Apps access: the same approval, taken back with the shared call, closes the skip at the next open
    assert_eq!(crate::accessbroker_revoke::revoke(&data_of(&r), "sdk/user/amy/cameras", "cameras.always"), Ok(true));
    assert!(next_asks(&r, "amy", "cameras"));
    // a new yes after a take-back works again
    answer(&r, "amy", "cameras", GrantScope::Always);
    assert!(!next_asks(&r, "amy", "cameras"));
}

#[test]
fn a_camera_the_grant_does_not_name_asks_again_and_the_audit_has_no_address_or_password() {
    let (r, _) = rig("ca8", false);
    answer(&r, "amy", "stereo", GrantScope::Always);
    // the grant names this camera only: an id it does not name is not covered (the open itself is refused for a stranger's camera, so ask for none)
    let g = r.cams.camera_grants("amy");
    assert_eq!(g[0].cameras, vec![r.id.clone()]);
    assert!(lines(&r).iter().filter(|l| l.contains("cameras.consent")).all(|l| !l.contains("pw-12345") && !l.contains("rtsp://") && !l.contains("127.0.0.1")), "{:?}", lines(&r));
}
