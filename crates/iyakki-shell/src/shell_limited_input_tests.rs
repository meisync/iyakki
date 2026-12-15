//! D-CONN-2: input from a session that a resume ticket opened (no password) never answers an approval or power card, as input from a paired computer
//! never does. Everything else it types or clicks works as before, and the person at the screen still answers the card. Written before the code (red).

use super::tests::*;
use super::*;

#[test]
fn a_limited_session_is_dropped_while_a_card_is_open_and_the_card_stays_up_and_says_why() {
    let (mut sh, host) = shell_with_users("lim-power");
    login(&mut sh, "root", "rootpass12");
    sh.fnk.power_card = true;
    for k in ['r', 'o', 'y', 's'] {
        assert!(!sh.handle_limited(&Event::Key(Key::Char(k))), "a key is dropped while a card is up");
    }
    assert!(sh.fnk.power_card, "the card is still up");
    assert!(host.powered_off.lock().unwrap().is_none(), "no restart, no power off");
    assert!(iyakki_shared::clientlink::resume::NO_APPROVALS_SENTENCE.contains("answer them on the computer"), "the words say where to answer");
    // the person's own key still answers it
    sh.handle(&Event::Key(Key::Char('r')));
    assert_eq!(*host.powered_off.lock().unwrap(), Some("reboot".into()));
}

#[test]
fn a_limited_session_types_and_clicks_as_usual_when_no_card_is_open() {
    let (mut sh, _host) = shell_with_users("lim-free");
    login(&mut sh, "root", "rootpass12");
    sh.screen = Screen::Launcher;
    assert!(sh.handle_limited(&Event::Key(Key::Char('p'))), "taken when no card is open");
    assert_eq!(sh.screen_name(), "power", "the key worked: it opened the power card");
    // and now the card is up, the next key (the answer) is dropped
    assert!(!sh.handle_limited(&Event::Key(Key::Char('r'))));
    assert_eq!(sh.screen_name(), "power");
}

// R-2 (D-SECR-2): an ALLOW that a resume-ticket session, a fleet master or a paired computer sent to an in-app approval card is refused where the card
// decides; the shell turns the refusal into one plain sentence on the screen and one audit line (names only), never silently.
#[test]
fn a_refused_allow_on_an_app_card_is_said_on_the_screen_and_audited() {
    let (mut sh, _host) = shell_with_users("lim-allow");
    login(&mut sh, "root", "rootpass12");
    sh.screen = Screen::Launcher;
    let _ = iyakki_apps::card_gate::take_refusals();
    sh.handle_remote(&Event::Tick); // no card, nothing refused, nothing said
    assert!(sh.toast.is_none() || !sh.toast.as_ref().is_some_and(|t| t.0 == iyakki_apps::card_gate::NEEDS_SCREEN));
    assert!(iyakki_core_api::broker::synthetic_input(|| iyakki_apps::card_gate::allow_refusal("chat")).is_some());
    sh.card_refusals_said();
    assert_eq!(sh.toast.as_ref().map(|t| t.0.as_str()), Some(iyakki_apps::card_gate::NEEDS_SCREEN));
    assert!(sh.env.audit.recent(20).iter().any(|l| l.contains("approval.refused") && l.contains("chat card")), "{:?}", sh.env.audit.recent(20));
    assert!(iyakki_apps::card_gate::take_refusals().is_empty(), "taken once");
}
