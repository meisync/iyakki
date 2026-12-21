//! The tests of the Assistant pane of Dictate (F-SDK-3607), the voice recorder (F-SDK-3605) and My IYAKKI (F-SDK-3606) in the VOICE app on the UI SDK. They are written
//! before the code they test: the first run of this file did not compile (no `with_recorder`, no `with_mine`, no `RecPage`, no `MinePage`), and each behaviour was then written to
//! make its test pass. Everything runs over the in-memory ports: no microphone, speaker, model or file is touched.

use std::path::Path;

use iyakki_ui_sdk::app::UiApp;
use iyakki_ui_sdk::assist::{MemAssist, Revise};
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::dictate::MemDictate;
use iyakki_ui_sdk::event::{Mods, Phase, UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::mine::{MemMine, MineState};
use iyakki_ui_sdk::recorder::MemRecorder;

use super::*;

const SIZES: [(&str, u32, u32); 3] = [("360x740", 360, 740), ("800x480", 800, 480), ("1280x720", 1280, 720)];

struct T {
    h: Host<VoiceApp>,
    ms: u64,
}

impl T {
    fn new(app: VoiceApp, w: u32, hh: u32) -> T {
        T { h: Host::new(app, Look::default(), Arrangement::single(w, hh), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default())), ms: 0 }
    }
    fn page(&mut self) -> DisplayList {
        self.h.record()
    }
    fn beats(&mut self, n: usize) {
        for _ in 0..n {
            self.ms += 10;
            self.h.tick(self.ms);
            self.h.record();
        }
    }
    fn key(&mut self, c: char) {
        self.h.event(&UiEvent::Key(UiKey::Char(c)));
    }
    fn press(&mut self, k: UiKey) {
        self.h.event(&UiEvent::Key(k));
    }
    fn says(&mut self, part: &str) -> bool {
        self.page().texts().iter().any(|t| t.contains(part))
    }
    fn has(&mut self, name: &str) -> bool {
        self.page().a11y().iter().any(|n| n.name == name)
    }
    fn tap(&mut self, name: &str) {
        let l = self.page();
        let (x, y) = l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control named {name}: {:?}", l.a11y().into_iter().map(|n| n.name).collect::<Vec<_>>()));
        self.h.mouse(x, y, Phase::Down, 0);
        self.h.mouse(x, y, Phase::Up, 60);
    }
    fn tool(&mut self, name: &str, args: &str) -> Result<String, String> {
        UiApp::run_tool(&mut self.h.app, name, args)
    }
}

fn voice_app() -> VoiceApp {
    VoiceApp::new(Box::new(MemVoice::demo()))
}

// =====================================================================================================================
// the Assistant pane of Dictate
// =====================================================================================================================

fn dictate_with(a: &MemAssist, w: u32, hh: u32) -> T {
    let d = MemDictate::new().with_assist(a.clone());
    let mut t = T::new(voice_app().with_dictate(Box::new(d)), w, hh);
    t.h.app.open_dictate().unwrap();
    t
}

fn dp(t: &T) -> &DictatePage {
    t.h.app.dictate_page().expect("the Dictate page is open")
}

fn set_text(t: &mut T, s: &str) {
    t.tool("voice_dictate_text_set", &format!("{{\"text\":\"{s}\"}}")).unwrap();
}

#[test]
fn a_host_without_an_assistant_port_shows_no_assistant_pane_and_its_tools_say_so() {
    let mut t = T::new(voice_app().with_dictate(Box::new(MemDictate::new())), 800, 700);
    t.h.app.open_dictate().unwrap();
    assert!(!dp(&t).has_assistant());
    assert!(!t.has("Shorter"));
    assert!(t.tool("voice_dictate_revise", "{\"kind\":\"shorter\"}").unwrap_err().contains("no assistant"));
}

#[test]
fn a_proposal_changes_nothing_until_apply_and_undo_brings_the_old_words_back() {
    let a = MemAssist::new();
    let mut t = dictate_with(&a, 800, 900);
    set_text(&mut t, "one two three four");
    t.tap("Shorter");
    assert!(dp(&t).is_working() || dp(&t).proposal().is_some());
    t.beats(2);
    assert_eq!(dp(&t).proposal(), Some("one two"));
    assert_eq!(dp(&t).transcript(), "one two three four", "nothing changed yet");
    assert!(t.says("nothing changes until you press Apply"));
    t.tap("Apply");
    assert_eq!(dp(&t).transcript(), "one two");
    assert!(dp(&t).proposal().is_none());
    t.tap("Undo");
    assert_eq!(dp(&t).transcript(), "one two three four");
    assert_eq!(a.asked(), vec![(Revise::Shorter, "one two three four".to_string())]);
}

#[test]
fn discard_throws_the_proposal_away_and_formal_and_translate_ask_with_their_words() {
    let a = MemAssist::new();
    let mut t = dictate_with(&a, 800, 900);
    set_text(&mut t, "hello");
    t.tap("Formal");
    t.beats(2);
    t.tap("Discard");
    assert!(dp(&t).proposal().is_none());
    assert_eq!(dp(&t).transcript(), "hello");
    t.key('l');
    t.press(UiKey::Down);
    t.press(UiKey::Enter);
    assert_eq!(dp(&t).language(), "French");
    t.tap("Translate to French");
    t.beats(2);
    assert_eq!(dp(&t).proposal(), Some("[French] hello"));
    assert_eq!(a.asked().iter().map(|x| x.0.clone()).collect::<Vec<_>>(), vec![Revise::Formal, Revise::Translate("French".into())]);
}

