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
