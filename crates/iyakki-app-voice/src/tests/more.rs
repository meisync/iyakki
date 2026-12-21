//! The rest of READ ALOUD (F-SDK-1052): open a text file into the box through the person's files, the Paste button through the port's clipboard, the sentence lit
//! inside the box while it is read, and the language of the text noticed with a warning for a voice that cannot read it. A submodule of the app's tests: the
//! helpers are the parent's.

use super::*;
use iyakki_ui_sdk::voice::pieces;

const TAMIL: &str = "\u{0B87}\u{0BA4}\u{0BC1} \u{0B92}\u{0BB0}\u{0BC1} \u{0BA4}\u{0BAE}\u{0BBF}\u{0BB4}\u{0BCD} \u{0BB5}\u{0BBE}\u{0B95}\u{0BCD}\u{0B95}\u{0BBF}\u{0BAF}\u{0BAE}\u{0BCD}.";

/// A port that has no clipboard and no file browser (the trait's own answers), over the in-memory voices.
struct Bare(MemVoice);

impl VoicePort for Bare {
    fn allowed(&mut self) -> bool {
        self.0.allowed()
    }
    fn voices(&mut self) -> Vec<VoiceChoice> {
        self.0.voices()
    }
    fn sound_output(&mut self) -> Result<(), String> {
        self.0.sound_output()
    }
    fn consent(&mut self, v: &str) -> Option<iyakki_ui_sdk::voice::Consent> {
        self.0.consent(v)
    }
    fn allow_server(&mut self, s: &str) -> Result<(), String> {
        self.0.allow_server(s)
    }
    fn read_start(&mut self, t: &str, v: &str, s: f32, f: usize) -> Result<usize, String> {
        self.0.read_start(t, v, s, f)
    }
    fn read_state(&mut self) -> ReadState {
        self.0.read_state()
    }
    fn read_pause(&mut self) {
        self.0.read_pause()
    }
    fn read_resume(&mut self) {
        self.0.read_resume()
    }
    fn read_stop(&mut self) {
        self.0.read_stop()
    }
}

fn tick(h: &mut Host<VoiceApp>) {
    h.event(&UiEvent::Tick);
}

fn select_last_chars(h: &mut Host<VoiceApp>, n: usize) {
    for _ in 0..n {
        h.event(&UiEvent::KeyMod(UiKey::Left, Mods { shift: true, ctrl: false, alt: false }));
    }
}

#[test]
fn the_paste_button_puts_the_clipboard_in_the_box_through_the_port_and_stops_a_reading() {
    let mem = MemVoice::demo();
    mem.set_clipboard(Some("Pasted words here. Second one."));
    let mut h = host(&mem, 800, 700);
    tap(&mut h, "Paste");
    assert_eq!(h.app.text(), "Pasted words here. Second one.");
    assert!(h.app.message().is_some_and(|m| m.1 && m.0.contains("Pasted 30 characters")), "{:?}", h.app.message());
    tap(&mut h, "Paste");
    assert_eq!(h.app.text(), "Pasted words here. Second one.Pasted words here. Second one.", "a second paste adds at the caret");
    // an empty clipboard says so and leaves the box as it was
    mem.set_clipboard(None);
    h.app.set_text("keep");
    tap(&mut h, "Paste");
    assert_eq!(h.app.text(), "keep");
    assert!(h.app.message().is_some_and(|m| !m.1 && m.0.contains("clipboard is empty")), "{:?}", h.app.message());
    // pasting while it reads stops the reading (the text changed under it)
    mem.set_clipboard(Some(" More."));
    ctrl(&mut h, UiKey::Enter);
    assert!(h.app.is_reading());
    h.app.paste().unwrap();
    assert!(!h.app.is_reading() && h.app.text() == "keep More.");
    // a port with no clipboard says the same sentence
    let mut b = VoiceApp::new(Box::new(Bare(MemVoice::demo())));
    assert!(b.paste().unwrap_err().contains("clipboard is empty, or cannot be read here"));
}

/// Choose a file in the chooser the way the person does: open each folder, then tap the file (one tap chooses it).
fn choose(h: &mut Host<VoiceApp>, folders: &[&str], file: &str) {
    for f in folders {
        tap(h, &format!("{f}/"));
    }
    tap(h, file);
}

