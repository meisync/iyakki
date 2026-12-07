//! A client's display-list mode in the shell (F-SDK-29): the checks of opening an app, the frames, the input lines and the audit.

use super::listapp_impl::{HomeOpen, HOME_APP};
use super::tests::*;
use super::*;

fn audit_text(sh: &Shell) -> String {
    std::fs::read_to_string(sh.env.audit.path_buf()).unwrap_or_default()
}

#[test]
fn an_sdk_app_opens_for_a_signed_in_person_gives_frames_and_takes_input_lines_and_is_audited() {
    let (mut sh, _h) = shell_with_users("listapp-ok");
    assert_eq!(sh.list_app_open("sample", 800, 600).unwrap_err().code, "denied", "nobody is signed in");
    login(&mut sh, "root", "rootpass12");
    let first = sh.list_app_open("sample", 800, 600).expect("the first frame");
    assert!(first.starts_with("iyakki-display-list"), "{}", &first[..first.len().min(60)]);
    assert_eq!(sh.list_app_id(), Some("sample"));
    // a key reaches the app and the next frame comes back; the app is still open
    let (next, left) = sh.list_app_input("key tab\nresize 640 480").expect("a frame");
    assert!(next.starts_with("iyakki-display-list") && !left);
    assert_eq!(sh.list_app_id(), Some("sample"));
    assert!(sh.list_app_close() && !sh.list_app_close(), "closing twice is harmless");
    let a = audit_text(&sh);
    assert!(a.contains("client.app.open") && a.contains("client.app.close"), "{a}");
    // the tile on the shell's own screen was never touched
    assert!(!matches!(sh.screen, Screen::App(..)), "the client's app is not the shell's screen");
}

#[test]
fn the_refusals_have_stable_words_and_a_bad_batch_applies_nothing() {
    let (mut sh, _h) = shell_with_users("listapp-refuse");
    login(&mut sh, "root", "rootpass12");
    assert_eq!(sh.list_app_open("chat", 800, 600).unwrap_err().code, "not_found", "only SDK apps can be shown");
    assert_eq!(sh.list_app_open("nope", 800, 600).unwrap_err().code, "not_found");
    assert_eq!(sh.list_app_open("sample", 10, 600).unwrap_err().code, "bad_request");
    assert_eq!(sh.list_app_open("sample", 800, 9000).unwrap_err().code, "bad_request");
    assert_eq!(sh.list_app_input("key enter").unwrap_err().code, "not_open");
    sh.list_app_open("sample", 800, 600).unwrap();
    let e = sh.list_app_input("key enter\nthis is not a line").unwrap_err();
    assert_eq!(e.code, "bad_request");
    assert!(e.message.contains("line 2"), "{}", e.message);
    assert_eq!(sh.list_app_id(), Some("sample"), "a bad batch does not close the app");
}

#[test]
fn a_role_without_the_app_is_refused_and_the_refusal_is_audited() {
    let (mut sh, _h) = shell_with_users("listapp-role");
    login(&mut sh, "gus", "guestpass1");
    let e = sh.list_app_open("sample", 800, 600).unwrap_err();
    assert_eq!(e.code, "denied");
    assert!(e.message.contains("guest"), "{}", e.message);
    assert!(sh.list_app_id().is_none());
    assert!(audit_text(&sh).contains("client.app.denied"));
}

#[test]
fn leaving_the_app_closes_it_and_a_second_open_replaces_the_first() {
    let (mut sh, _h) = shell_with_users("listapp-leave");
    login(&mut sh, "root", "rootpass12");
    sh.list_app_open("markdown", 800, 600).unwrap();
    assert_eq!(sh.list_app_id(), Some("markdown"));
    sh.list_app_open("sample", 800, 600).unwrap();
    assert_eq!(sh.list_app_id(), Some("sample"), "one app at a time");
    assert!(audit_text(&sh).matches("client.app.close").count() >= 1, "the replaced app was closed and audited");
    let (_, left) = sh.list_app_input("key esc").unwrap();
    assert!(left, "Esc on the home page of the app is Back");
    assert!(sh.list_app_id().is_none(), "the person left: the app is closed");
}

// ------------------------------------------------------------------------------------------------------------------ the client's Home (F-MOB-24)

