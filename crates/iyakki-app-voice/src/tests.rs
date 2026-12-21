//! The behaviour tests of VOICE (READ ALOUD slice) as an SDK app. The read-aloud tests of the older tile (`iyakki-apps::voice_tests`, `iyakki-tile-voice::fake_tests`) that
//! do not need the real services are ported onto `Host` and `MemVoice` (the first block, named after theirs); the ones that need Kokoro's request, a real server, the
//! language of a text, a text file, or any of dictation, the recorder and My IYAKKI are not (row F-SDK-1051). Then what the SDK adds: every control named, inside the
//! pane and 44 high on touch at three sizes and text 1x and 3x on every screen, the source rules, golden frames at three sizes and Material skins, and the shared
//! scroll harness over the page.

use std::path::Path;

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Mods, Phase, UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;

use super::*;

mod layout;
mod more;

const SIZES: [(&str, u32, u32); 3] = [("360x740", 360, 740), ("800x480", 800, 480), ("1280x720", 1280, 720)];

fn app(mem: &MemVoice) -> VoiceApp {
    VoiceApp::new(Box::new(mem.clone()))
}

fn host_look(mem: &MemVoice, look: Look, w: u32, h: u32) -> Host<VoiceApp> {
    Host::new(app(mem), look, Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn host(mem: &MemVoice, w: u32, h: u32) -> Host<VoiceApp> {
    host_look(mem, Look::default(), w, h)
}

fn centers(l: &DisplayList, name: &str) -> Vec<(f32, f32)> {
    l.ops.iter().filter_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).collect()
}

fn tap(h: &mut Host<VoiceApp>, name: &str) {
    let l = h.record();
    let (x, y) = centers(&l, name).last().copied().unwrap_or_else(|| panic!("no control named {name}: {:?}", names(&l)));
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

fn press(h: &mut Host<VoiceApp>, k: UiKey) -> Flow {
    h.event(&UiEvent::Key(k))
}

fn ctrl(h: &mut Host<VoiceApp>, k: UiKey) -> Flow {
    h.event(&UiEvent::KeyMod(k, Mods::CTRL))
}

/// Type a text into the box as the person does (the box has the keyboard when the app opens).
fn type_text(h: &mut Host<VoiceApp>, t: &str) {
    h.event(&UiEvent::Text(t.into()));
}

fn has_text(l: &DisplayList, part: &str) -> bool {
    l.texts().iter().any(|t| t.contains(part))
}

fn has_control(l: &DisplayList, name: &str) -> bool {
    l.a11y().iter().any(|n| n.name == name)
}

fn names(l: &DisplayList) -> Vec<String> {
    l.a11y().into_iter().map(|n| n.name).collect()
}

fn calls_with(mem: &MemVoice, word: &str) -> Vec<String> {
    mem.calls().into_iter().filter(|c| c.contains(word)).collect()
}

const TEXT: &str = "The sun is a star. It is very hot. Planets go round it.";

// ---- the tests of the older tile, ported ----

#[test]
fn pasted_text_is_read_with_the_chosen_voice_and_the_request_is_right() {
    let mem = MemVoice::demo();
    let mut h = host(&mem, 800, 700);
    type_text(&mut h, TEXT);
    ctrl(&mut h, UiKey::Enter);
    assert!(h.app.is_reading());
    assert_eq!(calls_with(&mem, "read_start"), [format!("read_start {} chars local 1.00 from 0", TEXT.chars().count())]);
    assert_eq!(mem.audit(), vec![("voice.read".to_string(), format!("{} characters with local", TEXT.chars().count()))]);
    let l = h.record();
    assert!(has_text(&l, "The sun is a star.") && has_text(&l, "sentence 1 of 3"), "{:?}", l.texts());
}

#[test]
fn the_voice_picker_and_the_speed_change_what_is_asked_for() {
    let mem = MemVoice::demo();
    let mut h = host(&mem, 800, 700);
    type_text(&mut h, TEXT);
    assert!(has_text(&h.record(), "Speed 1.00x"));
    tap(&mut h, "Faster");
    tap(&mut h, "Faster");
    assert!((h.app.speed() - 1.10).abs() < 0.001);
    tap(&mut h, "Slower");
    assert!((h.app.speed() - 1.05).abs() < 0.001);
    ctrl(&mut h, UiKey::Enter);
    assert!(calls_with(&mem, "read_start")[0].contains("local 1.05"));
    // the speed changes while it reads: it carries on from this sentence
    mem.step();
    tap(&mut h, "Faster");
    assert!(calls_with(&mem, "read_start")[1].ends_with("local 1.10 from 1"), "{:?}", mem.calls());
    // a voice with a fixed speed says so and gives no speed buttons
    press(&mut h, UiKey::Esc);
    press(&mut h, UiKey::Esc);
    tap(&mut h, "Voice: Kokoro (this computer)");
    tap(&mut h, "Studio voice (a server) · a server");
    assert_eq!(h.app.voice().map(|v| v.id.as_str()), Some("remote"));
    let l = h.record();
    assert!(has_text(&l, "Speed: fixed for this voice") && !has_control(&l, "Faster"), "{:?}", names(&l));
}

#[test]
fn the_sentence_being_read_is_shown_and_pause_resume_and_stop_work() {
    let mem = MemVoice::demo();
    let mut h = host(&mem, 800, 700);
    type_text(&mut h, TEXT);
    tap(&mut h, "Start reading");
    assert!(has_text(&h.record(), "The sun is a star."));
    mem.step();
    h.event(&UiEvent::Tick);
    let l = h.record();
    assert!(has_text(&l, "It is very hot.") && has_text(&l, "sentence 2 of 3"), "{:?}", l.texts());
    tap(&mut h, "Pause");
    let l = h.record();
    assert!(has_text(&l, "Paused") && has_control(&l, "Resume") && !has_control(&l, "Pause"), "{:?}", names(&l));
    mem.step();
    h.event(&UiEvent::Tick);
    assert!(has_text(&h.record(), "sentence 2 of 3"), "a paused reading does not move on");
    tap(&mut h, "Resume");
    mem.step();
    h.event(&UiEvent::Tick);
    assert!(has_text(&h.record(), "sentence 3 of 3"));
    tap(&mut h, "Stop");
    assert!(!h.app.is_reading());
    assert!(has_control(&h.record(), "Start reading"));
    assert_eq!(calls_with(&mem, "read_stop").len(), 1);
}

#[test]
fn a_reading_that_ends_says_so_and_a_failed_one_says_why() {
    let mem = MemVoice::demo();
    let mut h = host(&mem, 800, 700);
    type_text(&mut h, "One. Two.");
    ctrl(&mut h, UiKey::Enter);
    mem.step();
    mem.step();
    h.event(&UiEvent::Tick);
    assert!(!h.app.is_reading());
    assert!(has_text(&h.record(), "Finished reading."));
    ctrl(&mut h, UiKey::Enter);
    mem.fail("The reading voice stopped answering.");
    h.event(&UiEvent::Tick);
    assert!(!h.app.is_reading());
    assert!(has_text(&h.record(), "The reading voice stopped answering."));
}

#[test]
fn read_selection_reads_only_the_selected_part() {
    let mem = MemVoice::demo();
    let mut h = host(&mem, 800, 700);
    type_text(&mut h, TEXT);
    tap(&mut h, "Read selection");
    assert!(has_text(&h.record(), "Select some of the text first"), "nothing is selected");
    assert!(mem.calls().iter().all(|c| !c.starts_with("read_start")));
    h.app.text.event(&UiEvent::KeyMod(UiKey::Char('a'), Mods::CTRL));
    h.app.text.set_focus(false);
    tap(&mut h, "Read selection");
    assert!(h.app.is_reading());
    assert!(calls_with(&mem, "read_start")[0].starts_with(&format!("read_start {} chars", TEXT.chars().count())));
}

#[test]
fn a_remote_voice_asks_first_the_answer_is_kept_and_no_sends_nothing() {
    let mem = MemVoice::demo();
    let mut h = host(&mem, 800, 700);
    type_text(&mut h, TEXT);
    tap(&mut h, "Voice: Kokoro (this computer)");
    tap(&mut h, "Studio voice (a server) · a server");
    ctrl(&mut h, UiKey::Enter);
    assert!(h.app.asking() && !h.app.is_reading());
    let l = h.record();
    assert!(has_text(&l, "Send this text to another") && has_text(&l, "speech.example.net"), "{:?}", l.texts());
    // no sends nothing
    tap(&mut h, "Cancel");
    assert!(!h.app.asking() && !h.app.is_reading() && !mem.agreed());
    assert!(calls_with(&mem, "read_start").is_empty());
    // yes is kept by the port and goes on to read
    ctrl(&mut h, UiKey::Enter);
    tap(&mut h, "Yes, read it");
    assert!(mem.agreed() && h.app.is_reading());
    assert_eq!(calls_with(&mem, "allow_server"), ["allow_server speech.example.net"]);
    press(&mut h, UiKey::Esc);
    ctrl(&mut h, UiKey::Enter);
    assert!(!h.app.asking(), "a yes is not asked twice");
    assert!(h.app.is_reading());
}

#[test]
fn no_voice_at_all_says_so_and_no_sound_output_points_to_settings() {
    let mem = MemVoice::no_voices();
    let mut h = host(&mem, 800, 700);
    let l = h.record();
    assert!(has_text(&l, "No reading voice yet") && has_text(&l, "Store, then Setup"), "{:?}", l.texts());
    type_text(&mut h, TEXT);
    ctrl(&mut h, UiKey::Enter);
    assert!(has_text(&h.record(), "No reading voice is set up yet."));
    let mem = MemVoice::demo();
    mem.set_output(Err("no output"));
    let mut h = host(&mem, 800, 700);
    type_text(&mut h, TEXT);
    ctrl(&mut h, UiKey::Enter);
    assert!(has_text(&h.record(), "No sound output: choose where sound plays in Settings -> Sound."));
    assert!(!h.app.is_reading());
}

#[test]
fn nothing_to_read_and_text_with_nothing_to_say_are_said() {
    let mem = MemVoice::demo();
    let mut h = host(&mem, 800, 700);
    ctrl(&mut h, UiKey::Enter);
    assert!(has_text(&h.record(), "Nothing to read yet. Paste or type some text."));
    type_text(&mut h, "... ?!");
    ctrl(&mut h, UiKey::Enter);
    assert!(has_text(&h.record(), "There is nothing to say in this text (only addresses or marks)."));
    assert!(!h.app.is_reading());
}

#[test]
fn twenty_thousand_characters_fit_and_longer_text_is_cut() {
    let mem = MemVoice::demo();
    let mut h = host(&mem, 800, 700);
    type_text(&mut h, &"a".repeat(MAX_TEXT + 500));
    assert_eq!(h.app.text().chars().count(), MAX_TEXT);
}

#[test]
fn only_accounts_with_voice_may_read_and_the_refusal_is_audited() {
    let mem = MemVoice::demo();
    mem.set_allowed(false);
    let mut h = host(&mem, 800, 700);
    type_text(&mut h, TEXT);
    ctrl(&mut h, UiKey::Enter);
    assert!(has_text(&h.record(), "Voice is not enabled for your account."));
    assert!(!h.app.is_reading() && calls_with(&mem, "read_start").is_empty());
    assert_eq!(mem.audit(), vec![("voice.denied".to_string(), "read".to_string())]);
}

#[test]
fn typing_while_it_reads_stops_the_reading() {
    let mem = MemVoice::demo();
    let mut h = host(&mem, 800, 700);
    type_text(&mut h, TEXT);
    ctrl(&mut h, UiKey::Enter);
    assert!(h.app.is_reading());
    press(&mut h, UiKey::Char('e'));
    press(&mut h, UiKey::Char('x'));
    assert!(!h.app.is_reading());
    assert_eq!(calls_with(&mem, "read_stop").len(), 1);
}

#[test]
fn the_keyboard_reaches_everything() {
    let mem = MemVoice::demo();
    let mut h = host(&mem, 800, 700);
    type_text(&mut h, TEXT);
    // Esc leaves the box, then the keys are shortcuts
    press(&mut h, UiKey::Esc);
    press(&mut h, UiKey::Char(' '));
    assert!(h.app.is_reading());
    press(&mut h, UiKey::Char(' '));
    assert!(has_text(&h.record(), "Paused"));
    press(&mut h, UiKey::Char(' '));
    press(&mut h, UiKey::Char('s'));
    assert!(!h.app.is_reading());
    press(&mut h, UiKey::Char('+'));
    press(&mut h, UiKey::Char('+'));
    press(&mut h, UiKey::Char('-'));
    assert!((h.app.speed() - 1.05).abs() < 0.001);
    press(&mut h, UiKey::Char('v'));
    assert!(has_text(&h.record(), "Choose a voice"));
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.voice().map(|v| v.id.as_str()), Some("remote"));
    press(&mut h, UiKey::Char('e'));
    assert!(h.app.text.focus());
    // Esc: the box, then the app
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay);
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

// ---- what the SDK adds ----

#[test]
fn the_names_hint_and_help_are_the_apps() {
    let a = VoiceApp::empty();
    assert_eq!((a.id(), a.title().as_str()), ("voice", "Voice"));
    assert_eq!(a.hint(), HINT);
    assert_eq!(a.help().len(), HELP.len());
}

#[test]
fn clear_empties_the_box_and_stops_what_is_read() {
    let mem = MemVoice::demo();
    let mut h = host(&mem, 800, 700);
    type_text(&mut h, TEXT);
    ctrl(&mut h, UiKey::Enter);
    tap(&mut h, "Clear");
    assert!(h.app.text().is_empty() && !h.app.is_reading());
}

#[test]
fn every_control_is_named_inside_the_pane_and_big_enough_at_every_size_and_text_size_on_every_screen() {
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                for screen in ["empty", "typed", "reading", "paused", "fixed-speed", "no-voice", "consent", "voice-list", "long-text", "open-file"] {
                    let mem = if screen == "no-voice" { MemVoice::no_voices() } else { MemVoice::demo() };
                    let mut h = host(&mem, w, hh);
                    h.touch = touch;
                    h.text_scale = scale;
                    match screen {
                        "typed" | "reading" | "paused" => {
                            type_text(&mut h, TEXT);
                            if screen != "typed" {
                                ctrl(&mut h, UiKey::Enter);
                            }
                            if screen == "paused" {
                                ctrl(&mut h, UiKey::Enter);
                            }
                        }
                        "fixed-speed" | "consent" => {
                            type_text(&mut h, TEXT);
                            h.app.pick_voice(1);
                            if screen == "consent" {
                                ctrl(&mut h, UiKey::Enter);
                            }
                        }
                        "voice-list" => {
                            h.app.open_voices();
                        }
                        "open-file" => {
                            h.app.open_file_form();
                        }
                        "long-text" => {
                            type_text(&mut h, &"A sentence that goes on. ".repeat(60));
                        }
                        _ => {}
                    }
                    let l = h.record();
                    for n in l.a11y() {
                        assert!(!n.name.is_empty(), "a control has no name at {screen} {w}x{hh}, text x{scale}");
                        assert!(n.rect.x >= -0.5 && n.rect.y >= -0.5 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= hh as f32 + 0.5, "`{}` leaves the pane at {screen} {w}x{hh}, text x{scale}: {:?}", n.name, n.rect);
                        if touch && matches!(n.role, Role::Button | Role::ListItem) && n.name != "Scroll bar" {
                            assert!(n.rect.h >= 44.0 - 0.5, "`{}` is {} high on touch at {screen} {w}x{hh}, text x{scale}", n.name, n.rect.h);
                        }
                    }
                }
            }
        }
    }
}

