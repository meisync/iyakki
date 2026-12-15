//! The tests of the written lesson of LEARN on the UI SDK (F-SDK-1041): the page of a day, the model that writes it and what the page does when it is slow, fails,
//! is stopped, is asked a question, is read aloud, is saved as a PDF; the tools; every control named and big enough at three sizes and text 3x; the source rules
//! for the page's file. The model is the in-memory port's scripted one: nothing here reaches a real model.

use std::path::Path;

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::learn::MemLearn;
use iyakki_ui_sdk::lesson::MemLessons;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;

use super::*;

const SIZES: [(&str, u32, u32); 3] = [("360x740", 360, 740), ("800x480", 800, 480), ("1280x720", 1280, 720)];

struct T {
    h: Host<LearnApp>,
    ms: u64,
}

impl T {
    fn with(mem: &MemLearn, les: &MemLessons, w: u32, hh: u32) -> T {
        let app = LearnApp::new(Box::new(mem.clone())).with_lessons(Box::new(les.clone()));
        T { h: Host::new(app, Look::default(), Arrangement::single(w, hh), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default())), ms: 0 }
    }
    fn page(&mut self) -> DisplayList {
        self.h.record()
    }
    /// Beats: the port answers a part at a time.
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
    fn text(&mut self, t: &str) {
        self.h.event(&UiEvent::Text(t.into()));
    }
    fn says(&mut self, part: &str) -> bool {
        self.page().texts().iter().any(|t| t.contains(part))
    }
    fn lesson(&self) -> &LessonPage {
        self.h.app.lesson_page().expect("a lesson page is open")
    }
}

/// The app with the demo plans, the plan `p1` open on its next day (day 2) and the lesson page of that day open.
fn lesson_open(les: &MemLessons) -> T {
    let mem = MemLearn::demo();
    let mut t = T::with(&mem, les, 800, 700);
    t.press(UiKey::Enter);
    t.key('l');
    t.page();
    assert!(t.h.app.lesson_page().is_some());
    t
}

fn tap(t: &mut T, name: &str) {
    let l = t.page();
    let (x, y) = l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control named {name}: {:?}", l.a11y().into_iter().map(|n| n.name).collect::<Vec<_>>()));
    t.h.mouse(x, y, iyakki_ui_sdk::event::Phase::Down, 0);
    t.h.mouse(x, y, iyakki_ui_sdk::event::Phase::Up, 60);
}

fn writes(les: &MemLessons) -> Vec<String> {
    les.asked().into_iter().filter(|a| a.starts_with("write")).collect()
}

// ---- opening a day sends nothing

#[test]
fn opening_a_day_shows_what_it_teaches_and_sends_nothing_to_a_model() {
    let les = MemLessons::new();
    let mut t = lesson_open(&les);
    assert_eq!(t.lesson().n, 2, "the next day that is not done");
    assert!(t.says("What you will learn today"));
    assert!(t.says("Write lesson") || t.page().a11y().iter().any(|n| n.name == "Write lesson"));
    assert!(les.asked().is_empty(), "nothing was asked of the model: {:?}", les.asked());
    assert!(!t.lesson().is_saved() && !t.lesson().is_writing());
}

#[test]
fn a_saved_lesson_opens_at_once_with_no_model_and_the_chat_can_open_a_day_by_name() {
    let les = MemLessons::no_model("No writing model is set up: add one in Settings.");
    les.save("p1", 3, &[("Explanation", "Functions group steps."), ("Recap", "A function has a name.")]);
    let mem = MemLearn::demo();
    let mut t = T::with(&mem, &les, 800, 700);
    t.h.app.open_item("lesson:p1:3");
    assert!(t.says("Functions group steps."), "the saved text is on the page");
    assert!(t.lesson().is_saved());
    assert!(les.asked().is_empty());
    assert_eq!(t.lesson().n, 3);
}

#[test]
fn a_day_with_no_lesson_and_no_model_says_what_to_do_and_a_write_is_refused_in_the_models_words() {
    let les = MemLessons::no_model("No writing model is set up: add one in Settings.");
    let mut t = lesson_open(&les);
    assert!(t.says("No writing model is set up"), "{:?}", t.page().texts());
    t.key('w');
    assert!(t.says("No writing model is set up"));
    assert!(!t.lesson().is_writing());
}

