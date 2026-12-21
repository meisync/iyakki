//! The drop-down of the top-bar microphone button (Dictate, Read aloud, My IYAKKI): its entries, each choice through the core's own paths
//! (the voice right, the consent card, the audit line), the chat tool's request taken on the heartbeat, and the plain tap staying My IYAKKI.
use super::gv_tests::{default_rig, toast, Rig};
use super::tests::*;
use super::*;
use iyakki_agent::micmenu::{self, MicAction};

fn audit_text(r: &Rig) -> String {
    std::fs::read_to_string(r.sh.env.audit.path_buf()).unwrap_or_default()
}

fn drawn(r: &mut Rig) -> Vec<Event> {
    let mut g = Gfx::new(1280, 720);
    r.sh.render(&mut g);
    r.sh.hits().iter().map(|h| h.ev.clone()).collect()
}

#[test]
fn the_mic_button_has_a_small_menu_arrow_and_the_menu_lists_the_three_choices() {
    let mut r = default_rig("mm-list", true);
    let hits = drawn(&mut r);
    assert!(hits.contains(&Event::Tab(gv_impl::MIC)) && hits.contains(&Event::Tab(gv_impl::MENU)), "the button and its arrow");
    assert!(!hits.contains(&Event::Tab(gv_impl::MENU_DICTATE)), "closed: no entries");
    r.sh.handle(&Event::Tab(gv_impl::MENU));
    assert!(r.sh.gv.menu);
    let hits = drawn(&mut r);
    for id in [gv_impl::MENU_DICTATE, gv_impl::MENU_READ, gv_impl::MENU_MY] {
        assert!(hits.contains(&Event::Tab(id)), "entry {id}");
    }
    // the same arrow closes it, so does Esc
    r.sh.handle(&Event::Tab(gv_impl::MENU));
    assert!(!r.sh.gv.menu);
    r.sh.handle(&Event::Tab(gv_impl::MENU));
    r.sh.handle(&Event::Key(Key::Esc));
    assert!(!r.sh.gv.menu, "Esc closes the menu");
}

#[test]
fn a_plain_tap_on_the_mic_is_still_my_iyakki_and_closes_an_open_menu() {
    let mut r = default_rig("mm-tap", true);
    r.sh.handle(&Event::Tab(gv_impl::MENU));
    r.sh.handle(&Event::Tab(gv_impl::MIC));
    assert!(!r.sh.gv.menu);
    assert!(matches!(r.sh.screen, Screen::App(_, PApp::Voice)), "the default action: My IYAKKI listening");
}

#[test]
fn my_iyakki_in_the_menu_starts_listening_with_one_audit_line_and_closes_the_menu() {
    let mut r = default_rig("mm-my", true);
    r.sh.handle(&Event::Tab(gv_impl::MENU));
    r.sh.handle(&Event::Tab(gv_impl::MENU_MY));
    assert!(!r.sh.gv.menu);
    assert!(matches!(r.sh.screen, Screen::App(_, PApp::Voice)));
    assert!(audit_text(&r).contains("voice.mic_menu"), "{}", audit_text(&r));
    assert!(toast(&r.sh).contains("My IYAKKI"), "{}", toast(&r.sh));
}

#[test]
fn my_iyakki_in_the_menu_with_it_off_asks_the_consent_card_and_never_turns_it_on_silently() {
    let mut r = default_rig("mm-my-off", false);
    r.sh.handle(&Event::Tab(gv_impl::MENU));
    r.sh.handle(&Event::Tab(gv_impl::MENU_MY));
    assert!(r.sh.gv.consent && !r.sh.env.voice_settings().my_on);
}

#[test]
fn dictate_in_the_menu_opens_the_voice_tile_on_dictation_and_is_audited() {
    let mut r = default_rig("mm-dict", true);
    r.sh.handle(&Event::Tab(gv_impl::MENU));
    r.sh.handle(&Event::Tab(gv_impl::MENU_DICTATE));
    assert!(!r.sh.gv.menu);
    assert!(matches!(r.sh.screen, Screen::App(_, PApp::Voice)));
    assert!(audit_text(&r).contains("voice.mic_menu") && audit_text(&r).contains("dictate"), "{}", audit_text(&r));
}

#[test]
fn read_aloud_with_nothing_copied_says_so_and_opens_nothing_and_with_a_copied_text_hands_it_to_the_tile() {
    let mut r = default_rig("mm-read", true);
    crate::ui::clipboard::clear();
    r.sh.handle(&Event::Tab(gv_impl::MENU));
    r.sh.handle(&Event::Tab(gv_impl::MENU_READ));
    assert!(toast(&r.sh).contains("Copy the text"), "{}", toast(&r.sh));
    assert!(!matches!(r.sh.screen, Screen::App(_, PApp::Voice)));
    crate::ui::clipboard::remember("Read this to me.");
    r.sh.handle(&Event::Tab(gv_impl::MENU));
    r.sh.handle(&Event::Tab(gv_impl::MENU_READ));
    assert!(matches!(r.sh.screen, Screen::App(_, PApp::Voice)));
    assert!(audit_text(&r).contains("read"), "{}", audit_text(&r));
    // the text itself is never in the audit line
    assert!(!audit_text(&r).contains("Read this to me"));
}

#[test]
fn a_person_without_the_voice_right_gets_one_sentence_and_nothing_starts() {
    let mut r = default_rig("mm-noright", true);
    r.sh.session.as_mut().unwrap().policy.voice = false;
    r.sh.mic_menu_pick(MicAction::Dictate);
    assert!(toast(&r.sh).contains("not allowed"), "{}", toast(&r.sh));
    assert!(!matches!(r.sh.screen, Screen::App(_, PApp::Voice)));
}

#[test]
fn the_chat_tools_approved_request_is_taken_on_the_heartbeat_and_runs_the_same_path() {
    let mut r = default_rig("mm-tool", true);
    let _ = micmenu::take_tool_request();
    micmenu::request_from_tool(MicAction::MyIyakki);
    for _ in 0..3 {
        r.sh.handle(&Event::Tick);
    }
    assert!(matches!(r.sh.screen, Screen::App(_, PApp::Voice)));
    assert!(audit_text(&r).contains("voice.mic_menu"));
    assert!(micmenu::take_tool_request().is_none(), "taken once");
}

#[test]
fn the_menu_has_names_for_the_screen_reader_and_the_wake_phrase_is_not_in_it() {
    let mut r = default_rig("mm-names", true);
    r.sh.handle(&Event::Tab(gv_impl::MENU));
    let mut g = Gfx::new(1280, 720);
    r.sh.render(&mut g);
    let names: Vec<String> = r.sh.hits().iter().map(|h| h.label.clone()).collect();
    for want in ["Dictate", "Read aloud", "My IYAKKI"] {
        assert!(names.iter().any(|n| n.contains(want)), "{want} in {names:?}");
    }
    assert!(!names.iter().any(|n| n.to_lowercase().contains("wake phrase") && n.contains("Dictate")));
}