/// F-SDK-9965 (test first): READ ALOUD holds no files port. A text file reaches the box only through the shell's chooser: the person chooses, the app takes that one file once.
#[test]
fn a_text_file_is_opened_into_the_box_only_through_the_chooser_and_a_bad_one_is_said_in_words() {
    let mem = MemVoice::demo();
    mem.put_file("Documents/story.txt", "Once upon a time. It ended well.");
    mem.put_file("Documents/blank.txt", "   \n  ");
    mem.put_file("Documents/huge.txt", &"x".repeat(MAX_TEXT + 1));
    mem.put_file("Documents/never.txt", "the person never chose this");
    let mut h = host(&mem, 800, 700);
    h.app.set_text("old words");
    tap(&mut h, "Open file");
    assert!(h.app.file_form_open());
    let l = h.record();
    assert!(has_text(&l, "Documents"), "the chooser lists the person's folders: {:?}", l.texts());
    assert!(!names(&l).iter().any(|n| n.contains("File on this computer")), "there is no typed path to guess: {:?}", names(&l));
    // a file with no text: the chooser closes, says why, and the box is untouched
    choose(&mut h, &["Documents"], "blank.txt");
    assert!(!h.app.file_form_open());
    assert!(h.app.message().is_some_and(|m| !m.1 && m.0.contains("no text")), "{:?}", h.app.message());
    assert_eq!(h.app.text(), "old words");
    tap(&mut h, "Open file");
    choose(&mut h, &["Documents"], "huge.txt");
    assert!(h.app.message().is_some_and(|m| !m.1 && m.0.contains("takes at most")), "{:?}", h.app.message());
    // the good one
    tap(&mut h, "Open file");
    choose(&mut h, &["Documents"], "story.txt");
    assert!(!h.app.file_form_open());
    assert_eq!(h.app.text(), "Once upon a time. It ended well.");
    assert!(h.app.message().is_some_and(|m| m.1 && m.0.contains("Opened story.txt")), "{:?}", h.app.message());
    // the app read the files the person chose and no other
    assert_eq!(mem.picked_reads(), ["Documents/blank.txt", "Documents/huge.txt", "Documents/story.txt"]);
    // Esc leaves the chooser and changes nothing
    tap(&mut h, "Open file");
    press(&mut h, UiKey::Esc);
    assert!(!h.app.file_form_open());
    assert_eq!(h.app.text(), "Once upon a time. It ended well.");
    assert_eq!(mem.picked_reads().len(), 3, "a cancelled chooser reads nothing");
    // reading it works as any text does
    ctrl(&mut h, UiKey::Enter);
    assert!(h.app.is_reading());
}