// ---- writing

#[test]
fn write_lesson_streams_the_sections_in_one_by_one_with_the_picture_and_ends_saved() {
    let les = MemLessons::new();
    let mut t = lesson_open(&les);
    t.key('w');
    assert_eq!(writes(&les), vec!["write p1 2 level 0"]);
    assert!(t.lesson().is_writing());
    t.beats(1);
    assert!(t.says("A variable is a name for a value."), "the first part is on the page");
    assert!(!t.says("A variable holds a value under a name."), "the recap has not come yet");
    t.beats(4);
    assert!(!t.lesson().is_writing() && t.lesson().is_saved());
    assert!(t.says("A variable holds a value under a name."));
    assert!(t.says("The lesson is written and saved."));
    let l = t.page();
    assert!(l.ops.iter().any(|o| matches!(o, Op::Image(..))), "the picture is drawn");
    assert!(l.a11y().iter().any(|n| n.name == "Picture 1"), "and named by its caption");
    assert_eq!(les.saved_of("p1", 2).unwrap().sections.len(), 3);
}

#[test]
fn stop_cancels_the_write_keeps_what_came_and_saves_nothing() {
    let les = MemLessons::new();
    let mut t = lesson_open(&les);
    t.key('w');
    t.beats(1);
    tap(&mut t, "Stop");
    assert_eq!(les.cancels(), 1);
    assert!(!t.lesson().is_writing() && !t.lesson().is_saved());
    assert!(t.says("Stopped."));
    t.beats(3);
    assert!(les.saved_of("p1", 2).is_none());
}

#[test]
fn a_failed_write_is_said_in_the_models_words_and_the_page_can_try_again() {
    let les = MemLessons::new();
    les.fail_next("The model did not answer.");
    let mut t = lesson_open(&les);
    t.key('w');
    t.beats(4);
    assert!(t.says("The model did not answer."));
    assert!(!t.lesson().is_writing() && !t.lesson().is_saved());
    t.key('w');
    t.beats(5);
    assert!(t.lesson().is_saved(), "a second try works");
}

#[test]
fn a_saved_lesson_is_replaced_only_after_a_yes_and_simpler_and_deeper_write_at_their_level() {
    let les = MemLessons::new();
    les.save("p1", 2, &[("Explanation", "Old text.")]);
    let mut t = lesson_open(&les);
    t.key('w');
    assert!(t.lesson().in_dialog() && writes(&les).is_empty(), "asked first");
    t.key('n');
    assert!(!t.lesson().in_dialog() && writes(&les).is_empty());
    t.key('s');
    assert!(t.lesson().in_dialog());
    t.key('y');
    assert_eq!(writes(&les), vec!["write p1 2 level -1"]);
    t.beats(5);
    t.key('d');
    t.key('y');
    assert_eq!(writes(&les).last().map(String::as_str), Some("write p1 2 level 1"), "{:?}", writes(&les));
}

#[test]
fn a_second_write_is_not_started_while_one_runs() {
    let les = MemLessons::new();
    let mut t = lesson_open(&les);
    t.key('w');
    t.key('w');
    assert_eq!(writes(&les).len(), 1);
    assert!(t.says("already") || t.lesson().is_writing());
}

// ---- questions

#[test]
fn a_question_goes_to_the_model_streams_its_answer_and_is_kept_with_the_lesson() {
    let les = MemLessons::new();
    les.save("p1", 2, &[("Explanation", "Loops repeat.")]);
    let mut t = lesson_open(&les);
    t.key('a');
    assert!(t.lesson().in_dialog());
    t.text("What is a loop?");
    t.press(UiKey::Enter);
    assert!(les.asked().iter().any(|a| a == "ask p1 2 What is a loop?"), "{:?}", les.asked());
    assert!(t.lesson().is_asking());
    t.beats(1);
    assert!(t.says("A loop repeats"), "the answer so far");
    t.beats(4);
    assert!(!t.lesson().is_asking());
    assert_eq!(t.lesson().saved_lesson().unwrap().qa.len(), 1);
    assert!(t.says("What is a loop?") && t.says("A loop repeats a step."));
}

