//! Tests of the Radio app: every test of the old tile ported onto `Host` and the in-memory port, the behaviours of the new list and the filter, the
//! rules every SDK app follows (names, bounds, targets, no machine access), and the golden display lists at three sizes.
//!
//! The ten tests of `iyakki-tile-radio` (`fake_tests.rs`) are ported one by one (the section "the old tile's tests"); the shell's own tests of the
//! old adapter (`iyakki-apps` `apps/radio.rs`, they need the real player, the account's station files and a proxy) stay where they are and are
//! matched by `iyakki-apps` `apps/radio_sdk.rs` for the real port.

use super::*;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::Phase;
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::radio::MemRadio;

fn host(w: u32, h: u32) -> (Host<RadioApp>, MemRadio) {
    let p = MemRadio::new();
    (host_over(p.clone(), w, h), p)
}

fn host_over(p: MemRadio, w: u32, h: u32) -> Host<RadioApp> {
    Host::new(RadioApp::new(Box::new(p)), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn key(h: &mut Host<RadioApp>, k: UiKey) -> Flow {
    h.event(&UiEvent::Key(k))
}

fn ch(h: &mut Host<RadioApp>, c: char) {
    key(h, UiKey::Char(c));
}

fn type_into(h: &mut Host<RadioApp>, text: &str) {
    for c in text.chars() {
        ch(h, c);
    }
}

fn act(h: &mut Host<RadioApp>, a: u32) {
    h.event(&UiEvent::Action(a));
}

/// The heartbeat: the app asks the port again (a search that finished, a stop that ended, a state the test changed).
fn tick(h: &mut Host<RadioApp>) {
    h.event(&UiEvent::Tick);
}

fn size(h: &mut Host<RadioApp>, w: u32, hh: u32) -> DisplayList {
    h.resize(w as f32, hh as f32);
    h.record()
}

fn hit_of<'a>(l: &'a DisplayList, name: &str) -> Option<(&'a Rect, &'a Hit)> {
    l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r, hit)) } else { None })
}