/// F-SDK-9965: the choice is used once (a second take has nothing), nothing is read before a choice, the chat tool opens the chooser but takes no path, and a host with no chooser says so.
#[test]
fn a_chosen_file_is_taken_once_and_the_chat_tool_cannot_name_a_path() {
    let mem = MemVoice::demo();
    mem.put_file("a.txt", "One. Two.");
    mem.put_file("secret.txt", "private words");
    let mut h = host(&mem, 800, 700);
    type_text(&mut h, TEXT);
    ctrl(&mut h, UiKey::Enter);
    assert!(h.app.is_reading());
    // nothing was chosen: nothing is taken
    assert!(h.app.open_picked().unwrap_err().contains("No file was chosen"));
    // the tool opens the chooser; a path in its arguments is not looked at
    let r = h.app.run_tool("voice_read_file_open", r#"{"path":"secret.txt"}"#).unwrap();
    assert!(r.contains("chooser") && h.app.file_form_open(), "{r}");
    assert!(mem.picked_reads().is_empty(), "the tool read nothing");
    choose(&mut h, &[], "a.txt");
    assert!(!h.app.is_reading() && h.app.text() == "One. Two." && h.app.lit().is_none(), "opening a file stops the reading");
    assert_eq!(mem.picked_reads(), ["a.txt"]);
    assert!(h.app.open_picked().is_err(), "the second take is refused");
    // a host with no chooser
    let mut b = VoiceApp::new(Box::new(Bare(MemVoice::demo())));
    b.open_file_form();
    assert!(!b.file_form_open());
    assert!(b.message().is_some_and(|m| !m.1 && m.0.contains("not available here")), "{:?}", b.message());
    assert!(b.run_tool("voice_read_file_open", "{}").unwrap_err().contains("not available here"));
}

#[test]
fn the_sentence_being_read_is_lit_inside_the_box_follows_the_reading_and_goes_out_when_it_ends() {
    let mem = MemVoice::demo();
    let mut h = host(&mem, 800, 700);
    type_text(&mut h, TEXT);
    let quiet = h.record();
    assert_eq!(h.app.lit(), None);
    ctrl(&mut h, UiKey::Enter);
    let p = pieces(TEXT);
    assert_eq!(h.app.lit(), Some(p[0]));
    let lit = h.record();
    assert_ne!(lit.to_text(), quiet.to_text());
    mem.step();
    tick(&mut h);
    assert_eq!(h.app.lit(), Some(p[1]), "the light moves with the reading");
    // next and previous sentence move it too
    press(&mut h, UiKey::Char('['));
    assert_eq!(h.app.lit(), Some(p[0]), "{:?}", mem.calls());
    press(&mut h, UiKey::Char(']'));
    assert_eq!(h.app.lit(), Some(p[1]));
    // a stop and the end of the text put it out
    press(&mut h, UiKey::Esc);
    assert_eq!(h.app.lit(), None);
    ctrl(&mut h, UiKey::Enter);
    mem.step();
    mem.step();
    mem.step();
    tick(&mut h);
    assert_eq!(h.app.lit(), None, "everything was read");
}

#[test]
fn only_the_selection_is_lit_where_it_is_in_the_box() {
    let mem = MemVoice::demo();
    let mut h = host(&mem, 800, 700);
    type_text(&mut h, "Alpha one. Beta two. Gamma three.");
    select_last_chars(&mut h, "Gamma three.".chars().count());
    tap(&mut h, "Read selection");
    assert!(h.app.is_reading());
    let start = "Alpha one. Beta two. ".chars().count();
    assert_eq!(h.app.lit(), Some((start, start + "Gamma three.".chars().count())), "the light is where the selected sentence is in the whole text");
}

#[test]
fn the_language_of_the_text_is_noticed_and_a_voice_that_cannot_read_it_is_flagged() {
    let mem = MemVoice::demo();
    let mut h = host(&mem, 800, 700);
    assert_eq!(h.app.language(), None, "an empty box has no language");
    type_text(&mut h, TEXT);
    tick(&mut h);
    assert_eq!(h.app.language(), Some(("English".to_string(), None)));
    assert!(has_text(&h.record(), "Looks like English"));
    h.app.set_text(TAMIL);
    tick(&mut h);
    let (name, warn) = h.app.language().unwrap();
    assert_eq!(name, "Tamil");
    assert!(warn.as_deref().is_some_and(|w| w.contains("reads English only")), "{warn:?}");
    let l = h.record();
    assert!(has_text(&l, "Looks like Tamil") && has_text(&l, "reads English only"), "{:?}", l.texts());
    // the person picks a voice that can read it: the flag goes
    h.app.pick_voice(1);
    assert_eq!(h.app.language().map(|l| l.1), Some(None));
    assert!(!has_text(&h.record(), "reads English only"));
    // too little text to tell
    h.app.set_text("Hi.");
    tick(&mut h);
    assert_eq!(h.app.language(), None);
    // a host that does not look says nothing
    let mut b = VoiceApp::new(Box::new(Bare(MemVoice::demo())));
    b.set_text(TAMIL);
    b.refresh_note();
    assert_eq!(b.language(), None);
}

#[test]
fn the_new_tools_ask_and_do_what_the_buttons_do_and_the_status_names_the_language() {
    let mem = MemVoice::demo();
    mem.put_file("Documents/a.txt", "One thing. Another thing.");
    mem.set_clipboard(Some(" Tail."));
    let specs = tool_specs();
    for n in ["voice_read_file_open", "voice_read_paste"] {
        assert!(specs.iter().find(|t| t.name == n).is_some_and(|t| t.ask), "{n} asks");
    }
    let mut h = host(&mem, 800, 700);
    // F-SDK-9965: the tool shows the chooser and reads nothing; the person's choice fills the box (a path in the arguments is ignored)
    assert!(h.app.run_tool("voice_read_file_open", r#"{"path":"Documents/none.txt"}"#).unwrap().contains("chooser is open"));
    assert!(h.app.file_form_open() && mem.picked_reads().is_empty());
    choose(&mut h, &["Documents"], "a.txt");
    assert_eq!(h.app.text(), "One thing. Another thing.");
    assert!(h.app.run_tool("voice_read_paste", "{}").unwrap().contains("the box holds 31"));
    assert_eq!(h.app.text(), "One thing. Another thing. Tail.");
    mem.set_clipboard(None);
    assert!(h.app.run_tool("voice_read_paste", "{}").unwrap_err().contains("clipboard"));
    let s = h.app.run_tool("voice_read_status", "{}").unwrap();
    assert!(s.contains("The text looks like English."), "{s}");
    h.app.set_text(TAMIL);
    let s = h.app.run_tool("voice_read_status", "{}").unwrap();
    assert!(s.contains("looks like Tamil") && s.contains("reads English only"), "{s}");
}

#[test]
fn the_open_file_form_and_the_chooser_stay_inside_the_pane_and_every_control_is_named() {
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                let mem = MemVoice::demo();
                mem.put_file("Documents/a.txt", "One.");
                let mut h = host(&mem, w, hh);
                h.touch = touch;
                h.text_scale = scale;
                h.app.open_file_form();
                let l = h.record();
                assert!(!l.a11y().is_empty());
                for n in l.a11y() {
                    assert!(!n.name.is_empty(), "a control has no name at {w}x{hh}, text x{scale}");
                    assert!(n.rect.x >= -0.5 && n.rect.y >= -0.5 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= hh as f32 + 0.5, "`{}` leaves the pane at {w}x{hh}, text x{scale}: {:?}", n.name, n.rect);
                }
            }
        }
    }
}