#[test]
fn only_the_selected_part_is_sent_and_replaced() {
    let a = MemAssist::new();
    let mut t = dictate_with(&a, 800, 900);
    set_text(&mut t, "keep this. make these words shorter now");
    t.tap("Transcript");
    t.h.event(&UiEvent::KeyMod(UiKey::Home, Mods::CTRL));
    for _ in 0..11 {
        t.h.event(&UiEvent::KeyMod(UiKey::Right, Mods::NONE));
    }
    for _ in 0..28 {
        t.h.event(&UiEvent::KeyMod(UiKey::Right, Mods::SHIFT));
    }
    t.tap("Shorter");
    t.beats(2);
    let sent = a.asked()[0].1.clone();
    assert_eq!(sent, "make these words shorter now");
    t.tap("Apply");
    assert_eq!(dp(&t).transcript(), "keep this. make these words");
}

#[test]
fn a_proposal_is_refused_when_the_words_changed_while_the_assistant_worked() {
    let a = MemAssist::new();
    a.hold(true);
    let mut t = dictate_with(&a, 800, 900);
    set_text(&mut t, "alpha beta");
    t.tap("Shorter");
    t.beats(1);
    assert!(dp(&t).is_working());
    assert!(t.tool("voice_dictate_revise", "{\"kind\":\"formal\"}").unwrap_err().contains("still working"));
    a.release();
    t.beats(1);
    set_text(&mut t, "something else");
    // the proposal is thrown away when the transcript is replaced by a tool
    assert!(dp(&t).proposal().is_none());
    assert!(t.tool("voice_dictate_apply", "{}").is_err());
}

#[test]
fn an_edit_between_the_proposal_and_apply_stops_apply() {
    let a = MemAssist::new();
    let mut t = dictate_with(&a, 800, 900);
    set_text(&mut t, "alpha beta gamma");
    t.tap("Shorter");
    t.beats(2);
    t.tap("Transcript");
    t.h.event(&UiEvent::Text("X".into()));
    t.tap("Apply");
    assert!(t.says("changed while the assistant worked"));
    assert!(dp(&t).transcript().contains('X') && dp(&t).transcript().contains("gamma"));
}

#[test]
fn a_model_on_another_machine_asks_first_and_a_failure_leaves_the_text() {
    let a = MemAssist::needs_consent("llm.example");
    let mut t = dictate_with(&a, 800, 900);
    set_text(&mut t, "some words");
    t.tap("Formal");
    assert!(a.asked().is_empty(), "nothing is sent before the yes");
    assert!(dp(&t).in_dialog());
    t.key('y');
    assert_eq!(a.asked().len(), 1);
    a.fails("The model did not answer.");
    t.beats(2);
    assert!(dp(&t).proposal().is_some());
    t.tap("Discard");
    a.fails("The model did not answer.");
    t.tap("Formal");
    t.beats(2);
    assert!(t.says("The model did not answer."));
    assert_eq!(dp(&t).transcript(), "some words");
    let a2 = MemAssist::needs_consent("llm.example");
    let mut t2 = dictate_with(&a2, 800, 900);
    set_text(&mut t2, "some words");
    t2.tap("Formal");
    t2.key('n');
    assert!(a2.asked().is_empty());
}

#[test]
fn a_typed_instruction_is_sent_with_enter_and_no_model_is_a_sentence() {
    let a = MemAssist::new();
    let mut t = dictate_with(&a, 800, 900);
    set_text(&mut t, "give me that");
    t.key('i');
    t.h.event(&UiEvent::Text("be polite".into()));
    t.press(UiKey::Enter);
    t.beats(2);
    assert_eq!(a.asked()[0].0, Revise::Say("be polite".into()));
    assert_eq!(dp(&t).proposal(), Some("give me that (be polite)"));
    let none = MemAssist::no_model();
    let mut t2 = dictate_with(&none, 800, 900);
    set_text(&mut t2, "x");
    t2.tap("Shorter");
    assert!(t2.says("No chat model"));
}

#[test]
fn show_original_swaps_the_corrected_words_for_the_heard_ones_and_back_and_read_back_goes_to_read_aloud() {
    let a = MemAssist::new();
    let d = MemDictate::new().with_assist(a.clone());
    d.will_say(&["hello world"]);
    let mut t = T::new(voice_app().with_dictate(Box::new(d.clone())), 800, 900);
    t.h.app.open_dictate().unwrap();
    t.tool("voice_dictate_fix_set", "{\"on\":true}").unwrap();
    t.tool("voice_dictate_start", "{}").unwrap();
    t.tool("voice_dictate_stop", "{}").unwrap();
    t.beats(2);
    assert_eq!(dp(&t).transcript(), "Hello world.");
    t.tap("Show original");
    assert_eq!(dp(&t).transcript(), "hello world");
    assert!(dp(&t).shows_original());
    t.tap("Show corrected");
    assert_eq!(dp(&t).transcript(), "Hello world.");
    t.tap("Read back");
    assert!(t.h.app.dictate_page().is_none(), "the page closes");
    assert_eq!(t.h.app.text(), "Hello world.");
    assert!(t.h.app.is_reading(), "Read aloud reads it");
}

#[test]
fn the_assistant_tools_ask_where_they_change_or_send_text_and_do_what_the_buttons_do() {
    let specs = dictate_tool_specs();
    for (n, asks) in [("voice_dictate_revise", true), ("voice_dictate_apply", true), ("voice_dictate_undo", true), ("voice_dictate_original", true), ("voice_dictate_readback", true), ("voice_dictate_discard", false)] {
        assert_eq!(specs.iter().find(|s| s.name == n).unwrap_or_else(|| panic!("{n}")).ask, asks, "{n}");
    }
    let a = MemAssist::new();
    let mut t = dictate_with(&a, 800, 900);
    assert!(t.tool("voice_dictate_revise", "{\"kind\":\"shorter\"}").unwrap_err().contains("no text"));
    set_text(&mut t, "a b c d");
    assert!(t.tool("voice_dictate_revise", "{\"kind\":\"nope\"}").is_err());
    assert!(t.tool("voice_dictate_revise", "{\"kind\":\"translate\",\"language\":\"Klingon\"}").unwrap_err().contains("offers"));
    assert!(t.tool("voice_dictate_revise", "{\"kind\":\"say\",\"instruction\":\"  \"}").is_err());
    t.tool("voice_dictate_revise", "{\"kind\":\"shorter\"}").unwrap();
    t.beats(2);
    t.tool("voice_dictate_apply", "{}").unwrap();
    assert_eq!(dp(&t).transcript(), "a b");
    t.tool("voice_dictate_undo", "{}").unwrap();
    assert_eq!(dp(&t).transcript(), "a b c d");
    assert!(t.tool("voice_dictate_undo", "{}").is_err());
    assert!(t.tool("voice_dictate_discard", "{}").is_err());
    assert!(t.tool("voice_dictate_readback", "{}").unwrap().contains("Read aloud"));
}

