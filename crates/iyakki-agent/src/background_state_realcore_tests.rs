//! F-SDK-9979 over the REAL core: the state a background app hands over (`state:` text under its marked id `bg-<id>`) is kept by the core with the list of
//! open apps in the live record on the private root of the test, comes back through a restarted handle after a hand-over (the live restart) and is dropped
//! where the core's rules say so (an id that is not in the list, a text with a control character or over 512 bytes). The test's own clock and boot id.

use crate::testfix::Real;
use iyakki_core_api::SessionResume;

fn keys() -> Vec<(String, String, [u8; 32])> {
    vec![("alice".to_string(), "user".to_string(), [1u8; 32])]
}

#[test]
fn the_state_of_a_background_app_is_kept_by_the_real_core_and_comes_back_after_a_hand_over() {
    iyakki_testkit::run("bg-state-real", |cx| {
        let fx = iyakki_testkit::fixture::boot::<Real>(cx);
        let core = &fx.core.core;
        core.remember("alice");
        cx.clock().advance(std::time::Duration::from_secs(3));
        core.remember_apps(&["bg-calendar".to_string(), "bg-files".to_string(), "chat".to_string()]);
        core.remember_items(&[
            ("bg-calendar".to_string(), "state:day=2026-12-15;page=month".to_string()),
            ("bg-files".to_string(), "state:place=own;dir=Documents".to_string()),
            ("bg-radio".to_string(), "state:station=jazz".to_string()),            // not in the list of open apps
            ("chat".to_string(), "state:with\ncontrol".to_string()),               // a control character
            ("bg-browser".to_string(), format!("state:{}", "x".repeat(600))),      // not in the list, and too long
        ]);
        cx.clock().advance(std::time::Duration::from_secs(2));
        assert_eq!(crate::livekeys::hand_over_sessions_in(&fx.core.resume, &keys(), cx.clock().now_unix()), vec!["alice".to_string()]);
        let again = fx.core.restarted_handle();
        assert_eq!(again.apps(), vec!["bg-calendar".to_string(), "bg-files".to_string(), "chat".to_string()], "the list keeps the marked ids");
        let items = again.items();
        assert_eq!(
            items,
            vec![("bg-calendar".to_string(), "state:day=2026-12-15;page=month".to_string()), ("bg-files".to_string(), "state:place=own;dir=Documents".to_string())],
            "only the state of apps in the list, plain text, comes back"
        );
        // a too long text for an app that IS in the list is dropped too, and the record on disk holds no more than the core kept
        again.remember_items(&[("bg-calendar".to_string(), format!("state:{}", "y".repeat(513)))]);
        assert!(again.items().is_empty(), "a text over the limit replaces the old one with nothing, it never half-fits");
        // the sign-out forgets the state with the record
        again.forget();
        assert!(again.items().is_empty() && again.apps().is_empty());
    });
}
