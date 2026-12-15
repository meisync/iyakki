//! Radio plays in the UI program (KI-1100): a guard against the way it broke. `RadioApi::play` and `play_in` take closures that cannot cross a socket, so the
//! generated proxy (`gen_remote.rs`) stubbed them and Radio did nothing in the UI program (Mac mini 2018, 2026-11-29). They are served by hand
//! (`served_radio.rs`) and listed in `dist/split/rpc-manual.txt`, which keeps the generator from writing the stub again. This test reads those sources, so a
//! regeneration or a merge that loses the hand-written path fails here at once. The real call over a socket is
//! `iyakki-compose::remote_quick_install_real::radio_play_over_the_socket_reaches_the_cores_player_and_needs_a_signed_in_person` (Linux only).

use std::path::PathBuf;

fn read(rel: &str) -> String {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

#[test]
fn the_generator_is_told_the_two_play_calls_are_written_by_hand() {
    let manual = read("../../dist/split/rpc-manual.txt");
    let lines: Vec<&str> = manual.lines().map(|l| l.split('#').next().unwrap_or("").trim()).collect();
    for m in ["RadioApi::play", "RadioApi::play_in"] {
        assert!(lines.contains(&m), "dist/split/rpc-manual.txt must list {m}: without it a regeneration stubs the call and Radio is silent in the UI program");
    }
}

#[test]
fn the_generated_proxy_hands_both_play_calls_to_the_hand_written_functions() {
    let gen = read("src/gen_remote.rs");
    assert!(gen.contains("c_RadioApi_play(self, station, allow, play_cmd)"), "RemoteRadioApi::play must call c_RadioApi_play, not a stub");
    assert!(gen.contains("c_RadioApi_play_in(self, station, allow, play_cmd, around)"), "RemoteRadioApi::play_in must call c_RadioApi_play_in, not a stub");
}

#[test]
fn the_client_really_sends_the_call_and_the_core_checks_the_person_and_plays() {
    let src = read("src/served_radio.rs");
    // the program's end sends the call to the core (a stub would not)
    assert!(src.contains(r#"call::<bool>("RadioApi", s.obj, "play_in""#), "c_RadioApi_play_in must send `play_in` over the socket");
    // the core's end: nobody signed in is refused, the person's own list and play command are used, and the core's own player is started
    assert!(src.contains("s_RadioApi_play_in") && src.contains("nobody is signed in on this connection"), "the core must refuse a connection with nobody signed in");
    assert!(src.contains("t.play_in(&station"), "the core must start its own player with the station");
    assert!(src.contains("radio_person"), "the play command and the saved stations come from the core's own settings, never from the screen");
    // the screen's own closure and play command never cross: the core builds them
    assert!(src.contains("_play_cmd") && src.contains("_allow"), "the screen's closure and play command are dropped, not sent");
}

#[test]
fn the_server_side_dispatches_both_calls() {
    let serve = read("src/gen_serve.rs");
    assert!(serve.contains(r#""play" => crate::served_apps::s_RadioApi_play(t, reg, a)"#), "the core must dispatch `play` to the hand-written s_RadioApi_play");
    assert!(serve.contains(r#""play_in" => crate::served_apps::s_RadioApi_play_in(t, reg, a)"#), "the core must dispatch `play_in` to the hand-written s_RadioApi_play_in");
    // and the names the dispatch uses are the ones served_radio.rs defines
    let hand = read("src/served_radio.rs");
    assert!(hand.contains("pub(crate) fn s_RadioApi_play_in(") && hand.contains("pub(crate) fn s_RadioApi_play("));
}
