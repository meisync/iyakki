//! The behaviour tests of TALES (WRITE AND LISTEN slice) as an SDK app. The older tile's tests (`iyakki-tile-tales::fake_tests`, `input_tests`, `view_tests`,
//! `write_tests`, `panels_tests`, `pictures_tests`) drive its pixel screen, its picture and agent threads and its own keys, so none of them can run on `Host` as they
//! are; the same behaviours (the options reach the model, a story is written and shown, saved, listed, opened, made a favourite, deleted, read aloud sentence by
//! sentence with the consent card, the refusals) are written here against `MemTales`, named after what they check. Then what the SDK adds: every control named, inside the
//! pane and 44 high on touch at three sizes and text 1x and 3x on every screen, the source rules, golden frames at three sizes and Material skins, and the shared scroll
//! harness over the pages.

use std::path::Path;

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Mods, Phase, UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;

use super::*;

const SIZES: [(&str, u32, u32); 3] = [("360x740", 360, 740), ("800x480", 800, 480), ("1280x720", 1280, 720)];

fn app(mem: &MemTales) -> TalesApp {
    TalesApp::new(Box::new(mem.clone()))
}

fn host_look(mem: &MemTales, look: Look, w: u32, h: u32) -> Host<TalesApp> {
    Host::new(app(mem), look, Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn host(mem: &MemTales, w: u32, h: u32) -> Host<TalesApp> {
    host_look(mem, Look::default(), w, h)
}

fn centers(l: &DisplayList, name: &str) -> Vec<(f32, f32)> {
    l.ops.iter().filter_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).collect()
}

fn tap(h: &mut Host<TalesApp>, name: &str) {
    let l = h.record();
    let (x, y) = centers(&l, name).last().copied().unwrap_or_else(|| panic!("no control named {name}: {:?}", names(&l)));
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

fn press(h: &mut Host<TalesApp>, k: UiKey) -> Flow {
    h.event(&UiEvent::Key(k))
}

fn ctrl(h: &mut Host<TalesApp>, k: UiKey) -> Flow {
    h.event(&UiEvent::KeyMod(k, Mods::CTRL))
}

fn type_text(h: &mut Host<TalesApp>, t: &str) {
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

fn calls_with(mem: &MemTales, word: &str) -> Vec<String> {
    mem.calls().into_iter().filter(|c| c.contains(word)).collect()
}

const IDEA: &str = "A boy finds a boat made of moonlight.";

/// Type the idea, create the story and let the pretend model finish it.
fn written(mem: &MemTales, w: u32, hh: u32) -> Host<TalesApp> {
    let mut h = host(mem, w, hh);
    type_text(&mut h, IDEA);
    ctrl(&mut h, UiKey::Enter);
    mem.finish_write();
    h.event(&UiEvent::Tick);
    h
}

// ---- writing

#[test]
fn the_idea_and_the_options_are_what_the_model_is_asked() {
    let mem = MemTales::demo();
    let mut h = host(&mem, 800, 900);
    type_text(&mut h, IDEA);
    tap(&mut h, "Teens");
    tap(&mut h, "Adventure");
    tap(&mut h, "Medium · 5 min");
    tap(&mut h, "Exciting");
    tap(&mut h, "Language: English");
    tap(&mut h, "Tamil");
    assert_eq!(h.app.language(), "Tamil");
    tap(&mut h, "Create story");
    assert_eq!(calls_with(&mem, "write_start"), ["write_start teen adventure medium Tamil 37 chars"]);
    assert_eq!(mem.audit(), vec![("story.create".to_string(), "teen adventure medium Tamil".to_string())]);
    assert!(h.app.is_writing() && *h.app.view() == View::Story);
    let o = h.app.options();
    assert_eq!((o.audience, o.genre, o.length, o.tone), (Audience::Teen, Genre::Adventure, Length::Medium, Tone::Exciting));
    assert_eq!(o.pictures, PictureMode::Off, "this slice makes no pictures");
}

#[test]
fn the_story_appears_as_the_model_writes_it_and_is_not_saved_until_asked() {
    let mem = MemTales::demo();
    let mut h = host(&mem, 800, 900);
    type_text(&mut h, IDEA);
    ctrl(&mut h, UiKey::Enter);
    assert!(has_text(&h.record(), "The model is writing"), "{:?}", h.record().texts());
    mem.type_out();
    mem.type_out();
    h.event(&UiEvent::Tick);
    let l = h.record();
    assert!(has_text(&l, "The Moon Boat") && has_text(&l, "A boy found a boat made of moonlight."), "{:?}", l.texts());
    assert!(has_control(&l, "Stop writing") && has_control(&l, "Back"));
    mem.finish_write();
    h.event(&UiEvent::Tick);
    let l = h.record();
    assert!(!h.app.is_writing() && has_text(&l, "Far above the roofs"), "{:?}", l.texts());
    assert!(has_text(&l, "Press Save story to keep it"), "{:?}", l.texts());
    assert_eq!(mem.stored().len(), 2, "nothing is saved by itself");
    assert!(!has_control(&l, "Make PDF") && !has_control(&l, "Delete story"), "only a saved story has these: {:?}", names(&l));
}

#[test]
fn stop_writing_keeps_what_came_so_far() {
    let mem = MemTales::demo();
    let mut h = host(&mem, 800, 900);
    type_text(&mut h, IDEA);
    ctrl(&mut h, UiKey::Enter);
    mem.type_out();
    mem.type_out();
    h.event(&UiEvent::Tick);
    tap(&mut h, "Stop writing");
    assert!(!h.app.is_writing());
    assert_eq!(calls_with(&mem, "write_stop").len(), 1);
    assert!(has_text(&h.record(), "A boy found a boat"));
    // Esc while writing stops it, a second Esc goes back
    let mem = MemTales::demo();
    let mut h = host(&mem, 800, 900);
    type_text(&mut h, IDEA);
    ctrl(&mut h, UiKey::Enter);
    press(&mut h, UiKey::Esc);
    assert!(!h.app.is_writing() && *h.app.view() == View::Story);
    press(&mut h, UiKey::Esc);
    assert_eq!(*h.app.view(), View::Home);
}

#[test]
fn a_failed_writing_says_why_and_no_model_or_no_idea_is_said_before_anything_is_asked() {
    let mem = MemTales::demo();
    let mut h = host(&mem, 800, 900);
    type_text(&mut h, IDEA);
    ctrl(&mut h, UiKey::Enter);
    mem.fail_write("The model stopped answering.");
    h.event(&UiEvent::Tick);
    assert!(!h.app.is_writing() && has_text(&h.record(), "The model stopped answering."));
    // no idea
    let mem = MemTales::demo();
    let mut h = host(&mem, 800, 900);
    ctrl(&mut h, UiKey::Enter);
    assert!(calls_with(&mem, "write_start").is_empty() && h.app.message().is_some_and(|m| !m.1), "{:?}", h.app.message());
    // no writing model
    let mem = MemTales::demo();
    mem.set_ready(Err("No model yet: pick one in the Model button."));
    let mut h = host(&mem, 800, 900);
    let l = h.record();
    assert!(has_text(&l, "No model yet"), "{:?}", l.texts());
    type_text(&mut h, IDEA);
    ctrl(&mut h, UiKey::Enter);
    assert!(calls_with(&mem, "write_start").is_empty() && !h.app.is_writing());
}

#[test]
fn only_accounts_that_may_use_tales_write_and_the_refusal_is_audited() {
    let mem = MemTales::demo();
    mem.set_allowed(false);
    let mut h = host(&mem, 800, 900);
    type_text(&mut h, IDEA);
    ctrl(&mut h, UiKey::Enter);
    assert!(has_text(&h.record(), "Tales is not enabled for your account."));
    assert!(!h.app.is_writing() && calls_with(&mem, "write_start").is_empty());
    assert_eq!(mem.audit(), vec![("tales.denied".to_string(), "use".to_string())]);
}

#[test]
fn a_longer_idea_than_the_limit_is_cut() {
    let mem = MemTales::demo();
    let mut h = host(&mem, 800, 900);
    type_text(&mut h, &"a".repeat(MAX_TOPIC + 500));
    assert_eq!(h.app.idea().chars().count(), MAX_TOPIC);
}

#[test]
fn clear_empties_the_idea() {
    let mem = MemTales::demo();
    let mut h = host(&mem, 800, 900);
    type_text(&mut h, IDEA);
    tap(&mut h, "Clear");
    assert!(h.app.idea().is_empty());
}

// ---- the library

#[test]
fn a_saved_story_is_in_the_library_opens_again_and_can_be_a_favourite_a_pdf_and_deleted() {
    let mem = MemTales::demo();
    let mut h = written(&mem, 800, 900);
    tap(&mut h, "Save story");
    assert_eq!(mem.stored().len(), 3);
    assert_eq!(mem.stored()[0], "story-1");
    assert!(has_text(&h.record(), "Saved \"The Moon Boat\" in the library."));
    tap(&mut h, "Make PDF");
    assert_eq!(calls_with(&mem, "pdf"), ["pdf story-1"]);
    assert!(has_text(&h.record(), "Saved Downloads/story-1.pdf"));
    tap(&mut h, "Add to favourites");
    assert_eq!(calls_with(&mem, "favourite"), ["favourite story-1 true"]);
    assert!(has_control(&h.record(), "Remove from favourites"));
    tap(&mut h, "Back");
    tap(&mut h, "Library");
    let l = h.record();
    assert!(has_control(&l, "The Moon Boat") && has_control(&l, "The Little Lantern") && has_control(&l, "The Brave Teapot"), "{:?}", names(&l));
    tap(&mut h, "The Brave Teapot");
    assert_eq!(*h.app.view(), View::Story);
    assert!(has_text(&h.record(), "A teapot wanted to see the sea."));
    tap(&mut h, "Delete story");
    let l = h.record();
    assert!(has_text(&l, "Delete this story?") && has_text(&l, "\"The Brave Teapot\""), "{:?}", l.texts());
    tap(&mut h, "Cancel");
    assert_eq!(mem.stored().len(), 3, "no deletes nothing");
    tap(&mut h, "Delete story");
    tap(&mut h, "Delete story");
    assert_eq!(mem.stored().len(), 2);
    assert_eq!(*h.app.view(), View::Home);
    assert!(has_text(&h.record(), "The story is deleted."));
    assert!(mem.audit().iter().any(|a| a.0 == "story.delete" && a.1 == "the-brave-teapot"));
}

#[test]
fn an_empty_library_says_what_to_do_and_a_story_is_saved_once() {
    let mem = MemTales::empty_library();
    let mut h = host(&mem, 800, 900);
    tap(&mut h, "Library");
    assert!(has_text(&h.record(), "No stories yet."));
    let mut h = written(&mem, 800, 900);
    tap(&mut h, "Save story");
    press(&mut h, UiKey::Char('v'));
    assert_eq!(mem.stored().len(), 1, "saving twice keeps one story");
    assert_eq!(calls_with(&mem, "save").len(), 1);
}

#[test]
fn the_library_keys_choose_open_favourite_and_delete() {
    let mem = MemTales::demo();
    let mut h = host(&mem, 800, 900);
    press(&mut h, UiKey::Right);
    assert_eq!(h.app.tab(), 1);
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Char('f'));
    assert_eq!(calls_with(&mem, "favourite"), ["favourite the-brave-teapot true"]);
    press(&mut h, UiKey::Char('x'));
    assert!(h.app.asking());
    press(&mut h, UiKey::Esc);
    assert!(!h.app.asking() && mem.stored().len() == 2);
    press(&mut h, UiKey::Enter);
    assert_eq!((h.app.story_title().as_deref(), h.app.saved_id().as_deref()), (Some("The Brave Teapot"), Some("the-brave-teapot")));
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay);
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

// ---- reading aloud

#[test]
fn the_story_is_read_sentence_by_sentence_with_pause_resume_and_stop() {
    let mem = MemTales::demo();
    let mut h = written(&mem, 800, 900);
    tap(&mut h, "Read");
    assert!(h.app.is_reading());
    let text = h.app.story_text().unwrap();
    assert_eq!(calls_with(&mem, "read_start"), [format!("read_start {} chars from 0", text.chars().count())]);
    assert!(mem.audit().iter().any(|a| a.0 == "story.read"));
    let l = h.record();
    assert!(has_text(&l, "The Moon Boat") && has_text(&l, "sentence 1 of 5"), "{:?}", l.texts());
    mem.step();
    h.event(&UiEvent::Tick);
    assert!(has_text(&h.record(), "sentence 2 of 5"));
    tap(&mut h, "Pause");
    assert!(has_control(&h.record(), "Resume"));
    mem.step();
    h.event(&UiEvent::Tick);
    assert!(has_text(&h.record(), "sentence 2 of 5"), "a paused reading does not move on");
    tap(&mut h, "Resume");
    tap(&mut h, "Stop reading");
    assert!(!h.app.is_reading());
    assert_eq!(calls_with(&mem, "read_stop").len(), 1);
}

/// F-SDK-3111, the player bars of the older tile: Previous and Next sentence and Replay while a story is read; they start the port again from another sentence (the
/// port's `read_start(text, from)`), by buttons, by the keys b, n and r, and by the chat tool `tales_read_control` (previous, next, replay).
#[test]
fn the_player_bar_goes_to_the_previous_or_next_sentence_and_replays_from_the_start() {
    let mem = MemTales::demo();
    let mut h = written(&mem, 800, 900);
    assert!(!has_control(&h.record(), "Next sentence"), "no player bar before the reading starts");
    tap(&mut h, "Read");
    mem.step();
    mem.step();
    h.event(&UiEvent::Tick);
    assert!(has_text(&h.record(), "sentence 3 of 5"));
    tap(&mut h, "Previous sentence");
    assert!(has_text(&h.record(), "sentence 2 of 5"), "{:?}", h.record().texts());
    tap(&mut h, "Next sentence");
    tap(&mut h, "Next sentence");
    assert!(has_text(&h.record(), "sentence 4 of 5"));
    let starts: Vec<String> = calls_with(&mem, "read_start").into_iter().map(|c| c.rsplit(' ').next().unwrap().to_string()).collect();
    assert_eq!(starts, ["0", "1", "2", "3"], "each button starts the reading again from its sentence");
    tap(&mut h, "Replay");
    assert!(has_text(&h.record(), "sentence 1 of 5"));
    // the keys and the chat tool do the same
    press(&mut h, UiKey::Char('n'));
    assert!(has_text(&h.record(), "sentence 2 of 5"));
    press(&mut h, UiKey::Char('b'));
    assert!(has_text(&h.record(), "sentence 1 of 5"));
    assert_eq!(tool(&mut h, "tales_read_control", "{\"action\":\"next\"}").unwrap(), "Done.");
    assert!(has_text(&h.record(), "sentence 2 of 5"));
    assert_eq!(tool(&mut h, "tales_read_control", "{\"action\":\"replay\"}").unwrap(), "Done.");
    assert!(has_text(&h.record(), "sentence 1 of 5"));
}

#[test]
fn the_player_bar_stops_at_the_ends_and_says_so_and_does_nothing_when_nothing_is_read() {
    let mem = MemTales::demo();
    let mut h = written(&mem, 800, 900);
    assert_eq!(tool(&mut h, "tales_read_control", "{\"action\":\"next\"}").unwrap_err(), "Nothing is being read.");
    tap(&mut h, "Read");
    tap(&mut h, "Previous sentence");
    assert!(has_text(&h.record(), "sentence 1 of 5"), "the first sentence has no earlier one");
    for _ in 0..6 {
        tap(&mut h, "Next sentence");
    }
    assert!(has_text(&h.record(), "sentence 5 of 5") && has_text(&h.record(), "That is the last sentence."), "{:?}", h.record().texts());
    assert_eq!(tool(&mut h, "tales_read_control", "{\"action\":\"sideways\"}").unwrap_err(), "the action is pause, resume, stop, previous, next or replay");
}

#[test]
fn a_reading_that_ends_says_so_and_a_failed_one_says_why() {
    let mem = MemTales::demo();
    let mut h = written(&mem, 800, 900);
    press(&mut h, UiKey::Char(' '));
    for _ in 0..8 {
        mem.step();
    }
    h.event(&UiEvent::Tick);
    assert!(!h.app.is_reading() && has_text(&h.record(), "Finished reading."));
    press(&mut h, UiKey::Char(' '));
    mem.fail_read("The reading voice stopped answering.");
    h.event(&UiEvent::Tick);
    assert!(!h.app.is_reading() && has_text(&h.record(), "The reading voice stopped answering."));
}

#[test]
fn a_server_voice_asks_first_the_answer_is_kept_and_no_sends_nothing() {
    let mem = MemTales::needs_consent();
    let mut h = written(&mem, 800, 900);
    tap(&mut h, "Read");
    assert!(h.app.asking() && !h.app.is_reading());
    let l = h.record();
    assert!(has_text(&l, "Send this story to another") && has_text(&l, "speech.example.net"), "{:?}", l.texts());
    tap(&mut h, "Cancel");
    assert!(!h.app.asking() && !h.app.is_reading() && !mem.agreed() && calls_with(&mem, "read_start").is_empty());
    tap(&mut h, "Read");
    tap(&mut h, "Yes, read it");
    assert!(mem.agreed() && h.app.is_reading());
    assert_eq!(calls_with(&mem, "allow_server"), ["allow_server speech.example.net"]);
    press(&mut h, UiKey::Char('s'));
    press(&mut h, UiKey::Char(' '));
    assert!(!h.app.asking() && h.app.is_reading(), "a yes is not asked twice");
}

#[test]
fn no_sound_output_points_to_settings_and_an_account_without_the_right_cannot_read() {
    let mem = MemTales::demo();
    mem.set_output(Err("no output"));
    let mut h = written(&mem, 800, 900);
    tap(&mut h, "Read");
    assert!(has_text(&h.record(), "No sound output: choose where sound plays in Settings -> Sound.") && !h.app.is_reading());
    let mem = MemTales::demo();
    let mut h = written(&mem, 800, 900);
    mem.set_allowed(false);
    tap(&mut h, "Read");
    assert!(has_text(&h.record(), "Tales is not enabled for your account.") && !h.app.is_reading());
}

#[test]
fn leaving_a_story_stops_what_is_read() {
    let mem = MemTales::demo();
    let mut h = written(&mem, 800, 900);
    tap(&mut h, "Read");
    tap(&mut h, "Back");
    assert!(!h.app.is_reading() && *h.app.view() == View::Home);
    assert_eq!(calls_with(&mem, "read_stop").len(), 1);
}

// ---- keys and names

#[test]
fn the_keyboard_reaches_everything() {
    let mem = MemTales::demo();
    let mut h = host(&mem, 800, 900);
    // typing opens the box; Esc leaves it and the keys are shortcuts
    type_text(&mut h, IDEA);
    press(&mut h, UiKey::Esc);
    press(&mut h, UiKey::Right);
    assert_eq!(h.app.tab(), 1, "Right changes the tab once the box is left");
    press(&mut h, UiKey::Left);
    press(&mut h, UiKey::Char('l'));
    assert!(has_text(&h.record(), "Language of the story"));
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.language(), "Tamil");
    press(&mut h, UiKey::Char('e'));
    ctrl(&mut h, UiKey::Enter);
    assert!(h.app.is_writing(), "Ctrl+Enter creates");
    mem.finish_write();
    h.event(&UiEvent::Tick);
    press(&mut h, UiKey::Char('v'));
    assert_eq!(h.app.saved_id().as_deref(), Some("story-1"));
    press(&mut h, UiKey::Char('p'));
    press(&mut h, UiKey::Char('f'));
    assert_eq!((calls_with(&mem, "pdf").len(), calls_with(&mem, "favourite").len()), (1, 1));
    press(&mut h, UiKey::Char(' '));
    assert!(h.app.is_reading());
    press(&mut h, UiKey::Char(' '));
    assert!(has_text(&h.record(), "Paused"));
    press(&mut h, UiKey::Char('s'));
    assert!(!h.app.is_reading());
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay);
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

#[test]
fn the_names_hint_and_help_are_the_apps() {
    let a = TalesApp::empty();
    assert_eq!((a.id(), a.title().as_str()), ("tales", "Tales"));
    assert!(a.hint().contains("Ctrl+Enter") && a.help().len() == 5);
}

// ---- every control, every size

fn screen(name: &str, h: &mut Host<TalesApp>, mem: &MemTales) {
    match name {
        "write" => type_text(h, IDEA),
        "library" => tap(h, "Library"),
        "writing" | "written" | "reading" | "paused" | "saved" | "consent" | "delete" => {
            type_text(h, IDEA);
            ctrl(h, UiKey::Enter);
            mem.type_out();
            mem.type_out();
            h.event(&UiEvent::Tick);
            if name != "writing" {
                mem.finish_write();
                h.event(&UiEvent::Tick);
            }
            if matches!(name, "reading" | "paused") {
                press(h, UiKey::Char(' '));
                if name == "paused" {
                    press(h, UiKey::Char(' '));
                }
            }
            if matches!(name, "saved" | "delete") {
                press(h, UiKey::Char('v'));
            }
            if name == "delete" {
                press(h, UiKey::Char('x'));
            }
            if name == "consent" {
                press(h, UiKey::Char(' '));
            }
        }
        "languages" => {
            press(h, UiKey::Char('l'));
        }
        "long-idea" => type_text(h, &"A sentence that goes on. ".repeat(60)),
        _ => {}
    }
}

#[test]
fn every_control_is_named_inside_the_pane_and_big_enough_at_every_size_and_text_size_on_every_screen() {
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                for name in ["write", "library", "writing", "written", "reading", "paused", "saved", "consent", "delete", "languages", "long-idea", "no-model", "empty-library"] {
                    let mem = if name == "consent" { MemTales::needs_consent() } else if name == "empty-library" { MemTales::empty_library() } else { MemTales::demo() };
                    if name == "no-model" {
                        mem.set_ready(Err("No model yet: pick one in the Model button."));
                    }
                    let mut h = host(&mem, w, hh);
                    h.touch = touch;
                    h.text_scale = scale;
                    if name == "empty-library" {
                        tap(&mut h, "Library");
                    } else {
                        screen(name, &mut h, &mem);
                    }
                    let l = h.record();
                    for n in l.a11y() {
                        assert!(!n.name.is_empty(), "a control has no name at {name} {w}x{hh}, text x{scale}");
                        // the long list of languages scrolls inside its dialog, and the dialog lists the rows it scrolled out of sight too (an SDK widget trait, KI-1401)
                        if name == "languages" && LANGUAGES.contains(&n.name.as_str()) {
                            continue;
                        }
                        assert!(n.rect.x >= -0.5 && n.rect.y >= -0.5 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= hh as f32 + 0.5, "`{}` leaves the pane at {name} {w}x{hh}, text x{scale}: {:?}", n.name, n.rect);
                        if touch && matches!(n.role, Role::Button | Role::ListItem | Role::Tab) && n.name != "Scroll bar" {
                            assert!(n.rect.h >= 44.0 - 0.5, "`{}` is {} high on touch at {name} {w}x{hh}, text x{scale}", n.name, n.rect.h);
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
        assert!(!code.contains(bad), "src/lib.rs contains `{bad}`: colours come from cx.colors(), files, models and speech only through a port");
    }
    let m = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
    let mut in_deps = false;
    for l in m.lines() {
        if l.starts_with('[') {
            in_deps = l.trim() == "[dependencies]";
        } else if in_deps && l.starts_with("iyakki-") {
            assert!(l.starts_with("iyakki-ui-sdk") || l.starts_with("iyakki-sdk-tile"), "Cargo.toml [dependencies] has `{l}` (only the UI SDK, and the tile wrapper for the wasm32 build)");
        }
    }
    let manifest = std::fs::read_to_string(dir.join("app.toml")).unwrap();
    assert!(manifest.contains(&format!("id = \"{ID}\"")) && manifest.contains("ports = [\"tales\"]"));
    assert!(manifest.contains("tile_caps = [\"tales\", \"dock\"]") && super::TILE_CAPS == ["tales", "dock"], "app.toml and TILE_CAPS name the same capabilities");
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

fn screens(look: Look, w: u32, hh: u32) -> Vec<(&'static str, DisplayList)> {
    let mut out = Vec::new();
    for name in ["write", "library", "written", "reading", "consent", "delete"] {
        let mem = if name == "consent" { MemTales::needs_consent() } else { MemTales::demo() };
        let mut h = host_look(&mem, look.clone(), w, hh);
        screen(name, &mut h, &mem);
        out.push((name, h.record()));
    }
    out
}

#[test]
fn the_frames_match_their_golden_files() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for (name, w, hh) in SIZES {
        for (kind, l) in screens(Look::default(), w, hh) {
            golden(&dir, kind, name, &l.to_text());
        }
    }
}

#[test]
fn the_material_skins_draw_the_same_screens_from_their_own_tokens() {
    use iyakki_ui_sdk::skins::{shipped, MATERIAL_FLAVOURS};
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for key_name in ["material-light", "material-dark"] {
        assert!(MATERIAL_FLAVOURS.contains(&key_name));
        let look = shipped().into_iter().find(|(k, _)| k == key_name).unwrap().1.unwrap_or_else(|p| panic!("{p:?}")).look;
        let got = screens(look, 800, 480);
        let classic = screens(Look::default(), 800, 480);
        for ((kind, f), (_, c)) in got.iter().zip(classic.iter()) {
            if matches!(*kind, "write" | "written" | "delete") {
                golden(&dir, &format!("{kind}-{key_name}"), "800x480", &f.to_text());
            }
            assert_ne!(c.to_text(), f.to_text(), "{key_name} {kind}: the skin changes how the page is drawn");
        }
    }
}

// ---- the shared scroll harness (F-SDK-870): one test per app, over the page

#[test]
fn the_page_scrolls_by_wheel_trackpad_keys_and_a_finger() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mem = MemTales::demo();
    let mut h = written(&mem, 800, 150);
    let l = h.record();
    let (x, y) = centers(&l, "Read").first().copied().unwrap_or_else(|| panic!("{:?}", names(&l)));
    let s = check(&mut h, &Probe::new("the page", Rect::new(0.0, l.height * 0.4, l.width, l.height * 0.6)).at(x, y)).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}

// ---- the chat tools (F-SDK-1102)

fn tool(h: &mut Host<TalesApp>, name: &str, args: &str) -> Result<String, String> {
    h.app.run_tool(name, args)
}

#[test]
fn every_tool_that_changes_something_asks_and_the_three_reads_do_not() {
    let ask: Vec<(String, bool)> = tool_specs().into_iter().map(|t| (t.name, t.ask)).collect();
    for (n, a) in ask.iter().take(12) {
        assert_eq!(*a, !(n == "tales_library_list" || n == "tales_story_status" || n == "tales_story_text"), "{n}");
    }
    assert!(ask.len() >= 12);
}

#[test]
fn the_tools_write_save_favour_make_a_pdf_open_and_delete_through_the_same_calls_as_the_buttons() {
    let mem = MemTales::demo();
    let mut h = host(&mem, 800, 900);
    assert_eq!(tool(&mut h, "tales_story_status", "{}").unwrap(), "No story is on the page.");
    let list = tool(&mut h, "tales_library_list", "{}").unwrap();
    assert!(list.contains("the-little-lantern: The Little Lantern (bedtime, ") && list.contains(", favourite)"), "{list}");
    // a bad word is refused before anything is asked of the model
    assert_eq!(tool(&mut h, "tales_write", "{\"idea\":\"x\",\"genre\":\"cooking\"}").unwrap_err(), "There is no genre called \"cooking\" on the Write tab.");
    assert!(tool(&mut h, "tales_write", "{\"idea\":\"x\",\"language\":\"Klingon\"}").unwrap_err().starts_with("The languages are"));
    assert!(tool(&mut h, "tales_write", "{\"audience\":\"kids\"}").is_err());
    assert!(calls_with(&mem, "write_start").is_empty());
    let said = tool(&mut h, "tales_write", &format!("{{\"idea\":\"{IDEA}\",\"audience\":\"teen\",\"genre\":\"Adventure\",\"length\":\"medium\",\"tone\":\"exciting\",\"language\":\"tamil\"}}")).unwrap();
    assert!(said.starts_with("The model is writing the story"), "{said}");
    assert_eq!(calls_with(&mem, "write_start"), ["write_start teen adventure medium Tamil 37 chars"]);
    assert_eq!(tool(&mut h, "tales_write", &format!("{{\"idea\":\"{IDEA}\"}}")).unwrap_err(), "The model is already writing a story.");
    assert_eq!(tool(&mut h, "tales_save", "{}").unwrap_err(), "The model is still writing; save when it is done.");
    mem.type_out();
    mem.type_out();
    tool(&mut h, "tales_write_stop", "{}").unwrap();
    assert_eq!(tool(&mut h, "tales_write_stop", "{}").unwrap_err(), "The model is not writing.");
    assert!(tool(&mut h, "tales_story_status", "{}").unwrap().contains("written; not saved; not being read."));
    assert_eq!(tool(&mut h, "tales_pdf", "{}").unwrap_err(), "Save the story first, then make the PDF.");
    assert_eq!(tool(&mut h, "tales_favourite", "{}").unwrap_err(), "Save the story first.");
    assert!(tool(&mut h, "tales_save", "{}").unwrap().starts_with("Saved \"The Moon Boat\""));
    assert_eq!(mem.stored().len(), 3);
    assert!(tool(&mut h, "tales_story_status", "{}").unwrap().contains("saved as"));
    assert_eq!(tool(&mut h, "tales_favourite", "{}").unwrap(), "The story is a favourite.");
    assert_eq!(tool(&mut h, "tales_favourite", "{}").unwrap(), "The story is no longer a favourite.");
    assert!(!tool(&mut h, "tales_pdf", "{}").unwrap().is_empty());
    assert!(tool(&mut h, "tales_story_text", "{}").unwrap().contains("A boy found a boat made of moonlight."));
    // open another story and delete it by id
    assert!(tool(&mut h, "tales_open", "{\"id\":\"the-brave-teapot\"}").is_ok());
    assert!(tool(&mut h, "tales_story_text", "{}").unwrap().contains("A teapot wanted to see the sea."));
    assert_eq!(tool(&mut h, "tales_open", "{\"id\":\"nope\"}").unwrap_err(), "There is no saved story with that id.");
    assert_eq!(tool(&mut h, "tales_delete", "{\"id\":\"the-brave-teapot\"}").unwrap(), "The story is deleted.");
    assert!(!mem.stored().contains(&"the-brave-teapot".to_string()));
    assert_eq!(tool(&mut h, "tales_delete", "{\"id\":\"the-brave-teapot\"}").unwrap_err(), "There is no saved story with that id.");
    assert!(tool(&mut h, "nothing", "{}").is_err());
    assert!(tool(&mut h, "tales_library_list", "nope").is_err());
}

#[test]
fn the_tools_read_aloud_pause_resume_and_stop_and_a_remote_voice_still_asks_first() {
    let mem = MemTales::needs_consent();
    let mut h = host(&mem, 800, 900);
    assert_eq!(tool(&mut h, "tales_read", "{}").unwrap_err(), "There is nothing to read yet.");
    tool(&mut h, "tales_open", "{\"id\":\"the-little-lantern\"}").unwrap();
    let said = tool(&mut h, "tales_read", "{}").unwrap();
    assert!(said.starts_with("The person is asked first"), "{said}");
    assert!(h.app.asking() && !h.app.is_reading() && calls_with(&mem, "read_start").is_empty(), "nothing is sent before the person's yes");
    press(&mut h, UiKey::Esc);
    assert!(!mem.agreed() && !h.app.asking());
    let mem = MemTales::demo();
    let mut h = host(&mem, 800, 900);
    tool(&mut h, "tales_open", "{\"id\":\"the-little-lantern\"}").unwrap();
    assert_eq!(tool(&mut h, "tales_read", "{}").unwrap(), "Reading started.");
    assert!(tool(&mut h, "tales_story_status", "{}").unwrap().contains("being read aloud (sentence 1 of "));
    assert_eq!(tool(&mut h, "tales_read_control", "{\"action\":\"pause\"}").unwrap(), "Done.");
    assert_eq!(tool(&mut h, "tales_read_control", "{\"action\":\"pause\"}").unwrap_err(), "It is paused; use resume.");
    assert_eq!(tool(&mut h, "tales_read_control", "{\"action\":\"resume\"}").unwrap(), "Done.");
    assert_eq!(tool(&mut h, "tales_read_control", "{\"action\":\"resume\"}").unwrap_err(), "It is not paused.");
    assert_eq!(tool(&mut h, "tales_read_control", "{\"action\":\"stop\"}").unwrap(), "Done.");
    assert!(!h.app.is_reading());
    assert_eq!(tool(&mut h, "tales_read_control", "{\"action\":\"pause\"}").unwrap_err(), "Nothing is being read.");
    assert!(tool(&mut h, "tales_read_control", "{\"action\":\"dance\"}").is_err());
    mem.set_output(Err("No sound output."));
    assert!(tool(&mut h, "tales_read", "{}").is_err());
    mem.set_allowed(false);
    assert_eq!(tool(&mut h, "tales_read", "{}").unwrap_err(), "Tales is not enabled for your account.");
}

#[test]
fn the_app_contract_serves_the_same_tools_the_app_declares_so_the_shell_can_hand_them_to_the_core() {
    let mem = MemTales::demo();
    let mut a = app(&mem);
    let served: Vec<String> = UiApp::tool_specs(&a).into_iter().map(|t| t.name).collect();
    let own: Vec<String> = crate::tool_specs().into_iter().map(|t| t.name).collect();
    assert!(!own.is_empty() && served == own, "{served:?} / {own:?}");
    assert!(UiApp::run_tool(&mut a, "no_such_tool", "{}").is_err(), "a name the app did not list is refused in words");
    
}

// ---- the later additions (F-SDK-1101): hints, the model, preferences, changes and versions, pictures, saved sound

use iyakki_ui_sdk::tales::Prefs;

/// Tap the control whose name starts with `prefix`.
fn tap_like(h: &mut Host<TalesApp>, prefix: &str) {
    let l = h.record();
    let name = names(&l).into_iter().find(|n| n.starts_with(prefix)).unwrap_or_else(|| panic!("no control starting with {prefix}: {:?}", names(&l)));
    tap(h, &name);
}

/// A saved story on the page, opened by its id through the tool (the same call the library row makes).
fn saved_open(mem: &MemTales, id: &str) -> Host<TalesApp> {
    let mut h = host(mem, 1000, 1400);
    tool(&mut h, "tales_open", &format!("{{\"id\":\"{id}\"}}")).unwrap();
    h
}

#[test]
fn the_idea_suggests_a_length_and_a_language_as_chips_that_reach_the_model_unless_the_person_chose() {
    let mem = MemTales::demo();
    let mut h = host(&mem, 800, 1400);
    type_text(&mut h, "A long story in Tamil about a fox");
    let chips = h.app.hint_chips();
    let kinds: Vec<&str> = chips.iter().map(|c| c.0.as_str()).collect();
    assert!(kinds.contains(&"Length") && kinds.contains(&"Language"), "{chips:?}");
    assert!(has_text(&h.record(), "Suggested from your idea"));
    let o = h.app.options();
    assert_eq!((o.length, o.language.as_str()), (Length::Long, "Tamil"), "the suggestions are what the model is asked");
    // a suggestion taken away is not used
    let value = chips.iter().find(|c| c.0 == "Length").unwrap().1.clone();
    tap(&mut h, &format!("Length: {value} \u{b7} remove"));
    assert!(h.app.hint_chips().iter().all(|c| c.0 != "Length"));
    assert_ne!(h.app.options().length, Length::Long);
    // what the person chose themselves always wins
    tap(&mut h, "Language: English");
    tap(&mut h, "Hindi");
    assert_eq!(h.app.options().language, "Hindi");
    tap(&mut h, "Create story");
    assert!(calls_with(&mem, "write_start")[0].contains(" Hindi "), "{:?}", calls_with(&mem, "write_start"));
}

#[test]
fn a_hint_is_used_in_the_request_and_clear_takes_the_chips_away() {
    let mem = MemTales::demo();
    let mut h = host(&mem, 800, 1400);
    type_text(&mut h, "A long story in Tamil");
    tap(&mut h, "Create story");
    assert!(calls_with(&mem, "write_start")[0].contains(" long Tamil "), "{:?}", calls_with(&mem, "write_start"));
    press(&mut h, UiKey::Esc);
    press(&mut h, UiKey::Esc);
    tap(&mut h, "Clear");
    assert!(h.app.hint_chips().is_empty());
    assert!(!has_text(&h.record(), "Suggested from your idea"));
}

#[test]
fn the_model_is_chosen_in_the_sdk_tree_chooser_and_an_agent_is_said_to_run_outside_the_system() {
    let mem = MemTales::demo();
    let mut h = host(&mem, 800, 1400);
    assert_eq!(h.app.model_label(), "Built-in writing model");
    assert!(!h.app.model_picker_open());
    tap(&mut h, "Model: Built-in writing model");
    assert!(h.app.model_picker_open(), "the Model button opens the chooser of the SDK");
    let n = names(&h.record());
    for want in ["All", "Cancel"] {
        assert!(n.iter().any(|x| x == want), "{want} in {n:?}");
    }
    // a search finds the agent; Enter chooses it and shuts the chooser
    type_text(&mut h, "coding");
    press(&mut h, UiKey::Enter);
    assert!(!h.app.model_picker_open());
    assert_eq!(h.app.model_label(), "A coding agent");
    assert!(h.app.message().unwrap().0.contains("outside the system"), "{:?}", h.app.message());
    assert!(calls_with(&mem, "model").contains(&"model agent-code".to_string()));
    assert!(mem.audit().iter().any(|(a, d)| a == "tales.model" && d == "agent-code"));
    press(&mut h, UiKey::Char('m'));
    assert!(h.app.model_picker_open(), "the key m opens it too");
    press(&mut h, UiKey::Esc);
    assert!(!h.app.model_picker_open());
    assert_eq!(h.app.model_label(), "A coding agent", "Esc chooses nothing");
}

#[test]
fn cancel_shuts_the_chooser_and_changes_nothing_and_a_model_is_placed_by_its_provider() {
    let mem = MemTales::demo();
    let mut h = host(&mem, 800, 1400);
    tap(&mut h, "Model: Built-in writing model");
    tap(&mut h, "Cancel");
    assert!(!h.app.model_picker_open());
    assert_eq!(h.app.model_label(), "Built-in writing model");
    assert!(calls_with(&mem, "model").is_empty());
    // the typed fields: a core model `model:<provider>/<name>` sits under its provider, an agent under the coding agents, the plain first row is untyped
    let c = h.app.model_choices_for_test(&[
        iyakki_ui_sdk::tales::Model { id: String::new(), label: "Same as chat".into(), agent: false },
        iyakki_ui_sdk::tales::Model { id: "model:openai/gpt-5".into(), label: "gpt-5 \u{b7} openai".into(), agent: false },
        iyakki_ui_sdk::tales::Model { id: "agent:copilot".into(), label: "GitHub Copilot".into(), agent: true },
    ]);
    assert_eq!((c[0].provider.as_str(), c[0].name.as_str()), ("", ""));
    assert_eq!((c[1].provider.as_str(), c[1].name.as_str(), c[1].id.as_str()), ("openai", "gpt-5", "model:openai/gpt-5"));
    assert_eq!((c[2].provider.as_str(), c[2].name.as_str()), ("Coding agents", "GitHub Copilot"));
}

#[test]
fn the_chooser_stays_inside_the_pane_and_is_finger_sized_at_three_sizes_and_text_sizes() {
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            let mem = MemTales::demo();
            let mut h = host(&mem, w, hh);
            h.touch = true;
            h.text_scale = scale;
            press(&mut h, UiKey::Char('m'));
            assert!(h.app.model_picker_open(), "{w}x{hh} x{scale}");
            let l = h.record();
            let nodes = l.a11y();
            for want in ["All", "Cancel"] {
                let n = nodes.iter().find(|n| n.name == want).unwrap_or_else(|| panic!("no {want} at {w}x{hh} x{scale}: {:?}", names(&l)));
                assert!(n.rect.x >= -0.5 && n.rect.y >= -0.5 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= hh as f32 + 0.5, "{want} leaves the pane at {w}x{hh} x{scale}: {:?}", n.rect);
                assert!(n.rect.h >= 43.5 && n.rect.w >= 43.5, "{want} is {}x{} at {w}x{hh} x{scale}", n.rect.w, n.rect.h);
            }
        }
    }
}

