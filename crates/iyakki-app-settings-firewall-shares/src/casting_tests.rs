//! The Shared folders panel's QR code, package drop and casting buttons (F-SDK-403) over the in-memory port: each casting call is one call to the port,
//! its answer is read on the heartbeat, every call is audited as `media.cast`, and a page without a media server offers no casting.

use super::ports::*;
use super::shares::*;
use super::tests::*;
use iyakki_ui_sdk::event::UiEvent;
use iyakki_ui_sdk::host::Host;

type H = Host<Wrap<SharesPanel>>;

fn fixture() -> (MemShares, H) {
    let mem = MemShares::default();
    let mut h = host(SharesPanel::new(Box::new(mem.clone())), 1280, 1400);
    h.record();
    (mem, h)
}

fn audits(mem: &MemShares, action: &str) -> Vec<String> {
    mem.audit_lines().into_iter().filter(|a| a.0 == action).map(|a| a.1).collect()
}

fn msg(h: &H) -> String {
    h.app.0.message().map(|m| m.0.to_string()).unwrap_or_default()
}

fn media_on(mem: &MemShares) {
    let mut p = mem.clone();
    let mut d = ShareDraft::new("/home/person/music");
    d.name = "music".into();
    p.create(&d).unwrap();
    p.media_set(true).unwrap();
}

fn beat(h: &mut H) {
    h.record();
    h.event(&UiEvent::Tick);
    h.record();
}

#[test]
fn casting_is_offered_only_while_the_media_server_is_on_and_the_player_buttons_only_after_players_are_found() {
    let (mem, mut h) = fixture();
    let l = h.record();
    assert!(!has_hit(&l, "Find players"), "no media server, no casting");
    assert!(has_hit(&l, "Receive a package") && has_hit(&l, "Media server"), "the page-level rows are there with no share");
    media_on(&mem);
    mem.set_players(&["Living room TV", "Kitchen speaker"]);
    let l = h.record();
    assert!(has_hit(&l, "Find players") && !has_hit(&l, "Pause / resume"));
    tap(&mut h, "Find players");
    beat(&mut h);
    let l = h.record();
    assert!(msg(&h).contains("Found 2 player(s): Living room TV, Kitchen speaker"), "{}", msg(&h));
    assert!(has_hit(&l, "Pause / resume") && has_hit(&l, "Back 30 s") && has_hit(&l, "Forward 30 s") && has_hit(&l, "Cast progress") && has_hit(&l, "Stop cast"));
    assert_eq!(audits(&mem, "media.cast"), vec!["look for players"]);
    assert_eq!(mem.cast_calls(), vec![CastJob::Find]);
}

#[test]
fn a_player_is_chosen_with_next_player_and_every_button_makes_one_call_that_is_audited() {
    let (mem, mut h) = fixture();
    media_on(&mem);
    mem.set_players(&["TV", "Speaker"]);
    key(&mut h, 'p');
    beat(&mut h);
    key(&mut h, 'l');
    assert!(msg(&h).contains("Player: Speaker"), "{}", msg(&h));
    key(&mut h, 'u');
    beat(&mut h);
    assert!(msg(&h).contains("Paused Speaker"), "{}", msg(&h));
    key(&mut h, 'u');
    beat(&mut h);
    assert!(msg(&h).contains("Resumed Speaker"), "pause and resume take turns: {}", msg(&h));
    key(&mut h, ',');
    beat(&mut h);
    key(&mut h, '.');
    beat(&mut h);
    key(&mut h, 'i');
    beat(&mut h);
    assert!(msg(&h).contains("1:05 of 3:00"), "{}", msg(&h));
    assert!(has_text(&h.record(), "Speaker"), "the page names the player");
    key(&mut h, 'o');
    beat(&mut h);
    assert!(msg(&h).contains("Stopped Speaker"), "{}", msg(&h));
    let calls = mem.cast_calls();
    assert_eq!(
        calls,
        vec![
            CastJob::Find,
            CastJob::Pause { player: "Speaker".into() },
            CastJob::Resume { player: "Speaker".into() },
            CastJob::Jump { player: "Speaker".into(), secs: -30 },
            CastJob::Jump { player: "Speaker".into(), secs: 30 },
            CastJob::Progress { player: "Speaker".into() },
            CastJob::Stop { player: "Speaker".into() },
        ]
    );
    assert_eq!(audits(&mem, "media.cast").len(), 7);
}

#[test]
fn playing_asks_for_the_player_and_the_item_first_and_a_busy_player_is_waited_for() {
    let (mem, mut h) = fixture();
    media_on(&mem);
    key(&mut h, 'g');
    assert!(msg(&h).contains("Find players first"), "{}", msg(&h));
    mem.set_players(&["TV"]);
    key(&mut h, 'p');
    beat(&mut h);
    key(&mut h, 'g');
    assert!(h.app.0.has_dialog() && has_text(&h.record(), "Play on a player"));
    tap(&mut h, "Save");
    beat(&mut h);
    assert!(msg(&h).contains("Holiday video is playing on TV") || msg(&h).contains("a1 is playing on TV"), "{}", msg(&h));
    assert_eq!(mem.cast_calls().last(), Some(&CastJob::Play { player: "TV".into(), item: "a1".into() }));
    // a call that has not answered yet blocks the next button
    key(&mut h, 'i');
    key(&mut h, 'o');
    assert!(msg(&h).contains("Wait until"), "{}", msg(&h));
}