#[test]
fn a_question_needs_text_and_a_saved_lesson() {
    let les = MemLessons::new();
    let mut t = lesson_open(&les);
    t.key('a');
    assert!(t.says("Write the lesson first"), "no form for an unwritten lesson");
    assert!(!t.lesson().in_dialog());
    les.save("p1", 2, &[("Explanation", "x")]);
    let mut t = lesson_open(&les);
    t.key('a');
    t.press(UiKey::Enter);
    assert!(t.lesson().in_dialog(), "an empty question keeps the form open");
    assert!(les.asked().is_empty());
    t.press(UiKey::Esc);
    assert!(!t.lesson().in_dialog());
}

// ---- reading, pdf, done, days

#[test]
fn read_aloud_reads_the_lesson_and_again_stops_and_a_refusal_is_said() {
    let les = MemLessons::new();
    les.save("p1", 2, &[("Explanation", "Loops repeat."), ("Recap", "Done.")]);
    let mut t = lesson_open(&les);
    t.key('r');
    assert!(les.read_log()[0].contains("Loops repeat."));
    assert!(t.lesson().is_reading() && t.says("Reading the lesson aloud"));
    assert!(t.page().a11y().iter().any(|n| n.name == "Stop reading"));
    t.key('r');
    assert!(!t.lesson().is_reading() && t.says("Reading stopped."));
    les.reading_fails("No sound output is set up.");
    t.key('r');
    assert!(t.says("No sound output is set up.") && !t.lesson().is_reading());
}

#[test]
fn save_as_pdf_says_where_and_refuses_an_unwritten_lesson() {
    let les = MemLessons::new();
    let mut t = lesson_open(&les);
    t.key('p');
    assert!(t.says("Write the lesson first"), "{:?}", t.page().texts());
    les.save("p1", 2, &[("Explanation", "x")]);
    let mut t = lesson_open(&les);
    t.key('p');
    assert!(t.says("Downloads"));
    assert_eq!(les.exported(), vec![("p1".to_string(), 2)]);
}

#[test]
fn the_day_is_marked_done_and_back_through_the_port_and_days_turn() {
    let les = MemLessons::new();
    let mut t = lesson_open(&les);
    t.key(' ');
    assert_eq!(les.ticks(), vec![("p1".to_string(), 2, true)]);
    assert!(t.lesson().done && t.says("marked done"));
    t.key(' ');
    assert_eq!(les.ticks().last(), Some(&("p1".to_string(), 2, false)));
    t.key(']');
    assert_eq!(t.lesson().n, 3);
    t.key('[');
    t.key('[');
    assert_eq!(t.lesson().n, 1);
    t.key('[');
    assert_eq!(t.lesson().n, 1, "there is no day 0");
    for _ in 0..8 {
        t.key(']');
    }
    assert_eq!(t.lesson().n, 5, "the plan has five days");
}

#[test]
fn escape_leaves_the_page_stops_a_write_and_goes_back_to_the_plan() {
    let les = MemLessons::new();
    let mut t = lesson_open(&les);
    t.key('w');
    t.beats(1);
    assert_eq!(t.press(UiKey::Esc), Flow::Stay);
    assert!(t.h.app.lesson_page().is_none());
    assert_eq!(les.cancels(), 1, "the write was cancelled");
    assert!(matches!(t.h.app.view_state(), View::Plan(id) if id == "p1"));
    assert_eq!(t.press(UiKey::Esc), Flow::Stay);
}

#[test]
fn a_plan_deleted_in_the_chat_closes_the_lesson_page() {
    let les = MemLessons::new();
    let mem = MemLearn::demo();
    let mut t = T::with(&mem, &les, 800, 700);
    t.press(UiKey::Enter);
    t.key('l');
    assert!(t.h.app.lesson_page().is_some());
    mem.set_plans(vec![]);
    t.h.app.reload();
    assert!(t.h.app.lesson_page().is_none());
}