// ---- source rules and golden frames ----

#[test]
fn no_styling_numbers_in_the_drawing_code() {
    let code = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lib.rs")).unwrap();
    let bad = iyakki_ui_sdk::lint::style_literals(&code);
    assert!(bad.is_empty(), "src/lib.rs has styling numbers; use m.size(TypeRole::..), m.gap(Space::..), m.radius(Radius::..), m.line(Line::..):\n{}", bad.join("\n"));
}

#[test]
fn the_source_keeps_the_sdk_rules_and_the_manifest_names_no_other_iyakki_crate() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let code = std::fs::read_to_string(dir.join("src/lib.rs")).unwrap();
    for bad in ["rgb(", "rgba(", "Color::new(", "std::fs", "std::net", "std::process", "std::thread", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_tile", "\"/proc", "\"/sys", "\"/dev"] {
        assert!(!code.contains(bad), "src/lib.rs contains `{bad}`: colours come from cx.colors(), sound and speech only through a port");
    }
    let m = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
    let mut in_deps = false;
    for l in m.lines() {
        if l.starts_with('[') {
            in_deps = l.trim() == "[dependencies]";
        } else if in_deps && l.starts_with("iyakki-") {
            assert!(l.starts_with("iyakki-ui-sdk") || l.starts_with("iyakki-sdk-tile"), "Cargo.toml [dependencies] has `{l}` (only the UI SDK, and the tile wrapper for the wasm32 build, F-SDK-6006)");
        }
    }
    let manifest = std::fs::read_to_string(dir.join("app.toml")).unwrap();
    assert!(manifest.contains(&format!("id = \"{ID}\"")) && manifest.contains("ports = [\"voice\"]"));
}

