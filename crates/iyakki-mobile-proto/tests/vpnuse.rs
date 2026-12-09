use iyakki_mobile_proto::route::Mode;
use iyakki_mobile_proto::vpnuse::{effective_mode, Step, UseMode, Users};

#[test]
fn the_setting_is_read_from_a_word_and_anything_odd_is_off() {
    assert_eq!(UseMode::parse("off"), UseMode::Off);
    assert_eq!(UseMode::parse("when"), UseMode::WhenConnecting);
    assert_eq!(UseMode::parse("always"), UseMode::Always);
    for odd in ["", "ON", "yes", "when ", "always\n", "\u{0}"] {
        assert_eq!(UseMode::parse(odd), UseMode::Off, "{odd:?}");
    }
    for m in [UseMode::Off, UseMode::WhenConnecting, UseMode::Always] {
        assert_eq!(UseMode::parse(m.word()), m);
    }
    assert_eq!(UseMode::default(), UseMode::Off);
}

#[test]
fn the_three_states_have_their_own_words_and_say_what_happens() {
    let l: Vec<&str> = [UseMode::Off, UseMode::WhenConnecting, UseMode::Always].iter().map(|m| m.label()).collect();
    assert_eq!(l, ["Off", "When connecting", "Always on"]);
    assert!(UseMode::Off.help().contains("route setting"));
    assert!(UseMode::WhenConnecting.help().contains("stops after") && UseMode::WhenConnecting.help().contains("another computer"));
    assert!(UseMode::Always.help().contains("app starts") && UseMode::Always.help().contains("until you stop"));
}

#[test]
fn a_connection_with_the_setting_off_never_touches_the_tunnel() {
    let mut u = Users::new();
    assert_eq!(u.acquire("a"), Step::Keep);
    assert_eq!(u.holders(), 0);
    assert_eq!(u.release("a"), Step::Keep);
}

#[test]
fn when_connecting_starts_the_tunnel_for_the_first_connection_and_stops_it_after_the_last() {
    let mut u = Users::new();
    assert_eq!(u.set_mode("a", UseMode::WhenConnecting), Step::Keep, "setting it starts nothing");
    assert_eq!(u.acquire("a"), Step::Start);
    assert_eq!(u.acquire("a"), Step::Keep, "asking again while it starts is no second start");
    assert_eq!(u.tunnel_changed(true), Step::Keep);
    assert_eq!(u.release("a"), Step::Keep, "one of the two connections is still open");
    assert_eq!(u.release("a"), Step::Stop);
    assert_eq!(u.tunnel_changed(false), Step::Keep);
}

#[test]
fn two_computers_share_one_tunnel() {
    let mut u = Users::new();
    u.set_mode("a", UseMode::WhenConnecting);
    u.set_mode("b", UseMode::WhenConnecting);
    assert_eq!(u.acquire("a"), Step::Start);
    u.tunnel_changed(true);
    assert_eq!(u.acquire("b"), Step::Keep, "the tunnel is already on for a");
    assert_eq!(u.holders(), 2);
    assert_eq!(u.release("a"), Step::Keep, "b still needs it");
    assert_eq!(u.release("b"), Step::Stop);
}

#[test]
fn a_computer_that_is_always_on_keeps_the_tunnel_after_every_connection_closed() {
    let mut u = Users::new();
    u.set_mode("a", UseMode::WhenConnecting);
    assert_eq!(u.set_mode("h", UseMode::Always), Step::Start, "switching Always on starts it");
    u.tunnel_changed(true);
    assert_eq!(u.acquire("a"), Step::Keep);
    assert_eq!(u.release("a"), Step::Keep, "h is always on");
    assert_eq!(u.set_mode("h", UseMode::Off), Step::Stop, "and switching it off lets the tunnel go when nobody needs it");
}

#[test]
fn always_on_starts_with_the_app_and_a_forgotten_computer_lets_go() {
    let mut u = Users::new();
    u.set_mode("h", UseMode::Always);
    u.tunnel_changed(true);
    let mut v = Users::new();
    v.load("h", UseMode::Always); // the saved setting read at start; nothing is running yet
    assert_eq!(v.app_started(), Step::Start);
    assert_eq!(u.forget("h"), Step::Stop);
    assert_eq!(u.holders(), 0);
}

#[test]
fn a_tunnel_that_failed_or_was_stopped_by_the_person_is_not_restarted_by_itself() {
    let mut u = Users::new();
    u.set_mode("a", UseMode::WhenConnecting);
    assert_eq!(u.acquire("a"), Step::Start);
    assert_eq!(u.tunnel_changed(false), Step::Keep, "a start that failed is not retried in a loop");
    assert_eq!(u.acquire("a"), Step::Start, "the next connection tries again");
    u.tunnel_changed(true);
    assert_eq!(u.tunnel_changed(false), Step::Keep, "the person pressed Stop: the app obeys");
    assert_eq!(u.release("a"), Step::Keep);
    assert_eq!(u.release("a"), Step::Keep);
}

#[test]
fn a_start_is_made_after_a_stop_when_a_connection_arrived_meanwhile() {
    let mut u = Users::new();
    u.set_mode("a", UseMode::WhenConnecting);
    u.acquire("a");
    u.tunnel_changed(true);
    assert_eq!(u.release("a"), Step::Stop);
    assert_eq!(u.acquire("a"), Step::Keep, "it is stopping; the start waits for it to be down");
    assert_eq!(u.tunnel_changed(false), Step::Start);
}

#[test]
fn odd_calls_never_panic_or_go_below_zero() {
    let mut u = Users::new();
    assert_eq!(u.release("nobody"), Step::Keep);
    assert_eq!(u.forget("nobody"), Step::Keep);
    assert_eq!(u.tunnel_changed(false), Step::Keep);
    assert_eq!(u.tunnel_changed(true), Step::Stop, "a tunnel nobody needs is let go");
    assert_eq!(u.holders(), 0);
}

#[test]
fn the_route_mode_follows_the_computer_setting_over_the_global_one() {
    use Mode::*;
    for per in [UseMode::Off] {
        for g in [Auto, VpnOnly, DirectOnly] {
            assert_eq!(effective_mode(g, per), g, "off changes nothing");
        }
    }
    for per in [UseMode::WhenConnecting, UseMode::Always] {
        assert_eq!(effective_mode(Auto, per), Auto);
        assert_eq!(effective_mode(VpnOnly, per), VpnOnly);
        assert_eq!(effective_mode(DirectOnly, per), VpnOnly, "a computer that asks for the VPN is not reached directly by a global 'directly only'");
    }
}