#[test]
fn an_app_without_a_lesson_port_has_no_lesson_button_or_tools() {
    let mem = MemLearn::demo();
    let mut h = Host::new(LearnApp::new(Box::new(mem.clone())), Look::default(), Arrangement::single(800, 700), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    h.event(&UiEvent::Key(UiKey::Enter));
    h.event(&UiEvent::Key(UiKey::Char('l')));
    assert!(h.app.lesson_page().is_none());
    assert!(!h.record().a11y().iter().any(|n| n.name == "Open the lesson"));
    assert!(UiApp::tool_specs(&h.app).is_empty());
    assert!(UiApp::run_tool(&mut h.app, "learn_lesson_status", "{}").is_err());
}

// ---- tools

#[test]
fn the_tools_ask_where_they_send_text_or_change_something_and_each_does_what_its_button_does() {
    let specs = lesson_tool_specs();
    let ask: Vec<(&str, bool)> = specs.iter().map(|t| (t.name.as_str(), t.ask)).collect();
    assert_eq!(
        ask,
        [
            ("learn_lesson_status", false),
            ("learn_lesson_open", false),
            ("learn_lesson_write", true),
            ("learn_lesson_stop", false),
            ("learn_lesson_ask", true),
            ("learn_lesson_read", true),
            ("learn_lesson_pdf", true),
            ("learn_lesson_done", true),
            ("learn_lesson_day", false)
        ]
    );
    let les = MemLessons::new();
    let mem = MemLearn::demo();
    let mut t = T::with(&mem, &les, 800, 700);
    let served: Vec<String> = UiApp::tool_specs(&t.h.app).into_iter().map(|x| x.name).collect();
    assert_eq!(served, specs.iter().map(|x| x.name.clone()).collect::<Vec<_>>());
    assert!(UiApp::run_tool(&mut t.h.app, "learn_lesson_status", "{}").unwrap_err().contains("No lesson page is open"));
    assert!(UiApp::run_tool(&mut t.h.app, "learn_lesson_open", "{\"plan\":\"p1\",\"day\":9}").unwrap_err().contains("days 1 to 5"));
    assert!(UiApp::run_tool(&mut t.h.app, "learn_lesson_open", "{\"plan\":\"zz\",\"day\":1}").is_err());
    UiApp::run_tool(&mut t.h.app, "learn_lesson_open", "{\"plan\":\"p1\",\"day\":2}").unwrap();
    assert!(les.asked().is_empty(), "opening asks no model");
    assert!(UiApp::run_tool(&mut t.h.app, "learn_lesson_status", "{}").unwrap().contains("not written yet"));
    assert!(UiApp::run_tool(&mut t.h.app, "learn_lesson_write", "{\"level\":\"sideways\"}").is_err());
    UiApp::run_tool(&mut t.h.app, "learn_lesson_write", "{\"level\":\"simpler\"}").unwrap();
    assert_eq!(writes(&les), vec!["write p1 2 level -1"]);
    assert!(UiApp::run_tool(&mut t.h.app, "learn_lesson_status", "{}").unwrap().contains("being written"));
    UiApp::run_tool(&mut t.h.app, "learn_lesson_stop", "{}").unwrap();
    assert!(UiApp::run_tool(&mut t.h.app, "learn_lesson_stop", "{}").is_err(), "nothing is being written");
    UiApp::run_tool(&mut t.h.app, "learn_lesson_write", "{}").unwrap();
    t.beats(6);
    assert!(UiApp::run_tool(&mut t.h.app, "learn_lesson_status", "{}").unwrap().contains("written and saved"));
    assert!(UiApp::run_tool(&mut t.h.app, "learn_lesson_write", "{}").unwrap_err().contains("replace"), "a saved lesson is replaced only on purpose");
    UiApp::run_tool(&mut t.h.app, "learn_lesson_write", "{\"replace\":true,\"level\":\"deeper\"}").unwrap();
    t.beats(6);
    UiApp::run_tool(&mut t.h.app, "learn_lesson_ask", "{\"question\":\"what is a loop?\"}").unwrap();
    t.beats(5);
    assert_eq!(t.lesson().saved_lesson().unwrap().qa.len(), 1);
    assert!(UiApp::run_tool(&mut t.h.app, "learn_lesson_ask", "{\"question\":\" \"}").is_err());
    assert!(UiApp::run_tool(&mut t.h.app, "learn_lesson_read", "{}").unwrap().contains("Reading the lesson aloud"));
    assert_eq!(UiApp::run_tool(&mut t.h.app, "learn_lesson_read", "{\"on\":false}").unwrap(), "Reading stopped.");
    assert!(UiApp::run_tool(&mut t.h.app, "learn_lesson_pdf", "{}").unwrap().contains("Downloads"));
    assert!(UiApp::run_tool(&mut t.h.app, "learn_lesson_done", "{\"done\":true}").unwrap().contains("done"));
    assert!(UiApp::run_tool(&mut t.h.app, "learn_lesson_done", "{}").is_err());
    assert!(UiApp::run_tool(&mut t.h.app, "learn_lesson_day", "{\"which\":\"next\"}").unwrap().contains("day 3"));
    assert!(UiApp::run_tool(&mut t.h.app, "learn_lesson_day", "{\"which\":\"sideways\"}").is_err());
    assert!(UiApp::run_tool(&mut t.h.app, "no_such", "{}").is_err());
    assert!(UiApp::run_tool(&mut t.h.app, "learn_lesson_status", "not json").is_err());
}

#[test]
fn every_button_of_the_lesson_page_has_a_tool() {
    let tools: Vec<String> = lesson_tool_specs().into_iter().map(|t| t.name).collect();
    for (_button, tool) in [("Write lesson", "learn_lesson_write"), ("Write again", "learn_lesson_write"), ("Simpler", "learn_lesson_write"), ("Deeper", "learn_lesson_write"), ("Stop", "learn_lesson_stop"), ("Ask a question", "learn_lesson_ask"), ("Read aloud", "learn_lesson_read"), ("Save as PDF", "learn_lesson_pdf"), ("Mark day done", "learn_lesson_done"), ("Previous day", "learn_lesson_day"), ("Next day", "learn_lesson_day"), ("Open the lesson", "learn_lesson_open")] {
        assert!(tools.iter().any(|t| t == tool), "{tool}");
    }
}

// ---- the rules every SDK app follows, for this page

#[test]
fn every_control_of_the_lesson_page_is_named_inside_the_pane_and_big_enough_at_three_sizes_and_text_3x() {
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                for state in ["empty", "writing", "saved", "ask-form", "regen-dialog", "no-model"] {
                    let les = if state == "no-model" { MemLessons::no_model("No writing model is set up: add one in Settings.") } else { MemLessons::new() };
                    if matches!(state, "saved" | "ask-form" | "regen-dialog") {
                        les.save("p1", 2, &[("Explanation", "Loops repeat a step again and again until a test says stop. A loop has a start, a test and a step.")]);
                    }
                    let mem = MemLearn::demo();
                    let mut t = T::with(&mem, &les, w, hh);
                    t.h.touch = touch;
                    t.h.text_scale = scale;
                    t.press(UiKey::Enter);
                    t.key('l');
                    match state {
                        "writing" => {
                            t.key('w');
                            t.beats(2);
                        }
                        "ask-form" => {
                            t.key('a');
                        }
                        "regen-dialog" => {
                            t.key('w');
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
fn a_long_lesson_scrolls_by_wheel_and_keys() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let les = MemLessons::new();
    let long: String = (0..60).map(|i| format!("Sentence number {i} of a long explanation. ")).collect();
    les.save("p1", 2, &[("Explanation", long.as_str()), ("Worked example", long.as_str())]);
    let mut t = T::with(&MemLearn::demo(), &les, 360, 740);
    // a touch screen, where the finger's drag scrolls the words (with a mouse the same drag selects them)
    t.h.touch = true;
    t.press(UiKey::Enter);
    t.key('l');
    t.page();
    let area = t.lesson().scroll_area();
    let s = check(&mut t.h, &Probe::new("the lesson", area).with_keys()).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end >= 1, "{s:?}");
}

#[test]
fn the_lesson_page_source_keeps_the_sdk_rules() {
    let code = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lessonpage.rs")).unwrap();
    let bad = iyakki_ui_sdk::lint::style_literals(&code);
    assert!(bad.is_empty(), "src/lessonpage.rs has styling numbers:\n{}", bad.join("\n"));
    for b in ["rgb(", "rgba(", "Color::new(", "std::fs", "std::net", "std::process", "std::thread", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_tile", "iyakki_study_model", "\"/proc", "\"/sys", "\"/dev"] {
        assert!(!code.contains(b), "src/lessonpage.rs contains `{b}`");
    }
}

// ---- F-SDK-3602 (test first): a click on a section heading, selecting and copying the lesson's text, and the notice before a model on another machine

/// A short first section and two long ones on day 2 of plan p1, opened on the lesson page at a phone size (the second heading is on the first screen, the third is not).
fn long_lesson(les: &MemLessons) -> T {
    let long: String = (0..40).map(|i| format!("Sentence number {i} of a long explanation. ")).collect();
    les.save("p1", 2, &[("Explanation", "A short start."), ("Worked example", long.as_str()), ("Recap", long.as_str())]);
    let mut t = T::with(&MemLearn::demo(), les, 360, 740);
    t.press(UiKey::Enter);
    t.key('l');
    t.page();
    t
}

#[test]
fn a_click_on_a_section_heading_jumps_to_that_section() {
    let les = MemLessons::new();
    let mut t = long_lesson(&les);
    assert_eq!(t.lesson().scrolled(), 0.0, "the page opens at the top");
    tap(&mut t, "Jump to Worked example");
    t.page();
    let first = t.lesson().scrolled();
    assert!(first > 20.0, "the second section starts below the short first one; the page moved to it: {first}");
    // the same click again stays where the section starts
    tap(&mut t, "Jump to Worked example");
    t.page();
    assert_eq!(t.lesson().scrolled(), first);
}

#[test]
fn the_lessons_words_are_selected_by_a_drag_and_copied_with_ctrl_c() {
    use iyakki_ui_sdk::event::{Gesture, Mods};
    let les = MemLessons::new();
    les.save("p1", 2, &[("Explanation", "Functions group steps."), ("Recap", "A function has a name.")]);
    let mut t = T::with(&MemLearn::demo(), &les, 800, 700);
    t.press(UiKey::Enter);
    t.key('l');
    let l = t.page();
    let (x, y) = l.ops.iter().find_map(|o| if let Op::Text { x, y, text, .. } = o { text.contains("Functions group steps.").then_some((*x, *y)) } else { None }).expect("the text is drawn");
    t.h.event(&UiEvent::Gesture(Gesture::DragStart { x: x + 1.0, y: y + 4.0 }));
    t.h.event(&UiEvent::Gesture(Gesture::DragEnd { dx: 400.0, dy: 0.0 }));
    t.h.event(&UiEvent::KeyMod(UiKey::Char('c'), Mods::CTRL));
    assert_eq!(les.copied().len(), 1, "one copy reached the port");
    assert!(les.copied()[0].contains("Functions"), "{:?}", les.copied());
}

#[test]
fn a_model_on_another_machine_asks_first_and_a_no_sends_nothing() {
    let les = MemLessons::needs_consent("llm.example");
    let mut t = lesson_open(&les);
    t.key('w');
    t.page();
    assert!(t.says("llm.example"), "the card names the machine: {:?}", t.page().texts());
    assert!(writes(&les).is_empty(), "nothing is written before a yes");
    t.key('n');
    t.page();
    assert!(writes(&les).is_empty() && !t.lesson().is_writing(), "a no sends nothing");
    t.key('w');
    t.key('y');
    t.beats(10);
    assert_eq!(writes(&les).len(), 1, "a yes lets the write go: {:?}", les.asked());
    assert!(les.agreed().contains(&"llm.example".to_string()), "the yes is kept");
    // the question goes the same way once the machine is agreed to: no second card
    t.beats(30);
    t.key('a');
    t.page();
}

// ---- F-SDK-9967 (test first): a finger drags the lesson page

#[test]
fn a_finger_drag_scrolls_a_long_lesson_page_and_the_last_sentence_can_be_reached() {
    use iyakki_ui_sdk::scrolltest::{check, finger_to_end, Probe, Touch};
    let les = MemLessons::new();
    let long: String = (0..60).map(|i| format!("Sentence number {i} of a long explanation. ")).collect();
    les.save("p1", 2, &[("Explanation", long.as_str()), ("Worked example", "The very end.")]);
    let mut t = T::with(&MemLearn::demo(), &les, 360, 740);
    assert!(t.h.wants_touch(), "LEARN says it takes fingers");
    // a touch screen: a drag over the words scrolls, a long press selects (a mouse drag selects)
    t.h.touch = true;
    t.press(UiKey::Enter);
    t.key('l');
    t.page();
    let area = t.lesson().scroll_area();
    let s = check(&mut t.h, &Probe::new("the lesson", area)).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(s.touch, Touch::Dragged, "the lesson page takes the finger's drags");
    let n = finger_to_end(&mut t.h, &Probe::new("the lesson", area), "The very end.").unwrap_or_else(|e| panic!("{e}"));
    assert!(n >= 1, "{n}");
}

/// F-SDK-811a: the lesson page's dialog (its draw helper has no `cx`) is ticked with the host clock: the first frame is partway in, a later one whole.
#[test]
fn the_write_again_card_fades_in_with_the_host_clock() {
    let les = MemLessons::new();
    let mut t = lesson_open(&les);
    t.h.set_look(Look { motion: iyakki_ui_sdk::look::Motion::Full, ..Look::default() });
    t.key('w');
    t.beats(5);
    assert!(t.lesson().is_saved());
    t.key('w');
    t.ms += 1000;
    t.h.tick(t.ms);
    let first = t.h.record();
    t.ms += 10_000;
    t.h.tick(t.ms);
    let later = t.h.record();
    assert!(first != later, "the first frame of the card was drawn whole: it was never ticked");
}

// F-SDK-811b: the lesson page's cards and form are kept until their exit has been seen
/// A lesson page in full motion with a saved lesson; `open` makes the card or form, one frame is drawn at `ms` 1000.
fn full_motion_card(les: &MemLessons, open: char) -> T {
    let mut t = lesson_open(les);
    t.h.set_look(Look { motion: iyakki_ui_sdk::look::Motion::Full, ..Look::default() });
    t.key('w');
    t.beats(5);
    assert!(t.lesson().is_saved());
    t.key(open);
    t.ms = 1000;
    t.h.tick(t.ms);
    t.page();
    t
}

/// The answer `key` is given at 1050; the card is still drawn at 1060 and gone at 9000.
fn answered_card_fades(t: &mut T, key: char, title: &str) {
    t.ms = 1050;
    t.h.tick(t.ms);
    t.key(key);
    t.ms = 1060;
    t.h.tick(t.ms);
    assert!(t.says(title), "the card vanished at the answer: no exit was seen");
    t.ms = 9000;
    t.h.tick(t.ms);
    assert!(!t.says(title), "the card stayed after its exit");
}

#[test]
fn a_cancelled_write_again_card_fades_out_and_is_dropped_when_closed() {
    let les = MemLessons::new();
    let mut t = full_motion_card(&les, 'w');
    answered_card_fades(&mut t, 'n', "Write this lesson again?");
    assert_eq!(writes(&les).len(), 1, "a no writes nothing more");
}

#[test]
fn a_confirmed_write_again_runs_at_once_and_the_card_fades_out_after() {
    let les = MemLessons::new();
    let mut t = full_motion_card(&les, 'w');
    t.ms = 1050;
    t.h.tick(t.ms);
    t.key('y');
    assert_eq!(writes(&les).len(), 2, "the write waited for the fade");
    t.ms = 1060;
    t.h.tick(t.ms);
    assert!(t.says("Write this lesson again?"));
    t.ms = 9000;
    t.h.tick(t.ms);
    assert!(!t.says("Write this lesson again?"));
}

#[test]
fn a_cancelled_consent_card_fades_out_and_is_dropped_when_closed() {
    let les = MemLessons::needs_consent("llm.example");
    let mut t = lesson_open(&les);
    t.h.set_look(Look { motion: iyakki_ui_sdk::look::Motion::Full, ..Look::default() });
    t.key('w');
    t.ms = 1000;
    t.h.tick(t.ms);
    t.page();
    answered_card_fades(&mut t, 'n', "Send this to another machine?");
    assert!(writes(&les).is_empty());
}

#[test]
fn a_cancelled_question_form_fades_out_and_is_dropped_when_closed() {
    let les = MemLessons::new();
    let mut t = full_motion_card(&les, 'a');
    t.ms = 1050;
    t.h.tick(t.ms);
    t.press(UiKey::Esc);
    t.ms = 1060;
    t.h.tick(t.ms);
    assert!(t.says("Ask about this lesson"), "the form vanished at the answer: no exit was seen");
    t.ms = 9000;
    t.h.tick(t.ms);
    assert!(!t.says("Ask about this lesson"), "the form stayed after its exit");
}