fn golden(dir: &Path, kind: &str, name: &str, got: &str) {
    let file = dir.join(format!("{kind}-{name}.txt"));
    if std::env::var("IYAKKI_GOLDEN_WRITE").is_ok_and(|v| v == "1") {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(&file, got).unwrap();
        return;
    }
    let Ok(want) = std::fs::read_to_string(&file) else {
        // the first run makes the golden file; read it and commit it (a later run compares against it)
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(&file, got).unwrap();
        eprintln!("wrote {}: read it and commit it", file.display());
        return;
    };
    assert_eq!(got, want, "the {kind} {name} frame changed; if you meant it, delete tests/golden and run the tests once, then read the diff");
}

fn screens(mem_for: &dyn Fn() -> MemVoice, look: Look, w: u32, hh: u32) -> Vec<(&'static str, DisplayList)> {
    let mut out = Vec::new();
    out.push(("empty", host_look(&mem_for(), look.clone(), w, hh).record()));
    let mut h = host_look(&mem_for(), look.clone(), w, hh);
    type_text(&mut h, TEXT);
    ctrl(&mut h, UiKey::Enter);
    out.push(("reading", h.record()));
    let mut h = host_look(&mem_for(), look.clone(), w, hh);
    type_text(&mut h, TEXT);
    h.app.pick_voice(1);
    ctrl(&mut h, UiKey::Enter);
    out.push(("consent", h.record()));
    let mut h = host_look(&mem_for(), look, w, hh);
    h.app.open_voices();
    out.push(("voices", h.record()));
    out
}