#[test]
fn no_player_on_the_network_is_said_in_words() {
    let (mem, mut h) = fixture();
    media_on(&mem);
    key(&mut h, 'p');
    beat(&mut h);
    assert!(msg(&h).contains("No player answered"), "{}", msg(&h));
    assert!(h.app.0.message().is_some_and(|m| !m.1));
}

#[test]
fn a_package_drop_is_for_administrators_copies_its_command_and_is_audited() {
    let (mem, mut h) = fixture();
    mem.set_admin(false);
    key(&mut h, 'r');
    assert!(msg(&h).contains("Only administrators"), "{}", msg(&h));
    assert!(mem.package_open().is_none());
    mem.set_admin(true);
    key(&mut h, 'r');
    assert!(msg(&h).contains("Ready for 10 minutes") && msg(&h).contains("curl -T"), "{}", msg(&h));
    assert!(mem.copied().is_some_and(|c| c.starts_with("curl -T")));
    assert_eq!(audits(&mem, "share.package_drop"), vec!["8095"]);
}

#[test]
fn a_package_drop_the_firewall_blocks_asks_before_it_opens_the_shared_folder_ports() {
    let (mem, mut h) = fixture();
    mem.block_port(8095);
    key(&mut h, 'r');
    assert!(h.app.0.has_dialog() && has_text(&h.record(), "Open the firewall?"));
    tap(&mut h, "Open it");
    assert!(mem.firewall_opened());
}

#[test]
fn the_qr_code_of_the_chosen_share_is_drawn_and_named_and_q_again_hides_it() {
    let (mem, mut h) = fixture();
    key(&mut h, 'q');
    assert!(msg(&h).contains("Choose a share first"), "{}", msg(&h));
    let mut p = mem.clone();
    let mut d = ShareDraft::new("/home/person/photos");
    d.name = "photos".into();
    p.create(&d).unwrap();
    h.record();
    key(&mut h, 'q');
    let l = h.record();
    assert!(has_hit(&l, "QR code of the link"), "{:?}", h.record().texts());
    let (rect, _) = hits(&l).into_iter().find(|(_, hit)| hit.name == "QR code of the link").unwrap();
    assert!(rect.w >= 5.0 && (rect.w - rect.h).abs() < 0.01 && rect.right() <= 1280.0, "{rect:?}");
    key(&mut h, 'q');
    assert!(!has_hit(&h.record(), "QR code of the link"));
}

// ---- the media followers (F-SDK-3700)

#[test]
fn the_players_that_follow_the_media_server_are_listed_under_its_line_and_none_is_said_in_words() {
    let (mem, mut h) = fixture();
    // off: no list
    let l = h.record();
    assert!(!l.texts().iter().any(|t| t.contains("follows") || t.contains("No player follows")), "{:?}", l.texts());
    media_on(&mem);
    beat(&mut h);
    assert!(h.record().texts().iter().any(|t| t.contains("No player follows the server for changes.")));
    mem.set_followers(vec![("192.0.2.5".into(), "ContentDirectory".into(), 1500), ("192.0.2.5".into(), "ConnectionManager".into(), 90), ("192.0.2.9".into(), "ContentDirectory".into(), 61)]);
    beat(&mut h);
    let rec = h.record();
    let t = rec.texts();
    assert!(t.iter().any(|x| x.contains("3 subscription(s) from 2 player(s): 192.0.2.5, 192.0.2.9.")), "{t:?}");
    assert!(t.iter().any(|x| x.contains("192.0.2.5 follows ContentDirectory (25 min left)")), "{t:?}");
    assert!(t.iter().any(|x| x.contains("192.0.2.9 follows ContentDirectory (2 min left)")), "{t:?}");
    // switching the server off takes the list away with it
    let mut p = mem.clone();
    p.media_set(false).unwrap();
    beat(&mut h);
    assert!(!h.record().texts().iter().any(|x| x.contains("follows")));
}

#[test]
fn the_followers_line_says_how_many_players_and_names_at_most_six() {
    assert_eq!(followers_text(&[]), "No player follows the server for changes.");
    let many: Vec<(String, String, i64)> = (1..=8).map(|i| (format!("192.0.2.{i}"), "ContentDirectory".to_string(), 60)).collect();
    let t = followers_text(&many);
    assert!(t.starts_with("8 subscription(s) from 8 player(s): 192.0.2.1,") && t.contains("192.0.2.6") && !t.contains("192.0.2.7"), "{t}");
}
