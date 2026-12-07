//! What a client device is allowed to ask for: grant, hold, revoke, and what the broker says at its next call.

use super::*;
use iyakki_core_api::broker::{Call, Denial};

fn data(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("iyakki-devperm-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn the_names_map_to_broker_capabilities_and_only_those_can_be_given() {
    assert_eq!(permission_capability("audio.out"), Some("speaker.play"));
    assert_eq!(permission_capability("camera.view"), Some("camera.view"));
    assert_eq!(permission_capability("files.read"), None);
    assert!(DEVICE_PERMISSIONS.iter().all(|(_, c, _)| GRANTABLE.contains(c)) && DEVICE_PERMISSIONS.len() == GRANTABLE.len());
    let d = data("names");
    assert!(grant_device(&d, "dev", "admin", &["files.read"], 1).is_err());
    assert!(revoke_device(&d, "dev", &["files.read"]).is_err());
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn grant_hold_revoke_and_grant_again_take_effect_at_the_next_broker_call() {
    let d = data("cycle");
    let (broker, _log) = crate::accessbroker::local(&d, None);
    let caller = Caller { app: "client".into(), kind: CallerKind::Client { device_id: "dev1".into() }, person: "ann".into(), device: "Phone".into() };
    let call = Call { caller: &caller, capability: "camera.view", unit: Some("usb:video0"), label: "cam" };
    assert!(device_holds(&d, "dev1").is_empty());
    assert_eq!(broker.decide(&call), Err(Denial::NotGranted));
    grant_device(&d, "dev1", "admin", &["camera.view", "speaker.play"], 5).unwrap();
    assert_eq!(device_holds(&d, "dev1"), vec!["speaker.play", "camera.view"]);
    assert_eq!(broker.decide(&call), Ok(()));
    assert_eq!(revoke_device(&d, "dev1", &["camera.view"]).unwrap(), 1);
    assert_eq!(revoke_device(&d, "dev1", &["camera.view"]).unwrap(), 0, "already off");
    assert_eq!(revoke_device(&d, "other", &["camera.view"]).unwrap(), 0, "a device with no book entry");
    assert_eq!(broker.decide(&call), Err(Denial::Revoked), "the same broker refuses at its next call");
    assert_eq!(device_holds(&d, "dev1"), vec!["speaker.play"]);
    grant_device(&d, "dev1", "admin", &["camera.view"], 6).unwrap();
    assert_eq!(broker.decide(&call), Ok(()));
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn on_means_allowed_to_ask_a_hard_ask_still_needs_the_card_every_use() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    struct Count(AtomicUsize);
    impl CardAsk for Count {
        fn ask(&self, _: &Caller, _: &str, _: &str) -> CardAnswer {
            self.0.fetch_add(1, Ordering::SeqCst);
            CardAnswer::Allow
        }
    }
    let d = data("hard");
    let card = Arc::new(Count(AtomicUsize::new(0)));
    let (broker, _log) = crate::accessbroker::local(&d, Some(card.clone()));
    let caller = Caller { app: "client".into(), kind: CallerKind::Client { device_id: "dev1".into() }, person: "ann".into(), device: "Phone".into() };
    grant_device(&d, "dev1", "admin", &["client.camera.offer"], 5).unwrap();
    let call = Call { caller: &caller, capability: "client.camera.offer", unit: None, label: "cam" };
    for _ in 0..3 {
        assert_eq!(broker.decide(&call), Ok(()));
    }
    assert_eq!(card.0.load(Ordering::SeqCst), 3, "asked at every use although the permission is on");
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn a_role_grants_what_it_has_and_takes_the_rest_away_and_the_broker_follows() {
    let d = data("roles");
    let (broker, _log) = crate::accessbroker::local(&d, None);
    let caller = Caller { app: "client".into(), kind: CallerKind::Client { device_id: "dev9".into() }, person: "ann".into(), device: "Phone".into() };
    let cam = Call { caller: &caller, capability: "camera.view", unit: Some("usb:video0"), label: "cam" };
    assert_eq!(role_of(&d, "dev9"), "viewer", "a new device may ask for nothing");
    assert!(apply_role(&d, "dev9", "root", "admin", 1).unwrap_err().contains("not a role"));
    apply_role(&d, "dev9", "full", "admin", 2).unwrap();
    assert_eq!(role_of(&d, "dev9"), "full");
    assert_eq!(broker.decide(&cam), Ok(()));
    apply_role(&d, "dev9", "listener", "admin", 3).unwrap();
    assert_eq!(device_holds(&d, "dev9"), vec!["speaker.play"]);
    assert_eq!(role_of(&d, "dev9"), "listener");
    assert_eq!(broker.decide(&cam), Err(Denial::Revoked), "the next call is refused");
    // one switch set by hand leaves the table: the role is named custom, not guessed
    set_permission(&d, "dev9", "clipboard.client", true, "admin", 4).unwrap();
    assert_eq!(role_of(&d, "dev9"), "presenter");
    set_permission(&d, "dev9", "camera.view", true, "admin", 5).unwrap();
    assert_eq!(role_of(&d, "dev9"), "custom");
    apply_role(&d, "dev9", "viewer", "admin", 6).unwrap();
    assert!(device_holds(&d, "dev9").is_empty());
    assert!(DEVICE_ROLES.iter().all(|r| r.2.iter().all(|c| GRANTABLE.contains(c))));
    let _ = std::fs::remove_dir_all(d);
}

// F-MOB-48: the Mobile view's scopes of a device are kept with the device, apart from its permissions and its role.
#[test]
fn the_mobile_views_scopes_are_kept_per_device_off_by_default_and_no_role_gives_or_takes_one() {
    let d = data("mobile");
    let (broker, _log) = crate::accessbroker::local(&d, None);
    let caller = Caller { app: "client".into(), kind: CallerKind::Client { device_id: "phone1".into() }, person: "ann".into(), device: "Phone".into() };
    let ask = |cap: &'static str| broker.decide(&Call { caller: &caller, capability: cap, unit: None, label: "the Mobile view" });
    // the table: four scopes, each a catalogue capability that is not a device permission and not in any role
    assert_eq!(MOBILE_SCOPES.iter().map(|s| s.0).collect::<Vec<_>>(), ["work.read", "work.answer", "work.control", "work.approve"]);
    assert_eq!(MOBILE_DEFAULT, &["work.read", "work.answer"]);
    assert_eq!(MOBILE_HARD, &["work.control", "work.approve"]);
    for (_, cap, _) in MOBILE_SCOPES {
        assert!(iyakki_core_api::appcaps::lookup(cap).is_some(), "{cap} is in the catalogue");
        assert!(!GRANTABLE.contains(cap) && DEVICE_ROLES.iter().all(|r| !r.2.contains(cap)), "{cap} is not a role's to give");
    }
    // a device nobody gave the Mobile view holds nothing, and the broker says so
    assert!(mobile_scopes(&d, "phone1").is_empty());
    assert_eq!(ask("mobile.work.read"), Err(Denial::NotGranted));
    set_mobile_scopes(&d, "phone1", &[], "admin", 1).unwrap();
    assert!(mobile_scopes(&d, "phone1").is_empty(), "switching off what was never on changes nothing");
    // the switch: read and answer; nothing else
    set_mobile_scopes(&d, "phone1", MOBILE_DEFAULT, "admin", 2).unwrap();
    assert_eq!(mobile_scopes(&d, "phone1"), ["work.read", "work.answer"]);
    assert_eq!((ask("mobile.work.read"), ask("mobile.work.answer")), (Ok(()), Ok(())));
    assert_eq!((ask("mobile.work.control"), ask("mobile.work.approve")), (Err(Denial::NotGranted), Err(Denial::NotGranted)));
    assert!(mobile_scopes(&d, "phone2").is_empty(), "another device is another entry");
    // a word that is not a scope changes nothing
    assert!(set_mobile_scopes(&d, "phone1", &["work.read", "work.everything"], "admin", 3).is_err());
    assert!(set_mobile_scopes(&d, "phone1", &["mobile.work.read"], "admin", 3).is_err(), "the scope word, not the capability");
    assert_eq!(mobile_scopes(&d, "phone1"), ["work.read", "work.answer"]);
    // one more, then fewer: the set is what was said last, and the broker follows at its next call
    set_mobile_scopes(&d, "phone1", &["work.read", "work.answer", "work.control"], "admin", 4).unwrap();
    assert_eq!(ask("mobile.work.control"), Ok(()));
    set_mobile_scopes(&d, "phone1", &["work.read"], "admin", 5).unwrap();
    assert_eq!(mobile_scopes(&d, "phone1"), ["work.read"]);
    assert_eq!((ask("mobile.work.answer"), ask("mobile.work.control")), (Err(Denial::Revoked), Err(Denial::Revoked)));
    // a role and the device's permissions do not touch them, and they do not show as permissions or change the role's name
    apply_role(&d, "phone1", "full", "admin", 6).unwrap();
    assert_eq!(mobile_scopes(&d, "phone1"), ["work.read"]);
    assert_eq!(role_of(&d, "phone1"), "full");
    assert!(device_holds(&d, "phone1").iter().all(|c| !c.starts_with("mobile.")));
    apply_role(&d, "phone1", "viewer", "admin", 7).unwrap();
    assert_eq!(mobile_scopes(&d, "phone1"), ["work.read"]);
    assert_eq!(ask("mobile.work.read"), Ok(()));
    // off: everything is taken away; on again gives the default, not what was held before
    set_mobile_scopes(&d, "phone1", &[], "admin", 8).unwrap();
    assert!(mobile_scopes(&d, "phone1").is_empty());
    assert_eq!(ask("mobile.work.read"), Err(Denial::Revoked));
    set_mobile_scopes(&d, "phone1", MOBILE_DEFAULT, "admin", 9).unwrap();
    assert_eq!(mobile_scopes(&d, "phone1"), ["work.read", "work.answer"]);
    let _ = std::fs::remove_dir_all(d);
}