fn center_of(l: &DisplayList, name: &str) -> (f32, f32) {
    let (r, _) = hit_of(l, name).unwrap_or_else(|| panic!("no control named {name}: {:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>()));
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

fn tap(h: &mut Host<RadioApp>, name: &str) {
    let l = h.record();
    let (x, y) = center_of(&l, name);
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

fn names(l: &DisplayList) -> Vec<String> {
    l.a11y().into_iter().map(|n| n.name).collect()
}

fn has(l: &DisplayList, name: &str) -> bool {
    hit_of(l, name).is_some()
}

fn started(p: &MemRadio, prefix: &str) -> bool {
    p.calls().iter().any(|c| c.starts_with(prefix))
}

fn problem() -> CertProblem {
    CertProblem { station: "Hello FM".into(), url: "https://radio.example.org:8002/3".into(), host: "radio.example.org".into(), port: 8002, changed: false, sha256: "ab".repeat(32), subject: "radio.example.org".into(), issuer: "Some CA".into(), not_after: 4_000_000_000, trustable: true, message: "The certificate is not signed by an authority this computer knows.".into() }
}

fn tales() -> Holder {
    Holder { says: "TALES is reading".into(), own_key: Some("tales".into()), outside: None }
}

// ---- the old tile's tests, ported (fake_tests.rs of iyakki-tile-radio) -----------------------------------------------------------------------

#[test]
fn the_keys_play_stop_pause_and_set_the_volume_through_the_port_and_nothing_else() {
    let (mut h, p) = host(1280, 720);
    // language tab 2 has presets; choose the first and play it with Enter
    key(&mut h, UiKey::Right);
    let first = h.app.station_names()[0].clone();
    key(&mut h, UiKey::Enter);
    let calls = p.calls();
    assert!(calls.iter().any(|c| c.starts_with(&format!("play {first} "))), "{calls:?}");
    assert!(calls.iter().any(|c| c.starts_with("audit radio.play ")), "{calls:?}");
    // the audit line names the host only, never the path or a query
    let line = calls.iter().find(|c| c.starts_with("audit radio.play ")).unwrap();
    assert!(!line.contains('/') && !line.contains('?'), "{line}");
    // Space stops a playing station, and starts the chosen one when nothing plays
    ch(&mut h, ' ');
    assert_eq!(p.calls().last().unwrap(), "stop");
    ch(&mut h, ' ');
    assert!(p.calls().last().unwrap().starts_with("play "));
    // pause and carry on
    ch(&mut h, 'p');
    assert_eq!(p.calls().last().unwrap(), "pause");
    ch(&mut h, 'p');
    assert_eq!(p.calls().last().unwrap(), "resume");
    // volume in steps of five, never past either end
    for _ in 0..30 {
        ch(&mut h, '+');
    }
    assert_eq!(p.volume_now(), 100);
    for _ in 0..30 {
        ch(&mut h, '-');
    }
    assert_eq!(p.volume_now(), 0);
    // a tap on the ninth volume bar is 40
    act(&mut h, 208);
    assert_eq!(p.volume_now(), 40);
    // s stops; only these calls reached the port, none of them a path or a program
    ch(&mut h, 's');
    assert!(p.calls().iter().all(|c| ["play ", "audit ", "stop", "pause", "resume", "volume "].iter().any(|k| c.starts_with(k))), "{:?}", p.calls());
}

#[test]
fn a_host_the_account_may_not_reach_is_refused_before_anything_plays_and_the_person_is_told() {
    let (mut h, p) = host(1280, 720);
    key(&mut h, UiKey::Right);
    let host_name = host_of(&h.app.cursor_station().unwrap().url);
    p.deny_host(&host_name);
    key(&mut h, UiKey::Enter);
    assert!(h.app.status_text().unwrap().contains(&host_name) && h.app.status_text().unwrap().contains("may not reach"), "{:?}", h.app.status_text());
    assert!(!started(&p, "play ") && !started(&p, "audit radio.play"), "{:?}", p.calls());
}

#[test]
fn adding_a_station_goes_through_the_port_and_its_refusal_stays_in_the_form() {
    let (mut h, p) = host(1280, 720);
    ch(&mut h, 'n');
    type_into(&mut h, "Jazz FM");
    key(&mut h, UiKey::Tab);
    type_into(&mut h, "https://jazz.example.org/live.mp3");
    p.set_add_error(Some("That address is not allowed."));
    key(&mut h, UiKey::Enter);
    assert_eq!(h.app.mode_name(), "add", "the form stays open with the reason");
    assert_eq!(h.app.form_error(), Some("That address is not allowed."));
    assert!(!started(&p, "add "));
    p.set_add_error(None);
    key(&mut h, UiKey::Enter);
    assert_eq!(h.app.mode_name(), "browse");
    assert_eq!(p.calls().iter().filter(|c| c.starts_with("add ")).count(), 1);
    assert!(p.calls().contains(&"audit radio.add jazz.example.org".to_string()), "{:?}", p.calls());
    assert_eq!(h.app.tab_name(), "My stations");
    assert_eq!(h.app.station_names(), ["Jazz FM"]);
}

#[test]
fn a_removal_asks_first_and_only_y_removes() {
    let p = MemRadio::new();
    p.set_mine(vec![Station::new("One", "https://a.example.org/1"), Station::new("Two", "https://a.example.org/2")]);
    let mut h = host_over(p.clone(), 1280, 720);
    ch(&mut h, 'd');
    assert_eq!(h.app.mode_name(), "confirm");
    ch(&mut h, 'x');
    assert!(!started(&p, "remove "), "any other key is a no");
    ch(&mut h, 'd');
    ch(&mut h, 'y');
    assert_eq!(p.calls().iter().filter(|c| c.starts_with("remove ")).count(), 1);
    assert_eq!(h.app.station_names(), ["Two"]);
    assert!(p.calls().contains(&"audit radio.remove a.example.org".to_string()), "{:?}", p.calls());
}

#[test]
fn a_search_runs_through_the_port_and_its_answer_becomes_the_last_entry() {
    let (mut h, p) = host(1280, 720);
    ch(&mut h, '/');
    type_into(&mut h, "tamil jazz");
    key(&mut h, UiKey::Enter);
    assert_eq!(h.app.mode_name(), "search");
    assert!(p.calls().contains(&"search tamil jazz".to_string()) && p.calls().contains(&"audit radio.search stations".to_string()));
    // nothing yet: still searching
    tick(&mut h);
    assert_eq!(h.app.mode_name(), "search");
    // the answer arrives
    p.answer_search(vec![("A", "https://a.example.org/a"), ("B", "https://b.example.org/b")], Some("No internet: the built-in lists only."));
    tick(&mut h);
    assert_eq!(h.app.mode_name(), "browse");
    assert_eq!(h.app.tab_name(), "Search results");
    assert_eq!(h.app.station_names(), ["A", "B"]);
    let t = h.app.status_text().unwrap();
    assert!(t.contains("2 stations") && t.contains("No internet"), "{t}");
    // a search that is given up
    ch(&mut h, '/');
    type_into(&mut h, "x");
    key(&mut h, UiKey::Enter);
    key(&mut h, UiKey::Esc);
    assert!(h.app.status_text().unwrap().contains("Search stopped"));
    assert!(p.calls().contains(&"search cancel".to_string()), "the directory is told to stop");
}

#[test]
fn a_certificate_is_trusted_only_after_the_person_chooses_trust_and_cancel_is_where_the_dialog_starts() {
    let p = MemRadio::new();
    p.set_mine(vec![Station::new("Hello FM", "https://radio.example.org:8002/3")]);
    let mut h = host_over(p.clone(), 1280, 720);
    p.set_state(RadioState::Failed { station: "Hello FM".into(), why: "certificate".into() });
    p.set_problem(Some(problem()));
    tick(&mut h);
    ch(&mut h, 't');
    assert_eq!(h.app.trust_focus(), Some(0));
    // Enter on the starting button is a no
    key(&mut h, UiKey::Enter);
    assert_eq!(h.app.mode_name(), "browse");
    assert!(!started(&p, "trust "), "{:?}", p.calls());
    assert_eq!(h.app.status_text(), Some("Nothing was trusted."));
    // the other way: move to Trust, confirm
    ch(&mut h, 't');
    key(&mut h, UiKey::Right);
    key(&mut h, UiKey::Enter);
    assert!(p.calls().contains(&"trust Hello FM radio.example.org".to_string()), "{:?}", p.calls());
    assert!(p.calls().iter().any(|c| c.starts_with("audit radio.trust radio.example.org sha256 ")), "{:?}", p.calls());
    assert!(started(&p, "play Hello FM "), "the station starts again after the trust");
    // a station whose certificate cannot work is shown and never trusted
    let mut bad = problem();
    bad.trustable = false;
    p.set_state(RadioState::Failed { station: "Hello FM".into(), why: "certificate".into() });
    p.set_problem(Some(bad));
    tick(&mut h);
    ch(&mut h, 't');
    assert_eq!(h.app.mode_name(), "browse", "no dialog for a certificate that trusting cannot fix");
}

#[test]
fn the_app_draws_in_every_state_at_the_usual_sizes_from_what_the_port_says() {
    let p = MemRadio::new();
    p.set_mine(vec![Station::new("One", "https://a.example.org/1")]);
    let mut h = host_over(p.clone(), 1280, 720);
    let states = [RadioState::Idle, RadioState::Connecting("One".into()), RadioState::Playing { station: "One".into(), title: "A song".into(), kbps: 128 }, RadioState::Failed { station: "One".into(), why: "needs the audio add-on".into() }];
    for st in states {
        p.set_state(st.clone());
        p.set_active(!matches!(st, RadioState::Idle));
        tick(&mut h);
        for (w, hh) in [(360u32, 740u32), (800, 480), (1280, 720), (1920, 1080)] {
            let l = size(&mut h, w, hh);
            assert!(!l.a11y().is_empty());
        }
    }
    // with no add-on in place a failed station that needs it offers the installer
    p.set_addon(false);
    tick(&mut h);
    let l = size(&mut h, 1280, 720);
    assert!(has(&l, "Install audio add-on"), "the Install audio add-on button is there: {:?}", names(&l));
}

#[test]
fn a_player_in_the_way_is_asked_about_first_keep_it_starts_nothing_and_the_audit_names_only_the_kind() {
    let (mut h, p) = host(1280, 720);
    p.set_holder(Some(tales()));
    key(&mut h, UiKey::Right);
    key(&mut h, UiKey::Enter);
    assert_eq!(h.app.mode_name(), "hold");
    assert_eq!(h.app.hold_question().as_deref(), Some("TALES is reading. Stop it so the radio can play?"));
    assert!(!started(&p, "play "), "nothing starts before the answer");
    ch(&mut h, 'n');
    assert_eq!(h.app.mode_name(), "browse");
    assert!(h.app.status_text().unwrap().contains("TALES is reading") && h.app.status_text().unwrap().contains("not started"));
    assert!(!started(&p, "play "));
    assert!(p.calls().contains(&"audit radio.sound.ask own:tales asked".to_string()), "{:?}", p.calls());
    assert!(p.calls().contains(&"audit radio.sound.keep own:tales kept".to_string()), "{:?}", p.calls());
    assert!(p.stops().is_empty());
}

#[test]
fn stop_it_asks_the_port_to_stop_the_holder_then_the_station_starts() {
    let (mut h, p) = host(1280, 720);
    p.set_holder(Some(tales()));
    key(&mut h, UiKey::Right);
    key(&mut h, UiKey::Enter);
    ch(&mut h, 'y');
    assert_eq!(p.stops(), vec!["TALES is reading".to_string()]);
    // the answer is already there: the next heartbeat ends the question and starts the station
    tick(&mut h);
    assert_eq!(h.app.mode_name(), "browse");
    assert!(started(&p, "play "), "{:?}", p.calls());
    assert!(p.calls().contains(&"audit radio.sound.stopped own:tales Stopped.".to_string()), "{:?}", p.calls());
}

#[test]
fn a_stop_that_fails_says_why_and_starts_nothing() {
    let (mut h, p) = host(1280, 720);
    p.set_holder(Some(Holder { says: "mpv is using the sound card".into(), own_key: None, outside: Some((4242, "mpv".into())) }));
    p.set_stop_result(Err("it did not let go".into()));
    key(&mut h, UiKey::Right);
    key(&mut h, UiKey::Enter);
    ch(&mut h, 'y');
    tick(&mut h);
    assert_eq!(h.app.mode_name(), "browse");
    assert!(!started(&p, "play "));
    assert!(h.app.status_text().unwrap().contains("it did not let go"));
    assert!(p.calls().contains(&"audit radio.sound.stopfailed outside:mpv it did not let go".to_string()), "{:?}", p.calls());
}

// ---- the behaviours of the old shell adapter's tests that need no real service (apps/radio.rs), on the fake port ----------------------------

#[test]
fn media_keys_pause_resume_step_through_the_stations_and_stop() {
    let (mut h, p) = host(1280, 720);
    // nothing plays and nothing is paused: PlayPause starts the chosen station
    assert!(h.app.media_key(MediaKey::PlayPause));
    assert!(started(&p, "play Alpha One "));
    assert!(h.app.media_key(MediaKey::PlayPause));
    assert_eq!(p.calls().last().unwrap(), "pause");
    assert!(h.app.media_key(MediaKey::PlayPause));
    assert_eq!(p.calls().last().unwrap(), "resume");
    assert!(h.app.media_key(MediaKey::Next));
    assert!(p.calls().last().unwrap().starts_with("audit radio.play") || p.calls().iter().any(|c| c.starts_with("play Alpha Two ")), "{:?}", p.calls());
    assert!(h.app.media_key(MediaKey::Next));
    assert!(p.calls().iter().rev().any(|c| c.starts_with("play Alpha One ")), "the list wraps");
    assert!(h.app.media_key(MediaKey::Prev));
    assert!(p.calls().iter().rev().any(|c| c.starts_with("play Alpha Two ")), "{:?}", p.calls());
    assert!(h.app.media_key(MediaKey::Stop));
    assert_eq!(p.calls().last().unwrap(), "stop");
    // a question is open: the keys are the question's, not the player's
    p.set_holder(Some(tales()));
    key(&mut h, UiKey::Enter);
    assert_eq!(h.app.mode_name(), "hold");
    assert!(!h.app.media_key(MediaKey::Stop));
}

#[test]
fn the_language_tabs_hold_presets_that_can_be_played_kept_and_stepped_through() {
    let (mut h, p) = host(1280, 720);
    assert_eq!(h.app.tab_name(), "Alpha", "with no station of my own the first language shows");
    assert_eq!(h.app.station_names(), ["Alpha One", "Alpha Two"]);
    // keep the chosen preset in My stations
    ch(&mut h, 'a');
    assert!(p.calls().contains(&"add Alpha One".to_string()) && p.calls().contains(&"audit radio.add alpha.example.org".to_string()), "{:?}", p.calls());
    assert_eq!(h.app.status_text(), Some("Alpha One is in My stations."));
    let l = size(&mut h, 1280, 720);
    let (_, hit) = hit_of(&l, "Alpha One").expect("the row");
    assert!(hit.value.contains("in My stations"), "{:?}", hit.value);
    assert!(!has(&l, "Keep (a)"), "a kept station has no Keep button");
    // the next and previous buttons play from the chosen row and wrap around
    act(&mut h, A_NEXT);
    assert!(started(&p, "play Alpha Two "));
    act(&mut h, A_NEXT);
    assert!(p.calls().iter().rev().any(|c| c.starts_with("play Alpha One ")));
    act(&mut h, A_PREV);
    assert!(p.calls().iter().rev().any(|c| c.starts_with("play Alpha Two ")));
    // the arrow keys go through My stations, the languages and round again
    for _ in 0..2 {
        key(&mut h, UiKey::Right);
    }
    assert_eq!(h.app.tab_name(), "My stations");
    key(&mut h, UiKey::Left);
    assert_eq!(h.app.tab_name(), "Beta");
}

#[test]
fn the_wheel_scrolls_the_stations_and_a_tap_on_a_row_plays_it() {
    let stations: Vec<(String, String)> = (0..40).map(|i| (format!("Station {i:02}"), format!("https://s{i}.example.org/live"))).collect();
    let p = MemRadio::with_languages(vec![Lang { name: "Big".into(), stations }]);
    let mut h = host_over(p.clone(), 800, 480);
    let rows = |l: &DisplayList| l.a11y().into_iter().filter(|n| n.role == Role::ListItem && n.name.starts_with("Station ")).map(|n| n.name).collect::<Vec<_>>();
    let before = rows(&size(&mut h, 800, 480));
    assert_eq!(before[0], "Station 00");
    assert!(before.len() < 10, "the pane holds a few rows only: {before:?}");
    // Wheel(positive) is towards older content, negative scrolls on
    h.event(&UiEvent::Wheel(-3));
    let after = rows(&h.record());
    assert_eq!(after[0], "Station 03", "the wheel moves the list");
    assert!(!started(&p, "play "), "the wheel plays nothing");
    tap(&mut h, &after[0]);
    assert!(started(&p, &format!("play {} ", after[0])), "a tap on a row plays it: {:?}", p.calls());
}

#[test]
fn the_language_list_is_on_the_left_on_a_wide_pane_and_a_row_of_tabs_on_a_narrow_one() {
    let (mut h, _p) = host(1280, 720);
    let wide = size(&mut h, 1280, 720);
    let roles = |l: &DisplayList, n: &str| l.a11y().into_iter().find(|x| x.name == n).map(|x| (x.role, x.rect));
    let (role, rect) = roles(&wide, "Beta").expect("a language row");
    assert_eq!(role, Role::ListItem);
    assert!(rect.x < 200.0, "down the left side: {rect:?}");
    tap(&mut h, "Beta");
    assert_eq!(h.app.tab_name(), "Beta");
    let narrow = size(&mut h, 360, 740);
    let (role, _) = roles(&narrow, "Beta").expect("a language tab");
    assert_eq!(role, Role::Tab);
    tap(&mut h, "Previous language");
    assert_eq!(h.app.tab_name(), "Alpha");
    tap(&mut h, "Next language");
    assert_eq!(h.app.tab_name(), "Beta");
    tap(&mut h, "Previous language");
    tap(&mut h, "My stations");
    assert_eq!(h.app.tab_name(), "My stations", "a tab can be tapped");
    assert_ne!(wide.to_text(), narrow.to_text());
}

#[test]
fn an_empty_my_stations_says_how_to_start_and_the_add_button_opens_the_form() {
    let p = MemRadio::new();
    let mut h = host_over(p.clone(), 1280, 720);
    // the first language shows when nothing is kept; go to My stations
    key(&mut h, UiKey::Right);
    key(&mut h, UiKey::Right);
    assert_eq!(h.app.tab_name(), "My stations");
    let l = size(&mut h, 1280, 720);
    assert!(l.texts().iter().any(|t| t.starts_with("No stations of your own yet")), "{:?}", l.texts());
    assert!(has(&l, "Browse Alpha"));
    tap(&mut h, "Browse Alpha");
    assert_eq!(h.app.tab_name(), "Alpha");
    tap(&mut h, "+ Add station (n)");
    assert_eq!(h.app.mode_name(), "add");
    assert!(h.app.wants_keyboard());
    // the buttons of the form: Cancel closes, Add with a name and an address adds
    tap(&mut h, "Cancel");
    assert_eq!(h.app.mode_name(), "browse");
    ch(&mut h, 'n');
    h.event(&UiEvent::Text("Jazz FM".into()));
    key(&mut h, UiKey::Tab);
    h.event(&UiEvent::Text("https://jazz.example.org/live.mp3".into()));
    tap(&mut h, "Add");
    assert_eq!(h.app.mode_name(), "browse");
    assert_eq!(p.mine_names(), ["Jazz FM"]);
    assert_eq!(h.app.status_text(), Some("Added Jazz FM. Press Enter to play it."));
}

#[test]
fn the_buttons_of_the_question_and_of_the_certificate_dialog_do_what_the_keys_do() {
    let p = MemRadio::new();
    p.set_mine(vec![Station::new("Hello FM", "https://radio.example.org:8002/3"), Station::new("Two", "https://two.example.org/x")]);
    p.set_holder(Some(tales()));
    let mut h = host_over(p.clone(), 360, 740);
    // the speaker question: Cancel, Keep it, Stop it
    key(&mut h, UiKey::Enter);
    h.record();
    tap(&mut h, "Cancel");
    assert_eq!(h.app.mode_name(), "browse");
    assert!(p.calls().contains(&"audit radio.sound.cancel own:tales cancelled".to_string()));
    key(&mut h, UiKey::Enter);
    h.record();
    tap(&mut h, "Stop it");
    assert!(started(&p, "play Hello FM "), "{:?}", p.calls());
    // a certificate that is not trusted: the review button, Cancel, then Trust
    p.set_state(RadioState::Failed { station: "Hello FM".into(), why: "certificate".into() });
    p.set_problem(Some(problem()));
    tick(&mut h);
    h.record();
    tap(&mut h, "Review certificate…");
    assert_eq!(h.app.mode_name(), "trust");
    tap(&mut h, "Cancel");
    assert_eq!(h.app.mode_name(), "browse");
    assert!(!started(&p, "trust "));
    tap(&mut h, "Review certificate…");
    tap(&mut h, "Trust this certificate");
    assert!(started(&p, "trust Hello FM "), "{:?}", p.calls());
    // a trusted station shows it, and the person can forget it
    let l = size(&mut h, 360, 740);
    assert!(hit_of(&l, "Hello FM").is_some_and(|(_, hit)| hit.value.contains("trusted certificate")), "{:?}", names(&l));
    tap(&mut h, "Forget trust (f)");
    assert!(started(&p, "forget Hello FM"), "{:?}", p.calls());
    assert!(p.calls().iter().any(|c| c.starts_with("audit radio.trust.revoked ")), "{:?}", p.calls());
    // the removal question has buttons too
    tap(&mut h, "Remove (d)");
    assert_eq!(h.app.mode_name(), "confirm");
    tap(&mut h, "Yes, remove");
    assert_eq!(p.mine_names(), ["Two"]);
}

#[test]
fn the_audio_add_on_button_asks_the_shell_to_open_the_installer_once_and_the_station_is_tried_again_when_it_is_in_place() {
    let p = MemRadio::new();
    p.set_mine(vec![Station::new("One", "https://a.example.org/1.aac")]);
    let mut h = host_over(p.clone(), 1280, 720);
    p.set_state(RadioState::Failed { station: "One".into(), why: "needs the audio add-on".into() });
    p.set_addon(false);
    tick(&mut h);
    let l = size(&mut h, 1280, 720);
    assert!(l.texts().iter().any(|t| t.contains("sends AAC audio")), "{:?}", l.texts());
    assert!(hit_of(&l, "One").is_some_and(|(_, hit)| hit.value.contains("needs audio add-on")), "the row says it");
    assert_eq!(h.app.take_request(), None, "nothing is asked before the button");
    tap(&mut h, "Install audio add-on");
    assert_eq!(h.app.take_request(), Some(("quickinstall".to_string(), "ffmpeg".to_string())));
    assert_eq!(h.app.take_request(), None, "once");
    assert!(!started(&p, "play "));
    // back from the installer with the add-on in place
    p.set_addon(true);
    tick(&mut h);
    assert!(started(&p, "play One "), "{:?}", p.calls());
}

/// F-SDK-233: the installer route is the port's answer (`RadioPort::addon_installer`), not a name the app holds; a port that names another route gets it asked.
#[test]
fn the_audio_add_on_button_asks_for_the_route_the_port_names_and_not_one_the_app_holds() {
    let p = MemRadio::new();
    p.set_mine(vec![Station::new("One", "https://a.example.org/1.aac")]);
    p.set_installer("setup", "audio-codecs");
    let mut h = host_over(p.clone(), 1280, 720);
    p.set_state(RadioState::Failed { station: "One".into(), why: "needs the audio add-on".into() });
    p.set_addon(false);
    tick(&mut h);
    size(&mut h, 1280, 720);
    tap(&mut h, "Install audio add-on");
    assert_eq!(h.app.take_request(), Some(("setup".to_string(), "audio-codecs".to_string())));
}

#[test]
fn the_level_display_rises_at_once_and_falls_slowly() {
    let (mut h, p) = host(1280, 720);
    p.set_levels([0.8; BANDS]);
    tick(&mut h);
    assert!((h.app.peaks()[0] - 0.8).abs() < 1e-6);
    p.set_levels([0.0; BANDS]);
    tick(&mut h);
    assert!((h.app.peaks()[0] - 0.765).abs() < 1e-4, "{}", h.app.peaks()[0]);
}

// ---- the list and the filter (ListView) ---------------------------------------------------------------------------------------------------

#[test]
fn the_stations_are_a_list_with_a_search_filter_that_keeps_the_keys_until_it_is_left() {
    let (mut h, p) = host(1280, 720);
    let l = size(&mut h, 1280, 720);
    let rows: Vec<String> = l.a11y().into_iter().filter(|n| n.role == Role::ListItem && n.name.starts_with("Alpha ")).map(|n| n.name).collect();
    assert_eq!(rows, ["Alpha One", "Alpha Two"], "one list row per station");
    assert!(has(&l, "Search"), "the filter field");
    // L puts the keys in the filter: the letters narrow the list and do nothing else
    assert!(!h.app.filter_has_keys());
    ch(&mut h, 'l');
    assert!(h.app.filter_has_keys() && h.app.wants_keyboard());
    type_into(&mut h, "two");
    assert_eq!(h.app.shown_names(), ["Alpha Two"]);
    ch(&mut h, 'p');
    assert!(!started(&p, "pause") && !started(&p, "play "), "a letter in the filter acts on nothing: {:?}", p.calls());
    assert_eq!(h.app.filter_text(), "twop");
    key(&mut h, UiKey::Backspace);
    // Enter plays the station the filter left
    key(&mut h, UiKey::Enter);
    assert!(started(&p, "play Alpha Two "), "{:?}", p.calls());
    // Esc clears the filter, Esc again gives the keys back, Esc once more leaves
    assert_eq!(key(&mut h, UiKey::Esc), Flow::Stay);
    assert_eq!(h.app.filter_text(), "");
    assert_eq!(h.app.shown_names().len(), 2);
    assert_eq!(key(&mut h, UiKey::Esc), Flow::Stay);
    assert!(!h.app.filter_has_keys());
    assert_eq!(key(&mut h, UiKey::Esc), Flow::Back);
    // a tap on the field puts the keys there too, and pasted text goes to the filter
    tap(&mut h, "Search");
    assert!(h.app.filter_has_keys());
    h.event(&UiEvent::Text("one".into()));
    assert_eq!(h.app.shown_names(), ["Alpha One"]);
    // a filter ends with the tab
    key(&mut h, UiKey::Right);
    assert_eq!(h.app.filter_text(), "");
    assert!(!h.app.filter_has_keys());
    // a filter that keeps nothing says so, and the transport still works on the chosen station
    ch(&mut h, 'l');
    type_into(&mut h, "zzz");
    let l = size(&mut h, 1280, 720);
    assert!(l.texts().iter().any(|t| t.starts_with("Nothing matches")), "{:?}", l.texts());
}

#[test]
fn the_up_and_down_keys_move_the_choice_without_playing_and_enter_plays_it() {
    let (mut h, p) = host(1280, 720);
    assert_eq!(h.app.cursor_station().unwrap().name, "Alpha One");
    key(&mut h, UiKey::Down);
    assert_eq!(h.app.cursor_station().unwrap().name, "Alpha Two");
    assert!(!started(&p, "play "));
    key(&mut h, UiKey::Down);
    assert_eq!(h.app.cursor_station().unwrap().name, "Alpha Two", "the list ends");
    key(&mut h, UiKey::Enter);
    assert!(started(&p, "play Alpha Two "));
    // the row of the station on air says so
    tick(&mut h);
    let l = size(&mut h, 1280, 720);
    assert!(hit_of(&l, "Alpha Two").is_some_and(|(_, hit)| hit.value.contains("on air") && hit.value.contains("needs") == false));
    // the chosen preset that is not kept has a Keep button; Alpha One is not kept
    assert!(has(&l, "Keep (a)"));
}

#[test]
fn a_search_has_a_stop_button_and_found_stations_are_listed_once() {
    let (mut h, p) = host(1280, 720);
    tap(&mut h, "Search (/)");
    assert_eq!(h.app.mode_name(), "find");
    type_into(&mut h, "jazz");
    tap(&mut h, "Find");
    assert_eq!(h.app.mode_name(), "search", "the form's own button starts it");
    assert!(p.search_running());
    let l = size(&mut h, 1280, 720);
    assert!(l.texts().iter().any(|t| t.starts_with("Searching for")));
    tap(&mut h, "Stop searching");
    assert_eq!(h.app.mode_name(), "browse");
    assert!(!p.search_running());
    // an empty question is not asked
    ch(&mut h, '/');
    key(&mut h, UiKey::Enter);
    assert_eq!(h.app.mode_name(), "browse");
    assert!(h.app.status_text().unwrap().starts_with("Type a name"));
    // the answer, with a station twice, lists it once; and no answer says so
    ch(&mut h, '/');
    type_into(&mut h, "jazz");
    key(&mut h, UiKey::Enter);
    p.answer_search(vec![("Jazz", "https://j.example.org/1"), ("Jazz", "https://j.example.org/1"), ("Blues", "https://b.example.org/1")], None);
    tick(&mut h);
    assert_eq!(h.app.station_names(), ["Jazz", "Blues"]);
    ch(&mut h, '/');
    type_into(&mut h, "nothing");
    key(&mut h, UiKey::Enter);
    p.answer_search(vec![], None);
    tick(&mut h);
    assert_eq!(h.app.status_text(), Some("No station matches \u{201c}nothing\u{201d}."));
    assert_eq!(h.app.tab_name(), "Search results");
}

#[test]
fn a_keep_in_my_stations_in_my_stations_asks_for_an_address_and_a_failing_port_is_told_to_the_person() {
    let p = MemRadio::new();
    p.set_mine(vec![Station::new("One", "https://a.example.org/1")]);
    let mut h = host_over(p.clone(), 1280, 720);
    ch(&mut h, 'a');
    assert_eq!(h.app.mode_name(), "add", "a in My stations adds your own");
    key(&mut h, UiKey::Esc);
    assert_eq!(h.app.mode_name(), "browse");
    key(&mut h, UiKey::Right);
    p.set_add_error(Some("You have too many stations."));
    ch(&mut h, 'a');
    assert_eq!(h.app.status_text(), Some("You have too many stations."));
    // the port refuses an empty name or address in words
    let mut port = MemRadio::new();
    assert!(iyakki_ui_sdk::radio::RadioPort::add(&mut port, " ", "x").is_err());
}

// ---- the rules every SDK app follows ------------------------------------------------------------------------------------------------------

const SIZES: [(u32, u32); 3] = [(360, 740), (800, 480), (1280, 720)];

fn screens() -> Vec<(String, Host<RadioApp>)> {
    let mut out = vec![];
    let seeded = || {
        let p = MemRadio::demo();
        p.set_state(RadioState::Playing { station: "Jazz FM".into(), title: "Evening raga with a title that is much too long to fit on one line of the card".into(), kbps: 128 });
        p.set_active(true);
        p
    };
    let build = |p: MemRadio, keys: &str| {
        let mut x = host_over(p, 360, 740);
        tick(&mut x);
        for c in keys.chars() {
            match c {
                '>' => drop(key(&mut x, UiKey::Right)),
                '\n' => drop(key(&mut x, UiKey::Enter)),
                _ => ch(&mut x, c),
            }
        }
        x
    };
    out.push(("my stations playing".to_string(), build(seeded(), "")));
    out.push(("a language".to_string(), build(seeded(), ">")));
    out.push(("filtered".to_string(), build(seeded(), "ljazz")));
    out.push(("add form".to_string(), build(seeded(), "n")));
    out.push(("find form".to_string(), build(seeded(), "/")));
    out.push(("searching".to_string(), build(seeded(), "/x\n")));
    out.push(("remove question".to_string(), build(seeded(), "d")));
    let p = seeded();
    p.set_holder(Some(tales()));
    out.push(("speaker question".to_string(), build(p, "\n")));
    let p = seeded();
    p.set_state(RadioState::Failed { station: "Jazz FM".into(), why: "certificate".into() });
    let mut pr = problem();
    pr.station = "Jazz FM".into();
    p.set_problem(Some(pr));
    let mut x = build(p.clone(), "");
    out.push(("certificate failed".to_string(), build(p.clone(), "")));
    ch(&mut x, 't');
    out.push(("certificate question".to_string(), x));
    let p = seeded();
    p.set_state(RadioState::Failed { station: "Jazz FM".into(), why: "needs the audio add-on".into() });
    p.set_addon(false);
    out.push(("audio add-on".to_string(), build(p, "")));
    out
}

#[test]
fn every_screen_names_every_control_and_keeps_it_inside_the_pane_at_three_sizes() {
    for (name, mut s) in screens() {
        for (w, hh) in SIZES {
            let l = size(&mut s, w, hh);
            assert!(!l.a11y().is_empty(), "{name} {w}x{hh} has controls");
            for n in l.a11y() {
                assert!(!n.name.trim().is_empty(), "{name} {w}x{hh}: a control without a name at {:?}", n.rect);
                let inside = n.rect.x >= -0.5 && n.rect.y >= -0.5 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= hh as f32 + 0.5;
                assert!(inside, "{name} {w}x{hh}: {:?} leaves the pane", n);
            }
        }
    }
}

#[test]
fn on_touch_every_control_is_at_least_a_finger_high_and_text_three_times_larger_still_draws() {
    for (name, mut s) in screens() {
        s.touch = true;
        for (w, hh) in SIZES {
            let l = size(&mut s, w, hh);
            for n in l.a11y() {
                if n.name == "Dialog backdrop" {
                    continue;
                }
                assert!(n.rect.h >= 43.9, "{name} {w}x{hh}: {} is {} high", n.name, n.rect.h);
            }
        }
        s.touch = false;
        s.text_scale = 3.0;
        for (w, hh) in SIZES {
            let l = size(&mut s, w, hh);
            assert!(!l.a11y().is_empty(), "{name} at 3x {w}x{hh}");
        }
    }
}

#[test]
fn nothing_is_drawn_twice_on_top_of_a_control_name_in_the_player() {
    // the three transport buttons, the twenty volume bars and the list's own controls all have one name each
    let mut s = host_over(MemRadio::demo(), 1280, 720);
    let l = size(&mut s, 1280, 720);
    let n = names(&l);
    for must in ["Previous", "Play or stop", "Next", "Volume 5%", "Volume 100%", "Search", "Search (/)", "+ Add station (n)", "My stations", "Tamil"] {
        assert_eq!(n.iter().filter(|x| x.as_str() == must).count(), 1, "{must} in {n:?}");
    }
}

#[test]
fn the_app_has_no_styling_numbers_of_its_own() {
    for (file, src) in [("lib.rs", include_str!("lib.rs")), ("form.rs", include_str!("form.rs"))] {
        let bad = iyakki_ui_sdk::lint::style_literals(src);
        assert!(bad.is_empty(), "{file}: use m.gap, m.size, m.radius, m.line or a named proportion:\n{}", bad.join("\n"));
    }
}

#[test]
fn the_app_reads_no_clock_no_file_no_socket_no_thread_and_names_no_toolkit_colour() {
    for (file, src) in [("lib.rs", include_str!("lib.rs")), ("form.rs", include_str!("form.rs"))] {
        let body = src.split("#[cfg(test)]").next().unwrap_or(src);
        for bad in ["std::fs", "std::net", "std::process", "std::thread", "std::sync::mpsc", "SystemTime", "Instant::now", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "rgb("] {
            let hits: Vec<&str> = body.lines().filter(|l| !l.trim_start().starts_with("//") && l.contains(bad)).collect();
            assert!(hits.is_empty(), "{file} names {bad}: {hits:?}");
        }
    }
}

#[test]
fn the_manifest_names_the_sdk_and_nothing_else() {
    let m = include_str!("../Cargo.toml");
    let deps: Vec<&str> = m.split("[dev-dependencies]").next().unwrap_or("").lines().filter(|l| l.trim_start().starts_with("iyakki-")).map(|l| l.split(['=', ' ']).next().unwrap_or("")).collect();
    assert_eq!(deps, vec!["iyakki-ui-sdk", "iyakki-sdk-tile"], "the SDK, and the tile crate only for the optional `tile` feature (the WASM export)");
}

#[test]
fn the_app_is_the_radio_of_the_dock_and_says_so() {
    let (h, _p) = host(800, 480);
    assert_eq!((h.app.id(), h.app.title().as_str()), ("radio", "Radio"));
    assert!(h.app.hint().contains("Enter play") && h.app.help().len() == HELP.len());
    let manifest = include_str!("../app.toml");
    assert!(manifest.contains("id = \"radio\"") && manifest.contains("ports = [\"radio\", \"dock\"]"));
}

// ---- golden display lists at three sizes -------------------------------------------------------------------------------------------------

fn golden(name: &str, text: &str) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden").join(name);
    match std::fs::read_to_string(&path) {
        Ok(old) if std::env::var("IYAKKI_BLESS").is_err() => assert_eq!(old, text, "{name} changed: read the difference, then IYAKKI_BLESS=1 to keep it"),
        _ => {
            std::fs::write(&path, text).expect("the golden file is written");
            eprintln!("golden written: {name}");
        }
    }
}

#[test]
fn golden_pictures_of_the_player_and_its_questions_at_three_sizes() {
    for (name, mut s) in screens() {
        let slug: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
        for (w, hh) in SIZES {
            golden(&format!("{slug}-{w}x{hh}.txt"), &size(&mut s, w, hh).to_text());
        }
    }
}

#[test]
fn a_recorded_frame_replays_to_the_same_text_and_the_display_list_reads_back() {
    let mut h = host_over(MemRadio::demo(), 800, 480);
    let l = h.record();
    assert_eq!(DisplayList::parse(&l.to_text()).map(|p| p.to_text()), Ok(l.to_text()));
}

#[test]
fn the_in_memory_port_is_one_player_for_the_test_and_the_app() {
    let p = MemRadio::new();
    let mut q = p.clone();
    use iyakki_ui_sdk::radio::RadioPort;
    q.set_volume(120);
    assert_eq!(p.volume_now(), 100, "the volume is cut at 100");
    q.play(&Station::new("A", "https://a.example.org/x"));
    assert!(q.is_active());
    assert!(matches!(q.state(), RadioState::Playing { .. }));
    assert!(q.pause() && q.is_paused() && q.resume() && !q.resume());
    q.stop();
    assert!(!q.is_active() && !q.pause());
    assert_eq!(p.calls(), ["volume 100", "play A https://a.example.org/x", "pause", "resume", "stop"]);
    // a station the person kept can be trusted, forgotten and refused when it is unknown
    let st = q.add("Kept", "https://k.example.org/x").unwrap();
    let t = q.trust(&st, &problem()).unwrap();
    assert!(t.cert_pin.is_some());
    assert!(q.forget_trust("Kept").unwrap().cert_pin.is_none());
    assert!(q.forget_trust("Nobody").is_err());
}

// ---- the bars take their colours and glow from the theme and the skin (F-SDK-808) -------------------------------------------------------

fn host_with(look: Look) -> Host<RadioApp> {
    Host::new(RadioApp::new(Box::new(MemRadio::demo())), look, Arrangement::single(900, 760), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn count_ops(l: &DisplayList, f: impl Fn(&Op) -> bool) -> usize {
    l.ops.iter().filter(|o| f(o)).count()
}

#[test]
fn the_futuristic_skin_shades_and_lights_the_bars_and_the_classic_one_draws_them_flat() {
    use iyakki_ui_sdk::look::Chrome;
    use iyakki_ui_sdk::skin;
    let base = Look::default();
    let classic = host_with(skin::compose(&base, &base.theme, Chrome::Classic)).record();
    let fut = host_with(skin::compose(&base, &base.theme, Chrome::Futuristic)).record();
    let shaded = |l: &DisplayList| count_ops(l, |o| matches!(o, Op::Gradient(..)));
    let glows = |l: &DisplayList| count_ops(l, |o| matches!(o, Op::Shadow(..)));
    assert_eq!(glows(&classic), 1, "no glow on the bars without the skin: only the halo of the player card");
    // the level display and the volume: each bar has its own glow and its own shade under the futuristic skin
    assert!(glows(&fut) >= iyakki_ui_sdk::radio::BANDS, "{} glows", glows(&fut));
    assert!(shaded(&fut) > shaded(&classic) + iyakki_ui_sdk::radio::BANDS, "the bars are shaded");
}

#[test]
fn the_ends_of_the_bars_are_the_themes_accent_pair() {
    use iyakki_ui_sdk::look::Chrome;
    use iyakki_ui_sdk::skin;
    let base = Look::default();
    let th = base.theme;
    for ch in [Chrome::Classic, Chrome::Futuristic] {
        let l = host_with(skin::compose(&base, &th, ch)).record();
        // the first bar of the level display is the low end of the pair; the colour is the theme's, not one written in the app
        assert!(l.ops.iter().any(|o| matches!(o, Op::RoundRect(_, _, c) if c[..3] == th.cyan[..3])) || count_ops(&l, |o| matches!(o, Op::Gradient(..))) > 0, "{ch:?}");
    }
    let l = host_with(base.clone()).record();
    assert!(l.ops.iter().any(|o| matches!(o, Op::RoundRect(_, _, c) if *c == th.cyan)), "the classic bars use the theme's cyan exactly");
}

// ---- the page matches the older tile's: wallpaper, glowing card, languages panel, station cards (owner request 2026-11-28) ---------------------

#[test]
fn the_page_paints_no_background_of_its_own_so_the_wallpaper_shows_and_the_player_card_glows() {
    for (w, hh) in SIZES {
        let l = size(&mut host_over(MemRadio::demo(), w, hh), w, hh);
        let covers = |r: &Rect| r.w >= w as f32 - 0.5 && r.h >= hh as f32 - 0.5;
        assert!(!l.ops.iter().any(|o| matches!(o, Op::Gradient(r, ..) if covers(r))), "{w}x{hh}: a full-pane gradient hides the wallpaper");
        assert!(!l.ops.iter().any(|o| matches!(o, Op::Rect(r, _) if covers(r))), "{w}x{hh}: a full-pane fill hides the wallpaper");
        assert!(count_ops(&l, |o| matches!(o, Op::Shadow(..))) >= 1, "{w}x{hh}: the player card has a glow");
    }
}

#[test]
fn the_glow_of_the_card_is_stronger_while_it_plays() {
    let strength = |h: &mut Host<RadioApp>| {
        let l = h.record();
        l.ops.iter().find_map(|o| if let Op::Shadow(_, _, spread, c) = o { Some((*spread, c[3])) } else { None }).expect("a glow")
    };
    let p = MemRadio::demo();
    let mut h = host_over(p.clone(), 1280, 720);
    let idle = strength(&mut h);
    p.set_state(RadioState::Playing { station: "Jazz FM".into(), title: String::new(), kbps: 128 });
    p.set_active(true);
    p.set_levels([0.9; BANDS]);
    tick(&mut h);
    let on = strength(&mut h);
    assert!(on.0 > idle.0 && on.1 > idle.1, "idle {idle:?}, playing {on:?}");
}

#[test]
fn the_languages_are_a_panel_with_a_heading_counts_and_the_add_button_at_its_foot() {
    let mut h = host_over(MemRadio::demo(), 1280, 720);
    let l = size(&mut h, 1280, 720);
    let t = l.texts();
    assert!(t.contains(&"LANGUAGES"), "{t:?}");
    // a count beside each language: Tamil has six stations, My stations three
    let (tamil, _) = hit_of(&l, "Tamil").expect("a row");
    let (mine, hit) = hit_of(&l, "My stations").expect("a row");
    assert_eq!(hit.value, "3");
    assert!(mine.y < tamil.y);
    assert!(t.contains(&"6") && t.contains(&"3"), "{t:?}");
    let (add, _) = hit_of(&l, "+ Add station (n)").expect("the add button");
    assert!(add.x < 260.0 && add.y > tamil.bottom(), "in the panel, under the rows: {add:?}");
    // narrow: no panel, no heading
    let n = size(&mut h, 360, 740);
    assert!(!n.texts().contains(&"LANGUAGES"));
    assert!(has(&n, "+ Add station (n)"), "the add button is on the narrow page too");
}

#[test]
fn a_station_is_a_card_with_its_number_its_full_address_and_keep_on_the_chosen_one() {
    let (mut h, p) = host(1280, 720);
    let l = size(&mut h, 1280, 720);
    let t = l.texts();
    assert!(t.contains(&"02"), "the number of the second station: {t:?}");
    assert!(t.contains(&"https://alpha.example.org/two.aac"), "the whole address under the name: {t:?}");
    // the chosen card carries Keep (a), at the right end of its row
    let (row, _) = hit_of(&l, "Alpha One").expect("the row");
    let (keep, _) = hit_of(&l, "Keep (a)").expect("the keep button");
    assert!(keep.right() > row.right() - 40.0 && keep.y >= row.y && keep.bottom() <= row.bottom() + 0.5, "{keep:?} in {row:?}");
    assert_eq!(l.a11y().iter().filter(|n| n.name == "Keep (a)").count(), 1);
    tap(&mut h, "Keep (a)");
    assert!(p.calls().contains(&"add Alpha One".to_string()), "{:?}", p.calls());
    // the one that is on shows the level display in place of its number
    p.set_state(RadioState::Playing { station: "Alpha Two".into(), title: String::new(), kbps: 128 });
    p.set_active(true);
    tick(&mut h);
    let on = h.record();
    assert!(!on.texts().contains(&"02") && on.texts().contains(&"01"), "{:?}", on.texts());
}

#[test]
fn search_is_a_button_at_the_right_of_the_list_and_the_filter_stays_beside_it() {
    let (mut h, _p) = host(1280, 720);
    let l = size(&mut h, 1280, 720);
    let (search, _) = hit_of(&l, "Search (/)").expect("the button");
    let (field, _) = hit_of(&l, "Search").expect("the filter field");
    assert!(search.x > field.x + field.w / 2.0 || search.x >= field.right() - 0.5, "{search:?} beside {field:?}");
    assert!((search.right() - 1280.0).abs() < 60.0, "at the right edge: {search:?}");
    tap(&mut h, "Search (/)");
    assert_eq!(h.app.mode_name(), "find");
}

#[test]
fn the_wheel_scrolls_the_list_the_pointer_is_over_the_languages_or_the_stations() {
    let stations: Vec<(String, String)> = (0..60).map(|i| (format!("Station {i:02}"), format!("https://s{i}.example.org/live"))).collect();
    let langs: Vec<Lang> = (0..40).map(|i| Lang { name: format!("Lang {i:02}"), stations: stations.clone() }).collect();
    let p = MemRadio::with_languages(langs);
    let mut h = host_over(p, 1280, 480);
    let l = size(&mut h, 1280, 480);
    let first = |l: &DisplayList, prefix: &str| l.a11y().into_iter().filter(|n| n.role == Role::ListItem && n.name.starts_with(prefix)).map(|n| n.name).next();
    let (lang0, _) = hit_of(&l, "Lang 00").expect("a language row");
    // over the languages
    h.mouse(lang0.x + 10.0, lang0.y + 5.0, Phase::Move, 0);
    h.event(&UiEvent::Wheel(-5));
    let moved = h.record();
    assert!(hit_of(&moved, "Lang 00").is_none(), "the languages scrolled");
    assert_eq!(first(&moved, "Station "), Some("Station 00".to_string()), "the stations stayed");
    // over the stations
    let (st0, _) = hit_of(&moved, "Station 00").expect("a station row");
    h.mouse(st0.x + 200.0, st0.y + 5.0, Phase::Move, 10);
    h.event(&UiEvent::Wheel(-5));
    let after = h.record();
    assert_eq!(first(&after, "Station "), Some("Station 05".to_string()), "the stations scrolled by the wheel");
}

// ---- F-SDK-870: the shared scroll harness over the language list and the station list

#[test]
fn the_languages_and_the_stations_scroll_each_by_wheel_trackpad_and_finger_under_the_pointer() {
    use iyakki_ui_sdk::scrolltest::{area_of_prefix, check_all, check_isolated, Probe, Touch};
    let langs: Vec<Lang> = (0..30).map(|i| Lang { name: format!("Lang {i:02}"), stations: (0..40).map(|j| (format!("Station {j:02}"), format!("https://s{j}.example.org/live"))).collect() }).collect();
    let mut h = host_over(MemRadio::with_languages(langs), 1280, 360);
    let l = size(&mut h, 1280, 360);
    let nav = Probe::new("the languages", area_of_prefix(&l, "Lang ").expect("languages are listed"));
    let stations = Probe::new("the stations", area_of_prefix(&l, "Station ").expect("stations are listed"));
    let all = check_all(&mut h, &[nav.clone(), stations.clone()]).unwrap_or_else(|e| panic!("{e}"));
    assert!(all.iter().all(|s| s.steps_to_end > 1 && s.touch == Touch::Dragged), "{all:?}");
    check_isolated(&mut h, &nav, &stations).unwrap_or_else(|e| panic!("{e}"));
    check_isolated(&mut h, &stations, &nav).unwrap_or_else(|e| panic!("{e}"));
}

// ---- F-SDK-990: a search field for the languages

fn demo_host(w: u32, hh: u32) -> Host<RadioApp> {
    let mut h = host_over(MemRadio::demo(), w, hh);
    size(&mut h, w, hh);
    h
}

fn row_names(l: &DisplayList, among: &[&str]) -> Vec<String> {
    l.a11y().into_iter().filter(|n| n.role == Role::ListItem && among.contains(&n.name.as_str())).map(|n| n.name).collect()
}

#[test]
fn typing_in_the_language_field_keeps_the_names_that_hold_the_text_whatever_the_case_and_never_the_counts() {
    let mut h = demo_host(1280, 720);
    let l = size(&mut h, 1280, 720);
    let (field, hit) = hit_of(&l, "Search languages").expect("the field of the languages");
    assert_eq!(hit.role, Role::Field);
    assert!(field.x < 260.0, "in the panel at the left: {field:?}");
    ch(&mut h, 'g');
    assert!(h.app.language_filter_has_keys() && h.app.wants_keyboard());
    type_into(&mut h, "I");
    assert_eq!(h.app.shown_languages(), ["Tamil", "English", "Hindi"], "a part of the name, any case");
    key(&mut h, UiKey::Esc);
    type_into(&mut h, "n");
    assert_eq!(h.app.shown_languages(), ["English", "Hindi"]);
    // the counts are no part of the name: a language has six stations, but "6" only finds the stations called FM 6 (the tree reads station names too, F-SDK-8701), and
    // nothing is called 60, so a text that is only a count finds nothing
    key(&mut h, UiKey::Esc);
    type_into(&mut h, "6");
    assert_eq!(h.app.shown_languages(), ["Tamil", "Telugu", "English", "Hindi"], "each language has a station called FM 6");
    type_into(&mut h, "0");
    assert!(h.app.shown_languages().is_empty(), "{:?}", h.app.shown_languages());
    // My stations stays in the list, and the line says nothing matches
    let l = size(&mut h, 1280, 720);
    assert_eq!(row_names(&l, &["My stations", "Tamil", "Hindi"]), ["My stations"]);
    // (the tree keeps My stations as a pinned row, so its own "Nothing matches" line is not drawn; the foot says it)
    assert!(l.texts().contains(&"0 of 4 languages"), "{:?}", l.texts());
    // F-SDK-8701: a text with a space is two words that must both be in one name
    key(&mut h, UiKey::Backspace);
    type_into(&mut h, "tamil hindi");
    assert!(h.app.shown_languages().is_empty());
}

#[test]
fn the_foot_of_the_languages_counts_the_matches_of_the_total() {
    let mut h = demo_host(1280, 720);
    // F-SDK-8701: the tree's foot always says how many languages are shown (the count of its rows would count the stations too)
    assert!(size(&mut h, 1280, 720).texts().contains(&"4 of 4 languages"));
    ch(&mut h, 'g');
    type_into(&mut h, "i");
    let l = size(&mut h, 1280, 720);
    assert!(l.texts().contains(&"3 of 4 languages"), "{:?}", l.texts());
    type_into(&mut h, "zz");
    assert!(size(&mut h, 1280, 720).texts().contains(&"0 of 4 languages"));
    key(&mut h, UiKey::Esc);
    assert!(size(&mut h, 1280, 720).texts().contains(&"4 of 4 languages"), "the count follows the filter");
}

#[test]
fn enter_opens_the_first_match_and_gives_the_keys_back_and_esc_clears_before_it_leaves() {
    let mut h = demo_host(1280, 720);
    ch(&mut h, 'g');
    type_into(&mut h, "e");
    // the first match, not My stations, which stays above it
    assert_eq!(h.app.language_cursor().as_deref(), Some("Telugu"));
    // F-SDK-8701: Down walks the rows of the tree, and the stations of Telugu that hold an e are rows too: the next row is the first of them, still under Telugu
    key(&mut h, UiKey::Down);
    assert_eq!(h.app.tree_cursor().as_deref(), Some("lang/1/0"));
    assert_eq!(h.app.language_cursor().as_deref(), Some("Telugu"), "a station is named by its language");
    key(&mut h, UiKey::Up);
    key(&mut h, UiKey::Enter);
    assert_eq!(h.app.tab_name(), "Telugu");
    assert!(!h.app.language_filter_has_keys(), "the keys go back to the player");
    assert_eq!(h.app.language_filter(), "e", "the filter stays until it is cleared");
    // Enter with nothing matching does nothing
    ch(&mut h, 'g');
    type_into(&mut h, "zz");
    key(&mut h, UiKey::Enter);
    assert_eq!(h.app.tab_name(), "Telugu");
    assert!(h.app.language_filter_has_keys());
    // Esc clears, Esc again gives the keys back, Esc once more leaves the app
    assert_eq!(key(&mut h, UiKey::Esc), Flow::Stay);
    assert_eq!(h.app.language_filter(), "");
    assert!(h.app.language_filter_has_keys());
    assert_eq!(key(&mut h, UiKey::Esc), Flow::Stay);
    assert!(!h.app.language_filter_has_keys());
    assert_eq!(key(&mut h, UiKey::Esc), Flow::Back);
}

#[test]
fn the_chosen_language_stays_chosen_and_its_stations_stay_when_the_filter_hides_it() {
    let mut h = demo_host(1280, 720);
    for _ in 0..8 {
        if h.app.tab_name() == "Hindi" {
            break;
        }
        key(&mut h, UiKey::Right);
    }
    assert_eq!(h.app.tab_name(), "Hindi");
    let before = h.app.station_names();
    ch(&mut h, 'g');
    type_into(&mut h, "tam");
    assert_eq!(h.app.shown_languages(), ["Tamil"]);
    assert_eq!(h.app.tab_name(), "Hindi", "a filter chooses nothing");
    assert_eq!(h.app.station_names(), before);
    // the arrows do not change the language while the keys are in the field
    key(&mut h, UiKey::Right);
    assert_eq!(h.app.tab_name(), "Hindi");
    // clearing the filter brings the whole list back with the choice still on its row
    tap(&mut h, "Clear");
    assert_eq!(h.app.language_filter(), "");
    assert_eq!(h.app.shown_languages().len(), 4);
    let l = size(&mut h, 1280, 720);
    let (_, hit) = hit_of(&l, "Hindi").expect("the row");
    assert!(hit.state & Hit::SELECTED != 0, "Hindi is still the chosen one");
}

#[test]
fn the_slash_key_is_the_stations_search_l_the_stations_filter_and_g_the_languages_filter() {
    let mut h = demo_host(1280, 720);
    ch(&mut h, '/');
    assert_eq!(h.app.mode_name(), "find");
    key(&mut h, UiKey::Esc);
    ch(&mut h, 'l');
    assert!(h.app.filter_has_keys() && !h.app.language_filter_has_keys());
    type_into(&mut h, "g");
    assert_eq!(h.app.filter_text(), "g", "a g in the stations' filter is a letter of it");
    assert_eq!(h.app.language_filter(), "");
    key(&mut h, UiKey::Esc);
    key(&mut h, UiKey::Esc);
    ch(&mut h, 'g');
    assert!(h.app.language_filter_has_keys() && !h.app.filter_has_keys());
    type_into(&mut h, "l/");
    assert_eq!(h.app.language_filter(), "l/", "an l or a slash in the languages' field is text");
    assert_eq!(h.app.mode_name(), "browse");
    assert_eq!(h.app.filter_text(), "");
    // a tap on the stations' field moves the keys there
    tap(&mut h, "Search");
    assert!(h.app.filter_has_keys() && !h.app.language_filter_has_keys());
    // the two fields have their own names
    let l = size(&mut h, 1280, 720);
    assert!(has(&l, "Search") && has(&l, "Search languages"));
    // the hint names the key
    assert!(HINT.contains("G filter languages") && HELP.iter().any(|x| x.starts_with("G or a tap on the Search languages field")));
}

#[test]
fn a_tap_on_the_language_field_puts_the_keys_there_and_pasted_text_goes_into_it() {
    let mut h = demo_host(1280, 720);
    assert!(!h.app.wants_keyboard());
    tap(&mut h, "Search languages");
    assert!(h.app.language_filter_has_keys() && h.app.wants_keyboard(), "the on-screen keyboard is asked for");
    h.event(&UiEvent::Text("hin".into()));
    assert_eq!(h.app.shown_languages(), ["Hindi"]);
    // a tap on a row opens it and gives the keys back
    tap(&mut h, "Hindi");
    assert_eq!(h.app.tab_name(), "Hindi");
    assert!(!h.app.language_filter_has_keys() && !h.app.wants_keyboard());
}

#[test]
fn the_filtered_languages_scroll_under_the_pointer_and_the_chosen_row_stays_in_view() {
    let stations: Vec<(String, String)> = (0..60).map(|i| (format!("Station {i:02}"), format!("https://s{i}.example.org/live"))).collect();
    let langs: Vec<Lang> = (0..40).map(|i| Lang { name: format!("Lang {i:02}"), stations: stations.clone() }).collect();
    let mut h = host_over(MemRadio::with_languages(langs), 1280, 400);
    let l = size(&mut h, 1280, 400);
    let (first, _) = hit_of(&l, "Lang 00").expect("a language row");
    let (x, y) = (first.x + 10.0, first.y + 5.0);
    ch(&mut h, 'g');
    type_into(&mut h, "lang 1");
    // F-SDK-8701: the tree's search wants every word in a name, so "lang 1" keeps Lang 10 to 19 and also Lang 01, 21 and 31
    assert_eq!(h.app.shown_languages().len(), 13);
    let l = size(&mut h, 1280, 400);
    let among: Vec<String> = (10..20).map(|i| format!("Lang {i}")).collect();
    let among: Vec<&str> = among.iter().map(String::as_str).collect();
    let shown = row_names(&l, &among);
    assert!(shown.len() >= 2 && shown.len() < 10, "the pane is short, so the filtered list scrolls: {shown:?}");
    assert!(hit_of(&l, "Lang 20").is_none() && hit_of(&l, "Lang 00").is_none());
    // the wheel over the languages moves them and not the stations
    h.mouse(x, y, Phase::Move, 0);
    h.event(&UiEvent::Wheel(-3));
    let moved = h.record();
    assert!(hit_of(&moved, "Lang 10").is_none(), "the filtered languages scrolled");
    assert!(hit_of(&moved, "Station 00").is_some(), "the stations stayed");
    // the keys walk down to the last match and its row is drawn
    for _ in 0..15 {
        key(&mut h, UiKey::Down);
    }
    assert_eq!(h.app.language_cursor().as_deref(), Some("Lang 31"));
    assert!(hit_of(&h.record(), "Lang 31").is_some(), "the cursor row is in view");
    // Enter opens it
    key(&mut h, UiKey::Enter);
    assert_eq!(h.app.tab_name(), "Lang 31");
    assert!(hit_of(&h.record(), "Lang 31").is_some(), "the chosen row is in view");
}

/// F-SDK-233: the shell reaches the app through the `UiApp` contract (`UiApp::media_key`), not through the app's own method, so it needs no
/// knowledge of which app is open. Same answers as the method: a key is used while browsing and left alone while a question is open.
#[test]
fn the_media_key_of_the_app_contract_reaches_the_player_and_waits_for_an_open_question() {
    let (mut h, p) = host(1280, 720);
    assert!(UiApp::media_key(&mut h.app, MediaKey::PlayPause));
    assert!(started(&p, "play Alpha One "));
    assert!(UiApp::media_key(&mut h.app, MediaKey::Stop));
    assert_eq!(p.calls().last().unwrap(), "stop");
    p.set_holder(Some(tales()));
    key(&mut h, UiKey::Enter);
    assert_eq!(h.app.mode_name(), "hold");
    assert!(!UiApp::media_key(&mut h.app, MediaKey::Stop), "a question is open: the key is the question's");
}

// ---- the languages and stations as a tree with search (F-SDK-5702, slice 1: the model, kept in step with the app; drawing it is F-SDK-8701) ------------

fn tree_texts(h: &Host<RadioApp>) -> Vec<String> {
    h.app.tree_rows().into_iter().map(|r| format!("{}{} [{}]", "  ".repeat(r.depth), r.label, r.detail)).collect()
}

#[test]
fn the_tree_lists_my_stations_the_languages_and_their_stations_with_a_count_on_each_and_everything_folded() {
    let p = MemRadio::new();
    p.set_mine(vec![Station::new("Mine A", "https://m.example.org/a"), Station::new("Mine B", "https://m.example.org/b")]);
    let mut h = host_over(p, 1280, 720);
    h.event(&UiEvent::Tick); // the first heartbeat asks the port
    assert_eq!(tree_texts(&h), vec!["My stations [2]", "Alpha [2]", "Beta [1]"], "folded: a count on each branch");
    h.app.tree_open("lang/0");
    assert_eq!(tree_texts(&h), vec!["My stations [2]", "Alpha [2]", "  Alpha One []", "  Alpha Two []", "Beta [1]"]);
    h.app.tree_open("my");
    assert!(tree_texts(&h).contains(&"  Mine A []".to_string()));
}

#[test]
fn the_tree_search_reads_language_and_station_names_never_the_counts_and_keeps_the_branch_above_a_match() {
    let (mut h, _p) = host(1280, 720);
    h.event(&UiEvent::Tick);
    h.app.tree_filter("two");
    assert_eq!(tree_texts(&h), vec!["My stations [0]", "Alpha [2]", "  Alpha Two []"], "a station's name finds it and its language; My stations is pinned and stays");
    h.app.tree_filter("beta");
    assert_eq!(tree_texts(&h), vec!["My stations [0]", "Beta [1]", "  Beta One []"], "a language's name finds the language (and the station whose name has the word too)");
    h.app.tree_filter("alpha t");
    assert_eq!(tree_texts(&h), vec!["My stations [0]", "Alpha [2]", "  Alpha Two []"], "every word must be in the name");
    h.app.tree_filter("2");
    assert_eq!(tree_texts(&h), vec!["My stations [0]"], "the count of a language is not searched: only the pinned root stays");
    h.app.tree_filter("");
    assert_eq!(h.app.tree_rows().len(), 3, "My stations and the two languages");
}

#[test]
fn the_station_on_air_is_marked_in_the_tree_and_its_language_is_opened() {
    let (mut h, p) = host(1280, 720);
    h.event(&UiEvent::Tick);
    assert!(!h.app.tree_is_open("lang/1"));
    p.set_state(RadioState::Playing { station: "Beta One".into(), title: String::new(), kbps: 128 });
    p.set_active(true);
    h.event(&UiEvent::Tick);
    assert!(h.app.tree_is_open("lang/1"), "the language of the station on air is open");
    assert!(!h.app.tree_is_open("lang/0"), "the others stay as they were");
    assert!(tree_texts(&h).contains(&"  Beta One [on air]".to_string()), "{:?}", tree_texts(&h));
}

#[test]
fn a_row_of_the_tree_says_which_tab_and_station_it_is() {
    let (h, _p) = host(1280, 720);
    assert_eq!(h.app.tree_target("my"), Some((0, None)));
    assert_eq!(h.app.tree_target("lang/1"), Some((2, None)), "the tab of a language is its place after My stations");
    assert_eq!(h.app.tree_target("lang/0/1"), Some((1, Some(1))));
    assert_eq!(h.app.tree_target("nonsense"), None);
}

// ---- F-SDK-990: the language search on a narrow pane (the row of tabs) and its chat tool

fn tab_names(l: &DisplayList) -> Vec<String> {
    l.a11y().into_iter().filter(|n| n.role == Role::Tab).map(|n| n.name).collect()
}

#[test]
fn on_a_narrow_pane_g_opens_a_search_field_above_the_tabs_that_keeps_the_matching_languages_and_my_stations() {
    let mut h = demo_host(360, 740);
    let l = size(&mut h, 360, 740);
    let before = tab_names(&l);
    assert!(hit_of(&l, "Search languages").is_none(), "no field until it is asked for: the pictures of a narrow pane do not change");
    ch(&mut h, 'g');
    assert!(h.app.language_filter_has_keys() && h.app.wants_keyboard(), "the keys and the on-screen keyboard go to the field");
    let l = size(&mut h, 360, 740);
    let (_, field) = hit_of(&l, "Search languages").expect("the field is drawn on a narrow pane once it has the keys");
    assert_eq!(field.role, Role::Field);
    type_into(&mut h, "HI");
    let l = size(&mut h, 360, 740);
    assert_eq!(hit_of(&l, "Search languages").unwrap().1.value, "HI");
    // My stations (the open tab) stays; Hindi holds the text; Telugu and English do not
    let tabs = tab_names(&l);
    assert!(tabs.contains(&"My stations".to_string()) && tabs.contains(&"Hindi".to_string()), "{tabs:?}");
    assert!(!tabs.contains(&"Tamil".to_string()) && !tabs.contains(&"Telugu".to_string()) && !tabs.contains(&"English".to_string()), "{tabs:?}");
    // Esc clears and then gives the keys back
    key(&mut h, UiKey::Esc);
    assert_eq!(h.app.language_filter(), "");
    key(&mut h, UiKey::Esc);
    assert!(!h.app.language_filter_has_keys());
    let l = size(&mut h, 360, 740);
    assert!(hit_of(&l, "Search languages").is_none(), "closed again, nothing left over");
    assert_eq!(tab_names(&l), before, "the row is as it was");
    // Enter opens the first match and gives the keys back; the filter stays and so does the field
    ch(&mut h, 'g');
    type_into(&mut h, "hi");
    key(&mut h, UiKey::Enter);
    assert_eq!(h.app.tab_name(), "Hindi");
    assert!(!h.app.language_filter_has_keys());
    assert!(hit_of(&size(&mut h, 360, 740), "Search languages").is_some(), "a kept filter stays in view");
}

#[test]
fn the_open_tab_is_never_hidden_by_the_filter_and_a_tap_on_the_narrow_field_puts_the_keys_there() {
    let mut h = demo_host(360, 740);
    act(&mut h, A_TAB + 2);
    assert_eq!(h.app.tab_name(), "Telugu");
    ch(&mut h, 'g');
    type_into(&mut h, "zz");
    let l = size(&mut h, 360, 740);
    assert!(tab_names(&l).contains(&"Telugu".to_string()), "the tab that is open stays in the row: {:?}", tab_names(&l));
    // the keys go back to the page while the filter is kept; the field stays drawn and a tap puts the keys there again
    key(&mut h, UiKey::Esc);
    assert_eq!(h.app.language_filter(), "");
    type_into(&mut h, "h");
    tap(&mut h, "Next language");
    tap(&mut h, "Search languages");
    assert!(h.app.language_filter_has_keys());
}

#[test]
fn the_chat_tool_narrows_the_languages_opens_one_and_clears_and_asks_nothing_for_it_changes_no_station() {
    let mut h = demo_host(360, 740);
    let specs = <RadioApp as UiApp>::tool_specs(&h.app);
    assert!(specs.iter().all(|t| t.name.starts_with("radioapp_") && !t.description.is_empty() && t.schema.starts_with('{')), "{specs:?}");
    let t = specs.iter().find(|t| t.name == "radioapp_language_search").expect("the tool");
    assert!(!t.ask, "view state only: nothing on the machine changes");
    let a = <RadioApp as UiApp>::run_tool(&mut h.app, "radioapp_language_search", r#"{"words":"i"}"#).unwrap();
    assert!(a.contains("3 of 4") && a.contains("Tamil") && !a.contains("Telugu"), "{a}");
    assert_eq!(h.app.language_filter(), "i");
    let a = <RadioApp as UiApp>::run_tool(&mut h.app, "radioapp_language_search", r#"{"words":"hin","open":true}"#).unwrap();
    assert!(a.contains("Hindi"), "{a}");
    assert_eq!(h.app.tab_name(), "Hindi");
    let a = <RadioApp as UiApp>::run_tool(&mut h.app, "radioapp_language_search", r#"{"words":"qqq","open":true}"#).unwrap();
    assert!(a.contains("0 of 4") && a.to_lowercase().contains("no language"), "{a}");
    assert_eq!(h.app.tab_name(), "Hindi", "nothing matched: nothing opened");
    let a = <RadioApp as UiApp>::run_tool(&mut h.app, "radioapp_language_search", r#"{"words":""}"#).unwrap();
    assert!(a.contains("4 of 4"), "{a}");
    assert_eq!(h.app.language_filter(), "");
    assert!(<RadioApp as UiApp>::run_tool(&mut h.app, "radioapp_language_search", "not json").is_err());
    assert!(<RadioApp as UiApp>::run_tool(&mut h.app, "radioapp_nothing", "{}").is_err());
}

// ---- F-SDK-8701: the tree is the languages' pane: taps, keys and the mark of the station on air

#[test]
fn the_languages_pane_is_a_tree_with_a_chevron_a_count_and_the_station_on_air_marked_in_its_open_language() {
    let p = MemRadio::demo();
    let mut h = host_over(p.clone(), 1280, 720);
    size(&mut h, 1280, 720);
    let l = size(&mut h, 1280, 720);
    assert!(l.texts().contains(&"LANGUAGES") && has(&l, "Search languages") && has(&l, "+ Add station (n)"), "{:?}", l.texts());
    assert!(l.texts().contains(&"4 of 4 languages"), "the foot counts languages, not rows: {:?}", l.texts());
    assert!(hit_of(&l, "Tamil FM 1").is_none(), "folded: no station is a row yet");
    p.set_state(RadioState::Playing { station: "English FM 2".into(), title: String::new(), kbps: 128 });
    p.set_active(true);
    h.event(&UiEvent::Tick);
    let l = size(&mut h, 1280, 720);
    assert!(h.app.tree_is_open("lang/2"), "the language of the station on air is open");
    assert!(hit_of(&l, "English FM 2").is_some() && l.texts().iter().filter(|t| **t == "on air").count() >= 1, "the station is a row and is marked: {:?}", l.texts());
    assert!(hit_of(&l, "Tamil FM 1").is_none(), "the others stay folded");
}

#[test]
fn a_tap_on_a_language_opens_its_tab_a_tap_on_a_station_row_plays_it_and_the_arrow_keys_fold_and_unfold() {
    let p = MemRadio::demo();
    let mut h = host_over(p.clone(), 1280, 720);
    size(&mut h, 1280, 720);
    tap(&mut h, "Hindi");
    assert_eq!(h.app.tab_name(), "Hindi", "a tap on a language opens it");
    // the tap also opened the branch (a tap on the row of a branch flips it): its stations are rows now
    assert!(h.app.tree_is_open("lang/3"));
    tap(&mut h, "Hindi FM 2");
    assert_eq!(h.app.tab_name(), "Hindi");
    assert!(p.calls().iter().any(|c| c.starts_with("play Hindi FM 2 ")), "{:?}", p.calls());
    // the keys of the languages' field walk the same rows: Left closes the branch the cursor is on, Right opens it, Enter opens its tab
    ch(&mut h, 'g');
    assert!(h.app.language_filter_has_keys());
    assert_eq!(h.app.tree_cursor().as_deref(), Some("lang/3"), "the cursor is on the open tab");
    key(&mut h, UiKey::Left);
    assert!(!h.app.tree_is_open("lang/3"));
    key(&mut h, UiKey::Right);
    assert!(h.app.tree_is_open("lang/3"));
    key(&mut h, UiKey::Enter);
    assert_eq!(h.app.tab_name(), "Hindi");
    assert!(!h.app.language_filter_has_keys(), "Enter gives the keys back to the player");
}

#[test]
fn enter_on_a_station_found_by_the_languages_search_plays_it_from_its_own_language() {
    let p = MemRadio::demo();
    let mut h = host_over(p.clone(), 1280, 720);
    size(&mut h, 1280, 720);
    ch(&mut h, 'g');
    type_into(&mut h, "english fm 4");
    // the language holding the match is open and is the first match; one Down reaches the station
    assert_eq!(h.app.language_cursor().as_deref(), Some("English"));
    key(&mut h, UiKey::Down);
    assert_eq!(h.app.tree_cursor().as_deref(), Some("lang/2/3"));
    key(&mut h, UiKey::Enter);
    assert_eq!(h.app.tab_name(), "English");
    assert!(p.calls().iter().any(|c| c.starts_with("play English FM 4 ")), "{:?}", p.calls());
}


/// F-SDK-7495: the second keyboard-walk key (F6, Ctrl+Tab) reaches every button and tab of the first frame, Shift goes back, Enter uses the one the ring
/// is on and Esc takes it away (that the app is never told the key is the SDK host test `second_walk_tests`).
#[test]
fn the_second_walk_key_reaches_every_button_and_esc_takes_the_ring_away() {
    iyakki_ui_sdk::walktest::assert_second_key_walk(&mut host(1280, 720).0);
}

/// F-SDK-9999: the app hands the language shown and the station under the cursor to the core as plain text and takes them back after a restart of the
/// screen program; nothing plays by itself, and any other text changes nothing.
#[test]
fn the_radio_hands_its_language_and_station_over_and_gets_them_back_without_playing() {
    let (mut h, _p) = host(1280, 720);
    key(&mut h, UiKey::Down);
    assert_eq!(h.app.resume_item().as_deref(), Some("state:tab=Alpha;station=Alpha Two"));
    let (mut h2, p2) = host(1280, 720);
    h2.app.open_item("state:tab=Alpha;station=Alpha Two");
    assert_eq!(h2.app.tab_name(), "Alpha");
    assert_eq!(h2.app.cursor_station().map(|s| s.name), Some("Alpha Two".to_string()));
    let (mut h3, _p3) = host(1280, 720);
    h3.app.open_item("state:tab=Beta;station=Beta One");
    assert_eq!(h3.app.tab_name(), "Beta");
    assert!(!p2.calls().iter().any(|c| c.starts_with("play ")), "a restart never starts the sound: {:?}", p2.calls());
    // a language or a station that does not exist, a request from another app, damaged text: nothing changes
    for bad in ["state:tab=Nowhere;station=X", "state:station=Alpha Two", "state:tab=Beta;bogus", "Alpha One", "state:", "state:tab=Beta;station=Alpha One"] {
        let (mut h4, _p4) = host(1280, 720);
        h4.app.open_item(bad);
        assert_eq!(h4.app.tab_name(), if bad.contains("tab=Beta") && !bad.contains("bogus") { "Beta" } else { "Alpha" }, "{bad}");
    }
}

/// F-SDK-9999: a deferred radio that has not asked the port yet has nothing to hand over; a station name the text cannot carry is left out.
#[test]
fn a_radio_not_yet_asked_holds_nothing_and_a_name_with_the_separator_is_left_out() {
    let lazy = RadioApp::deferred(Box::new(MemRadio::new()));
    assert_eq!(lazy.resume_item(), None);
    let p = MemRadio::with_languages(vec![Lang::new("Odd", &[("A;B", "https://odd.example.org/a.mp3")])]);
    let h = host_over(p, 1280, 720);
    assert_eq!(h.app.resume_item().as_deref(), Some("state:tab=Odd"));
}

/// F-SDK-9999: a deferred radio (the WASM tile's start) takes the state before its first heartbeat and keeps it.
#[test]
fn a_deferred_radio_takes_the_state_back_before_its_first_heartbeat() {
    let mut a = RadioApp::deferred(Box::new(MemRadio::new()));
    a.open_item("state:tab=Beta;station=Beta One");
    assert_eq!(a.tab_name(), "Beta");
    assert_eq!(a.resume_item().as_deref(), Some("state:tab=Beta;station=Beta One"));
}

/// A mouse move costs the player no reads of the engine: the levels, state and the rest are read on the heartbeat (the lag of 2026-12-20: eight reads
/// of the audio engine's locks at every move of the mouse, and the dial and bars stuttered when the engine was busy).
#[test]
fn a_mouse_move_does_not_read_the_player_but_a_tick_and_a_press_do() {
    let (mut h, p) = host(900, 600);
    h.tick(10);
    let base = p.level_reads();
    for i in 0..50 {
        h.event(&UiEvent::Pointer(iyakki_ui_sdk::event::Pointer { id: 0, x: 100.0 + i as f32, y: 100.0, phase: Phase::Move, t_ms: 20 + i }));
    }
    assert_eq!(p.level_reads(), base, "50 moves read the player {} times", p.level_reads() - base);
    h.tick(100);
    assert!(p.level_reads() > base, "the heartbeat still follows the player");
}

/// Never block the UI thread: with a port that a worker can read, the heartbeat makes NO call of the port (the levels counter of the fake stands
/// still over 200 heartbeats while the "core" is stuck), the screen follows the worker's newest answer when it comes, and a press reads the port
/// once, exactly, and drops what was read before it.
#[test]
fn the_heartbeat_reads_the_player_through_the_background_reader_and_a_press_reads_it_exactly() {
    use iyakki_testkit::sync::Counter;
    use iyakki_testkit::wait::{wait_until, BUDGET};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::Arc;
    let p = MemRadio::new();
    let (go, calls) = (Arc::new(Counter::new()), Arc::new(AtomicU64::new(0)));
    let (g, c) = (go.clone(), calls.clone());
    p.set_reader(Arc::new(move || {
        let n = c.fetch_add(1, Ordering::SeqCst) + 1;
        g.wait_at_least(n, "the test lets the core answer", BUDGET);
        iyakki_ui_sdk::bgradio::RadioSnapshot { served: true, volume: 77, active: true, state: RadioState::Playing { station: "Beta One".into(), title: String::new(), kbps: 128 }, ..Default::default() }
    }));
    let mut h = host_over(p.clone(), 1280, 720);
    h.event(&UiEvent::Tick); // the first heartbeat loads the lists and starts the reader
    let base = p.level_reads();
    // no clock: the reader is parked on `go` (released only below), so a heartbeat that waited for the core would hang until BUDGET and fail there
    for _ in 0..200 {
        h.event(&UiEvent::Tick);
    }
    assert_eq!(p.level_reads(), base, "a heartbeat made a call of the port on the UI thread");
    assert_ne!(h.app.snap.volume, 77, "nothing answered yet: the screen keeps what it had");
    // the core answers: the next heartbeats show it
    for _ in 0..1000 {
        go.bump();
    }
    wait_until(BUDGET, || {
        h.event(&UiEvent::Tick);
        h.app.snap.volume == 77
    });
    assert!(h.app.snap.active);
    assert_eq!(p.level_reads(), base, "still no call of the port from the heartbeat");
    // a key is a press: ONE exact read of the port (the fake says volume 50, nothing playing), and the reader's older answer is dropped
    key(&mut h, UiKey::Down);
    assert_eq!(p.level_reads(), base + 1, "a press reads the player once");
    assert_eq!(h.app.snap.volume, 50);
}