// =====================================================================================================================
// the voice recorder
// =====================================================================================================================

fn rec_app(r: &MemRecorder, w: u32, hh: u32) -> T {
    let mut t = T::new(voice_app().with_recorder(Box::new(r.clone())), w, hh);
    t.h.app.open_recorder().unwrap();
    t
}

fn rp(t: &T) -> &RecPage {
    t.h.app.recorder_page().expect("the recorder page is open")
}

#[test]
fn an_app_without_a_recorder_has_no_button_and_no_tools_and_one_with_it_opens_and_records_nothing() {
    let mut t = T::new(voice_app(), 800, 700);
    assert!(!t.has("Record only"));
    assert!(!UiApp::tool_specs(&t.h.app).iter().any(|s| s.name.starts_with("voice_rec_")));
    assert!(t.tool("voice_rec_status", "{}").is_err());
    let r = MemRecorder::new();
    let mut t = T::new(voice_app().with_recorder(Box::new(r.clone())), 800, 700);
    t.tap("Dictate");
    assert!(t.h.app.recorder_page().is_some());
    t.beats(3);
    assert!(r.asked().is_empty() && !rp(&t).is_recording());
    assert!(t.says("Not recording") && t.says("Meeting notes"));
    t.press(UiKey::Esc);
    assert!(t.h.app.recorder_page().is_none());
}

#[test]
fn record_shows_the_level_and_stop_saves_and_selects_the_new_recording() {
    let r = MemRecorder::empty();
    let mut t = rec_app(&r, 800, 700);
    assert!(t.says("No recordings yet"));
    t.tap("Start recording");
    assert!(rp(&t).is_recording());
    r.hear(0.5);
    r.elapse(75);
    t.beats(1);
    assert!(t.says("Recording · 1:15 of 5:00"));
    t.tap("Stop");
    t.beats(1);
    assert_eq!(rp(&t).names(), vec!["Recording 1".to_string()]);
    assert!(t.says("Saved as Recording 1"));
    assert!(!rp(&t).is_recording());
}

#[test]
fn escape_while_recording_stops_and_keeps_and_the_limit_saves_by_itself() {
    let r = MemRecorder::empty();
    let mut t = rec_app(&r, 800, 700);
    t.h.event(&UiEvent::KeyMod(UiKey::Enter, Mods::CTRL));
    r.elapse(5);
    t.press(UiKey::Esc);
    assert_eq!(rp(&t).names().len(), 1);
    assert!(t.h.app.recorder_page().is_some(), "the first Esc only stops");
    t.h.event(&UiEvent::KeyMod(UiKey::Enter, Mods::CTRL));
    r.elapse(300);
    t.beats(1);
    assert_eq!(rp(&t).names().len(), 2);
    assert!(!rp(&t).is_recording());
}

#[test]
fn refusals_are_sentences_and_a_failed_save_is_shown() {
    let mut t = rec_app(&MemRecorder::no_mic(), 800, 700);
    t.tap("Start recording");
    assert!(t.says("No microphone"));
    let r = MemRecorder::new();
    r.hold_by_dictation(true);
    let mut t = rec_app(&r, 800, 700);
    t.tap("Start recording");
    assert!(t.says("Dictate is using the microphone"));
    let r = MemRecorder::new();
    r.disk_full(true);
    let mut t = rec_app(&r, 800, 700);
    t.tap("Start recording");
    t.tap("Stop");
    t.beats(1);
    assert!(t.says("no room left"));
}

#[test]
fn play_stops_when_asked_and_when_it_ends_and_rename_and_delete_keep_the_list_straight() {
    let r = MemRecorder::new();
    let mut t = rec_app(&r, 800, 700);
    t.tap("Recording Idea");
    t.tap("Play");
    assert_eq!(rp(&t).playing(), Some("Idea"));
    t.tap("Stop playing");
    assert!(rp(&t).playing().is_none());
    t.key(' ');
    r.finish_play();
    t.beats(1);
    assert!(rp(&t).playing().is_none());
    t.tap("Rename");
    assert!(rp(&t).in_dialog());
    for _ in 0..4 {
        t.press(UiKey::Backspace);
    }
    t.h.event(&UiEvent::Text("Plan".into()));
    t.press(UiKey::Enter);
    assert!(rp(&t).names().contains(&"Plan".to_string()), "{:?}", rp(&t).names());
    assert_eq!(rp(&t).selected().unwrap().name, "Plan");
}

#[test]
fn delete_asks_first_and_no_keeps_the_recording() {
    let r = MemRecorder::new();
    let mut t = rec_app(&r, 800, 700);
    t.tap("Recording Idea");
    t.tap("Delete");
    assert!(rp(&t).in_dialog());
    assert!(!r.asked().iter().any(|a| a.starts_with("delete")), "nothing deleted before the yes");
    t.key('n');
    assert!(r.names().contains(&"Idea".to_string()));
    t.tap("Delete");
    t.key('y');
    assert!(!r.names().contains(&"Idea".to_string()));
    assert!(t.says("Deleted Idea"));
}

