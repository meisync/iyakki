//! The behaviour tests of LEARN as an SDK app. The plan and quiz tests of the older tile (`iyakki-tile-learn`, `src/fake_tests.rs`) are ported one by one onto `Host` and
//! `MemLearn` (the first block, named after theirs); the tests of the written lesson (opening a day, the writer, a question, reading aloud, pictures: eight of the old
//! twenty) are not ported, the lesson is the row F-SDK-1041. Then what the SDK adds: every control named, inside the pane and 44 high on touch at three sizes and text
//! 1x and 3x on every screen, the source rules, golden frames at three sizes and Material skins, and the shared scroll harness over a long plan.

use std::path::Path;

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Phase, UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::learn::{Plan, Session};
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;

use super::*;

const SIZES: [(&str, u32, u32); 3] = [("360x740", 360, 740), ("800x480", 800, 480), ("1280x720", 1280, 720)];

fn app(mem: &MemLearn) -> LearnApp {
    LearnApp::new(Box::new(mem.clone()))
}

fn host_look(mem: &MemLearn, look: Look, w: u32, h: u32) -> Host<LearnApp> {
    Host::new(app(mem), look, Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn host(mem: &MemLearn, w: u32, h: u32) -> Host<LearnApp> {
    host_look(mem, Look::default(), w, h)
}

fn centers(l: &DisplayList, name: &str) -> Vec<(f32, f32)> {
    l.ops.iter().filter_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).collect()
}

fn center_of(l: &DisplayList, name: &str) -> (f32, f32) {
    centers(l, name).first().copied().unwrap_or_else(|| panic!("no control named {name}: {:?}", names(l)))
}

fn tap(h: &mut Host<LearnApp>, name: &str) {
    let l = h.record();
    let (x, y) = center_of(&l, name);
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

/// A tap on the last control of that name: the dialog's button over the page's.
fn tap_last(h: &mut Host<LearnApp>, name: &str) {
    let l = h.record();
    let (x, y) = centers(&l, name).last().copied().unwrap_or_else(|| panic!("no control named {name}: {:?}", names(&l)));
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

fn key(h: &mut Host<LearnApp>, c: char) -> Flow {
    h.event(&UiEvent::Key(UiKey::Char(c)))
}

fn press(h: &mut Host<LearnApp>, k: UiKey) -> Flow {
    h.event(&UiEvent::Key(k))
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

fn calls_with(mem: &MemLearn, word: &str) -> Vec<String> {
    mem.calls().into_iter().filter(|c| c.contains(word)).collect()
}

/// A long plan, for the scroll and the pane checks.
fn long_plan(n: usize) -> Plan {
    let sessions = (0..n).map(|i| Session { date: format!("2026-12-{:02}", i % 28 + 1), time: "18:00".into(), minutes: 30, title: format!("Day {} of the long plan", i + 1), notes: "Read, then try the exercise.".into(), done: false }).collect();
    Plan { id: "long".into(), topic: "A long plan".into(), created: 9, unit: "days".into(), count: n as u32, every: "daily".into(), sessions, events: vec![] }
}

// ---- the tests of the older tile, ported one by one ----

#[test]
fn the_lists_show_what_the_port_holds_and_an_empty_app_says_how_to_make_a_plan() {
    let mut h = host(&MemLearn::empty(), 800, 700);
    let l = h.record();
    assert!(has_text(&l, "No study plans yet"), "{:?}", l.texts());
    let mut h = host(&MemLearn::demo(), 800, 700);
    let l = h.record();
    assert!(has_text(&l, "Programming basics") && has_text(&l, "1 of 5 done"), "{:?}", l.texts());
    press(&mut h, UiKey::Right);
    let l = h.record();
    assert!(has_text(&l, "The solar system") && has_text(&l, "3 questions") && has_text(&l, "not taken yet") && has_text(&l, "last score 2 of 3 = 67% (1 attempt)"), "{:?}", l.texts());
    assert_eq!((h.app.title().as_str(), h.app.tab()), ("Learn", 1));
    let mut h = host(&MemLearn::empty(), 800, 700);
    press(&mut h, UiKey::Right);
    assert!(has_text(&h.record(), "No quizzes yet"));
}

#[test]
fn ticking_a_session_asks_the_port_and_a_second_tick_takes_it_back() {
    let mem = MemLearn::demo();
    let mut h = host(&mem, 800, 700);
    press(&mut h, UiKey::Enter);
    assert!(matches!(h.app.view_state(), View::Plan(id) if id == "p1"));
    assert_eq!(h.app.selected_session(), 1, "the plan opens on the next session not done");
    key(&mut h, ' ');
    assert!(mem.plan("p1").unwrap().sessions[1].done);
    key(&mut h, ' ');
    assert!(!mem.plan("p1").unwrap().sessions[1].done);
    assert_eq!(calls_with(&mem, "set_done"), ["set_done p1 2 true", "set_done p1 2 false"]);
    // the button does the same
    tap(&mut h, "Mark done");
    assert!(mem.plan("p1").unwrap().sessions[1].done);
    assert!(has_control(&h.record(), "Mark not done"));
}

#[test]
fn a_refused_change_is_said_in_the_port_words_and_nothing_changes() {
    let mem = MemLearn::demo();
    mem.set_down(Some("Your account may not change plans."));
    let mut h = host(&mem, 800, 700);
    press(&mut h, UiKey::Enter);
    key(&mut h, ' ');
    let l = h.record();
    assert!(has_text(&l, "Your account may not change plans."), "{:?}", l.texts());
    assert!(!mem.plan("p1").unwrap().sessions[1].done);
    assert!(h.app.message().is_some_and(|m| !m.1));
}

#[test]
fn the_calendar_button_adds_and_removes_the_plans_events_and_the_label_follows() {
    let mem = MemLearn::demo();
    let mut h = host(&mem, 800, 700);
    press(&mut h, UiKey::Enter);
    let l = h.record();
    assert!(has_control(&l, "Add to the calendar") && !has_control(&l, "Take out of the calendar"));
    tap(&mut h, "Add to the calendar");
    let l = h.record();
    assert!(has_text(&l, "Added 5 sessions to the calendar."), "{:?}", l.texts());
    assert!(has_control(&l, "Take out of the calendar") && !has_control(&l, "Add to the calendar"));
    key(&mut h, 'c');
    assert!(has_text(&h.record(), "Removed 5 events from the calendar."));
    assert_eq!(calls_with(&mem, "calendar").iter().filter(|c| !c.starts_with("plans")).cloned().collect::<Vec<_>>(), ["to_calendar p1", "calendar_remove p1"]);
}

#[test]
fn deleting_asks_in_a_dialog_and_then_the_port_deletes() {
    let mem = MemLearn::demo();
    let mut h = host(&mem, 800, 700);
    press(&mut h, UiKey::Enter);
    key(&mut h, 'x');
    assert!(h.app.asking_to_delete() && calls_with(&mem, "delete").is_empty());
    let l = h.record();
    assert!(has_text(&l, "Delete this plan?") && has_text(&l, "Programming basics"), "{:?}", l.texts());
    key(&mut h, 'n');
    assert!(!h.app.asking_to_delete() && calls_with(&mem, "delete").is_empty());
    key(&mut h, 'x');
    tap_last(&mut h, "Cancel");
    assert!(!h.app.asking_to_delete());
    key(&mut h, 'x');
    tap_last(&mut h, "Delete");
    assert_eq!(calls_with(&mem, "delete"), ["delete_plan p1"]);
    assert!(matches!(h.app.view_state(), View::List));
    let l = h.record();
    assert!(has_text(&l, "Plan deleted.") && !has_text(&l, "Programming basics") && has_text(&l, "Basic Spanish greetings"), "{:?}", l.texts());
}

#[test]
fn a_quiz_hides_the_key_until_the_answer_and_the_score_is_worked_out_by_the_code() {
    let mem = MemLearn::demo();
    let mut h = host(&mem, 800, 700);
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    assert!(matches!(h.app.view_state(), View::Quiz(_)));
    let l = h.record();
    assert!(has_text(&l, "Which planet is closest to the sun?") && !has_text(&l, "Mercury orbits closest") && !has_text(&l, "Not quite") && !has_text(&l, "Right."), "the key is hidden: {:?}", l.texts());
    key(&mut h, 'b');
    let l = h.record();
    assert!(has_text(&l, "Right.") && has_text(&l, "Mercury orbits closest"), "{:?}", l.texts());
    key(&mut h, 'c'); // a second pick on an answered question changes nothing
    assert!(mem.quiz("q1").unwrap().attempts.is_empty());
    press(&mut h, UiKey::Enter);
    key(&mut h, 'c'); // Saturn is the first option: a wrong pick
    press(&mut h, UiKey::Enter);
    key(&mut h, '3');
    assert!(has_text(&h.record(), "Right."));
    press(&mut h, UiKey::Enter);
    assert!(matches!(h.app.view_state(), View::Result(..)));
    let l = h.record();
    assert!(has_text(&l, "The solar system: 2 of 3 = 67%"), "{:?}", l.texts());
    assert_eq!(calls_with(&mem, "record_attempt"), ["record_attempt q1 [Some(1), Some(2), Some(2)]"]);
}

#[test]
fn a_wrong_pick_names_the_answer_after_it_and_a_tap_on_an_option_picks_it() {
    let mem = MemLearn::demo();
    let mut h = host(&mem, 800, 700);
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    tap(&mut h, "A) Venus");
    let l = h.record();
    assert!(has_text(&l, "Not quite. The answer is B) Mercury"), "{:?}", l.texts());
    assert!(has_control(&l, "Next") && has_control(&l, "Report a wrong question"));
}

#[test]
fn a_reported_question_stops_counting_and_taking_it_back_makes_it_count_again() {
    let mem = MemLearn::demo();
    let mut h = host(&mem, 800, 700);
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    for (i, c) in ['b', 'a', '1'].into_iter().enumerate() {
        key(&mut h, c);
        if i == 2 {
            key(&mut h, 'r'); // report the wrong one while it is open
        }
        press(&mut h, UiKey::Enter);
    }
    let l = h.record();
    assert!(has_text(&l, "The solar system: 2 of 2 = 100%") && has_text(&l, "1 reported question is not counted"), "{:?}", l.texts());
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Down);
    key(&mut h, 'r'); // take it back from the result
    assert!(has_text(&h.record(), "The solar system: 2 of 3 = 67%"));
    assert_eq!(calls_with(&mem, "flag"), ["flag_question q1 2 true", "flag_question q1 2 false"]);
}

#[test]
fn a_pdf_names_what_is_open_and_the_answer_key_switch_goes_with_a_quiz() {
    let mem = MemLearn::demo();
    let mut h = host(&mem, 800, 700);
    key(&mut h, 'p');
    assert_eq!(mem.exports(), [Export::Plan("p1".into())]);
    assert!(has_text(&h.record(), "Saved the PDF in Downloads."));
    press(&mut h, UiKey::Right);
    key(&mut h, 'k');
    assert!(has_text(&h.record(), "Quiz PDFs will have the answer key on a page of their own."));
    assert!(h.app.pdf_key());
    key(&mut h, 'p');
    assert_eq!(mem.exports().last().unwrap(), &Export::Quiz { id: "q1".into(), key: true });
    mem.set_down(Some("Other scripts are not supported."));
    key(&mut h, 'p');
    assert!(has_text(&h.record(), "Other scripts are not supported."));
}

#[test]
fn a_quiz_being_taken_has_no_pdf_so_the_key_cannot_leave_the_page() {
    let mem = MemLearn::demo();
    let mut h = host(&mem, 800, 700);
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    h.app.export_pdf();
    assert!(h.app.message().is_some_and(|m| m.0.contains("nothing to put in a PDF")));
    assert!(mem.exports().is_empty());
    assert!(!has_control(&h.record(), "Save as PDF"), "no PDF button while a quiz is taken");
}

#[test]
fn what_the_chat_deletes_while_a_page_is_open_is_said_and_the_app_goes_back_to_the_list() {
    let mem = MemLearn::demo();
    let mut h = host(&mem, 800, 700);
    press(&mut h, UiKey::Enter);
    mem.set_plans(vec![]);
    h.app.reload();
    assert!(matches!(h.app.view_state(), View::List));
    let l = h.record();
    assert!(has_text(&l, "That item was deleted.") && has_text(&l, "No study plans yet"), "{:?}", l.texts());
    // a chat that adds a plan shows on the next look
    mem.set_plans(vec![long_plan(3)]);
    h.app.reload();
    assert!(has_text(&h.record(), "A long plan"));
}

#[test]
fn the_chat_can_open_a_plan_a_quiz_or_a_lessons_plan_by_name() {
    let mem = MemLearn::demo();
    let mut h = host(&mem, 800, 700);
    h.app.open_item("quiz:q2");
    assert_eq!((h.app.tab(), h.app.selected()), (1, 1));
    assert!(matches!(h.app.view_state(), View::List));
    h.app.open_item("plan:p2");
    assert!(matches!(h.app.view_state(), View::Plan(id) if id == "p2"));
    h.app.open_item("lesson:p1:2");
    assert!(matches!(h.app.view_state(), View::Plan(id) if id == "p1"), "a lesson opens its plan until lessons are here");
}

#[test]
fn escape_goes_one_step_back_and_leaves_the_app_from_the_list() {
    let mem = MemLearn::demo();
    let mut h = host(&mem, 800, 700);
    press(&mut h, UiKey::Enter);
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay);
    assert!(matches!(h.app.view_state(), View::List));
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay, "Esc stops a quiz");
    assert!(matches!(h.app.view_state(), View::List));
}

// ---- what the SDK adds ----

#[test]
fn the_names_hint_and_help_are_the_apps() {
    let a = LearnApp::empty();
    assert_eq!((a.id(), a.title().as_str()), ("learn", "Learn"));
    assert_eq!(a.hint(), HINT);
    assert_eq!(a.help().len(), HELP.len());
}

#[test]
fn a_tap_on_a_row_opens_it_and_the_tabs_and_back_work_by_touch() {
    let mem = MemLearn::demo();
    let mut h = host(&mem, 800, 700);
    tap(&mut h, "Basic Spanish greetings");
    assert!(matches!(h.app.view_state(), View::Plan(id) if id == "p2"));
    assert!(has_control(&h.record(), "Take out of the calendar"), "a plan already in the calendar offers to take it out");
    tap(&mut h, "Back");
    assert!(matches!(h.app.view_state(), View::List));
    tap(&mut h, "Quizzes");
    assert_eq!(h.app.tab(), 1);
    tap(&mut h, "Capital cities");
    assert!(matches!(h.app.view_state(), View::Quiz(r) if r.id == "q2"));
    tap(&mut h, "Stop");
    assert!(matches!(h.app.view_state(), View::List));
}

#[test]
fn the_result_lists_every_question_and_again_starts_over() {
    let mem = MemLearn::demo();
    let mut h = host(&mem, 800, 700);
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Enter);
    for c in ['b', 'c', 'a'] {
        key(&mut h, c);
        press(&mut h, UiKey::Enter);
    }
    let l = h.record();
    assert!(has_text(&l, "Capital cities: 2 of 3 = 67%"), "{:?}", l.texts());
    assert!(has_control(&l, "Take it again") && has_control(&l, "Save as PDF"));
    assert_eq!(mem.quiz("q2").unwrap().attempts.len(), 2);
    tap(&mut h, "Take it again");
    assert!(matches!(h.app.view_state(), View::Quiz(r) if r.idx == 0 && r.picks.iter().all(Option::is_none)));
}