// ---- F-VOICE-04 (word highlight, test first): the word being said is lit inside the lit sentence

fn chars_of(h: &Host<VoiceApp>, w: (usize, usize)) -> String {
    h.app.text().chars().skip(w.0).take(w.1 - w.0).collect()
}

#[test]
fn the_word_being_said_is_lit_inside_the_sentence_follows_the_reading_and_the_speed_change_and_goes_out_with_it() {
    let mem = MemVoice::demo();
    mem.set_word_timing(true);
    let mut h = host(&mem, 800, 700);
    type_text(&mut h, TEXT);
    assert_eq!(h.app.word(), None);
    ctrl(&mut h, UiKey::Enter);
    let first = h.app.word().expect("the first word is lit");
    assert_eq!(chars_of(&h, first), "The");
    let sentence = h.app.lit().unwrap();
    assert!(first.0 >= sentence.0 && first.1 <= sentence.1, "the word is inside the sentence");
    let mut seen = vec!["The".to_string()];
    for _ in 0..8 {
        mem.step_word();
        tick(&mut h);
        if let Some(w) = h.app.word() {
            seen.push(chars_of(&h, w));
        }
    }
    assert_eq!(&seen[..6], ["The", "sun", "is", "a", "star", "It"], "the word follows the voice, into the next sentence: {seen:?}");
    // Slower/Faster restart the sentence with the new speed: the word is lit again from the sentence's reading
    tap(&mut h, "Slower");
    assert!(h.app.word().is_some() && h.app.lit().is_some(), "{:?}", mem.calls());
    // next and previous sentence take the word along
    press(&mut h, UiKey::Char(']'));
    let w = h.app.word().unwrap();
    assert!(w.0 >= h.app.lit().unwrap().0 && w.1 <= h.app.lit().unwrap().1);
    // a stop puts both out
    press(&mut h, UiKey::Esc);
    assert_eq!((h.app.lit(), h.app.word()), (None, None));
}