#[test]
fn the_recorder_tools_ask_where_a_file_or_the_microphone_or_the_speaker_is_used() {
    for (n, asks) in [("voice_rec_start", true), ("voice_rec_play", true), ("voice_rec_rename", true), ("voice_rec_delete", true), ("voice_rec_status", false), ("voice_rec_stop", false), ("voice_rec_stop_play", false), ("voice_rec_open", false)] {
        assert_eq!(recorder_tool_specs().iter().find(|s| s.name == n).unwrap_or_else(|| panic!("{n}")).ask, asks, "{n}");
    }
    let r = MemRecorder::new();
    let mut t = T::new(voice_app().with_recorder(Box::new(r.clone())), 800, 700);
    assert!(t.tool("voice_rec_open", "{}").unwrap().contains("records nothing"));
    assert!(r.asked().is_empty());
    assert!(t.tool("voice_rec_status", "{}").unwrap().contains("2 saved"));
    assert!(t.tool("voice_rec_stop", "{}").unwrap_err().contains("not recording"));
    assert!(t.tool("voice_rec_start", "{}").unwrap().contains("Recording"));
    t.tool("voice_rec_stop", "{}").unwrap();
    assert!(t.tool("voice_rec_play", "{\"name\":\"Nope\"}").unwrap_err().contains("no recording"));
    t.tool("voice_rec_play", "{\"name\":\"Idea\"}").unwrap();
    t.tool("voice_rec_stop_play", "{}").unwrap();
    t.tool("voice_rec_rename", "{\"name\":\"Idea\",\"to\":\"Plan\"}").unwrap();
    assert!(t.tool("voice_rec_rename", "{\"name\":\"Plan\",\"to\":\"Meeting notes\"}").is_err());
    t.tool("voice_rec_delete", "{\"name\":\"Plan\"}").unwrap();
    assert!(!r.names().contains(&"Plan".to_string()));
    assert!(t.tool("voice_rec_delete", "{}").is_err());
}

// =====================================================================================================================
// My IYAKKI
// =====================================================================================================================

fn mine_app(m: &MemMine, w: u32, hh: u32) -> T {
    let mut t = T::new(voice_app().with_mine(Box::new(m.clone())), w, hh);
    t.h.app.open_mine().unwrap();
    t
}

#[test]
fn an_app_without_the_assistant_has_no_button_and_no_tools() {
    let mut t = T::new(voice_app(), 800, 700);
    assert!(!t.has("My IYAKKI"));
    assert!(!UiApp::tool_specs(&t.h.app).iter().any(|s| s.name.starts_with("voice_mine_")));
}

#[test]
fn the_microphone_opens_only_on_talk_and_the_indicator_follows_the_port() {
    let m = MemMine::new();
    let mut t = mine_app(&m, 800, 700);
    t.beats(3);
    assert!(m.asked().is_empty());
    assert!(t.says("Idle"));
    t.tap("Talk");
    t.beats(1);
    assert!(t.says("Listening: the microphone is open"));
    m.go(MineState::Thinking);
    t.beats(1);
    assert!(t.says("Thinking") && !t.says("microphone is open"));
    m.hears("what time is it");
    m.says("It is noon.");
    t.beats(1);
    assert!(t.says("what time is it") && t.says("It is noon."));
    t.tap("Stop");
    t.beats(1);
    assert!(t.says("Idle"));
}

#[test]
fn the_page_and_the_status_tool_name_the_model_the_assistant_answers_with() {
    let m = MemMine::new();
    let mut t = mine_app(&m, 800, 700);
    t.beats(1);
    assert!(!t.says("Answers with"), "no model is named while none runs");
    m.uses("lemonade-local/Qwen2.5-VL-3B-Instruct-GGUF (the chat model of Settings -> Models)");
    t.beats(1);
    assert!(t.says("Answers with") && t.says("Qwen2.5-VL-3B"));
    let mut t = T::new(voice_app().with_mine(Box::new(m.clone())), 800, 700);
    assert!(t.tool("voice_mine_status", "{}").unwrap().contains("Qwen2.5-VL-3B"));
}

#[test]
fn while_a_yes_or_no_is_awaited_the_page_counts_down_listening_for_yes_or_no() {
    let m = MemMine::new();
    let mut t = mine_app(&m, 800, 700);
    t.beats(1);
    assert!(!t.says("Listening for yes or no"));
    m.awaiting_answer(Some(8_000));
    t.beats(1);
    assert!(t.says("Listening for yes or no (8 s)"));
    m.awaiting_answer(Some(2_300));
    t.beats(1);
    assert!(t.says("Listening for yes or no (3 s)"));
    m.awaiting_answer(None);
    t.beats(1);
    assert!(!t.says("Listening for yes or no"));
}

#[test]
fn mute_unmute_and_the_off_switch_say_what_they_did_and_refuse_in_words() {
    let m = MemMine::off();
    let mut t = mine_app(&m, 800, 700);
    assert!(t.says("Off"));
    t.key('t');
    assert!(t.says("is off"), "talk while off is a sentence");
    t.tap("Turn on");
    t.beats(1);
    assert!(t.says("Idle"));
    t.tap("Mute");
    t.beats(1);
    assert!(t.says("Muted"));
    t.tap("Talk");
    assert!(t.says("muted"));
    t.tap("Unmute");
    t.tap("Turn off");
    t.beats(1);
    assert!(t.says("Off"));
    let mut t = mine_app(&MemMine::no_engine(), 800, 700);
    t.tap("Turn on");
    assert!(t.says("No speech engine"));
}

#[test]
fn an_approval_card_is_answered_by_a_tap_or_a_key_only_and_no_tool_can_answer_it() {
    let m = MemMine::new();
    let mut t = mine_app(&m, 800, 700);
    m.raise(1, "files_delete", "Delete notes.txt");
    m.raise(2, "wifi_join", "Join Home");
    t.beats(1);
    assert!(t.says("Delete notes.txt") && t.says("files_delete"));
    t.tap("Allow files_delete");
    t.tap("Deny wifi_join");
    assert_eq!(m.asked(), vec!["answer files_delete allow".to_string(), "answer wifi_join deny".to_string()]);
    t.beats(1);
    assert!(!t.says("Delete notes.txt"));
    m.raise(3, "x_tool", "Do x");
    t.beats(1);
    t.key('y');
    assert_eq!(m.asked().last().unwrap(), "answer x_tool allow");
    for s in UiApp::tool_specs(&t.h.app) {
        assert!(!["answer", "approve", "allow", "deny"].iter().any(|w| s.name.contains(w)), "{} could answer a card", s.name);
    }
}