#[test]
fn the_frames_match_their_golden_files() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for (name, w, hh) in SIZES {
        for (kind, l) in screens(&MemVoice::demo, Look::default(), w, hh) {
            golden(&dir, kind, name, &l.to_text());
        }
    }
    let l = host(&MemVoice::no_voices(), 800, 480).record();
    golden(&dir, "no-voice", "800x480", &l.to_text());
}

#[test]
fn the_material_skins_draw_the_same_screens_from_their_own_tokens() {
    use iyakki_ui_sdk::skins::{shipped, MATERIAL_FLAVOURS};
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for key_name in ["material-light", "material-dark"] {
        assert!(MATERIAL_FLAVOURS.contains(&key_name));
        let look = shipped().into_iter().find(|(k, _)| k == key_name).unwrap().1.unwrap_or_else(|p| panic!("{p:?}")).look;
        let got = screens(&MemVoice::demo, look, 800, 480);
        let classic = screens(&MemVoice::demo, Look::default(), 800, 480);
        for ((kind, f), (_, c)) in got.iter().zip(classic.iter()) {
            if matches!(*kind, "reading" | "consent") {
                golden(&dir, &format!("{kind}-{key_name}"), "800x480", &f.to_text());
            }
            assert_ne!(c.to_text(), f.to_text(), "{key_name} {kind}: the skin changes how the page is drawn");
        }
    }
}