/// The input lines that turn the client's Home (at a pane so big that every group is one page) to tile `label` and tap it.
fn tap_lines(sh: &Shell, label: &str) -> String {
    let data = sh.client_home_data();
    let pages: Vec<_> = data.groups.iter().filter(|g| !g.tiles.is_empty()).collect();
    let (page, index) = pages.iter().enumerate().find_map(|(p, g)| g.tiles.iter().position(|t| t.label == label).map(|i| (p, i))).unwrap_or_else(|| panic!("{label} is not on this Home"));
    format!("{}action {}", "key right\n".repeat(page), 100 + index)
}

const BIG: (u32, u32) = (1280, 4000);

/// The words of a frame: display-list text writes every character that is not a letter, a digit, a dot, a dash or an underscore as %XX.
fn words(frame: &str) -> String {
    let b = frame.as_bytes();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < b.len() {
        match (b[i], b.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(v)) => {
                out.push(v);
                i += 3;
            }
            (c, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[test]
fn the_clients_home_is_the_persons_own_home_as_data_in_the_computers_groups_and_order() {
    let (mut sh, _h) = shell_with_users("clienthome-data");
    assert_eq!(sh.list_app_open(HOME_APP, 360, 740).unwrap_err().code, "denied", "nobody is signed in");
    login(&mut sh, "root", "rootpass12");
    let data = sh.client_home_data();
    // the groups are the built-in ones in the launcher's order, and each tile is in the group the computer's Home puts it in
    let ids: Vec<&str> = data.groups.iter().map(|g| g.id.as_str()).collect();
    let want: Vec<&str> = Group::CHIPS.iter().map(|g| g.id()).filter(|id| ids.contains(id)).collect();
    assert_eq!(ids, want);
    assert_eq!(data.groups[0].label, "Ask & Create");
    let all: Vec<&crate::apps::client_home::HomeTile> = data.groups.iter().flat_map(|g| &g.tiles).collect();
    for t in TILES.iter().filter(|t| t.group.is_some()) {
        let on = all.iter().filter(|x| x.label == t.label).count();
        assert_eq!(on, usize::from(sh.visible_tiles().iter().any(|v| v.label == t.label)), "{} is on the client's Home exactly when it is on the computer's", t.label);
    }
    let chat = all.iter().find(|t| t.label == "CHAT").expect("CHAT");
    assert_eq!((chat.key.as_str(), chat.icon.as_str(), chat.accent), ("sys:chat", "chat", TILES[0].accent));
    assert_eq!(data.groups[0].tiles[0].label, sh_first_home_tile(&sh), "the first tile is the computer's first tile");
    // SETTINGS, which the computer keeps on its top bar, closes the Devices & System group
    assert_eq!(data.groups.iter().find(|g| g.id == "system").and_then(|g| g.tiles.last()).map(|t| t.label.as_str()), Some("SETTINGS"));
    // most icons are ones the SDK draws by name; the rest are drawn as a letter and are few
    let unnamed: Vec<&str> = all.iter().filter(|t| !iyakki_ui_sdk_icon_names().contains(&t.icon.as_str())).map(|t| t.label.as_str()).collect();
    assert!(unnamed.len() * 4 <= all.len(), "too many tiles without an SDK icon: {unnamed:?}");
    // the first frame at phone size is a display list that names the computer's tiles
    let first = sh.list_app_open(HOME_APP, 360, 740).expect("the first frame");
    assert!(first.starts_with("iyakki-display-list") && words(&first).contains("CHAT") && words(&first).contains("Ask & Create"), "{}", &first[..first.len().min(80)]);
    assert_eq!((sh.list_app_id(), sh.list_app_inner()), (Some("home"), None));
    assert!(audit_text(&sh).contains("client.home.open"));
    assert_eq!(sh.list_app_open(HOME_APP, 10, 740).unwrap_err().code, "bad_request");
    assert!(!matches!(sh.screen, Screen::App(..)), "the client's Home is not the shell's screen");
}

fn sh_first_home_tile(sh: &Shell) -> &'static str {
    sh.visible_tiles().into_iter().find(|t| sh.tile_gid(t) == "home").map(|t| t.label).unwrap_or("")
}

fn iyakki_ui_sdk_icon_names() -> Vec<&'static str> {
    crate::apps::client_home::icon_names().to_vec()
}

#[test]
fn a_tap_on_an_sdk_app_shows_it_in_the_client_and_leaving_it_comes_back_to_home() {
    let (mut sh, _h) = shell_with_users("clienthome-sdk");
    login(&mut sh, "root", "rootpass12");
    sh.list_app_open(HOME_APP, BIG.0, BIG.1).unwrap();
    let (frame, left) = sh.list_app_input(&tap_lines(&sh, "SAMPLE")).expect("the app's first frame");
    assert!(frame.starts_with("iyakki-display-list") && !left);
    assert_eq!((sh.list_app_id(), sh.list_app_inner()), (Some("home"), Some("sample")));
    assert!(audit_text(&sh).contains("client.app.open"));
    assert!(!matches!(sh.screen, Screen::App(..)), "an SDK app opened from the client's Home is not put on the shell's screen");
    // input goes to the app now
    let (next, left) = sh.list_app_input("key tab").unwrap();
    assert!(next.starts_with("iyakki-display-list") && !left);
    // leaving the app (Esc on its first page is Back) comes back to Home: the session stays in display-list mode
    // (after the Tab above the first Esc may only take the focus back; the second leaves)
    let (mut home, mut left) = sh.list_app_input("key esc").unwrap();
    for _ in 0..2 {
        if sh.list_app_inner().is_some() {
            (home, left) = sh.list_app_input("key esc").unwrap();
        }
    }
    assert!(!left && words(&home).contains("SAMPLE") && words(&home).contains("waiting for you") == (sh.client_home_data().needs_me() > 0), "back on Home, on the page the app was opened from: {}", &words(&home)[..words(&home).len().min(200)]);
    assert_eq!((sh.list_app_id(), sh.list_app_inner()), (Some("home"), None));
    assert!(audit_text(&sh).contains("client.app.close"));
    // leaving Home itself ends display-list mode
    let (_, left) = sh.list_app_input("key esc").unwrap();
    assert!(left && sh.list_app_id().is_none());
    assert!(audit_text(&sh).contains("client.home.close"));
}

#[test]
fn a_role_without_the_app_gets_a_sentence_on_home_and_the_refusal_is_audited() {
    let (mut sh, _h) = shell_with_users("clienthome-role");
    login(&mut sh, "gus", "guestpass1");
    sh.list_app_open(HOME_APP, BIG.0, BIG.1).unwrap();
    let (frame, left) = sh.list_app_input(&tap_lines(&sh, "SAMPLE")).unwrap();
    assert!(!left && words(&frame).contains("cannot open SAMPLE"), "the sentence is on Home: {}", words(&frame));
    assert_eq!((sh.list_app_id(), sh.list_app_inner()), (Some("home"), None));
    assert!(audit_text(&sh).contains("client.app.denied"));
    // a key that is not on this person's Home opens nothing, whatever the client sends
    assert!(matches!(sh.client_home_open("sys:no-such-tile", 800.0, 600.0), HomeOpen::Refused(_)));
    assert!(matches!(sh.client_home_open("app:calc", 800.0, 600.0), HomeOpen::Refused(_)));
}

#[test]
fn every_tile_of_the_home_opens_as_an_sdk_app_in_the_client_or_on_the_session_screen_and_none_fails() {
    let (mut sh, _h) = shell_with_users("clienthome-all");
    login(&mut sh, "root", "rootpass12");
    let labels: Vec<String> = sh.client_home_data().groups.iter().flat_map(|g| g.tiles.iter().map(|t| t.label.clone())).collect();
    let (mut listed, mut pictured) = (Vec::new(), Vec::new());
    for label in &labels {
        sh.list_app_close();
        sh.list_app_open(HOME_APP, BIG.0, BIG.1).unwrap();
        let (frame, left) = sh.list_app_input(&tap_lines(&sh, label)).unwrap_or_else(|e| panic!("{label}: {} {}", e.code, e.message));
        if left {
            assert!(sh.list_app_id().is_none(), "{label}: display-list mode ended");
            assert!(matches!(sh.screen, Screen::App(..)), "{label}: the app is on the session screen");
            pictured.push(label.as_str());
            key(&mut sh, Key::Esc);
        } else {
            assert!(frame.starts_with("iyakki-display-list"), "{label}");
            assert!(sh.list_app_inner().is_some(), "{label}: an app is shown from Home (a refusal would leave Home showing)");
            listed.push(label.as_str());
        }
    }
    eprintln!("client Home: {} tiles as SDK apps in the client: {listed:?}; {} on the session screen: {pictured:?}", listed.len(), pictured.len());
    // the apps whose only screen is the SDK one are shown in the client; the count of the others falls as apps move onto the SDK
    for must in ["SAMPLE", "MARKDOWN", "CHAT", "RADIO", "USAGE", "FILES", "SETTINGS"] {
        assert!(listed.contains(&must), "{must} is an SDK app and must be shown in the client: {listed:?}");
    }
    assert_eq!(listed.len() + pictured.len(), labels.len());
}