#[test]
fn the_my_iyakki_tools_ask_where_the_microphone_or_a_setting_changes() {
    for (n, asks) in [("voice_mine_open", false), ("voice_mine_status", false), ("voice_mine_talk", true), ("voice_mine_stop", false), ("voice_mine_mute", true), ("voice_mine_enable", true)] {
        assert_eq!(mine_tool_specs().iter().find(|s| s.name == n).unwrap_or_else(|| panic!("{n}")).ask, asks, "{n}");
    }
    let m = MemMine::new();
    let mut t = T::new(voice_app().with_mine(Box::new(m.clone())), 800, 700);
    assert!(t.tool("voice_mine_open", "{}").unwrap().contains("microphone opens only"));
    assert!(m.asked().is_empty());
    assert!(t.tool("voice_mine_status", "{}").unwrap().contains("Idle"));
    t.tool("voice_mine_talk", "{}").unwrap();
    assert!(t.tool("voice_mine_status", "{}").unwrap().contains("Listening"));
    t.tool("voice_mine_stop", "{}").unwrap();
    t.tool("voice_mine_mute", "{\"on\":true}").unwrap();
    assert!(t.tool("voice_mine_talk", "{}").unwrap_err().contains("muted"));
    assert!(t.tool("voice_mine_mute", "{}").is_err());
    t.tool("voice_mine_enable", "{\"on\":false}").unwrap();
    assert!(t.tool("voice_mine_status", "{}").unwrap().contains("Off"));
}

// =====================================================================================================================
// the rules every SDK app follows, for these pages
// =====================================================================================================================