// ---- the shared scroll harness (F-SDK-870): the page, and the box inside it

#[test]
fn the_page_scrolls_by_wheel_trackpad_keys_and_a_finger() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mem = MemVoice::demo();
    let mut h = host(&mem, 800, 200);
    let l = h.record();
    let (x, y) = centers(&l, "Text to read aloud").first().copied().unwrap_or_else(|| panic!("{:?}", names(&l)));
    let s = check(&mut h, &Probe::new("the page", Rect::new(0.0, l.height * 0.4, l.width, l.height * 0.6)).at(x, y)).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}

// ---- sentence by sentence and the chat tools (F-SDK-1601)

#[test]
fn next_and_previous_sentence_carry_the_reading_on_from_there_and_the_ends_hold() {
    let mem = MemVoice::demo();
    let mut h = host(&mem, 800, 700);
    type_text(&mut h, TEXT);
    // nothing to jump in before a reading
    h.app.jump_sentence(1);
    assert_eq!(h.app.message().unwrap(), &("Nothing is being read.".to_string(), false));
    ctrl(&mut h, UiKey::Enter);
    let l = h.record();
    assert!(has_control(&l, "Next sentence") && has_control(&l, "Previous sentence"));
    tap(&mut h, "Next sentence");
    assert!(calls_with(&mem, "read_start")[1].ends_with("from 1"), "{:?}", mem.calls());
    assert!(has_text(&h.record(), "sentence 2 of 3"));
    press(&mut h, UiKey::Char(']'));
    assert!(has_text(&h.record(), "sentence 3 of 3"));
    press(&mut h, UiKey::Char(']'));
    assert!(has_text(&h.record(), "sentence 3 of 3"), "the last sentence holds");
    press(&mut h, UiKey::Char('['));
    tap(&mut h, "Previous sentence");
    assert!(has_text(&h.record(), "sentence 1 of 3"));
    press(&mut h, UiKey::Char('['));
    assert!(has_text(&h.record(), "sentence 1 of 3"), "the first sentence holds");
    // a paused reading stays paused after the jump
    tap(&mut h, "Pause");
    press(&mut h, UiKey::Char(']'));
    assert!(has_text(&h.record(), "Paused") && has_text(&h.record(), "sentence 2 of 3"));
}