#[test]
fn a_paused_reading_keeps_the_word_lit_where_it_was_and_resume_goes_on_from_it() {
    let mem = MemVoice::demo();
    mem.set_word_timing(true);
    let mut h = host(&mem, 800, 700);
    type_text(&mut h, TEXT);
    ctrl(&mut h, UiKey::Enter);
    mem.step_word();
    tick(&mut h);
    tap(&mut h, "Pause");
    let at = h.app.word();
    assert_eq!(chars_of(&h, at.unwrap()), "sun");
    mem.step_word();
    tick(&mut h);
    assert_eq!(h.app.word(), at, "paused: the word does not move");
    tap(&mut h, "Resume");
    mem.step_word();
    tick(&mut h);
    assert_eq!(chars_of(&h, h.app.word().unwrap()), "is");
}

#[test]
fn an_engine_without_timing_lights_the_sentence_only_and_draws_no_word() {
    let mem = MemVoice::demo();
    let mut h = host(&mem, 800, 700);
    type_text(&mut h, TEXT);
    ctrl(&mut h, UiKey::Enter);
    mem.step_word();
    tick(&mut h);
    assert!(h.app.lit().is_some(), "the sentence is lit");
    assert_eq!(h.app.word(), None, "no timing: no word, and no error shown");
    assert!(h.app.message().is_none(), "{:?}", h.app.message());
}

#[test]
fn the_word_of_a_read_selection_is_where_it_is_in_the_whole_text_and_tamil_words_count_characters() {
    let mem = MemVoice::demo();
    mem.set_word_timing(true);
    let mut h = host(&mem, 800, 700);
    type_text(&mut h, "Alpha one. Beta two. Gamma three.");
    select_last_chars(&mut h, "Gamma three.".chars().count());
    tap(&mut h, "Read selection");
    assert_eq!(chars_of(&h, h.app.word().unwrap()), "Gamma", "an offset selection: the word is placed in the whole text");
    h.app.stop_reading();
    h.app.set_text(TAMIL);
    ctrl(&mut h, UiKey::Enter);
    let w = h.app.word().expect("a Tamil word");
    assert_eq!(chars_of(&h, w), "\u{0B87}\u{0BA4}\u{0BC1}");
    assert_eq!(w, (0, 3));
}

#[test]
fn the_lit_word_is_drawn_over_the_lit_sentence_at_three_sizes_and_text_1x_and_3x() {
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            let mem = MemVoice::demo();
            mem.set_word_timing(true);
            let mut h = host(&mem, w, hh);
            h.text_scale = scale;
            type_text(&mut h, TEXT);
            let before = h.record().ops.iter().filter(|o| matches!(o, Op::Rect(..))).count();
            ctrl(&mut h, UiKey::Enter);
            let sentence_only = {
                mem.set_word_timing(false);
                tick(&mut h);
                h.record().ops.iter().filter(|o| matches!(o, Op::Rect(..))).count()
            };
            mem.set_word_timing(true);
            tick(&mut h);
            let with_word = h.record().ops.iter().filter(|o| matches!(o, Op::Rect(..))).count();
            assert!(h.app.lit().is_some() && sentence_only >= before.saturating_sub(1), "the sentence is lit at {w}x{hh} x{scale}");
            assert!(with_word > sentence_only, "the word adds a light at {w}x{hh} x{scale}: {with_word} vs {sentence_only}");
        }
    }
}

// ---- lane voicespeed 2026-12-17: speed buttons never touch the text, presets, chat tool ----

#[test]
fn pressing_slower_or_faster_never_adds_a_line_to_the_text_box() {
    let mem = MemVoice::demo();
    let mut h = host(&mem, 800, 700);
    type_text(&mut h, TEXT);
    assert!(h.app.text().ends_with("hot. Planets go round it."));
    let before = h.app.text();
    // a tap (the box still has the keyboard)
    tap(&mut h, "Slower");
    tap(&mut h, "Faster");
    assert_eq!(h.app.text(), before, "a tap changed the text");
    assert_eq!(h.app.text().lines().count(), 1, "a tap added a line");
    // the press of a focused button: the host gives the app the action, and the Enter that went with it on some screens is not text
    h.event(&UiEvent::Action(7));
    h.event(&UiEvent::Action(8));
    assert_eq!(h.app.text(), before);
    // the press of a control takes the keyboard out of the box: the Enter (or space) that comes with a press on some screens starts no line
    tap(&mut h, "Slower");
    assert!(!h.app.box_has_keyboard(), "the box kept the keyboard after a press");
    h.event(&UiEvent::Key(UiKey::Enter));
    assert_eq!(h.app.text(), before, "an Enter after the press went into the box");
    assert!(h.app.box_has_keyboard(), "Enter gives the keyboard back to the box, without a line");
    // typing still works, and a plain Enter in the box is still a new line (the person asked for it)
    h.event(&UiEvent::Key(UiKey::Enter));
    assert_eq!(h.app.text(), format!("{before}\n"));
    tap(&mut h, "Faster");
    h.event(&UiEvent::Key(UiKey::Char(' ')));
    assert_eq!(h.app.text(), format!("{before}\n"), "a space after the press went into the box");
}