#[test]
fn a_refused_attempt_keeps_the_quiz_open_and_says_why() {
    let mem = MemLearn::demo();
    mem.set_down(Some("The study store is not available now."));
    let mut h = host(&mem, 800, 700);
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    for c in ['b', 'a', 'c'] {
        key(&mut h, c);
        press(&mut h, UiKey::Enter);
    }
    assert!(matches!(h.app.view_state(), View::Quiz(_)));
    assert!(has_text(&h.record(), "The study store is not available now."));
}

#[test]
fn every_control_is_named_inside_the_pane_and_big_enough_at_every_size_and_text_size_on_every_screen() {
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                for screen in ["plans", "quizzes", "plan", "plan-calendar", "quiz", "answered", "result", "delete-dialog", "empty", "long-plan"] {
                    let mem = MemLearn::demo();
                    if screen == "long-plan" {
                        mem.set_plans(vec![long_plan(40)]);
                    }
                    if screen == "empty" {
                        mem.set_plans(vec![]);
                    }
                    let mut h = host(&mem, w, hh);
                    h.touch = touch;
                    h.text_scale = scale;
                    match screen {
                        "quizzes" => {
                            press(&mut h, UiKey::Right);
                        }
                        "plan" | "long-plan" => {
                            press(&mut h, UiKey::Enter);
                        }
                        "plan-calendar" => {
                            press(&mut h, UiKey::Down);
                            press(&mut h, UiKey::Enter);
                        }
                        "quiz" | "answered" | "result" => {
                            press(&mut h, UiKey::Right);
                            press(&mut h, UiKey::Enter);
                            if screen == "answered" {
                                key(&mut h, 'a');
                            }
                            if screen == "result" {
                                for c in ['b', 'a', 'c'] {
                                    key(&mut h, c);
                                    press(&mut h, UiKey::Enter);
                                }
                            }
                        }
                        "delete-dialog" => {
                            key(&mut h, 'x');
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
    for bad in ["rgb(", "rgba(", "Color::new(", "std::fs", "std::net", "std::process", "std::thread", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_tile", "iyakki_study_model", "\"/proc", "\"/sys", "\"/dev"] {
        assert!(!code.contains(bad), "src/lib.rs contains `{bad}`: colours come from cx.colors(), the store only through a port");
    }
    let m = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
    let mut in_deps = false;
    for l in m.lines() {
        if l.starts_with('[') {
            in_deps = l.trim() == "[dependencies]";
        } else if in_deps && l.starts_with("iyakki-") {
            assert!(l.starts_with("iyakki-ui-sdk") || l.starts_with("iyakki-sdk-tile = { path = \"../iyakki-sdk-tile\", optional = true }"), "Cargo.toml [dependencies] has `{l}`");
        }
    }
    let manifest = std::fs::read_to_string(dir.join("app.toml")).unwrap();
    assert!(manifest.contains(&format!("id = \"{ID}\"")) && manifest.contains("ports = [\"learn\"]"));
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

fn screens(mem: &MemLearn, look: Look, w: u32, hh: u32) -> Vec<(&'static str, DisplayList)> {
    let mut out = Vec::new();
    out.push(("plans", host_look(mem, look.clone(), w, hh).record()));
    let mut h = host_look(mem, look.clone(), w, hh);
    press(&mut h, UiKey::Right);
    out.push(("quizzes", h.record()));
    let mut h = host_look(mem, look.clone(), w, hh);
    press(&mut h, UiKey::Enter);
    out.push(("plan", h.record()));
    let mut h = host_look(mem, look.clone(), w, hh);
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    key(&mut h, 'a');
    out.push(("quiz-answered", h.record()));
    let mut h = host_look(mem, look.clone(), w, hh);
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    for c in ['b', 'a', 'c'] {
        key(&mut h, c);
        press(&mut h, UiKey::Enter);
    }
    out.push(("result", h.record()));
    let mut h = host_look(mem, look, w, hh);
    key(&mut h, 'x');
    out.push(("delete", h.record()));
    out
}

#[test]
fn the_frames_match_their_golden_files() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for (name, w, hh) in SIZES {
        for (kind, l) in screens(&MemLearn::demo(), Look::default(), w, hh) {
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
        let got = screens(&MemLearn::demo(), look, 800, 480);
        let classic = screens(&MemLearn::demo(), Look::default(), 800, 480);
        for ((kind, f), (_, c)) in got.iter().zip(classic.iter()) {
            if matches!(*kind, "plans" | "plan" | "delete") {
                golden(&dir, &format!("{kind}-{key_name}"), "800x480", &f.to_text());
            }
            assert_ne!(c.to_text(), f.to_text(), "{key_name} {kind}: the skin changes how the page is drawn");
        }
    }
}

// ---- the shared scroll harness (F-SDK-870): the sessions of a long plan

#[test]
fn the_sessions_of_a_long_plan_scroll_by_wheel_trackpad_keys_and_a_finger() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mem = MemLearn::demo();
    mem.set_plans(vec![long_plan(40)]);
    let mut h = host(&mem, 800, 300);
    press(&mut h, UiKey::Enter);
    let l = h.record();
    let (x, y) = centers(&l, "Session 1: Day 1 of the long plan").first().copied().unwrap_or_else(|| panic!("{:?}", names(&l)));
    let s = check(&mut h, &Probe::new("the sessions", Rect::new(0.0, l.height * 0.4, l.width, l.height * 0.6)).at(x, y)).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}

#[test]
fn the_down_key_keeps_the_chosen_session_in_view() {
    let mem = MemLearn::demo();
    mem.set_plans(vec![long_plan(40)]);
    let mut h = host(&mem, 800, 300);
    press(&mut h, UiKey::Enter);
    h.record();
    for _ in 0..30 {
        press(&mut h, UiKey::Down);
        h.record();
    }
    let l = h.record();
    assert_eq!(h.app.selected_session(), 30);
    assert!(has_control(&l, "Session 31: Day 31 of the long plan"), "the chosen session is on the screen: {:?}", names(&l));
}

// ---- the WASM tile starts without asking (F-SDK-2486)

#[test]
fn a_deferred_app_holds_nothing_while_it_is_made_and_reads_the_store_at_its_first_heartbeat() {
    let mem = MemLearn::demo();
    let app = LearnApp::deferred(Box::new(mem.clone()));
    assert!(mem.calls().is_empty(), "nothing is asked while the module is made");
    assert!(app.plans().is_empty() && app.quizzes().is_empty());
    let mut h = Host::new(app, Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    h.event(&UiEvent::Tick);
    assert_eq!(mem.calls(), ["plans", "quizzes"], "the first heartbeat reads the store, once");
    assert_eq!(h.app.plans().len(), 2);
    assert_eq!(h.app.quizzes().len(), 2);
}

/// F-SDK-7495 (F-SDK-284): the keyboard walk reaches every button and tab of LEARN. The key decision: the screen uses no Tab key of its own and
/// the walk is not offered while a text field is in focus, so its own letter and Enter keys still work. Added with the `wants_walk` line in `lib.rs`;
/// remove both together.
#[test]
fn the_keyboard_walk_reaches_every_button_and_tab() {
    let mem = MemLearn::demo();
    let mut h = host(&mem, 800, 700);
    let frame = h.record();
    let mut names: Vec<String> = Vec::new();
    for op in &frame.ops {
        if let iyakki_ui_sdk::list::Op::Hit(_, hit) = op {
            if matches!(hit.role, iyakki_ui_sdk::canvas::Role::Button | iyakki_ui_sdk::canvas::Role::Tab) && hit.state & iyakki_ui_sdk::canvas::Hit::DISABLED == 0 && !names.contains(&hit.name) {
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

// ---- F-SDK-9967 (test first): a finger drags the sessions of a plan

#[test]
fn a_finger_drag_scrolls_the_sessions_of_a_long_plan() {
    use iyakki_ui_sdk::scrolltest::{check, Probe, Touch};
    let mem = MemLearn::demo();
    mem.set_plans(vec![long_plan(40)]);
    let mut h = host(&mem, 800, 300);
    assert!(h.wants_touch(), "LEARN says it takes fingers");
    press(&mut h, UiKey::Enter);
    let l = h.record();
    let (x, y) = centers(&l, "Session 1: Day 1 of the long plan").first().copied().unwrap_or_else(|| panic!("{:?}", names(&l)));
    let s = check(&mut h, &Probe::new("the sessions", Rect::new(0.0, l.height * 0.4, l.width, l.height * 0.6)).at(x, y)).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(s.touch, Touch::Dragged, "the sessions take the finger's drags");
}

// F-SDK-811b: the delete card is kept until its exit has been seen
fn full_motion_host_on_the_delete_card(mem: &MemLearn) -> Host<LearnApp> {
    let mut h = host_look(mem, Look { motion: iyakki_ui_sdk::look::Motion::Full, ..Look::default() }, 800, 700);
    press(&mut h, UiKey::Enter);
    key(&mut h, 'x');
    assert!(h.app.asking_to_delete());
    h.tick(1000);
    let _ = h.record();
    h
}

#[test]
fn a_cancelled_delete_card_fades_out_and_is_dropped_when_closed() {
    let mem = MemLearn::demo();
    let mut h = full_motion_host_on_the_delete_card(&mem);
    h.tick(1050);
    key(&mut h, 'n');
    h.tick(1060);
    assert!(has_text(&h.record(), "Delete this plan?"), "the card vanished at the answer: no exit was seen");
    h.tick(9000);
    assert!(!has_text(&h.record(), "Delete this plan?"), "the card stayed after its exit");
    assert!(calls_with(&mem, "delete").is_empty());
}

#[test]
fn a_confirmed_delete_runs_at_once_and_the_card_fades_out_after() {
    let mem = MemLearn::demo();
    let mut h = full_motion_host_on_the_delete_card(&mem);
    h.tick(1050);
    key(&mut h, 'y');
    assert_eq!(calls_with(&mem, "delete"), ["delete_plan p1"], "the delete waited for the fade");
    h.tick(1060);
    assert!(has_text(&h.record(), "Delete this plan?"));
    h.tick(9000);
    assert!(!has_text(&h.record(), "Delete this plan?"));
}