fn tool(h: &mut Host<VoiceApp>, name: &str, args: &str) -> Result<String, String> {
    h.app.run_tool(name, args)
}

#[test]
fn every_tool_that_changes_something_asks_and_the_two_reads_do_not() {
    let ask: Vec<(String, bool)> = tool_specs().into_iter().map(|t| (t.name, t.ask)).collect();
    for (n, a) in &ask {
        assert_eq!(*a, !n.ends_with("_status") && !n.ends_with("_voices"), "{n}");
    }
    assert_eq!(ask.len(), 9);
}

#[test]
fn the_tools_do_what_the_buttons_and_keys_do() {
    let mem = MemVoice::demo();
    let mut h = host(&mem, 800, 700);
    assert!(tool(&mut h, "voice_read_status", "{}").unwrap().contains("Voice: Kokoro (this computer); speed: 1.00x; not reading; the box holds 0 characters."));
    let voices = tool(&mut h, "voice_read_voices", "{}").unwrap();
    assert!(voices.contains("local: Kokoro (this computer) (this computer)") && voices.contains("remote: Studio voice (a server) (a server, fixed speed)"), "{voices}");
    // reading nothing is refused in words
    assert_eq!(tool(&mut h, "voice_read_start", "{}").unwrap_err(), "Nothing to read yet. Paste or type some text.");
    assert_eq!(tool(&mut h, "voice_read_text_set", &format!("{{\"text\":\"{TEXT}\"}}")).unwrap(), format!("The box holds {} characters.", TEXT.chars().count()));
    assert_eq!(h.app.text(), TEXT);
    assert_eq!(tool(&mut h, "voice_read_speed_set", "{\"speed\":1.2}").unwrap(), "The speed is 1.20x.");
    assert_eq!(tool(&mut h, "voice_read_start", "{}").unwrap(), "Reading started.");
    assert!(calls_with(&mem, "read_start")[0].contains("local 1.20"));
    assert!(tool(&mut h, "voice_read_status", "{}").unwrap().contains("reading sentence 1 of 3"));
    assert_eq!(tool(&mut h, "voice_read_control", "{\"action\":\"next\"}").unwrap(), "Done.");
    assert!(tool(&mut h, "voice_read_status", "{}").unwrap().contains("reading sentence 2 of 3"));
    assert_eq!(tool(&mut h, "voice_read_control", "{\"action\":\"pause\"}").unwrap(), "Done.");
    assert_eq!(tool(&mut h, "voice_read_control", "{\"action\":\"pause\"}").unwrap_err(), "It is already paused.");
    assert!(tool(&mut h, "voice_read_status", "{}").unwrap().contains("paused at sentence 2 of 3"));
    assert_eq!(tool(&mut h, "voice_read_control", "{\"action\":\"resume\"}").unwrap(), "Done.");
    assert_eq!(tool(&mut h, "voice_read_control", "{\"action\":\"resume\"}").unwrap_err(), "It is not paused.");
    assert_eq!(tool(&mut h, "voice_read_control", "{\"action\":\"stop\"}").unwrap(), "Done.");
    assert!(!h.app.is_reading());
    assert_eq!(tool(&mut h, "voice_read_control", "{\"action\":\"pause\"}").unwrap_err(), "Nothing is being read.");
    assert!(tool(&mut h, "voice_read_control", "{\"action\":\"dance\"}").is_err());
    // the voice: the one with a fixed speed refuses a speed, an unknown id is refused
    assert_eq!(tool(&mut h, "voice_read_voice_set", "{\"id\":\"remote\"}").unwrap(), "The voice is Studio voice (a server).");
    assert_eq!(tool(&mut h, "voice_read_speed_set", "{\"speed\":1.3}").unwrap_err(), "This voice has no speed control.");
    assert!(tool(&mut h, "voice_read_voice_set", "{\"id\":\"nope\"}").is_err());
    assert!(tool(&mut h, "nothing", "{}").is_err());
    assert!(tool(&mut h, "voice_read_status", "nope").is_err());
}