#[test]
fn every_control_of_the_new_pages_is_named_inside_the_pane_and_big_enough_at_three_sizes_and_text_3x() {
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                for state in ["assist-idle", "assist-proposal", "assist-lang", "rec-list", "rec-recording", "rec-delete", "rec-rename", "mine-idle", "mine-cards"] {
                    let mut t = match state {
                        s if s.starts_with("assist") => dictate_with(&MemAssist::new(), w, hh),
                        s if s.starts_with("rec") => rec_app(&MemRecorder::new(), w, hh),
                        _ => mine_app(&MemMine::new(), w, hh),
                    };
                    t.h.touch = touch;
                    t.h.text_scale = scale;
                    match state {
                        "assist-proposal" => {
                            set_text(&mut t, "one two three four five six");
                            t.tool("voice_dictate_revise", "{\"kind\":\"shorter\"}").unwrap();
                            t.beats(2);
                        }
                        "assist-lang" => {
                            t.tool("voice_dictate_text_set", "{\"text\":\"hi\"}").unwrap();
                            t.key('i');
                            t.press(UiKey::Esc);
                            t.key('l');
                        }
                        "rec-recording" => {
                            t.key('r');
                        }
                        "rec-delete" => {
                            t.key('x');
                        }
                        "rec-rename" => {
                            t.key('n');
                        }
                        "mine-cards" => {
                            let m = MemMine::new();
                            m.raise(1, "files_delete", "Delete notes.txt");
                            t = mine_app(&m, w, hh);
                            t.h.touch = touch;
                            t.h.text_scale = scale;
                            t.beats(1);
                        }
                        _ => {}
                    }
                    let l = t.page();
                    for n in l.a11y() {
                        assert!(!n.name.is_empty(), "a control has no name at {state} {w}x{hh}, text x{scale}");
                        assert!(n.rect.x >= -0.5 && n.rect.y >= -0.5 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= hh as f32 + 0.5, "`{}` leaves the pane at {state} {w}x{hh}, text x{scale}: {:?}", n.name, n.rect);
                        if touch && matches!(n.role, Role::Button) && n.name != "Scroll bar" {
                            assert!(n.rect.h >= 44.0 - 0.5, "`{}` is {} high on touch at {state} {w}x{hh}, text x{scale}", n.name, n.rect.h);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn the_new_page_sources_keep_the_sdk_rules() {
    for f in ["src/dictatepage.rs", "src/recpage.rs", "src/minepage.rs"] {
        let code = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(f)).unwrap();
        let bad = iyakki_ui_sdk::lint::style_literals(&code);
        assert!(bad.is_empty(), "{f} has styling numbers:\n{}", bad.join("\n"));
        for b in ["rgb(", "rgba(", "Color::new(", "std::fs", "std::net", "std::process", "std::thread", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_tile", "\"/proc", "\"/sys", "\"/dev", "arecord", "alsa", "aplay"] {
            assert!(!code.contains(b), "{f} contains `{b}`: the microphone, the speaker and the files are the core's");
        }
    }
}

// ---- F-SDK-7700 (test first): the words the assistant changed are marked in the proposal

#[test]
fn the_words_the_assistant_added_are_marked_in_the_proposal_and_the_kept_words_are_not() {
    let a = MemAssist::new();
    let mut t = dictate_with(&a, 800, 900);
    set_text(&mut t, "hello world");
    t.tap("Formal");
    t.beats(2);
    assert_eq!(dp(&t).proposal(), Some("Dear reader, hello world"));
    let l = t.page();
    let colour_of = |word: &str| -> Vec<[u8; 4]> { l.ops.iter().filter_map(|o| if let Op::Text { text, color, .. } = o { (text == word).then_some(*color) } else { None }).collect() };
    let kept = colour_of("hello");
    let added = colour_of("Dear");
    assert!(!added.is_empty(), "the added word is drawn on its own: {:?}", l.texts());
    assert!(kept.iter().all(|k| !added.contains(k)), "the added word has another colour than the kept ones: {added:?} against {kept:?}");
    assert!(t.says("Changed words are marked"), "a line says what the colour means");
    // the whole proposal is still one control with its whole text (a reader of the screen hears it whole)
    assert!(t.page().ops.iter().any(|o| matches!(o, Op::Hit(_, h) if h.name == "Proposal" && h.value == "Dear reader, hello world")));
}

#[test]
fn a_proposal_that_only_takes_words_away_marks_nothing_and_says_so() {
    let a = MemAssist::new();
    let mut t = dictate_with(&a, 800, 900);
    set_text(&mut t, "one two three four");
    t.tap("Shorter");
    t.beats(2);
    assert_eq!(dp(&t).proposal(), Some("one two"));
    assert!(t.says("Words were only taken away"), "{:?}", t.page().texts());
}

// ---- F-SDK-7701 (test first): a spoken instruction

/// The Dictate page whose assistant can listen for one instruction (it will hear `words`).
fn say_with(a: &MemAssist) -> T {
    dictate_with(a, 800, 900)
}

#[test]
fn a_spoken_instruction_is_listened_for_once_put_in_the_instruction_line_and_never_sent() {
    let a = MemAssist::with_voice("make it sound polite");
    let mut t = say_with(&a);
    set_text(&mut t, "hello world");
    assert!(t.has("Say an instruction"));
    t.tap("Say an instruction");
    assert!(dp(&t).is_listening(), "it listens only after the person pressed the button");
    assert!(t.has("Stop listening"));
    a.finish();
    t.beats(2);
    assert!(!dp(&t).is_listening());
    assert_eq!(dp(&t).instruction(), "make it sound polite", "the heard words are in the instruction line");
    assert!(a.asked().is_empty(), "nothing was sent to the model: {:?}", a.asked());
    assert!(t.says("has not run"), "{:?}", t.page().texts());
    // the person sends it (or edits it first)
    t.tap("Send instruction");
    t.beats(2);
    assert_eq!(a.asked().len(), 1);
}

#[test]
fn an_assistant_that_cannot_listen_has_no_say_button_and_its_tool_says_so() {
    let a = MemAssist::new();
    let mut t = say_with(&a);
    assert!(!t.has("Say an instruction"));
    assert!(t.tool("voice_dictate_say", "{}").unwrap_err().contains("not available"));
}

#[test]
fn a_dictation_and_a_spoken_instruction_do_not_run_together_and_stop_ends_the_listening() {
    let a = MemAssist::with_voice("shorter please");
    let mut t = say_with(&a);
    t.tap("Say an instruction");
    assert!(dp(&t).is_listening());
    // the microphone is held by the listening: Record says why and does not start
    t.h.event(&UiEvent::KeyMod(UiKey::Enter, Mods::CTRL));
    t.beats(1);
    assert!(!dp(&t).is_recording(), "Record did not start while listening");
    assert!(t.says("instruction"), "{:?}", t.page().texts());
    // Stop listening keeps what was heard
    t.tap("Stop listening");
    t.beats(2);
    assert!(!dp(&t).is_listening());
    assert_eq!(dp(&t).instruction(), "shorter please");
    // and the other way: while a dictation records, Say an instruction refuses
    t.h.event(&UiEvent::KeyMod(UiKey::Enter, Mods::CTRL));
    t.beats(1);
    assert!(dp(&t).is_recording());
    t.tap("Say an instruction");
    assert!(!dp(&t).is_listening(), "the dictation holds the microphone");
}

#[test]
fn a_speech_engine_on_another_machine_asks_first_before_an_instruction_is_listened_for() {
    let a = MemAssist::with_voice("make it formal");
    let d = MemDictate::needs_consent("stt.example").with_assist(a.clone());
    let mut t = T::new(voice_app().with_dictate(Box::new(d)), 800, 900);
    t.h.app.open_dictate().unwrap();
    t.tap("Say an instruction");
    assert!(t.says("stt.example"), "the card names the machine: {:?}", t.page().texts());
    assert!(!dp(&t).is_listening());
    t.key('n');
    t.beats(1);
    assert!(!dp(&t).is_listening(), "a no listens to nothing");
    t.tap("Say an instruction");
    t.key('y');
    t.beats(1);
    assert!(dp(&t).is_listening(), "a yes starts the listening");
}

#[test]
fn the_say_tool_asks_and_does_what_the_button_does() {
    assert!(dictate_tool_specs().iter().find(|s| s.name == "voice_dictate_say").expect("a tool for the button").ask);
    let a = MemAssist::with_voice("translate it");
    let mut t = say_with(&a);
    t.tool("voice_dictate_say", "{}").unwrap();
    assert!(dp(&t).is_listening());
    assert!(t.tool("voice_dictate_say", "{}").unwrap_err().contains("already"));
    a.finish();
    t.beats(2);
    assert_eq!(dp(&t).instruction(), "translate it");
}

// F-SDK-7701 (the nothing-heard path, test first): a listening that hears no words says so, leaves the instruction line empty and sends nothing.
#[test]
fn a_silent_instruction_says_nothing_was_heard_and_leaves_the_line_empty() {
    let a = MemAssist::with_voice("");
    let mut t = say_with(&a);
    set_text(&mut t, "hello world");
    t.tap("Say an instruction");
    assert!(dp(&t).is_listening());
    a.finish();
    t.beats(2);
    assert!(!dp(&t).is_listening(), "the listening ends after the pause");
    assert_eq!(dp(&t).instruction(), "", "nothing was heard, so nothing is in the instruction line");
    assert!(t.says("did not hear an instruction"), "{:?}", t.page().texts());
    assert!(a.asked().is_empty(), "nothing is sent to the model");
    assert!(t.has("Say an instruction"), "the button is back for another try");
}

// =====================================================================================================================
// never fail silently (lane voiceerr, 2026-12-17): a failed step shows its reason in words, not only "Idle"
// =====================================================================================================================

const PAID_OUT: &str = "Google answered with an unexpected status (402). Google said: Your prepayment credits are depleted. Please go to AI Studio at https://aistudio.google.com/projects to manage your project and billing. Adding funds can also be done from the account page.";
const BIG_SIZES: [(u32, u32); 4] = [(800, 480), (1280, 720), (1920, 1200), (2560, 1600)];

fn all_text(t: &mut T) -> String {
    t.page().texts().join(" ")
}

fn nothing_runs_off_the_right_edge(t: &mut T, w: u32, hh: u32, what: &str) {
    for o in &t.page().ops {
        if let Op::Text { x, size, style, text, .. } = o {
            let right = x + iyakki_ui_sdk::list::approx_measure(*size, text, *style);
            assert!(right <= w as f32 + 1.0, "{what}: `{text}` runs to {right} on a {w}x{hh} screen");
        }
    }
}

#[test]
fn a_402_from_the_model_is_shown_in_words_with_what_to_do_and_not_only_idle() {
    let m = MemMine::new();
    let mut t = mine_app(&m, 1280, 720);
    t.tap("Talk");
    m.go(MineState::Thinking);
    t.beats(1);
    m.fails(PAID_OUT);
    t.beats(1);
    let s = all_text(&mut t);
    assert!(s.contains("Failed:") && s.contains("402") && s.contains("credits are depleted"), "{s}");
    assert!(s.contains("Settings > Models") && s.contains("top up"), "{s}");
}

#[test]
fn each_failing_kind_has_its_own_words() {
    for (why, part) in [("The model said: too many requests (429)", "too many requests"), ("Could not reach the provider: connection refused", "could not be reached"), ("No microphone was found on this computer.", "Settings > Voice"), ("Google refused the key (401).", "did not accept the key")] {
        let m = MemMine::new();
        let mut t = mine_app(&m, 1280, 720);
        m.fails(why);
        t.beats(1);
        let s = all_text(&mut t);
        assert!(s.contains("Failed:") && s.contains(part), "{why}: {s}");
    }
}

#[test]
fn other_configured_models_are_named_in_the_offer_and_nothing_is_switched() {
    let m = MemMine::new();
    let mut t = mine_app(&m, 1280, 720);
    m.others(&["openai/gpt-4o", "ollama/llama3"]);
    m.fails(PAID_OUT);
    t.beats(1);
    let s = all_text(&mut t);
    assert!(s.contains("openai/gpt-4o") && s.contains("nothing is switched"), "{s}");
    assert!(!m.asked().iter().any(|a| a.contains("model")), "no switch was asked: {:?}", m.asked());
}

#[test]
fn talk_again_clears_the_failure_and_the_status_tool_names_it() {
    let m = MemMine::new();
    let mut t = mine_app(&m, 1280, 720);
    m.fails(PAID_OUT);
    t.beats(1);
    let said = t.tool("voice_mine_status", "{}").unwrap();
    assert!(said.contains("failed") && said.contains("402"), "{said}");
    t.tap("Talk");
    t.beats(1);
    assert!(!all_text(&mut t).contains("Failed:"));
}

#[test]
fn a_long_failure_wraps_inside_the_screen_at_three_big_sizes() {
    for (w, hh) in BIG_SIZES {
        let m = MemMine::new();
        let mut t = mine_app(&m, w, hh);
        m.fails(PAID_OUT);
        t.beats(1);
        nothing_runs_off_the_right_edge(&mut t, w, hh, "My IYAKKI");
        // the provider's whole sentence can be read (not cut after three rows)
        let s = all_text(&mut t);
        assert!(s.contains("billing"), "{w}x{hh}: {s}");
    }
}

#[test]
fn a_long_error_banner_wraps_on_dictate_and_read_aloud_too() {
    for (w, hh) in BIG_SIZES {
        let d = MemDictate::new();
        d.stt_fails(PAID_OUT);
        let mut t = T::new(voice_app().with_dictate(Box::new(d.clone())), w, hh);
        t.h.app.open_dictate().unwrap();
        t.tool("voice_dictate_text_set", "{\"text\":\"keep this\"}").unwrap();
        t.tap("Start recording");
        t.beats(1);
        t.tap("Stop");
        t.beats(3);
        nothing_runs_off_the_right_edge(&mut t, w, hh, "Dictate");
        let s = all_text(&mut t);
        assert!(s.contains("402") && s.contains("billing"), "{w}x{hh}: {s}");
        assert!(s.contains("keep this"), "the text area keeps what was captured: {s}");
        assert!(t.has("Start recording"), "the Record button is back: {s}");
    }
}

// =====================================================================================================================
// My IYAKKI keeps listening and stops itself when idle (owner 2026-12-17)
// =====================================================================================================================

#[test]
fn the_page_offers_the_idle_choices_with_one_minute_as_the_default_and_saves_a_choice() {
    let m = MemMine::new();
    let mut t = mine_app(&m, 800, 900);
    t.beats(2);
    assert_eq!(m.idle_limit(), 60);
    assert!(t.says("Stop listening after being idle for: 1 minute"));
    for n in ["Idle 30 seconds", "Idle 1 minute", "Idle 5 minutes", "Idle never"] {
        assert!(t.has(n), "{n}");
    }
    t.tap("Idle 30 seconds");
    t.beats(1);
    assert_eq!(m.idle_limit(), 30);
    assert!(t.says("Stop listening after being idle for: 30 seconds"));
}

#[test]
fn never_asks_once_shows_it_stays_always_on_and_is_not_asked_again() {
    let m = MemMine::new();
    let mut t = mine_app(&m, 800, 900);
    t.tap("Idle never");
    t.beats(1);
    assert_eq!(m.idle_limit(), 60, "nothing changed before the confirmation");
    assert!(t.says("keeps the microphone open until you stop it"));
    t.tap("Confirm always listening");
    t.beats(1);
    assert_eq!(m.idle_limit(), 0);
    m.session(None, 0);
    t.beats(1);
    assert!(t.says("Always listening until you stop it"), "the visible always-on sign");
    t.tap("Idle 5 minutes");
    t.tap("Idle never");
    t.beats(1);
    assert_eq!(m.idle_limit(), 0, "confirmed once, not asked again");
}

#[test]
fn not_confirming_never_leaves_the_timeout_alone() {
    let m = MemMine::new();
    let mut t = mine_app(&m, 800, 900);
    t.tap("Idle never");
    t.tap("Keep the timeout");
    t.beats(1);
    assert_eq!(m.idle_limit(), 60);
    assert!(!t.says("keeps the microphone open until you stop it"));
}

#[test]
fn the_last_ten_seconds_show_a_countdown_and_the_stop_shows_in_words() {
    let m = MemMine::new();
    let mut t = mine_app(&m, 800, 900);
    m.go(MineState::Listening);
    m.session(Some(30_000), 60);
    t.beats(2);
    assert!(!t.says("Stopping in"), "no countdown early");
    m.session(Some(8_000), 60);
    t.beats(1);
    assert!(t.says("Stopping in 8 s: say something to keep going"));
    m.go(MineState::Idle);
    m.stopped_after(60, "Stopped listening after 1 minute idle.");
    t.beats(1);
    assert!(t.says("Stopped listening after 1 minute idle.") && !t.says("Stopping in"));
}

#[test]
fn the_idle_tool_asks_checks_the_choice_and_the_status_tool_shows_timeout_and_time_left() {
    let m = MemMine::new();
    let mut t = mine_app(&m, 800, 900);
    let spec = UiApp::tool_specs(&t.h.app).into_iter().find(|s| s.name == "voice_mine_idle_set").expect("the tool exists");
    assert!(spec.ask, "changing it asks a card");
    assert!(t.tool("voice_mine_idle_set", "{\"seconds\":45}").is_err());
    t.tool("voice_mine_idle_set", "{\"seconds\":300}").unwrap();
    assert_eq!(m.idle_limit(), 300);
    m.go(MineState::Listening);
    m.session(Some(42_000), 300);
    let s = t.tool("voice_mine_status", "{}").unwrap();
    assert!(s.contains("idle timeout: 5 minutes") && s.contains("42 s left") && s.contains("My IYAKKI (default)"), "{s}");
}


// =====================================================================================================================
// KI-48321: typing to My IYAKKI instead of speaking (the HP lane could not test the tab without a microphone)
// =====================================================================================================================

#[test]
fn a_typed_message_goes_the_way_a_spoken_one_does_with_no_microphone_and_the_box_is_emptied() {
    let m = MemMine::new();
    let mut t = mine_app(&m, 800, 1100);
    assert!(t.has("Type a message to My IYAKKI") && t.has("Send message"), "the typed way in is on the page");
    t.tap("Type a message to My IYAKKI");
    // while the box has the keyboard, the letters of the shortcuts are letters
    t.h.event(&UiEvent::Text("Hello, open the browser and play YouTube Tamil".into()));
    t.key('t');
    assert!(!m.asked().iter().any(|a| a == "talk"), "t typed a letter, it did not press Talk: {:?}", m.asked());
    t.press(UiKey::Enter);
    t.beats(1);
    let asked = m.asked();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert!(asked[0].starts_with("type Hello, open the browser and play YouTube Tamil"), "{asked:?}");
    assert!(!t.h.app.mine_page().unwrap().status().mic_open, "typing never opens the microphone");
    assert!(t.says("Sent."), "the page says it was sent");
    assert_eq!(t.h.app.mine_page().unwrap().typed_text(), "", "the box is empty after a send");
    // the button sends too, an empty box sends nothing, and a muted assistant says so in words
    t.tap("Type a message to My IYAKKI");
    t.h.event(&UiEvent::Text("what can you do".into()));
    t.tap("Send message");
    assert_eq!(m.asked().len(), 2, "{:?}", m.asked());
    m.go(MineState::Idle);
    let e = t.tool("voice_mine_say", "{\"text\":\"   \"}").unwrap_err();
    assert!(e.contains("Type a message first"), "{e}");
    let mm = MemMine::new();
    let mut t2 = mine_app(&mm, 800, 1100);
    t2.tool("voice_mine_mute", "{\"on\":true}").unwrap();
    assert!(t2.tool("voice_mine_say", "{\"text\":\"hello\"}").unwrap_err().contains("muted"));
}

#[test]
fn the_chat_tool_voice_mine_say_asks_a_card_sends_the_words_and_status_shows_what_it_heard() {
    let m = MemMine::new();
    let mut t = mine_app(&m, 800, 900);
    let spec = UiApp::tool_specs(&t.h.app).into_iter().find(|s| s.name == "voice_mine_say").expect("the tool exists");
    assert!(spec.ask, "sending words as the person asks a card");
    assert!(t.tool("voice_mine_say", "{}").is_err());
    let said = t.tool("voice_mine_say", "{\"text\":\"open the browser and play YouTube Tamil\"}").unwrap();
    assert!(said.contains("typed words") && said.contains("approval card"), "{said}");
    assert_eq!(m.asked(), vec!["type open the browser and play YouTube Tamil".to_string()]);
    let s = t.tool("voice_mine_status", "{}").unwrap();
    assert!(s.contains("Thinking") && s.contains("last heard: open the browser and play YouTube Tamil"), "{s}");
    // an app whose port has no typing says so in words, and the microphone shortcuts still work with the box not focused
    let off = MemMine::off();
    let mut t3 = mine_app(&off, 800, 900);
    assert!(t3.tool("voice_mine_say", "{\"text\":\"hi\"}").unwrap_err().contains("off"));
    t.key('t');
    assert!(m.asked().iter().any(|a| a == "talk"));
}