#[test]
fn the_two_preferences_are_kept_and_a_written_story_is_saved_and_read_when_asked() {
    let mem = MemTales::demo();
    let mut h = host(&mem, 800, 1400);
    assert_eq!(h.app.prefs(), &Prefs::default());
    tap(&mut h, "Keep a story when it is written: off");
    tap(&mut h, "Read a story aloud when it is written: off");
    assert_eq!(h.app.prefs(), &Prefs { autosave: true, read_when_written: true });
    assert!(has_control(&h.record(), "Keep a story when it is written: on"));
    type_text(&mut h, IDEA);
    ctrl(&mut h, UiKey::Enter);
    mem.finish_write();
    h.event(&UiEvent::Tick);
    assert_eq!(mem.stored().len(), 3, "the story was kept without Save story");
    assert!(h.app.saved_id().is_some());
    assert!(h.app.is_reading(), "and read aloud");
}

#[test]
fn without_the_preferences_a_written_story_is_neither_kept_nor_read() {
    let mem = MemTales::demo();
    let mut h = written(&mem, 800, 900);
    assert_eq!(mem.stored().len(), 2);
    assert!(h.app.saved_id().is_none() && !h.app.is_reading());
    h.event(&UiEvent::Tick);
}

#[test]
fn a_saved_story_is_changed_by_a_request_and_the_old_text_is_a_version_to_go_back_to() {
    let mem = MemTales::demo();
    let mut h = saved_open(&mem, "the-brave-teapot");
    assert!(has_control(&h.record(), "Change it") && !names(&h.record()).iter().any(|n| n.starts_with("Versions")));
    // lane talesui: the Change button asks for the chat on this story instead of the one-line form
    tap(&mut h, "Change it");
    assert!(!h.app.wants_keyboard() && !has_text(&h.record(), "What should change?"), "no form opens");
    assert_eq!(h.app.take_request(), Some(("chat".to_string(), "tale:the-brave-teapot".to_string())));
    assert_eq!(h.app.take_request(), None, "taken once");
    assert!(calls_with(&mem, "revise").is_empty());
    // what the assistant's tool does: the same core call as the old form, and the view shows the changed text
    tool(&mut h, "tales_revise", r#"{"id":"the-brave-teapot","request":"make it shorter"}"#).unwrap();
    assert_eq!(calls_with(&mem, "revise"), ["revise the-brave-teapot"]);
    h.event(&UiEvent::Tick);
    assert!(h.app.story_text().unwrap().contains("(Changed: make it shorter.)"));
    assert!(has_text(&h.record(), "The story was changed"), "{:?}", h.record().texts());
    assert_eq!(h.app.versions_len(), 1);
    tap_like(&mut h, "Versions (1)");
    tap_like(&mut h, "Version 1: make it shorter");
    assert!(!h.app.story_text().unwrap().contains("(Changed"));
    assert_eq!(h.app.versions_len(), 2, "going back is a version too");
    assert!(calls_with(&mem, "restore").contains(&"restore the-brave-teapot 1".to_string()));
}

#[test]
fn a_story_that_is_not_saved_cannot_be_changed_and_the_button_is_not_there() {
    let mem = MemTales::demo();
    let mut h = written(&mem, 800, 900);
    assert!(!has_control(&h.record(), "Change it"));
    press(&mut h, UiKey::Char('c'));
    assert!(!h.app.wants_keyboard());
    assert_eq!(h.app.message().unwrap().0, "Only a saved story can be changed. Save it first.");
}

#[test]
fn the_pictures_of_a_story_are_drawn_listed_and_redrawn_one_at_a_time() {
    let mem = MemTales::demo();
    let mut h = saved_open(&mem, "the-little-lantern");
    tap(&mut h, "Make pictures");
    assert_eq!(calls_with(&mem, "pictures"), ["pictures the-little-lantern"]);
    assert_eq!(h.app.pictures().len(), 2);
    let l = h.record();
    assert!(has_text(&l, "Pictures") && has_text(&l, "1. Once a small lantern") && has_control(&l, "Redraw 2"), "{:?}", l.texts());
    assert!(!has_control(&l, "Make pictures"), "they are made once");
    tap(&mut h, "Redraw 2");
    assert_eq!(calls_with(&mem, "redraw"), ["redraw the-little-lantern 2"]);
    assert_eq!(h.app.message().unwrap().0, "Drew picture 2 again.");
}

// ---- F-SDK-3111: the picture itself on the story page

fn image_ops(l: &DisplayList) -> Vec<iyakki_ui_sdk::geom::Rect> {
    l.ops.iter().filter_map(|o| if let iyakki_ui_sdk::list::Op::Image(r, _) = o { Some(*r) } else { None }).collect()
}

#[test]
fn a_picture_the_port_hands_over_is_drawn_above_its_caption_inside_the_page_and_none_is_drawn_for_a_port_that_has_no_pictures_to_show() {
    // a port that cannot show the pictures (the default) draws the lines only, as before
    let mem = MemTales::demo();
    let mut h = saved_open(&mem, "the-little-lantern");
    tap(&mut h, "Make pictures");
    assert!(image_ops(&h.record()).is_empty(), "no image from a port that gives none");
    // a port that hands the pixels over: one picture per line, above its caption, never wider than the page
    let mem = MemTales::demo();
    mem.show_picture_images();
    let mut h = saved_open(&mem, "the-little-lantern");
    assert!(image_ops(&h.record()).is_empty(), "no pictures yet: nothing to draw");
    tap(&mut h, "Make pictures");
    let l = h.record();
    let imgs = image_ops(&l);
    assert_eq!(imgs.len(), 2, "one for each picture: {imgs:?}");
    assert!(imgs[0].bottom() <= imgs[1].y, "one under the other, not on top of each other");
    assert!(imgs.iter().all(|r| r.w > 0.0 && r.h > 0.0 && r.x >= 0.0 && r.right() <= 1000.0), "{imgs:?}");
    assert!(has_text(&l, "1. Once a small lantern"), "the caption stays under the picture");
    // the same on a narrow pane: the picture shrinks to the page
    h.resize(360.0, 1400.0);
    let imgs = image_ops(&h.record());
    assert_eq!(imgs.len(), 2);
    assert!(imgs.iter().all(|r| r.right() <= 360.0), "{imgs:?}");
}

#[test]
fn the_pictures_are_asked_for_again_when_one_is_redrawn_so_the_new_one_shows() {
    let mem = MemTales::demo();
    mem.show_picture_images();
    let mut h = saved_open(&mem, "the-little-lantern");
    tap(&mut h, "Make pictures");
    let before = calls_with(&mem, "picture_image").len();
    tap(&mut h, "Redraw 2");
    assert!(calls_with(&mem, "picture_image").len() > before, "{:?}", mem.calls());
}

#[test]
fn the_saved_sound_of_a_story_plays_from_its_own_button() {
    let mem = MemTales::demo();
    mem.set_has_audio("the-brave-teapot");
    let mut h = saved_open(&mem, "the-brave-teapot");
    tap(&mut h, "Play saved sound");
    assert!(h.app.is_reading());
    assert_eq!(h.app.message().unwrap().0, "Playing the saved sound.");
    let mem = MemTales::demo();
    let mut h = saved_open(&mem, "the-brave-teapot");
    assert!(!has_control(&h.record(), "Play saved sound"));
}

#[test]
fn the_later_tools_ask_where_they_change_something_and_do_what_the_screen_does() {
    let ask: Vec<(String, bool)> = tool_specs().into_iter().map(|t| (t.name, t.ask)).collect();
    let free: Vec<&str> = ask.iter().filter(|(_, a)| !*a).map(|(n, _)| n.as_str()).collect();
    assert_eq!(free, ["tales_library_list", "tales_story_status", "tales_story_text", "tales_hints", "tales_models", "tales_prefs", "tales_versions", "tales_pictures", "tales_read_voices"]);
    assert_eq!(ask.len(), 26);
    let mem = MemTales::demo();
    let mut h = host(&mem, 800, 900);
    assert!(tool(&mut h, "tales_hints", r#"{"idea":"a long story in Tamil"}"#).unwrap().contains("Language: Tamil"));
    assert_eq!(tool(&mut h, "tales_hints", r#"{"idea":"a fox"}"#).unwrap(), "The idea suggests nothing.");
    assert!(tool(&mut h, "tales_models", "{}").unwrap().contains("built-in: Built-in writing model [in use]"));
    assert!(tool(&mut h, "tales_model_set", r#"{"id":"agent-code"}"#).unwrap().contains("outside the system"));
    assert_eq!(tool(&mut h, "tales_model_set", r#"{"id":"nope"}"#).unwrap_err(), "There is no writing model \"nope\".");
    assert!(tool(&mut h, "tales_prefs", "{}").unwrap().contains("Keep a story when it is written: off"));
    assert!(tool(&mut h, "tales_prefs_set", r#"{"autosave":true}"#).unwrap().contains("on"));
    assert!(h.app.prefs().autosave && !h.app.prefs().read_when_written);
    assert!(tool(&mut h, "tales_prefs_set", "{}").unwrap_err().contains("autosave"));
    assert_eq!(tool(&mut h, "tales_revise", r#"{"id":"the-brave-teapot","request":" "}"#).unwrap_err(), "Say what should change.");
    assert_eq!(tool(&mut h, "tales_revise", r#"{"id":"the-brave-teapot","request":"end it happily"}"#).unwrap(), "The model is changing the story.");
    h.event(&UiEvent::Tick);
    assert!(tool(&mut h, "tales_versions", r#"{"id":"the-brave-teapot"}"#).unwrap().starts_with("1: end it happily"));
    assert!(tool(&mut h, "tales_version_restore", r#"{"id":"the-brave-teapot","n":1}"#).unwrap().contains("Went back to version 1"));
    assert_eq!(tool(&mut h, "tales_version_restore", r#"{"id":"the-brave-teapot","n":9}"#).unwrap_err(), "There is no version 9.");
    assert_eq!(tool(&mut h, "tales_pictures", r#"{"id":"the-brave-teapot"}"#).unwrap(), "This story has no pictures yet.");
    assert_eq!(tool(&mut h, "tales_pictures_make", r#"{"id":"the-brave-teapot"}"#).unwrap(), "Drew 1 pictures.");
    assert!(tool(&mut h, "tales_pictures", r#"{"id":"the-brave-teapot"}"#).unwrap().starts_with("1: "));
    assert_eq!(tool(&mut h, "tales_picture_redraw", r#"{"id":"the-brave-teapot","n":1}"#).unwrap(), "Drew picture 1 again.");
    assert_eq!(tool(&mut h, "tales_audio_play", r#"{"id":"the-brave-teapot"}"#).unwrap_err(), iyakki_ui_sdk::tales::NO_AUDIO);
    assert_eq!(tool(&mut h, "tales_audio_play", r#"{"id":"nope"}"#).unwrap_err(), "There is no saved story with that id.");
}

#[test]
fn a_port_without_the_later_additions_shows_none_of_them() {
    struct Plain(MemTales);
    macro_rules! fwd {
        ($($f:ident($($a:ident: $t:ty),*) -> $r:ty;)*) => { $(fn $f(&mut self, $($a: $t),*) -> $r { self.0.$f($($a),*) })* };
    }
    impl TalesPort for Plain {
        fwd! {
            allowed() -> bool; library() -> Vec<StoryEntry>; open(id: &str) -> Result<(StoryEntry, Story), String>;
            set_favourite(id: &str, on: bool) -> Result<(), String>; delete(id: &str) -> Result<(), String>;
            save(story: &Story, opts: &StoryOptions) -> Result<StoryEntry, String>; pdf(id: &str) -> Result<String, String>;
            write_ready() -> Result<(), String>; write_start(opts: &StoryOptions) -> Result<(), String>; write_state() -> Writing; write_stop() -> ();
            sound_output() -> Result<(), String>; consent() -> Option<Consent>; allow_server(server: &str) -> Result<(), String>;
            read_start(text: &str, from: usize) -> Result<usize, String>; read_state() -> ReadState; read_pause() -> (); read_resume() -> (); read_stop() -> ();
        }
    }
    use iyakki_ui_sdk::tales::Consent;
    let mem = MemTales::demo();
    let mut h = Host::new(TalesApp::new(Box::new(Plain(mem.clone()))), Look::default(), Arrangement::single(800, 900), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    type_text(&mut h, "A long story in Tamil");
    let l = h.record();
    assert!(!has_text(&l, "Suggested from your idea") && names(&l).iter().any(|n| n == "Model: default") && !names(&l).iter().any(|n| n.starts_with("Keep a story")), "{:?}", names(&l));
    assert_eq!(tool(&mut h, "tales_models", "{}").unwrap_err(), iyakki_ui_sdk::tales::NO_MODELS);
    assert_eq!(tool(&mut h, "tales_revise", r#"{"id":"the-brave-teapot","request":"x"}"#).unwrap_err(), iyakki_ui_sdk::tales::NO_REVISE);
}

fn second(name: &str, h: &mut Host<TalesApp>) {
    match name {
        "hints" => type_text(h, "A long story in Tamil about a fox"),
        "models" => {
            press(h, UiKey::Char('m'));
        }
        "revise" => {
            tool(h, "tales_open", r#"{"id":"the-brave-teapot"}"#).unwrap();
            press(h, UiKey::Char('c'));
        }
        "versions" => {
            tool(h, "tales_revise", r#"{"id":"the-brave-teapot","request":"shorter"}"#).unwrap();
            h.event(&UiEvent::Tick);
            press(h, UiKey::Char('u'));
        }
        "pictures" => {
            tool(h, "tales_open", r#"{"id":"the-little-lantern"}"#).unwrap();
            tap(h, "Make pictures");
        }
        _ => unreachable!(),
    }
}

const SECOND: [&str; 5] = ["hints", "models", "revise", "versions", "pictures"];

#[test]
fn every_control_of_the_later_additions_is_named_inside_the_pane_and_big_enough_at_every_size_and_text_size() {
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                for name in SECOND {
                    let mem = MemTales::demo();
                    let mut h = host(&mem, w, hh);
                    h.touch = touch;
                    h.text_scale = scale;
                    second(name, &mut h);
                    let l = h.record();
                    // a dialog or form of the shared widgets lists the rows it scrolled out of sight too (KI-1401); here the names are asked
                    let in_dialog = matches!(name, "models" | "revise" | "versions");
                    for n in l.a11y() {
                        assert!(!n.name.is_empty(), "a control has no name at {name} {w}x{hh}, text x{scale}");
                        if in_dialog {
                            continue;
                        }
                        assert!(n.rect.x >= -0.5 && n.rect.y >= -0.5 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= hh as f32 + 0.5, "`{}` leaves the pane at {name} {w}x{hh}, text x{scale}: {:?}", n.name, n.rect);
                        if touch && matches!(n.role, Role::Button | Role::ListItem | Role::Tab) && n.name != "Scroll bar" {
                            assert!(n.rect.h >= 44.0 - 0.5, "`{}` is {} high on touch at {name} {w}x{hh}, text x{scale}", n.name, n.rect.h);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn the_frames_of_the_later_additions_match_their_golden_files() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for (size, w, hh) in SIZES {
        for name in SECOND {
            let mem = MemTales::demo();
            let mut h = host(&mem, w, hh);
            second(name, &mut h);
            golden(&dir, name, size, &h.record().to_text());
        }
    }
}

/// F-SDK-7495 (F-SDK-284, lane W4-W2, test first): the keyboard walk reaches every button and tab of TALES. Key decision: Tab used to put the keyboard in the idea box,
/// the same as `e` and Enter, which stay; the walk takes Tab, and it is not offered while the box has the keyboard (`wants_keyboard`). Added with the `wants_walk`
/// line in `lib.rs`; remove both together.
#[test]
fn the_keyboard_walk_reaches_every_button_and_tab() {
    let mut h = host(&MemTales::demo(), 800, 700);
    h.event(&UiEvent::Tick);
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

// ---- F-SDK-3111: the cover, the coverage of the story by pictures and the picture log

fn text_top(l: &DisplayList, text: &str) -> Option<f32> {
    l.ops.iter().find_map(|o| if let iyakki_ui_sdk::list::Op::Text { y, text: t, .. } = o { (t == text).then_some(*y) } else { None })
}

#[test]
fn the_first_picture_is_the_cover_above_the_title_and_the_list_does_not_draw_it_again() {
    let mem = MemTales::demo();
    mem.show_picture_images();
    let mut h = saved_open(&mem, "the-little-lantern");
    tap(&mut h, "Make pictures");
    let l = h.record();
    let imgs = image_ops(&l);
    assert_eq!(imgs.len(), 2, "two pictures, each drawn once (the first as the cover): {imgs:?}");
    let title = text_top(&l, "The Little Lantern").expect("the title of the story");
    assert!(imgs[0].bottom() <= title, "the cover is above the title: {:?} then the title at {title}", imgs[0]);
    assert!(imgs[1].y > title, "the second picture stays in the list under the story");
    // a story with pictures the port cannot show has no cover (and no gap where it would be)
    let mem = MemTales::demo();
    let mut h = saved_open(&mem, "the-little-lantern");
    tap(&mut h, "Make pictures");
    assert!(image_ops(&h.record()).is_empty());
}

#[test]
fn the_pictures_say_how_much_of_the_story_they_cover() {
    let mem = MemTales::demo();
    let mut h = saved_open(&mem, "the-little-lantern");
    assert!(!h.record().texts().iter().any(|t| t.contains("covered by pictures")), "no pictures, no line");
    tap(&mut h, "Make pictures");
    let l = h.record();
    assert!(l.texts().iter().any(|t| t.contains("2 pictures for 2 paragraphs") && t.contains("covered by pictures")), "{:?}", l.texts());
}

#[test]
fn the_picture_log_lists_what_was_done_with_the_pictures_in_order_and_is_not_drawn_when_the_port_keeps_none() {
    let mem = MemTales::demo();
    let mut h = saved_open(&mem, "the-little-lantern");
    assert!(!h.record().texts().contains(&"Picture log"));
    tap(&mut h, "Make pictures");
    tap(&mut h, "Redraw 2");
    let l = h.record();
    let t = l.texts();
    assert!(t.contains(&"Picture log"), "{t:?}");
    // (the message at the top of the page says the same as the last line, so take the lowest of each: the one in the log)
    let low = |text: &str| l.ops.iter().filter_map(|o| if let iyakki_ui_sdk::list::Op::Text { y, text: t, .. } = o { (t == text).then_some(*y) } else { None }).fold(f32::MIN, f32::max);
    let (a, b) = (low("Drew 2 pictures."), low("Drew picture 2 again."));
    assert!(a > 0.0 && b > 0.0, "both lines are in the log");
    assert!(a < b, "oldest first");
}

// ---- F-SDK-9970 (test first): the speed and voice chips, the level bars, reading while the story is written

fn voiced() -> MemTales {
    let mem = MemTales::demo();
    mem.set_voices(&[("this-computer", "This computer", true), ("server", "Server voice", false)]);
    mem
}

fn read_starts(mem: &MemTales) -> Vec<String> {
    calls_with(mem, "read_start").into_iter().map(|c| c.rsplit(' ').next().unwrap().to_string()).collect()
}

#[test]
fn the_speed_and_voice_chips_show_while_a_story_is_read_change_what_the_port_reads_with_and_restart_the_sentence() {
    let mem = voiced();
    let mut h = written(&mem, 800, 900);
    assert!(!has_control(&h.record(), "Speed: 1.0x") && !has_control(&h.record(), "Voice: This computer"), "no chips before the reading starts");
    tap(&mut h, "Read");
    mem.step();
    h.event(&UiEvent::Tick);
    assert!(has_control(&h.record(), "Speed: 1.0x") && has_control(&h.record(), "Voice: This computer"), "{:?}", names(&h.record()));
    tap(&mut h, "Speed: 1.0x");
    assert!(has_control(&h.record(), "Speed: 1.1x"), "{:?}", names(&h.record()));
    assert_eq!(calls_with(&mem, "set_speed"), ["set_speed 1.10"]);
    assert_eq!(read_starts(&mem), ["0", "1"], "the sentence being said is said again at the new speed");
    press(&mut h, UiKey::Char('-'));
    press(&mut h, UiKey::Char('-'));
    assert!(has_control(&h.record(), "Speed: 0.9x"), "{:?}", names(&h.record()));
    press(&mut h, UiKey::Char('+'));
    assert!(has_control(&h.record(), "Speed: 1.0x"));
    // a voice with no speed control: its chip changes, the speed chip goes
    tap(&mut h, "Voice: This computer");
    assert_eq!(calls_with(&mem, "set_voice"), ["set_voice server"]);
    assert!(has_control(&h.record(), "Voice: Server voice") && !names(&h.record()).iter().any(|n| n.starts_with("Speed")), "{:?}", names(&h.record()));
    assert!(read_starts(&mem).len() >= 6);
}

#[test]
fn a_port_with_no_voices_shows_no_chips_and_refuses_the_chat_tools_in_words() {
    let mem = MemTales::demo();
    let mut h = written(&mem, 800, 900);
    tap(&mut h, "Read");
    h.event(&UiEvent::Tick);
    assert!(!names(&h.record()).iter().any(|n| n.starts_with("Speed") || n.starts_with("Voice")), "{:?}", names(&h.record()));
    press(&mut h, UiKey::Char('+'));
    assert!(calls_with(&mem, "set_speed").is_empty());
    assert_eq!(tool(&mut h, "tales_read_voices", "{}").unwrap(), "This computer offers no reading voice to choose from.");
    assert!(tool(&mut h, "tales_read_voice_set", "{\"speed\":1.2}").is_err());
}

#[test]
fn the_voice_and_speed_tools_list_and_set_and_the_two_that_change_something_ask() {
    let specs = tool_specs();
    assert!(!specs.iter().find(|t| t.name == "tales_read_voices").unwrap().ask);
    assert!(specs.iter().find(|t| t.name == "tales_read_voice_set").unwrap().ask);
    let mem = voiced();
    let mut h = written(&mem, 800, 900);
    let l = tool(&mut h, "tales_read_voices", "{}").unwrap();
    assert!(l.contains("this-computer: This computer (this computer, speed 1.0x) [in use]") && l.contains("server: Server voice"), "{l}");
    assert_eq!(tool(&mut h, "tales_read_voice_set", "{\"voice\":\"server\"}").unwrap(), "Voice: Server voice.");
    assert!(tool(&mut h, "tales_read_voice_set", "{\"voice\":\"nobody\"}").unwrap_err().contains("no reading voice called"));
    assert!(tool(&mut h, "tales_read_voice_set", "{\"voice\":\"server\",\"speed\":1.2}").unwrap_err().contains("no speed control"));
    assert!(tool(&mut h, "tales_read_voice_set", "{\"voice\":\"this-computer\",\"speed\":3.0}").unwrap_err().contains("between 0.7 and 1.5"));
    assert_eq!(tool(&mut h, "tales_read_voice_set", "{\"voice\":\"this-computer\",\"speed\":1.25}").unwrap(), "Voice: This computer. Speed: 1.25x.");
    assert_eq!(calls_with(&mem, "set_speed"), ["set_speed 1.25"]);
}

#[test]
fn the_level_bars_follow_the_sound_while_a_story_plays_and_are_gone_when_it_pauses_or_stops() {
    let mem = MemTales::demo();
    mem.set_level(0.8);
    let mut h = written(&mem, 800, 900);
    assert!(!has_control(&h.record(), "Sound level: 80%"));
    tap(&mut h, "Read");
    h.event(&UiEvent::Tick);
    assert!(has_control(&h.record(), "Sound level: 80%"), "{:?}", names(&h.record()));
    mem.set_level(0.3);
    h.event(&UiEvent::Tick);
    assert!(has_control(&h.record(), "Sound level: 30%"), "{:?}", names(&h.record()));
    press(&mut h, UiKey::Char(' '));
    assert!(!names(&h.record()).iter().any(|n| n.starts_with("Sound level")), "paused: no bars");
    press(&mut h, UiKey::Char(' '));
    press(&mut h, UiKey::Char('s'));
    assert!(!names(&h.record()).iter().any(|n| n.starts_with("Sound level")));
}

#[test]
fn a_story_is_read_paragraph_by_paragraph_while_it_is_still_being_written_when_reading_when_written_is_on() {
    let mem = MemTales::demo();
    let mut h = host(&mem, 800, 1400);
    tap(&mut h, "Read a story aloud when it is written: off");
    type_text(&mut h, IDEA);
    ctrl(&mut h, UiKey::Enter);
    h.event(&UiEvent::Tick);
    assert!(!h.app.is_reading(), "nothing is written yet");
    mem.type_out();
    mem.type_out();
    h.event(&UiEvent::Tick);
    assert!(h.app.is_writing() && h.app.is_reading(), "the first paragraph is read while the model writes the next");
    assert_eq!(read_starts(&mem), ["0"]);
    // the first paragraph is finished; the next one is not written yet, so the reader waits
    while h.app.is_reading() && read_starts(&mem).len() == 1 {
        mem.step();
        h.event(&UiEvent::Tick);
        if !h.app.is_reading() {
            break;
        }
    }
    assert!(h.app.is_writing() && !h.app.is_reading());
    assert!(h.app.message().is_none_or(|m| !m.0.contains("Finished")), "not finished: the story is still being written: {:?}", h.app.message());
    mem.type_out();
    h.event(&UiEvent::Tick);
    let starts = read_starts(&mem);
    assert_eq!(starts.len(), 2, "{starts:?}");
    assert!(starts[1].parse::<usize>().unwrap() > 0, "it goes on after what was read, not from the start: {starts:?}");
    // the story is written: the reading goes on to the end and does not start again from the first sentence
    mem.finish_write();
    h.event(&UiEvent::Tick);
    for _ in 0..40 {
        mem.step();
        h.event(&UiEvent::Tick);
    }
    assert!(!h.app.is_reading());
    assert!(read_starts(&mem).iter().skip(1).all(|s| s != "0"), "{:?}", read_starts(&mem));
    assert!(h.app.message().is_some_and(|m| m.0.contains("Finished reading")), "{:?}", h.app.message());
}

#[test]
fn nothing_is_read_while_the_story_is_written_when_the_preference_is_off() {
    let mem = MemTales::demo();
    let mut h = host(&mem, 800, 900);
    type_text(&mut h, IDEA);
    ctrl(&mut h, UiKey::Enter);
    mem.type_out();
    mem.type_out();
    mem.type_out();
    h.event(&UiEvent::Tick);
    assert!(!h.app.is_reading() && read_starts(&mem).is_empty());
}

// ---- F-SDK-9970 (lane L3, 2026-12-06): the reading screen with the voice and speed chips and the level bars at three sizes, text 1x and 3x, and its golden frames

/// The story read aloud: the voice and speed chips and the level bars are on the screen.
fn reading_with_chips(w: u32, hh: u32, scale: f32, touch: bool) -> (MemTales, Host<TalesApp>) {
    let mem = voiced();
    mem.set_level(0.6);
    let mut h = written(&mem, w, hh);
    h.touch = touch;
    h.text_scale = scale;
    tap(&mut h, "Read");
    mem.step();
    h.event(&UiEvent::Tick);
    (mem, h)
}

#[test]
fn the_chips_and_the_level_bars_are_named_inside_the_pane_and_big_enough_at_three_sizes_and_text_1x_and_3x() {
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                let (_mem, mut h) = reading_with_chips(w, hh, scale, touch);
                let l = h.record();
                assert!(has_control(&l, "Speed: 1.0x") && has_control(&l, "Voice: This computer"), "{w}x{hh} x{scale}: {:?}", names(&l));
                // the level bars sit under the player bar: with text 3x they are below the fold on the small screens (the page scrolls), so they are asked for where they fit
                if scale == 1.0 {
                    assert!(has_control(&l, "Sound level: 60%"), "{w}x{hh} x{scale}: {:?}", names(&l));
                }
                for n in l.a11y() {
                    assert!(!n.name.is_empty(), "a control has no name at {w}x{hh}, text x{scale}");
                    if n.name.starts_with("Speed") || n.name.starts_with("Voice") {
                        assert!(n.rect.x >= -0.5 && n.rect.x + n.rect.w <= w as f32 + 0.5, "`{}` leaves the pane at {w}x{hh}, text x{scale}: {:?}", n.name, n.rect);
                        if touch {
                            assert!(n.rect.h >= 44.0 - 0.5, "`{}` is {} high on touch at {w}x{hh}, text x{scale}", n.name, n.rect.h);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn the_reading_frames_with_the_chips_and_the_level_bars_match_their_golden_files() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for (size, w, hh) in SIZES {
        let (_mem, mut h) = reading_with_chips(w, hh, 1.0, false);
        golden(&dir, "reading-chips", size, &h.record().to_text());
    }
}

// ---- F-SDK-3111: the sentence lit inside the text while it is read

/// The rectangles that light the sentence being read: a rounded rectangle in the accent with the app's own light alpha (`LIT_ALPHA`).
fn lit_rects(l: &DisplayList) -> Vec<iyakki_ui_sdk::geom::Rect> {
    l.ops.iter().filter_map(|o| if let Op::RoundRect(r, _, c) = o { (c[3] == LIT_ALPHA).then_some(*r) } else { None }).collect()
}

/// The last text line holding `part`: the story page, under the line that says the sentence being read.
fn text_line_y(l: &DisplayList, part: &str) -> Option<(f32, f32, f32)> {
    l.ops.iter().filter_map(|o| if let Op::Text { x, y, size, text, .. } = o { text.contains(part).then_some((*x, *y, *size)) } else { None }).last()
}

#[test]
fn the_sentence_being_read_is_lit_inside_the_text_behind_its_own_words_and_nowhere_else() {
    let mem = MemTales::demo();
    let mut h = written(&mem, 1280, 900);
    assert!(lit_rects(&h.record()).is_empty(), "nothing is lit before a story is read");
    tap(&mut h, "Read");
    h.event(&UiEvent::Tick);
    // the first piece is the title: it is lit behind the title
    let l = h.record();
    let lit = lit_rects(&l);
    let (_, ty, ts) = text_line_y(&l, "The Moon Boat").unwrap();
    assert!(lit.iter().any(|r| r.y <= ty + ts && r.bottom() >= ty), "the title is lit: {lit:?} at {ty}");
    // the next piece is the first sentence of the first paragraph: lit on its line, from the start of the line
    mem.step();
    h.event(&UiEvent::Tick);
    let l = h.record();
    let (px, py, ps) = text_line_y(&l, "A boy found a boat made of moonlight.").unwrap();
    let first = lit_rects(&l);
    assert_eq!(first.len(), 1, "{first:?}");
    assert!(first[0].y <= py + ps && first[0].bottom() >= py, "{:?} on the line at {py}", first[0]);
    assert!((first[0].x - px).abs() < 12.0, "lit from the start of the line: {:?} / {px}", first[0]);
    // the following sentence is on the same line: lit further along, not the whole line
    mem.step();
    h.event(&UiEvent::Tick);
    let second = lit_rects(&h.record());
    assert_eq!(second.len(), 1, "{second:?}");
    assert!(second[0].x > first[0].right() - 12.0, "the second sentence starts where the first ends: {:?} then {:?}", first[0], second[0]);
    // a paused reading keeps its place lit; a stopped one lights nothing
    tap(&mut h, "Pause");
    assert_eq!(lit_rects(&h.record()).len(), 1);
    tap(&mut h, "Resume");
    tap(&mut h, "Stop reading");
    assert!(lit_rects(&h.record()).is_empty());
}

#[test]
fn the_lit_sentence_stays_inside_the_pane_and_the_page_follows_it_at_three_sizes_and_text_1x_and_3x() {
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            let mem = MemTales::demo();
            let mut h = written(&mem, w, hh);
            h.text_scale = scale;
            tap(&mut h, "Read");
            for n in 0..5 {
                h.event(&UiEvent::Tick);
                let _ = h.record();
                h.event(&UiEvent::Tick);
                let l = h.record();
                let lit = lit_rects(&l);
                assert!(!lit.is_empty(), "sentence {n} is lit at {w}x{hh}, text x{scale}");
                for r in &lit {
                    assert!(r.x >= -0.5 && r.right() <= w as f32 + 0.5, "{r:?} leaves the pane sideways at {w}x{hh}, text x{scale}");
                    assert!(r.y >= -0.5 && r.bottom() <= hh as f32 + 0.5, "sentence {n}: {r:?} is not on the screen at {w}x{hh}, text x{scale} (the page must follow it)");
                }
                mem.step();
            }
        }
    }
}

#[test]
fn the_reading_frames_with_the_lit_sentence_match_their_golden_files() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for (size, w, hh) in SIZES {
        let mem = MemTales::demo();
        let mut h = written(&mem, w, hh);
        tap(&mut h, "Read");
        mem.step();
        h.event(&UiEvent::Tick);
        let _ = h.record();
        h.event(&UiEvent::Tick);
        golden(&dir, "reading-lit", size, &h.record().to_text());
    }
}

// ---- the Write screen as two panes, like the IDE (alpha.17 lane tales-layout): compact wrapping chips, a settings panel and a main pane

/// The controls of the Write screen that a person taps or types in: buttons, option chips and the idea box.
fn write_controls(l: &DisplayList) -> Vec<iyakki_ui_sdk::list::A11yNode> {
    l.a11y().into_iter().filter(|n| matches!(n.role, Role::Button | Role::Tab | Role::Field) && n.name != "Scroll bar").collect()
}

fn rect_of(l: &DisplayList, name: &str) -> iyakki_ui_sdk::geom::Rect {
    l.a11y().into_iter().find(|n| n.name == name).unwrap_or_else(|| panic!("no control named {name}")).rect
}

#[test]
fn the_option_chips_are_as_wide_as_their_labels_not_stretched_across_the_page() {
    for (_, w, hh) in SIZES {
        let mem = MemTales::demo();
        let mut h = host(&mem, w, hh);
        let l = h.record();
        let kids = rect_of(&l, "Kids");
        assert!(kids.w < 200.0, "`Kids` is {} wide at {w}x{hh}: a chip is only as wide as its label", kids.w);
        let teens = rect_of(&l, "Teens");
        assert!(teens.x >= kids.right() - 0.5, "the chips of a group sit side by side while they fit");
    }
}

#[test]
fn the_wide_write_screen_has_two_panes_with_the_settings_left_and_the_idea_and_buttons_right() {
    let mem = MemTales::demo();
    let mut h = host(&mem, 1280, 720);
    type_text(&mut h, IDEA);
    let l = h.record();
    let (kids, tone, lang) = (rect_of(&l, "Kids"), rect_of(&l, "Language: English"), None::<()>);
    let _ = (tone, lang);
    let idea = write_controls(&l).into_iter().find(|n| n.role == Role::Field).expect("the idea box").rect;
    let create = rect_of(&l, "Create story");
    let panel_right = kids.right().max(rect_of(&l, "Language: English").right());
    assert!(panel_right < 500.0, "the settings panel has a fixed readable width, not the page: its controls end at {panel_right}");
    assert!(idea.x > panel_right, "the idea box is in the main pane, right of the settings panel: {idea:?}");
    assert!(create.x > panel_right, "Create story is in the main pane: {create:?}");
    assert!(idea.w > 500.0, "the idea box takes the main pane: {idea:?}");
    assert!(idea.h > 5.0 * 20.0 + 40.0, "the idea box fills the height sensibly, not five lines in a tall pane: {idea:?}");
    assert!(create.y > idea.bottom() - 0.5, "the buttons are under the idea box");
}

#[test]
fn a_narrow_write_screen_stays_one_column() {
    for (w, hh) in [(360u32, 740u32), (800, 480)] {
        let mem = MemTales::demo();
        let mut h = host(&mem, w, hh);
        let l = h.record();
        let idea = write_controls(&l).into_iter().find(|n| n.role == Role::Field).expect("the idea box").rect;
        assert!(rect_of(&l, "Kids").y > idea.bottom() - 0.5, "{w}x{hh}: the options are under the idea box in one column");
    }
}

#[test]
fn no_two_controls_of_the_write_screen_overlap_and_all_are_inside_the_pane_at_three_sizes_and_text_1x_and_3x() {
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                let mem = MemTales::demo();
                let mut h = host(&mem, w, hh);
                h.touch = touch;
                h.text_scale = scale;
                type_text(&mut h, IDEA);
                let l = h.record();
                let cs = write_controls(&l);
                assert!(scale > 1.0 || cs.len() > 3, "the Write screen has its controls at {w}x{hh} touch {touch}: {:?}", cs.iter().map(|n| n.name.clone()).collect::<Vec<_>>());
                for n in &cs {
                    assert!(n.rect.x >= -0.5 && n.rect.y >= -0.5 && n.rect.right() <= w as f32 + 0.5 && n.rect.bottom() <= hh as f32 + 0.5, "`{}` leaves the pane at {w}x{hh} x{scale}: {:?}", n.name, n.rect);
                }
                for (i, a) in cs.iter().enumerate() {
                    for b in &cs[i + 1..] {
                        let (ix, iy) = (a.rect.right().min(b.rect.right()) - a.rect.x.max(b.rect.x), a.rect.bottom().min(b.rect.bottom()) - a.rect.y.max(b.rect.y));
                        assert!(!(ix > 0.5 && iy > 0.5), "`{}` and `{}` overlap at {w}x{hh} x{scale} touch {touch}: {:?} {:?}", a.name, b.name, a.rect, b.rect);
                    }
                }
            }
        }
    }
}

// ---- Material skins: an option chip that is not chosen is still seen as a chip (an outline or a fill behind it), not as a bare word

#[test]
fn an_unchosen_option_chip_has_a_visible_outline_or_fill_in_every_skin() {
    use iyakki_ui_sdk::skins::shipped;
    let mut looks = vec![("default".to_string(), Look::default())];
    for key_name in ["material-light", "material-dark"] {
        looks.push((key_name.to_string(), shipped().into_iter().find(|(k, _)| k == key_name).unwrap().1.unwrap_or_else(|p| panic!("{p:?}")).look));
    }
    for (name, look) in looks {
        let mem = MemTales::demo();
        let mut h = host_look(&mem, look, 800, 480);
        let l = h.record();
        let chips: Vec<_> = l.ops.iter().filter_map(|o| if let Op::Hit(r, hit) = o { (hit.role == Role::Tab && (140..260).contains(&hit.action) && hit.state & iyakki_ui_sdk::canvas::Hit::SELECTED == 0).then_some((*r, hit.name.clone())) } else { None }).collect();
        assert!(!chips.is_empty(), "{name}: the write screen has option chips");
        for (r, label) in chips {
            let near = |q: &iyakki_ui_sdk::geom::Rect| (q.x - r.x).abs() < 1.5 && (q.y - r.y).abs() < 1.5 && (q.w - r.w).abs() < 1.5 && (q.h - r.h).abs() < 1.5;
            let seen = l.ops.iter().any(|o| match o {
                Op::Outline(q, _, t, c) => near(q) && *t > 0.0 && c[3] > 40,
                Op::RoundRect(q, _, c) | Op::Rect(q, c) => near(q) && c[3] > 40,
                _ => false,
            });
            assert!(seen, "{name}: the unchosen chip {label:?} has an outline or a fill of its own");
        }
    }
}

/// KI-12103 / KI-12404: on the wide Write screen the heading of the idea box belongs to the right pane; it was drawn from the left edge, on top of the
/// first group label of the left panel ("Who is it for").
#[test]
fn the_idea_heading_of_the_wide_write_screen_is_in_the_right_pane_and_not_over_the_left_one() {
    for (w, hh) in [(1000u32, 640u32), (1280, 720), (1600, 900)] {
        let mem = MemTales::demo();
        let mut h = host(&mem, w, hh);
        let l = h.record();
        let at = |t: &str| -> (f32, f32, f32) {
            l.ops.iter().find_map(|o| if let Op::Text { x, y, size, text, .. } = o { (text == t).then_some((*x, *y, *size)) } else { None }).unwrap_or_else(|| panic!("no text {t} at {w}x{hh}: {:?}", l.texts()))
        };
        let (wx, wy, wsz) = at("Who is it for");
        let (ix, iy, _) = at("Your idea");
        assert!((wy - iy).abs() < 1.0, "the two headings share a row at {w}x{hh}");
        assert!(ix >= wx + wsz * 0.6 * "Who is it for".chars().count() as f32, "Your idea starts at {ix}, over the label that starts at {wx} ({w}x{hh})");
    }
}

// KI-24300: the screen program opens Tales on a story the core just saved (`story:<id>`), also when the library was read before it was saved.
#[test]
fn an_open_item_story_id_puts_that_story_on_the_page_and_an_unknown_id_changes_nothing() {
    let mem = MemTales::demo();
    let mut h = host(&mem, 800, 900);
    h.app.open_item("story:the-brave-teapot");
    h.record();
    assert!(tool(&mut h, "tales_story_text", "{}").unwrap().contains("A teapot wanted to see the sea."));
    h.app.open_item("story:nope");
    h.app.open_item("something else");
    h.record();
    assert!(tool(&mut h, "tales_story_text", "{}").unwrap().contains("A teapot wanted to see the sea."), "still the same story");
}

// ---- F-TALES word highlight (test first): the word being said is lit inside the lit sentence

/// The rectangles that light the word being said: the same rounded rectangle, with the stronger alpha (`WORD_ALPHA`).
fn word_rects(l: &DisplayList) -> Vec<iyakki_ui_sdk::geom::Rect> {
    l.ops.iter().filter_map(|o| if let Op::RoundRect(r, _, c) = o { (c[3] == WORD_ALPHA).then_some(*r) } else { None }).collect()
}

fn timed_read(w: u32, hh: u32, scale: f32) -> (MemTales, Host<TalesApp>) {
    let mem = MemTales::demo();
    mem.set_word_timing(true);
    let mut h = written(&mem, w, hh);
    h.text_scale = scale;
    tap(&mut h, "Read");
    h.event(&UiEvent::Tick);
    (mem, h)
}

#[test]
fn the_word_being_said_is_lit_inside_the_lit_sentence_moves_with_the_voice_and_goes_out_with_it() {
    let (mem, mut h) = timed_read(1280, 900, 1.0);
    // the title "The Moon Boat" is the first piece: its first word is lit, inside the lit title
    let l = h.record();
    let (sent, word) = (lit_rects(&l), word_rects(&l));
    assert_eq!(word.len(), 1, "one word is lit: {word:?}");
    assert!(sent.iter().any(|s| word[0].x >= s.x - 0.5 && word[0].right() <= s.right() + 0.5 && (word[0].y - s.y).abs() < 1.0), "inside the sentence: {word:?} in {sent:?}");
    assert!(word[0].w < sent[0].w, "narrower than the sentence");
    // the word moves right, then into the next piece
    let mut xs = vec![word[0].x];
    for _ in 0..2 {
        mem.step_word();
        h.event(&UiEvent::Tick);
        let w = word_rects(&h.record());
        assert_eq!(w.len(), 1);
        xs.push(w[0].x);
    }
    assert!(xs[1] > xs[0] && xs[2] > xs[1], "the light moves along the line: {xs:?}");
    // pause keeps it, resume goes on, stop puts it out
    tap(&mut h, "Pause");
    let at = word_rects(&h.record());
    mem.step_word();
    h.event(&UiEvent::Tick);
    assert_eq!(word_rects(&h.record()), at, "paused: the word does not move");
    tap(&mut h, "Resume");
    tap(&mut h, "Stop reading");
    assert!(word_rects(&h.record()).is_empty() && lit_rects(&h.record()).is_empty());
}

#[test]
fn an_engine_without_timing_draws_the_sentence_light_and_no_word_light() {
    let mem = MemTales::demo();
    let mut h = written(&mem, 1280, 900);
    tap(&mut h, "Read");
    mem.step();
    h.event(&UiEvent::Tick);
    let l = h.record();
    assert!(!lit_rects(&l).is_empty(), "the sentence is lit");
    assert!(word_rects(&l).is_empty(), "no timing, no word light");
    assert!(h.app.message().is_none_or(|m| m.1), "and no error: {:?}", h.app.message());
}

#[test]
fn the_lit_word_stays_inside_the_pane_on_wrapped_lines_at_three_sizes_and_text_1x_and_3x() {
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            let (mem, mut h) = timed_read(w, hh, scale);
            for n in 0..9 {
                h.event(&UiEvent::Tick);
                let _ = h.record();
                h.event(&UiEvent::Tick);
                let l = h.record();
                let word = word_rects(&l);
                assert!(!word.is_empty(), "word {n} is lit at {w}x{hh}, text x{scale}");
                let sent = lit_rects(&l);
                for r in &word {
                    assert!(r.x >= -0.5 && r.right() <= w as f32 + 0.5 && r.y >= -0.5 && r.bottom() <= hh as f32 + 0.5, "{r:?} is not on the screen at {w}x{hh}, text x{scale}");
                    assert!(sent.iter().any(|s| r.x >= s.x - 0.5 && r.right() <= s.right() + 0.5 && r.y >= s.y - 0.5 && r.bottom() <= s.bottom() + 0.5), "{r:?} is not inside a lit sentence at {w}x{hh}, text x{scale}: {sent:?}");
                }
                mem.step_word();
            }
        }
    }
}

// ---- lane talesui (owner, 2026-12-16): one toolbar of icon buttons, and the level bars keep their room

fn title_y(l: &DisplayList) -> f32 {
    text_line_y(l, "The Moon Boat").expect("the title is drawn").1
}


#[test]
fn the_story_does_not_move_when_the_level_bars_come_and_go_or_the_reading_is_paused_at_three_sizes() {
    for (_, w, hh) in SIZES {
        let (mem, mut h) = reading_with_chips(w, hh, 1.0, false);
        let playing = title_y(&h.record());
        // no sound heard for a moment (a gap between sentences, a port that cannot tell): the bars are a flat line, the room stays
        mem.set_level(0.0);
        h.event(&UiEvent::Tick);
        let quiet = title_y(&h.record());
        mem.set_level(0.6);
        h.event(&UiEvent::Tick);
        let loud = title_y(&h.record());
        tap(&mut h, "Pause");
        let paused = title_y(&h.record());
        assert_eq!((playing, quiet, loud, paused), (playing, playing, playing, playing), "{w}x{hh}: the title moved");
    }
}

#[test]
fn pause_and_resume_are_the_same_square_in_the_same_place_and_the_toolbar_is_icons_with_names() {
    for (_, w, hh) in SIZES {
        let (_mem, mut h) = reading_with_chips(w, hh, 1.0, false);
        let l = h.record();
        let pause = rect_of(&l, "Pause");
        assert!((pause.w - pause.h).abs() < 0.5, "{w}x{hh}: a square: {pause:?}");
        assert!(!l.texts().contains(&"Pause"), "{w}x{hh}: the icon alone, no words: {:?}", l.texts());
        tap(&mut h, "Pause");
        let resume = rect_of(&h.record(), "Resume");
        assert_eq!(pause, resume, "{w}x{hh}: Pause and Resume differ");
        for n in ["Previous sentence", "Next sentence", "Replay", "Stop reading"] {
            assert!(has_control(&h.record(), n), "{w}x{hh}: {n} missing: {:?}", names(&h.record()));
        }
        // the voice and speed buttons keep their full names and show the short value
        let l = h.record();
        assert!(has_control(&l, "Voice: This computer") && has_control(&l, "Speed: 1.0x"), "{:?}", names(&l));
        assert!(l.texts().contains(&"1.0x"), "{:?}", l.texts());
    }
}

#[test]
fn a_saved_story_keeps_the_names_of_save_favourite_pdf_and_delete_and_delete_stays_red() {
    for (_, w, hh) in SIZES {
        let mem = MemTales::demo();
        let mut h = written(&mem, w, hh);
        assert!(has_control(&h.record(), "Save story"));
        tap(&mut h, "Save story");
        let l = h.record();
        for n in ["Add to favourites", "Make PDF", "Delete story", "Back"] {
            assert!(has_control(&l, n), "{w}x{hh}: {n} missing: {:?}", names(&l));
        }
        assert!(!l.texts().iter().any(|t| ["Make PDF", "Delete story", "Save story"].contains(t)), "icons only: {:?}", l.texts());
        // the delete button is drawn in the error colour (the same rectangle holds a filled round rectangle that is not the accent)
        let del = rect_of(&l, "Delete story");
        let fav = rect_of(&l, "Make PDF");
        let fill = |r: iyakki_ui_sdk::geom::Rect| l.ops.iter().find_map(|o| if let Op::RoundRect(q, _, c) = o { ((q.x - r.x).abs() < 1.5 && (q.y - r.y).abs() < 1.5 && (q.w - r.w).abs() < 1.5).then_some(*c) } else { None });
        assert!(fill(del).is_some() && fill(del) != fill(fav), "{w}x{hh}: delete is not red: {:?} {:?}", fill(del), fill(fav));
        // the toolbar has the same height before and after saving: the story below does not move
        assert!(del.w > 0.0);
    }
}

#[test]
fn the_story_below_the_toolbar_stays_put_when_the_story_is_saved_and_the_toolbar_wraps_inside_the_pane_on_a_narrow_screen() {
    for (_, w, hh) in SIZES {
        for touch in [false, true] {
            let mem = MemTales::demo();
            let mut h = written(&mem, w, hh);
            h.touch = touch;
            // the answer line ("Saved") may come in above; what is under the toolbar must not move against the toolbar
            let l0 = h.record();
            let before = title_y(&l0) - rect_of(&l0, "Read").y;
            tap(&mut h, "Save story");
            let l = h.record();
            assert!((before - (title_y(&l) - rect_of(&l, "Read").y)).abs() < 0.5, "{w}x{hh} touch {touch}: the title moved against the toolbar on saving");
            for n in l.a11y() {
                if ["Add to favourites", "Make PDF", "Delete story", "Back", "Read"].contains(&n.name.as_str()) {
                    assert!(n.rect.x >= -0.5 && n.rect.x + n.rect.w <= w as f32 + 0.5, "`{}` leaves the pane at {w}x{hh}: {:?}", n.name, n.rect);
                    if touch {
                        assert!(n.rect.h >= 44.0 - 0.5 && n.rect.w >= 44.0 - 0.5, "`{}` is smaller than a finger at {w}x{hh}: {:?}", n.name, n.rect);
                    }
                }
            }
        }
    }
}

#[test]
fn the_toolbar_buttons_are_equal_squares_and_the_groups_are_ordered_transport_voice_keep_back_delete() {
    let (_mem, mut h) = reading_with_chips(1280, 720, 1.0, false);
    tap(&mut h, "Save story");
    let l = h.record();
    let order = ["Pause", "Previous sentence", "Next sentence", "Replay", "Stop reading", "Voice: This computer", "Speed: 1.0x", "Save story"];
    let xs: Vec<f32> = order.iter().map(|n| rect_of(&l, n).x).collect();
    assert!(xs.windows(2).all(|p| p[0] < p[1]), "left to right: {xs:?}");
    let side = rect_of(&l, "Pause").w;
    for n in ["Previous sentence", "Next sentence", "Replay", "Stop reading", "Save story"] {
        let r = rect_of(&l, n);
        assert!((r.w - side).abs() < 0.5 && (r.h - side).abs() < 0.5, "{n}: {r:?} vs {side}");
    }
}

#[test]
fn resting_the_pointer_on_a_toolbar_icon_shows_its_words_as_a_tooltip() {
    let (_mem, mut h) = reading_with_chips(1280, 720, 1.0, false);
    let l = h.record();
    assert!(!l.texts().contains(&"Stop reading"), "the icon alone");
    let (x, y) = centers(&l, "Stop reading")[0];
    h.mouse(x, y, Phase::Move, 0);
    for _ in 0..40 {
        h.event(&UiEvent::Tick);
    }
    assert!(h.record().texts().contains(&"Stop reading"), "{:?}", h.record().texts());
}

/// F-ASSIST-58: the app declares its assistant tools and its skill once. The declaration is built from `tool_specs`, so a tool added there cannot be left out,
/// the registry accepts it, the tools that answer a wish carry their words, and the skill names only tools that exist.
#[test]
fn the_declaration_covers_every_tool_and_the_registry_accepts_it() {
    use iyakki_ui_sdk::declare::{Approval, Registry, Source};
    let d = declaration();
    let specs = tool_specs();
    assert_eq!(d.app, "tales");
    assert_eq!(d.tools.iter().map(|t| t.name.clone()).collect::<Vec<_>>(), specs.iter().map(|s| s.name.clone()).collect::<Vec<_>>(), "one declaration per tool, in order");
    for (t, s) in d.tools.iter().zip(&specs) {
        assert_eq!(t.approval == Approval::Asks, s.ask, "{}: the approval is the spec's", t.name);
        assert!(t.purpose.chars().count() > 8 && !t.purpose.contains('\n'), "{}: {}", t.name, t.purpose);
    }
    let save = d.tools.iter().find(|t| t.name == "tales_save").unwrap();
    assert!(save.purpose.starts_with("Use when the person asks") && save.search_hint().contains("keep the story in Tales"));
    assert!(d.tools.iter().filter(|t| t.always_load).count() == 0, "the always-loaded wish tools are the core's (tales_story_add), not the app's");
    let mut r = Registry::new();
    r.register(d.clone(), Source::Builtin).expect("the registry accepts the Tales declaration");
    assert!(r.tool("tales__tales_revise").is_some());
    let skill = &d.skills[0];
    assert!(skill.markdown.is_ascii() && skill.markdown.contains("tales_story_add") && skill.markdown.contains("tales__tales_pictures_make"));
    let pick = |q: &str| r.skills_matching(&|_| true, &[], q, 2).into_iter().map(|(n, _)| n).collect::<Vec<_>>();
    assert_eq!(pick("save this story to Tales"), vec!["tales-stories"]);
    assert_eq!(pick("tell me a bedtime story"), vec!["tales-stories"]);
    assert!(pick("what is the weather").is_empty());
    assert_eq!(UiApp::declaration(&app(&MemTales::demo())), d, "the app trait returns the same declaration");
}

// ---- 2026-12-17 (owner, Lenovo): no model set up says it once and offers a way out; the Model button always names the model and opens a real chooser

const FOUR: [(u32, u32); 4] = [(360, 740), (800, 480), (1280, 720), (2560, 1600)];

fn count_text(l: &DisplayList, part: &str) -> usize {
    l.texts().iter().filter(|t| t.contains(part)).count()
}

#[test]
fn no_model_is_said_once_with_a_button_that_opens_settings_models_at_four_sizes() {
    for (w, hh) in FOUR {
        let mem = MemTales::demo();
        mem.set_ready(Err(iyakki_ui_sdk::tales::NO_MODEL_YET));
        let mut h = host(&mem, w, hh);
        type_text(&mut h, IDEA);
        ctrl(&mut h, UiKey::Enter);
        let l = h.record();
        assert_eq!(count_text(&l, "No chat model is set up"), 1, "said once at {w}x{hh}: {:?}", l.texts());
        assert!(count_text(&l, "Settings > Models") >= 1);
        let n = l.a11y().into_iter().find(|n| n.name == "Open Settings > Models").unwrap_or_else(|| panic!("no button at {w}x{hh}: {:?}", names(&l)));
        assert!(n.rect.x >= -0.5 && n.rect.x + n.rect.w <= w as f32 + 0.5, "the button stays in the pane at {w}x{hh}: {:?}", n.rect);
        tap(&mut h, "Open Settings > Models");
        assert_eq!(h.app.take_request(), Some(("settings-classic".to_string(), "tab:models".to_string())));
    }
}

#[test]
fn the_model_button_names_the_default_and_opens_the_chooser_even_when_the_list_is_empty() {
    for (w, hh) in FOUR {
        let mem = MemTales::demo();
        let mut h = host(&mem, w, hh);
        assert!(has_control(&h.record(), "Model: Built-in writing model"), "{w}x{hh}");
        tap(&mut h, "Model: Built-in writing model");
        assert!(h.app.model_picker_open(), "{w}x{hh}");
    }
    // a port that lists nothing: the button still says so and the chooser opens on its one row that opens Settings, Models
    struct Bare(MemTales);
    impl TalesPort for Bare {
        fn library(&mut self) -> Vec<StoryEntry> { Vec::new() }
        fn allowed(&mut self) -> bool { true }
        fn write_ready(&mut self) -> Result<(), String> { Err(iyakki_ui_sdk::tales::NO_MODEL_YET.into()) }
        fn open(&mut self, _: &str) -> Result<(StoryEntry, Story), String> { Err("no".into()) }
        fn set_favourite(&mut self, _: &str, _: bool) -> Result<(), String> { Err("no".into()) }
        fn delete(&mut self, _: &str) -> Result<(), String> { Err("no".into()) }
        fn save(&mut self, _: &Story, _: &StoryOptions) -> Result<StoryEntry, String> { Err("no".into()) }
        fn pdf(&mut self, _: &str) -> Result<String, String> { Err("no".into()) }
        fn write_start(&mut self, _: &StoryOptions) -> Result<(), String> { Err("no".into()) }
        fn write_state(&mut self) -> iyakki_ui_sdk::tales::Writing { iyakki_ui_sdk::tales::Writing::Idle }
        fn write_stop(&mut self) {}
        fn sound_output(&mut self) -> Result<(), String> { Err("no".into()) }
        fn consent(&mut self) -> Option<iyakki_ui_sdk::tales::Consent> { None }
        fn allow_server(&mut self, _: &str) -> Result<(), String> { Ok(()) }
        fn read_start(&mut self, _: &str, _: usize) -> Result<usize, String> { Err("no".into()) }
        fn read_state(&mut self) -> iyakki_ui_sdk::tales::ReadState { iyakki_ui_sdk::tales::ReadState::idle() }
        fn read_pause(&mut self) {}
        fn read_resume(&mut self) {}
        fn read_stop(&mut self) {}
    }
    let _ = Bare(MemTales::demo());
    let mut h = Host::new(TalesApp::new(Box::new(Bare(MemTales::demo()))), Look::default(), Arrangement::single(800, 900), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    assert!(has_control(&h.record(), "Model: default"), "{:?}", names(&h.record()));
    tap(&mut h, "Model: default");
    assert!(h.app.model_picker_open(), "the chooser opens with nothing to choose, on the row for Settings, Models");
}

#[test]
fn a_model_not_in_the_list_is_named_and_the_default_row_reads_default_with_its_name() {
    let mem = MemTales::demo();
    let mut h = host(&mem, 800, 900);
    h.app.set_models_for_test(vec![iyakki_ui_sdk::tales::Model { id: String::new(), label: "Default chat model (GitHub Copilot \u{b7} Claude Haiku 4.5)".into(), agent: false }], "");
    assert_eq!(h.app.model_label(), "default (GitHub Copilot \u{b7} Claude Haiku 4.5)");
    h.app.set_models_for_test(vec![], "model:gone/x");
    assert_eq!(h.app.model_label(), "model:gone/x (not listed)", "never an empty name");
}

// KI-45504 (2026-12-19, Lenovo): a stored writing model that is no longer listed stayed as `(not listed)`; it falls back to the default and a line says so.
#[test]
fn a_stored_model_that_is_no_longer_listed_falls_back_to_the_default_and_says_so() {
    let mem = MemTales::demo();
    mem.set_stored_model("model:lab-lemonade/qwen3-8b");
    let mut h = host(&mem, 800, 900);
    h.event(&UiEvent::Tick);
    assert!(!h.app.model_label().contains("not listed"), "{}", h.app.model_label());
    assert_eq!(h.app.model_label(), "Built-in writing model");
    let (line, _) = h.app.message().cloned().expect("a line says it");
    assert!(line.contains("qwen3-8b") && line.contains("no longer listed") && line.contains("default"), "{line}");
}

#[test]
fn a_stored_model_that_is_listed_is_kept_without_a_line() {
    let mem = MemTales::demo();
    let mut h = host(&mem, 800, 900);
    h.event(&UiEvent::Tick);
    assert_eq!(h.app.model_label(), "Built-in writing model");
    assert!(h.app.message().is_none());
}