#[test]
fn a_voice_on_another_machine_still_asks_the_person_first_when_a_tool_starts_it() {
    let mem = MemVoice::demo();
    let mut h = host(&mem, 800, 700);
    tool(&mut h, "voice_read_text_set", &format!("{{\"text\":\"{TEXT}\"}}")).unwrap();
    tool(&mut h, "voice_read_voice_set", "{\"id\":\"remote\"}").unwrap();
    let said = tool(&mut h, "voice_read_start", "{}").unwrap();
    assert!(said.starts_with("The person is asked first"), "{said}");
    assert!(h.app.asking() && !h.app.is_reading() && calls_with(&mem, "read_start").is_empty(), "nothing is sent before the person's yes");
    assert!(has_text(&h.record(), "speech.example.net"));
    // a no sends nothing
    press(&mut h, UiKey::Esc);
    assert!(!h.app.asking() && !mem.agreed());
    // refusals of the port are the tool's error
    mem.set_allowed(false);
    tool(&mut h, "voice_read_voice_set", "{\"id\":\"local\"}").unwrap();
    assert_eq!(tool(&mut h, "voice_read_start", "{}").unwrap_err(), "Voice is not enabled for your account.");
    mem.set_allowed(true);
    mem.set_output(Err("No sound output."));
    assert!(tool(&mut h, "voice_read_start", "{}").is_err());
}

// ---- a click or a tap on the progress bar jumps to a sentence

fn bar_rect(h: &mut Host<VoiceApp>) -> (f32, f32, f32, f32) {
    let l = h.record();
    l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == "Reading progress").then_some((r.x, r.y, r.w, r.h)) } else { None }).expect("the progress bar is drawn while it reads")
}

