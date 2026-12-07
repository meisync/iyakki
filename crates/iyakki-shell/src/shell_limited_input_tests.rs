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
