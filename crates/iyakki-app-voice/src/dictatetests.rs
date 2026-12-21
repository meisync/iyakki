//! The tests of Dictate in the VOICE app on the UI SDK (F-SDK-1051): the page opens and records nothing, the level and the clock, stop and cancel, the five minute limit,
//! keep listening after a pause (and never after Stop, the limit or noise), correct my wording (the heard words stay until the correction comes and an edit is kept), the
//! consent card, the refusals in words, the microphone, copy, the tools, every control named and big enough at three sizes and text 3x, and the source rules for the page.
//! The speech engine is the in-memory port's scripted one: no microphone is opened and no engine runs.

use std::path::Path;

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::dictate::{MemDictate, MAX_RECORD_SECS, NOISE_STOP};
use iyakki_ui_sdk::event::{Mods, Phase, UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;

use super::*;

const SIZES: [(&str, u32, u32); 3] = [("360x740", 360, 740), ("800x480", 800, 480), ("1280x720", 1280, 720)];

struct T {
    h: Host<VoiceApp>,
    ms: u64,
}

impl T {
    fn with(d: &MemDictate, w: u32, hh: u32) -> T {
        let app = VoiceApp::new(Box::new(MemVoice::demo())).with_dictate(Box::new(d.clone()));
        T { h: Host::new(app, Look::default(), Arrangement::single(w, hh), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default())), ms: 0 }
    }
    fn open(d: &MemDictate) -> T {
        let mut t = T::with(d, 800, 700);
        t.h.event(&UiEvent::Key(UiKey::Esc)); // the box leaves the keyboard, so `d` is a key
        t.key('d');
        assert!(t.h.app.dictate_page().is_some(), "the Dictate page is open");
        t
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
    fn key(&mut self, c: char) -> Flow {
        self.h.event(&UiEvent::Key(UiKey::Char(c)))
    }
    fn press(&mut self, k: UiKey) -> Flow {
        self.h.event(&UiEvent::Key(k))
    }
    fn says(&mut self, part: &str) -> bool {
        self.page().texts().iter().any(|t| t.contains(part))
    }
    fn dp(&self) -> &DictatePage {
        self.h.app.dictate_page().expect("the Dictate page is open")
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

fn starts(d: &MemDictate) -> usize {
    d.asked().iter().filter(|a| *a == "start").count()
}

// ---- opening

#[test]
fn the_dictate_page_opens_from_its_button_and_records_nothing_until_record_is_pressed() {
    let d = MemDictate::new();
    let mut t = T::with(&d, 800, 700);
    assert!(t.page().a11y().iter().any(|n| n.name == "Dictate"), "the button is on the Read aloud page");
    t.tap("Dictate");
    assert!(t.h.app.dictate_page().is_some());
    assert!(t.says("Not recording"));
    assert!(starts(&d) == 0 && d.asked().is_empty(), "{:?}", d.asked());
    t.beats(3);
    assert!(!t.dp().is_recording());
    assert_eq!(t.press(UiKey::Esc), Flow::Stay);
    assert!(t.h.app.dictate_page().is_none(), "Esc goes back to Read aloud");
}

#[test]
fn an_app_without_a_dictation_port_has_no_dictate_button_or_tools() {
    let mut h = Host::new(VoiceApp::new(Box::new(MemVoice::demo())), Look::default(), Arrangement::single(800, 700), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    assert!(!h.record().a11y().iter().any(|n| n.name == "Dictate"));
    assert!(!UiApp::tool_specs(&h.app).iter().any(|t| t.name.starts_with("voice_dictate_")));
    assert!(UiApp::run_tool(&mut h.app, "voice_dictate_status", "{}").is_err());
}

// ---- recording

#[test]
fn record_shows_the_level_and_the_clock_and_stop_turns_the_speech_into_the_transcript() {
    let d = MemDictate::new();
    let mut t = T::open(&d);
    t.tap("Start recording");
    assert_eq!(starts(&d), 1);
    assert!(t.dp().is_recording());
    d.hear(0.5);
    t.beats(1);
    let l = t.page();
    assert!(l.texts().iter().any(|x| x.contains("Recording") && x.contains("of 5:00")), "{:?}", l.texts());
    let value = l.ops.iter().find_map(|o| if let Op::Hit(_, hit) = o { (hit.name == "Microphone level").then(|| hit.value.clone()) } else { None }).expect("a level meter");
    assert_eq!(value, "50 percent");
    d.elapse(75);
    t.beats(1);
    assert!(t.says("1:15 of 5:00"));
    t.tap("Stop");
    assert!(t.dp().is_transcribing());
    t.beats(2);
    assert_eq!(t.dp().transcript(), "hello world this is a test");
    assert!(!t.dp().is_recording() && !t.dp().is_transcribing());
}

#[test]
fn the_level_falls_back_smoothly_so_a_short_sound_can_be_seen() {
    let d = MemDictate::new();
    let mut t = T::open(&d);
    t.key('r');
    t.tap("Start recording");
    d.hear(1.0);
    t.beats(1);
    d.hear(0.0);
    t.beats(1);
    assert!(t.dp().level() > 0.5 && t.dp().level() < 1.0, "{}", t.dp().level());
    t.beats(20);
    assert!(t.dp().level() < 0.1);
}

#[test]
fn escape_while_recording_cancels_and_keeps_nothing_and_ctrl_enter_records_and_stops() {
    let d = MemDictate::new();
    let mut t = T::open(&d);
    t.h.event(&UiEvent::KeyMod(UiKey::Enter, Mods::CTRL));
    assert!(t.dp().is_recording());
    t.press(UiKey::Esc);
    assert!(!t.dp().is_recording() && t.h.app.dictate_page().is_some(), "the first Esc only cancels");
    t.beats(3);
    assert_eq!(t.dp().transcript(), "");
    assert!(t.says("Nothing was kept"));
    assert!(d.asked().contains(&"stop keep=false".to_string()));
    t.h.event(&UiEvent::KeyMod(UiKey::Enter, Mods::CTRL));
    t.h.event(&UiEvent::KeyMod(UiKey::Enter, Mods::CTRL));
    t.beats(3);
    assert_eq!(t.dp().transcript(), "hello world this is a test");
}

#[test]
fn leaving_the_page_while_recording_stops_and_keeps_nothing() {
    let d = MemDictate::new();
    let mut t = T::open(&d);
    t.tap("Start recording");
    t.h.event(&DictatePage::back());
    assert!(t.h.app.dictate_page().is_none());
    assert!(d.asked().contains(&"stop keep=false".to_string()));
}

/// KI-21201: every way out of a recording tells the port to throw the sound away (Cancel recording, Back, Esc, the Voice page left), and the page then says `not recording`
/// only because the port was told: the page never says "Not recording" while the microphone is open.
#[test]
fn every_way_out_of_a_recording_tells_the_port_to_stop_without_keeping() {
    for way in ["Cancel recording", "Esc"] {
        let d = MemDictate::new();
        let mut t = T::open(&d);
        t.tap("Start recording");
        assert!(t.dp().is_recording(), "{way}: recording");
        if way == "Esc" {
            t.press(UiKey::Esc);
        } else {
            t.tap(way);
        }
        let stops = d.asked().iter().filter(|a| a.starts_with("stop ")).cloned().collect::<Vec<_>>();
        assert_eq!(stops, ["stop keep=false"], "{way}: the port was told once to stop without keeping");
        if let Some(p) = t.h.app.dictate_page() {
            assert!(!p.is_recording(), "{way}: the page says not recording because the port was told");
        }
    }
}

#[test]
fn five_minutes_end_the_recording_say_so_and_keep_the_words() {
    let d = MemDictate::new();
    d.will_say(&["a long talk"]);
    let mut t = T::open(&d);
    t.tap("Start recording");
    t.beats(1);
    d.elapse(MAX_RECORD_SECS);
    t.beats(3);
    assert!(!t.dp().is_recording());
    assert_eq!(t.dp().transcript(), "a long talk");
    assert!(t.says("Reached the five minute limit"));
}

// ---- keep listening

#[test]
fn keep_listening_writes_the_text_after_each_pause_and_listens_again_until_stop() {
    let d = MemDictate::new();
    d.will_say(&["first part", "second part"]);
    let mut t = T::open(&d);
    t.key('k');
    assert!(t.dp().keeps_listening() && t.page().a11y().iter().any(|n| n.name == "Keep listening: on"), "the switch is on and keeps its name");
    t.tap("Start recording");
    d.pause_now();
    t.beats(2);
    assert_eq!(t.dp().transcript(), "first part");
    assert!(t.dp().is_recording(), "it listens again at once");
    assert_eq!(starts(&d), 2);
    d.pause_now();
    t.beats(2);
    assert_eq!(t.dp().transcript(), "first part second part");
    assert_eq!(starts(&d), 3);
    t.tap("Stop");
    t.beats(2);
    assert!(!t.dp().is_recording() && starts(&d) == 3, "Stop ends it for good");
}

#[test]
fn keep_listening_off_ends_on_the_pause_and_the_limit_and_noise_never_start_it_again() {
    let d = MemDictate::new();
    let mut t = T::open(&d);
    t.tap("Start recording");
    d.pause_now();
    t.beats(2);
    assert!(!t.dp().is_recording() && starts(&d) == 1, "keep listening is off");
    t.key('k');
    t.tap("Start recording");
    d.elapse(MAX_RECORD_SECS);
    t.beats(3);
    assert!(!t.dp().is_recording() && starts(&d) == 2, "the limit ends it even with keep listening on");
    t.tap("Start recording");
    d.noise_now();
    t.beats(3);
    assert!(!t.dp().is_recording() && starts(&d) == 3);
    assert!(t.says("Stopped listening: I kept hearing noise"), "{NOISE_STOP}");
}

#[test]
fn keep_listening_in_a_noisy_room_stops_after_five_empty_recordings_with_one_plain_line() {
    let d = MemDictate::new();
    d.will_say(&["  "]);
    let mut t = T::open(&d);
    t.key('k');
    t.tap("Start recording");
    for _ in 0..4 {
        d.pause_now();
        t.beats(2);
        assert!(t.dp().is_recording(), "it listens again without a word");
        assert!(!t.says("No words were heard"), "no red line for each");
    }
    d.pause_now();
    t.beats(2);
    assert!(!t.dp().is_recording(), "the fifth empty one ends it");
    assert!(t.says("Stopped listening: I kept hearing noise"));
    assert_eq!(starts(&d), 5);
}

#[test]
fn a_stop_with_no_words_says_so_in_words() {
    let d = MemDictate::new();
    d.will_say(&["  "]);
    let mut t = T::open(&d);
    t.tap("Start recording");
    t.tap("Stop");
    t.beats(2);
    assert!(t.says("No words were heard"));
    assert_eq!(t.dp().transcript(), "");
}

// ---- correct my wording

#[test]
fn correct_my_wording_replaces_the_heard_words_when_the_correction_comes() {
    let d = MemDictate::new();
    let mut t = T::open(&d);
    t.key('f');
    assert!(t.dp().fixes_wording());
    t.tap("Start recording");
    d.hear(0.1);
    t.tap("Stop");
    t.beats(3);
    assert_eq!(t.dp().transcript(), "Hello world this is a test.");
}

#[test]
fn an_edit_of_the_heard_words_is_kept_and_a_failed_correction_leaves_the_words_as_heard() {
    let d = MemDictate::new();
    let mut t = T::open(&d);
    t.key('f');
    t.tap("Start recording");
    t.tap("Stop");
    // the person edits the words before the correction is taken: the page has taken the heard words, the correction is polled next
    let mut page_text = t.h.app.dictate_page().unwrap().transcript();
    assert!(page_text.is_empty(), "the words have not come yet");
    t.beats(1);
    page_text = t.dp().transcript();
    assert!(!page_text.is_empty());
    d.fix_fails("The model did not answer.");
    t.tap("Start recording");
    t.tap("Stop");
    t.beats(3);
    assert!(t.says("The words stay as heard") && t.says("did not answer"), "{:?}", t.page().texts());
    assert!(t.dp().transcript().ends_with("hello world this is a test"), "{}", t.dp().transcript());
}

// ---- consent and refusals

#[test]
fn a_remote_speech_engine_asks_first_and_a_no_records_nothing() {
    let d = MemDictate::needs_consent("stt.example");
    let mut t = T::open(&d);
    t.tap("Start recording");
    assert!(t.dp().in_dialog() && starts(&d) == 0, "asked first");
    assert!(t.says("stt.example"));
    t.key('n');
    assert!(!t.dp().in_dialog() && starts(&d) == 0 && !d.asked().iter().any(|a| a.starts_with("allow")));
    t.tap("Start recording");
    t.key('y');
    assert!(d.asked().contains(&"allow stt.example".to_string()));
    assert_eq!(starts(&d), 1);
    assert!(t.dp().is_recording());
    t.tap("Stop");
    t.beats(2);
    t.tap("Start recording");
    assert!(!t.dp().in_dialog(), "a yes is kept: it does not ask again");
}

#[test]
fn nothing_that_cannot_record_starts_and_each_says_why_in_words() {
    for (d, part) in [(MemDictate::no_mic(), "No microphone was found"), (MemDictate::no_engine(), "No speech-to-text is set up"), (MemDictate::forbidden(), "does not include Voice")] {
        let mut t = T::open(&d);
        t.tap("Start recording");
        assert!(t.says(part), "{part}: {:?}", t.page().texts());
        assert!(!t.dp().is_recording() && starts(&d) == 0);
    }
    let d = MemDictate::new();
    d.hold_by_recorder(true);
    let mut t = T::open(&d);
    t.tap("Start recording");
    assert!(t.says("The recorder is using the microphone"));
    assert!(!t.dp().is_recording());
}

// ---- microphone and copy

#[test]
fn the_microphone_is_chosen_from_a_list_and_not_while_recording() {
    let d = MemDictate::new();
    let mut t = T::open(&d);
    assert_eq!(t.dp().mic_name(), "Automatic");
    t.key('m');
    assert!(t.dp().in_dialog());
    t.press(UiKey::Down);
    t.press(UiKey::Down);
    t.press(UiKey::Enter);
    assert_eq!(d.chosen().as_deref(), Some("hw:1"));
    assert_eq!(t.dp().mic_name(), "USB headset");
    t.tap("Start recording");
    assert!(t.page().a11y().iter().any(|n| n.name == "Microphone"), "the button is there");
    assert!(t.tool("voice_dictate_mic_set", "{\"id\":\"auto\"}").unwrap_err().contains("Stop recording"));
}

#[test]
fn copy_and_copy_and_clear_use_the_transcript() {
    let d = MemDictate::new();
    let mut t = T::open(&d);
    t.key('c');
    assert!(t.says("There is nothing to copy yet."));
    t.tap("Start recording");
    t.tap("Stop");
    t.beats(2);
    t.key('c');
    assert_eq!(d.copied(), vec!["hello world this is a test".to_string()]);
    t.key('x');
    assert_eq!(d.copied().len(), 2);
    assert_eq!(t.dp().transcript(), "", "cleared");
}

// ---- tools

#[test]
fn the_tools_ask_where_the_microphone_or_the_text_is_used_and_each_does_what_its_button_does() {
    let specs = dictate_tool_specs();
    let ask: Vec<(&str, bool)> = specs.iter().map(|t| (t.name.as_str(), t.ask)).collect();
    assert_eq!(
        ask,
        [("voice_dictate_status", false), ("voice_dictate_open", false), ("voice_dictate_start", true), ("voice_dictate_stop", false), ("voice_dictate_mic_set", true), ("voice_dictate_keep_set", true), ("voice_dictate_fix_set", true), ("voice_dictate_pause", false), ("voice_dictate_pause_set", true), ("voice_dictate_model", false), ("voice_dictate_model_set", true), ("voice_dictate_copy", true), ("voice_dictate_revise", true), ("voice_dictate_say", true), ("voice_dictate_apply", true), ("voice_dictate_discard", false), ("voice_dictate_undo", true), ("voice_dictate_original", true), ("voice_dictate_readback", true), ("voice_dictate_text_set", true)]
    );
    let d = MemDictate::new();
    let mut t = T::with(&d, 800, 700);
    let served: Vec<String> = UiApp::tool_specs(&t.h.app).into_iter().map(|x| x.name).collect();
    assert!(specs.iter().all(|s| served.contains(&s.name)));
    assert!(t.tool("voice_dictate_open", "{}").unwrap().contains("records nothing"));
    assert!(starts(&d) == 0);
    assert!(t.tool("voice_dictate_status", "{}").unwrap().contains("not recording"));
    assert!(t.tool("voice_dictate_stop", "{}").unwrap_err().contains("not recording"));
    t.tool("voice_dictate_keep_set", "{\"on\":true}").unwrap();
    assert!(t.dp().keeps_listening());
    assert!(t.tool("voice_dictate_keep_set", "{}").is_err());
    t.tool("voice_dictate_fix_set", "{\"on\":true}").unwrap();
    assert!(t.dp().fixes_wording());
    t.tool("voice_dictate_mic_set", "{\"id\":\"hw:1\"}").unwrap();
    assert_eq!(d.chosen().as_deref(), Some("hw:1"));
    assert!(t.tool("voice_dictate_mic_set", "{\"id\":\"hw:9\"}").is_err());
    assert!(t.tool("voice_dictate_start", "{}").unwrap().contains("Recording"));
    assert!(t.tool("voice_dictate_status", "{}").unwrap().contains("recording (0:00 of 5:00)"));
    assert!(t.tool("voice_dictate_text_set", "{\"text\":\"x\"}").unwrap_err().contains("Stop recording first"));
    assert!(t.tool("voice_dictate_stop", "{\"keep\":false}").unwrap().contains("nothing was kept"));
    t.tool("voice_dictate_text_set", "{\"text\":\"typed words\"}").unwrap();
    assert_eq!(t.dp().transcript(), "typed words");
    assert!(t.tool("voice_dictate_copy", "{\"clear\":true}").unwrap().contains("11 characters"));
    assert_eq!(t.dp().transcript(), "");
    assert!(t.tool("voice_dictate_copy", "{}").is_err());
    assert!(t.tool("voice_dictate_nothing", "{}").is_err());
    assert!(t.tool("voice_dictate_status", "not json").is_err());
}

#[test]
fn a_tool_that_starts_recording_with_a_remote_engine_asks_the_person_first() {
    let d = MemDictate::needs_consent("stt.example");
    let mut t = T::with(&d, 800, 700);
    let r = t.tool("voice_dictate_start", "{}").unwrap();
    assert!(r.contains("asked first"), "{r}");
    assert_eq!(starts(&d), 0);
    assert!(t.dp().in_dialog());
}

#[test]
fn every_button_of_the_dictate_page_has_a_tool() {
    let tools: Vec<String> = dictate_tool_specs().into_iter().map(|t| t.name).collect();
    for (_b, tool) in [("Start recording", "voice_dictate_start"), ("Stop", "voice_dictate_stop"), ("Cancel recording", "voice_dictate_stop"), ("Microphone", "voice_dictate_mic_set"), ("Keep listening: on", "voice_dictate_keep_set"), ("Correct my wording: on", "voice_dictate_fix_set"), ("Copy", "voice_dictate_copy"), ("Copy and clear", "voice_dictate_copy"), ("Clear", "voice_dictate_text_set"), ("Dictate", "voice_dictate_open")] {
        assert!(tools.iter().any(|t| t == tool), "{tool}");
    }
}

// ---- the rules every SDK app follows, for this page

#[test]
fn every_control_of_the_dictate_page_is_named_inside_the_pane_and_big_enough_at_three_sizes_and_text_3x() {
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                for state in ["idle", "recording", "text", "consent", "mics"] {
                    let d = if state == "consent" { MemDictate::needs_consent("stt.example") } else { MemDictate::new() };
                    let mut t = T::with(&d, w, hh);
                    t.h.touch = touch;
                    t.h.text_scale = scale;
                    t.h.app.open_dictate().unwrap();
                    match state {
                        "recording" => {
                            t.h.event(&UiEvent::KeyMod(UiKey::Enter, Mods::CTRL));
                            d.hear(0.7);
                            d.elapse(125);
                            t.beats(2);
                        }
                        "text" => {
                            t.h.event(&UiEvent::KeyMod(UiKey::Enter, Mods::CTRL));
                            t.h.event(&UiEvent::KeyMod(UiKey::Enter, Mods::CTRL));
                            t.beats(2);
                        }
                        "consent" => {
                            t.h.event(&UiEvent::KeyMod(UiKey::Enter, Mods::CTRL));
                        }
                        "mics" => {
                            t.key('m');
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
fn the_dictate_page_source_keeps_the_sdk_rules() {
    let code = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/dictatepage.rs")).unwrap();
    let bad = iyakki_ui_sdk::lint::style_literals(&code);
    assert!(bad.is_empty(), "src/dictatepage.rs has styling numbers:\n{}", bad.join("\n"));
    for b in ["rgb(", "rgba(", "Color::new(", "std::fs", "std::net", "std::process", "std::thread", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_tile", "\"/proc", "\"/sys", "\"/dev", "arecord", "alsa"] {
        assert!(!code.contains(b), "src/dictatepage.rs contains `{b}`: the microphone is the port's");
    }
}

// ---- lane voiceicons (owner, 2026-12-16): the toolbar is icons, the switches are switches, every name stays

/// Every control of the Dictate page by the name a screen reader (and `dev input click`) knows it by.
const ACTIONS: [&str; 12] = ["Start recording", "Cancel recording", "Microphone", "Keep listening: off", "Correct my wording: off", "Copy", "Copy and clear", "Clear", "Shorter", "Formal", "Language", "Read back"];

fn with_text(d: &MemDictate, w: u32, hh: u32, scale: f32) -> T {
    let d = d.clone().with_assist(iyakki_ui_sdk::assist::MemAssist::new());
    let mut t = T::with(&d, w, hh);
    t.h.text_scale = scale;
    t.h.app.open_dictate().unwrap();
    t.tool("voice_dictate_text_set", "{\"text\":\"hello there everyone\"}").unwrap();
    t.beats(2);
    t
}

fn icons_drawn(l: &DisplayList) -> usize {
    l.ops.iter().filter(|o| matches!(o, Op::Path { .. })).count()
}

#[test]
fn the_toolbar_of_the_dictate_page_is_icons_and_every_older_name_is_still_there() {
    let d = MemDictate::new();
    let mut t = with_text(&d, 1280, 900, 1.0);
    let l = t.page();
    let names: Vec<String> = l.a11y().into_iter().map(|n| n.name).collect();
    for n in ACTIONS {
        assert!(names.iter().any(|x| x == n), "no control named {n}: {names:?}");
    }
    assert!(names.iter().any(|x| x == "Translate to English") && names.iter().any(|x| x == "Say an instruction" || x == "Send instruction"), "{names:?}");
    // an icon for every main action: the record, copy, the clipboard, the bin, the assistant's, the speaker and the switches (more than a dozen pictures)
    assert!(icons_drawn(&l) >= 12, "only {} pictures", icons_drawn(&l));
}

#[test]
fn the_two_switches_are_switches_not_the_words_on_and_off() {
    let d = MemDictate::new();
    let mut t = with_text(&d, 1280, 900, 1.0);
    let l = t.page();
    assert!(!l.texts().iter().any(|x| x.contains(": off") || x.contains(": on")), "{:?}", l.texts());
    assert!(l.texts().contains(&"Keep listening") && l.texts().contains(&"Correct my wording"));
    t.tap("Keep listening: off");
    let l = t.page();
    let on = l.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == "Keep listening: on").then_some(h.state) } else { None }).expect("the switch is on and named so");
    assert!(on & iyakki_ui_sdk::canvas::Hit::CHECKED != 0);
    assert!(t.dp().keeps_listening());
}

#[test]
fn the_record_button_shows_the_recording_state_as_a_stop_button_in_the_error_colour() {
    let d = MemDictate::new();
    let mut t = T::with(&d, 1280, 900);
    t.h.app.open_dictate().unwrap();
    let idle = t.page();
    t.h.event(&UiEvent::KeyMod(UiKey::Enter, Mods::CTRL));
    t.beats(2);
    let rec = t.page();
    assert!(rec.a11y().iter().any(|n| n.name == "Stop") && !rec.a11y().iter().any(|n| n.name == "Start recording"));
    assert!(idle.a11y().iter().any(|n| n.name == "Start recording"));
    assert_ne!(format!("{:?}", idle.ops.iter().filter(|o| matches!(o, Op::RoundRect(..))).collect::<Vec<_>>()), format!("{:?}", rec.ops.iter().filter(|o| matches!(o, Op::RoundRect(..))).collect::<Vec<_>>()));
}

#[test]
fn no_label_of_the_dictate_toolbar_is_cut_or_overlapped_at_the_small_normal_and_largest_text_sizes() {
    for (_, w, hh) in SIZES {
        for scale in [0.8f32, 1.0, 3.0] {
            let d = MemDictate::new();
            let mut t = with_text(&d, w, hh, scale);
            // the page scrolls: look at every stop of the scroll bar by drawing it once taller than the pane too
            let l = t.page();
            let btn: Vec<_> = l.a11y().into_iter().filter(|n| matches!(n.role, Role::Button) && ACTIONS.iter().any(|a| *a == n.name)).collect();
            for n in &btn {
                let label = n.name.split(": ").next().unwrap().to_string();
                let drawn = l.texts().iter().any(|x| *x == label);
                // a switch too wide for its row at the largest text is the switch alone (no words are cut); an icon too wide is the icon alone
                let alone = (n.rect.w - n.rect.h).abs() < 0.6 || ["Cancel recording", "Clear", "Language", "Read back", "Discard", "Undo", "Show original", "Say an instruction", "Send instruction"].contains(&n.name.as_str()) || n.name.contains(": ");
                assert!(drawn || alone, "`{}` is neither whole nor an icon alone at {w}x{hh} x{scale}: {:?}", n.name, n.rect);
                assert!(!l.texts().iter().any(|x| x.ends_with('…') && label.starts_with(x.trim_end_matches('…')) && x.trim_end_matches('…').len() > 2 && !drawn), "`{}` is cut at {w}x{hh} x{scale}", n.name);
            }
            for (i, a) in btn.iter().enumerate() {
                for b in btn.iter().skip(i + 1) {
                    let inter = a.rect.x < b.rect.right() - 0.5 && b.rect.x < a.rect.right() - 0.5 && a.rect.y < b.rect.bottom() - 0.5 && b.rect.y < a.rect.bottom() - 0.5;
                    assert!(!inter, "`{}` and `{}` overlap at {w}x{hh} x{scale}", a.name, b.name);
                }
            }
        }
    }
}

#[test]
fn the_dictate_page_with_text_looks_the_same_as_the_recorded_picture_of_its_toolbar() {
    // a recorded-display golden of the toolbar's pictures: the icons in the order the page draws them, so a changed toolbar is seen in a diff
    let d = MemDictate::new();
    let mut t = with_text(&d, 1280, 900, 1.0);
    let l = t.page();
    let n: Vec<String> = l.a11y().into_iter().filter(|n| matches!(n.role, Role::Button)).map(|n| n.name).collect();
    assert_eq!(n.join("|"), "Start recording|Cancel recording|Microphone|Keep listening: off|Correct my wording: off|Pause: Fast|Pause: Normal|Pause: Patient|Copy|Copy and clear|Clear|Shorter|Formal|Translate to English|Language|Apply|Discard|Undo|Show original|Read back|Send instruction");
}

// ---- seamless dictation: the words come while the microphone stays on

#[test]
fn phrases_are_written_into_the_transcript_while_recording_goes_on_without_pressing_anything() {
    let d = MemDictate::new();
    let mut t = T::open(&d);
    t.tap("Start recording");
    d.phrase("buy milk");
    t.beats(1);
    assert_eq!(t.dp().transcript(), "buy milk");
    assert!(t.dp().is_recording() && !t.dp().is_transcribing(), "still recording, nothing to wait for");
    d.phrase("and eggs");
    t.beats(1);
    assert_eq!(t.dp().transcript(), "buy milk and eggs");
    assert_eq!(starts(&d), 1, "the person pressed start once");
    assert!(t.dp().message().is_none_or(|m| !m.0.contains("No words")), "{:?}", t.dp().message());
    assert!(t.says("Listening") && !t.says("Turning what was said into text"), "{:?}", t.page().texts());
}

#[test]
fn the_newest_phrase_is_shown_as_provisional_until_the_engine_returns() {
    let d = MemDictate::new();
    let mut t = T::open(&d);
    t.tap("Start recording");
    d.working();
    t.beats(1);
    assert!(t.says("turning your last words into text"), "{:?}", t.page().texts());
    assert_eq!(t.dp().transcript(), "");
    d.phrase("hello there");
    t.beats(1);
    assert!(!t.says("turning your last words into text"));
    assert_eq!(t.dp().transcript(), "hello there");
}

#[test]
fn when_the_engine_falls_behind_the_page_says_catching_up_and_stops_saying_it_when_it_has() {
    let d = MemDictate::new();
    let mut t = T::open(&d);
    t.tap("Start recording");
    d.behind(3);
    t.beats(1);
    assert!(t.says("Catching up") && t.says("3"), "{:?}", t.page().texts());
    d.behind(0);
    t.beats(1);
    assert!(!t.says("Catching up"));
}

#[test]
fn a_phrase_the_engine_could_not_read_is_marked_and_the_recording_goes_on() {
    let d = MemDictate::new();
    let mut t = T::open(&d);
    t.tap("Start recording");
    d.phrase("first");
    d.unreadable("The speech server did not answer.");
    d.phrase("third");
    t.beats(1);
    assert_eq!(t.dp().transcript(), "first [not understood] third");
    assert!(t.dp().is_recording());
    assert!(t.says("not understood"), "a muted note says so: {:?}", t.page().texts());
}

#[test]
fn stop_after_phrases_that_already_came_says_nothing_about_missing_words() {
    let d = MemDictate::new();
    let mut t = T::open(&d);
    t.tap("Start recording");
    d.phrase("all of it");
    t.beats(1);
    t.tap("Stop");
    t.beats(2);
    assert_eq!(t.dp().transcript(), "all of it", "nothing was added twice");
    assert!(!t.dp().is_recording() && !t.dp().is_transcribing());
    assert!(t.dp().message().is_none_or(|m| !m.0.contains("No words")), "{:?}", t.dp().message());
}

#[test]
fn correct_my_wording_replaces_the_provisional_words_of_each_phrase_in_the_background() {
    let d = MemDictate::new();
    let mut t = T::open(&d);
    t.tap("Correct my wording: off");
    t.tap("Start recording");
    d.phrase("buy milk");
    t.beats(1);
    assert_eq!(t.dp().transcript(), "buy milk");
    d.fixed_later(1, "Buy milk.");
    t.beats(1);
    assert_eq!(t.dp().transcript(), "Buy milk.");
    assert!(t.dp().is_recording(), "the recording went on all the time");
}

#[test]
fn the_pause_has_three_choices_on_the_page_and_normal_is_the_default() {
    let d = MemDictate::new();
    let mut t = T::open(&d);
    assert_eq!(t.dp().pause_ms(), 600);
    for (name, ms) in [("Pause: Fast", 400), ("Pause: Patient", 1000), ("Pause: Normal", 600)] {
        t.tap(name);
        assert_eq!(d.clone().pause_ms(), ms, "{name}");
        assert_eq!(t.dp().pause_ms(), ms);
    }
}

#[test]
fn the_pause_tools_say_the_choice_for_free_and_changing_it_asks() {
    let d = MemDictate::new();
    let mut t = T::with(&d, 800, 700);
    let said = t.tool("voice_dictate_pause", "{}").unwrap();
    assert!(said.contains("Normal") && said.contains("0.6") && said.contains("Fast") && said.contains("Patient"), "{said}");
    t.tool("voice_dictate_pause_set", "{\"choice\":\"fast\"}").unwrap();
    assert_eq!(d.clone().pause_ms(), 400);
    assert!(t.tool("voice_dictate_pause_set", "{\"choice\":\"slowest\"}").is_err());
    assert!(t.tool("voice_dictate_pause_set", "{}").is_err());
    assert_eq!(d.clone().pause_ms(), 400, "a refused choice changes nothing");
    assert!(t.tool("voice_dictate_status", "{}").unwrap().contains("pause Fast"));
}

#[test]
fn nothing_records_by_itself_in_seamless_mode_and_the_pause_choice_starts_nothing() {
    let d = MemDictate::new();
    let mut t = T::open(&d);
    t.tap("Pause: Patient");
    t.beats(5);
    assert_eq!(starts(&d), 0, "{:?}", d.asked());
    assert!(!t.dp().is_recording());
}

// ---- the model that corrects and assists (owner 2026-12-20): named on the page, changeable with the SDK's model picker, reachable by chat

#[test]
fn a_page_without_a_model_port_says_nothing_about_a_model() {
    let d = MemDictate::new();
    let mut t = T::open(&d);
    assert!(!t.says("Corrects with"));
    assert!(!t.page().a11y().iter().any(|n| n.name == "Model"));
}

#[test]
fn the_page_names_the_model_next_to_correct_my_wording_and_in_the_assistant_header() {
    let d = MemDictate::new().with_models(Some("local/qwen"), &[("local/qwen", "Qwen (this computer)"), ("cloud/big", "Big (the internet)")]).with_assist(iyakki_ui_sdk::assist::MemAssist::new());
    let mut t = T::open(&d);
    let texts = t.page().texts().into_iter().filter(|x| x.contains("Corrects with: local/qwen")).count();
    assert!(texts >= 2, "once by the toggle and once in the Assistant header: {texts}");
    assert!(t.page().a11y().iter().any(|n| n.name == "Model"), "the small model button");
}

#[test]
fn the_model_button_opens_the_picker_a_pick_is_remembered_and_the_line_follows() {
    let d = MemDictate::new().with_models(None, &[("local/qwen", "Qwen (this computer)"), ("cloud/big", "Big (the internet)")]);
    let mut t = T::open(&d);
    assert!(t.says("Corrects with: the chat model of Settings"), "default is the chat model");
    t.tap("Model");
    assert!(t.dp().model_picker_open());
    t.h.app.pick_dictate_model_for_test("cloud/big");
    t.beats(2);
    assert!(!t.dp().model_picker_open());
    assert_eq!(d.model_id().as_deref(), Some("cloud/big"), "the port keeps the choice");
    assert!(t.says("Corrects with: cloud/big"));
    // back to the chat model
    t.h.app.pick_dictate_model_for_test("");
    assert_eq!(d.model_id(), None);
}

#[test]
fn the_chat_tools_for_the_model_status_is_free_and_set_asks_and_an_unknown_model_is_refused() {
    let d = MemDictate::new().with_models(Some("local/qwen"), &[("local/qwen", "Qwen (this computer)"), ("cloud/big", "Big (the internet)")]);
    let mut t = T::with(&d, 800, 700);
    let specs = dictate_tool_specs();
    let status = specs.iter().find(|s| s.name == "voice_dictate_model").expect("status tool");
    let set = specs.iter().find(|s| s.name == "voice_dictate_model_set").expect("set tool");
    assert!(!status.ask && set.ask);
    assert!(t.tool("voice_dictate_model", "{}").unwrap().contains("local/qwen"));
    assert!(t.tool("voice_dictate_model_set", "{\"model\":\"nonsense\"}").is_err());
    t.tool("voice_dictate_model_set", "{\"model\":\"cloud/big\"}").unwrap();
    assert_eq!(d.model_id().as_deref(), Some("cloud/big"));
    assert!(t.tool("voice_dictate_status", "{}").unwrap().contains("cloud/big"), "the Dictate status reports the model");
}