#[test]
fn a_press_and_release_on_the_progress_bar_carry_the_reading_on_from_the_sentence_under_it() {
    let mem = MemVoice::demo();
    let mut h = host(&mem, 800, 700);
    type_text(&mut h, TEXT);
    ctrl(&mut h, UiKey::Enter);
    let (x, y, w, bh) = bar_rect(&mut h);
    let cy = y + bh / 2.0;
    // near the end: the last sentence
    h.mouse(x + w * 0.9, cy, Phase::Down, 0);
    h.mouse(x + w * 0.9, cy, Phase::Up, 60);
    assert!(calls_with(&mem, "read_start").last().unwrap().ends_with("from 2"), "{:?}", mem.calls());
    assert!(has_text(&h.record(), "sentence 3 of 3"));
    // near the start: the first
    let (x, y, w, bh) = bar_rect(&mut h);
    h.mouse(x + w * 0.05, y + bh / 2.0, Phase::Down, 100);
    h.mouse(x + w * 0.05, y + bh / 2.0, Phase::Up, 160);
    assert!(has_text(&h.record(), "sentence 1 of 3"));
    // a press that began elsewhere, or a reading that is paused, behave
    let before = calls_with(&mem, "read_start").len();
    h.mouse(5.0, 5.0, Phase::Down, 200);
    let (x, y, w, bh) = bar_rect(&mut h);
    h.mouse(x + w * 0.9, y + bh / 2.0, Phase::Up, 260);
    assert_eq!(calls_with(&mem, "read_start").len(), before, "a release alone is not a tap on the bar");
    tap(&mut h, "Pause");
    let (x, y, w, bh) = bar_rect(&mut h);
    h.mouse(x + w * 0.5, y + bh / 2.0, Phase::Down, 300);
    h.mouse(x + w * 0.5, y + bh / 2.0, Phase::Up, 360);
    assert!(has_text(&h.record(), "Paused") && has_text(&h.record(), "sentence 2 of 3"));
}

#[test]
fn the_bar_does_nothing_when_nothing_is_read_and_a_fraction_outside_zero_to_one_is_held() {
    let mem = MemVoice::demo();
    let mut h = host(&mem, 800, 700);
    type_text(&mut h, TEXT);
    h.app.jump_to_fraction(0.5);
    assert_eq!(h.app.message().unwrap(), &("Nothing is being read.".to_string(), false));
    ctrl(&mut h, UiKey::Enter);
    h.app.jump_to_fraction(7.0);
    assert!(has_text(&h.record(), "sentence 3 of 3"));
    h.app.jump_to_fraction(-3.0);
    assert!(has_text(&h.record(), "sentence 1 of 3"));
}

/// F-SDK-7495 (F-SDK-284, lane W4-W2, test first): the keyboard walk reaches every button and tab of VOICE. Key decision: Tab used to put the keyboard in the text
/// box, the same as `e` and Enter, which stay; the walk takes Tab, and it is not offered while the box has the keyboard (`wants_keyboard`, as the page opens: Esc
/// leaves the box first), so Tab still leaves the box's own keys alone there. Added with the `wants_walk` line in `lib.rs`; remove both together.
#[test]
fn the_keyboard_walk_reaches_every_button_and_tab() {
    let mut h = host(&MemVoice::demo(), 800, 700);
    h.event(&UiEvent::Tick);
    // the page opens with the text box focused (typing is the main thing): Esc leaves the box, then Tab walks
    h.event(&UiEvent::Key(UiKey::Esc));
    let frame = h.record();
    let mut names: Vec<String> = Vec::new();
    for op in &frame.ops {
        if let Op::Hit(_, hit) = op {
            if matches!(hit.role, Role::Button | Role::Tab) && hit.state & iyakki_ui_sdk::canvas::Hit::DISABLED == 0 && !names.contains(&hit.name) {
                names.push(hit.name.clone());
            }
        }
    }
    assert!(!names.is_empty(), "the screen has buttons");
    let mut seen: Vec<String> = Vec::new();
    for _ in 0..names.len() * 2 + 2 {
        h.event(&UiEvent::Key(UiKey::Tab));
        if let Some(n) = h.walk_name() {
            seen.push(n);
        }
    }
    for n in &names {
        assert!(seen.contains(n), "the walk never reached `{n}`; it visited {seen:?}");
    }
}

/// F-SDK-6006 (test first): a tile's app does not ask the port while the module is made; the first heartbeat looks at the voices, and the app is the same afterwards.
#[test]
fn a_deferred_app_looks_at_the_voices_at_the_first_heartbeat_and_not_before() {
    let mem = MemVoice::demo();
    let eager = VoiceApp::new(Box::new(mem.clone()));
    assert!(eager.voice().is_some(), "the usual app looks at once");
    let mut h = Host::new(VoiceApp::deferred(Box::new(mem.clone())), Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    assert!(h.app.voice().is_none(), "nothing was asked while the app was made");
    h.event(&UiEvent::Tick);
    assert_eq!(h.app.voice().map(|v| v.id.clone()), eager.voice().map(|v| v.id.clone()), "the first heartbeat asked");
}