#[test]
fn speed_presets_are_buttons_and_the_active_one_is_marked() {
    let mem = MemVoice::demo();
    let mut h = host(&mem, 800, 700);
    type_text(&mut h, TEXT);
    let l = h.record();
    for name in ["0.5x", "0.75x", "1x", "1.25x", "1.5x", "2x"] {
        assert!(has_control(&l, name) || has_control(&l, &format!("{name} (current)")), "no preset {name}: {:?}", names(&l));
    }
    assert!(has_control(&l, "1x (current)"), "{:?}", names(&l));
    tap(&mut h, "1.25x");
    assert!((h.app.speed() - 1.25).abs() < 0.001);
    assert!(has_control(&h.record(), "1.25x (current)"));
    tap(&mut h, "2x");
    assert!((h.app.speed() - 2.0).abs() < 0.001, "{}", h.app.speed());
    tap(&mut h, "0.5x");
    assert!((h.app.speed() - 0.5).abs() < 0.001, "{}", h.app.speed());
    assert!(has_text(&h.record(), "Speed 0.50x"));
    // the steps still work inside the range and stop at its ends
    tap(&mut h, "Faster");
    assert!((h.app.speed() - 0.55).abs() < 0.001);
    tap(&mut h, "2x");
    tap(&mut h, "Faster");
    assert!((h.app.speed() - 2.0).abs() < 0.001);
    // a preset while it reads restarts the sentence at the new speed
    tap(&mut h, "1x");
    ctrl(&mut h, UiKey::Enter);
    tap(&mut h, "1.5x");
    assert!(calls_with(&mem, "read_start").last().unwrap().contains("local 1.50"), "{:?}", mem.calls());
}

#[test]
fn the_speed_tool_takes_the_presets_and_refuses_outside_the_range() {
    let mem = MemVoice::demo();
    let mut a = app(&mem);
    for (s, shown) in [(0.5, "0.50x"), (2.0, "2.00x"), (0.75, "0.75x")] {
        let r = a.run_tool("voice_read_speed_set", &format!("{{\"speed\":{s}}}")).unwrap();
        assert!(r.contains(shown), "{r}");
    }
    let err = a.run_tool("voice_read_speed_set", "{\"speed\":2.5}").unwrap_err();
    assert!(err.contains("0.5") && err.contains("2"), "{err}");
    assert!(a.run_tool("voice_read_speed_set", "{\"speed\":0.3}").is_err());
}

#[test]
fn the_speed_is_kept_in_the_voice_settings_and_read_back_when_the_app_opens() {
    let mem = MemVoice::demo();
    mem.set_saved_speed(Some(1.5));
    let mut h = host(&mem, 800, 700);
    assert!((h.app.speed() - 1.5).abs() < 0.001, "the saved speed is the start");
    assert!(has_control(&h.record(), "1.5x (current)"));
    tap(&mut h, "0.75x");
    tap(&mut h, "Faster");
    assert_eq!(calls_with(&mem, "save_speed"), ["save_speed 0.75", "save_speed 0.80"]);
    // another run of the app starts at what was kept; a saved value outside the range is held to it
    let h2 = host(&mem, 800, 700);
    assert!((h2.app.speed() - 0.8).abs() < 0.001);
    mem.set_saved_speed(Some(9.0));
    assert!((host(&mem, 800, 700).app.speed() - 2.0).abs() < 0.001);
    // a deferred app (the tile) reads it at its first look
    mem.set_saved_speed(Some(0.5));
    let mut d = VoiceApp::deferred(Box::new(mem.clone()));
    d.look();
    assert!((d.speed() - 0.5).abs() < 0.001);
}
