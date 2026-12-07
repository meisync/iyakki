//! KI-3948 (F-SDK-9933): the empty chat's `Try a free model` button did nothing in the Chat app (the view set a flag the app never read). Written before the
//! fix (TDD-RULE). To remove: delete this file and its `mod` line in tests.rs.

use super::*;
use iyakki_ui_sdk::assistant::KEYLESS_GROUP;

fn free_host(keyless: bool) -> (Host<ChatApp>, MemChatDesk) {
    let d = MemChatDesk::new();
    {
        let a = d.assistant_handle();
        let mut a = a.borrow_mut();
        a.no_model_set_up = true;
        if keyless {
            *a = std::mem::take(&mut *a).with_keyless_rows();
            a.no_model_set_up = true;
        }
    }
    (host_over(d.clone(), 800, 700), d)
}

#[test]
fn the_first_screen_button_opens_the_chooser_at_the_free_group_and_sends_nothing() {
    let (mut h, d) = free_host(true);
    assert!(shows(&mut h, "No model is set up yet"), "{:?}", h.record().texts());
    tap(&mut h, "Try a free model");
    assert_eq!(h.app.chooser_open(), Some(true), "the click must open the chooser");
    assert!(shows(&mut h, "Kilo AI Gateway"), "the free group is open: {:?}", h.record().texts());
    assert!(shows(&mut h, KEYLESS_GROUP));
    assert_eq!(d.choice().0, None, "nothing was chosen");
}

#[test]
fn with_no_free_model_listed_there_is_no_dead_button() {
    let (mut h, _d) = free_host(false);
    assert!(!has(&mut h, "Try a free model"), "no free row: no button that could do nothing");
}

#[test]
fn if_the_free_group_is_gone_when_clicked_the_app_says_so_in_words() {
    let (mut h, _d) = free_host(false);
    let _ = h.record();
    h.app.open_free_group();
    let t = h.record().texts().join(" | ");
    assert!(t.contains("No free model is offered"), "never silent: {t}");
}
