//! F-SDK-9303 (lane S3, 2026-12-02): the Jobs strip under the assistant of the AI IDE's editor pane (the EDIT app), the same `JobsView` over the same run-log port as
//! the Chat app's strip. Written before the code. HOW TO REMOVE: delete this file, `mod jobs_tests;` in tests.rs, `EditApp::with_jobs`, the bar button `Jobs`
//! and the strip in `view`.

use super::*;
use iyakki_ui_sdk::runlog::MemRunLog;

fn with_jobs(m: &MemRunLog, w: u32, hh: u32) -> Host<EditApp> {
    let (port, _) = SharedAssistant::new(vec![]);
    let app = EditApp::new(Box::new(home())).with_assistant(Box::new(port)).with_jobs(Box::new(m.clone()));
    host_of(app, w, hh)
}

fn shows(h: &mut Host<EditApp>, part: &str) -> bool {
    h.record().texts().iter().any(|t| t.contains(part))
}

fn esc(h: &mut Host<EditApp>) -> Flow {
    h.event(&UiEvent::Key(UiKey::Esc))
}

#[test]
fn the_jobs_button_is_there_only_with_an_assistant_and_a_port_and_the_port_is_not_asked_while_the_strip_is_hidden() {
    let (mut plain, _) = host(1000, 700);
    assert!(!plain.record().a11y().iter().any(|n| n.name.starts_with("Jobs")));
    let (port, _) = SharedAssistant::new(vec![]);
    let mut no_port = host_of(EditApp::new(Box::new(home())).with_assistant(Box::new(port)), 1000, 700);
    assert!(!no_port.record().a11y().iter().any(|n| n.name.starts_with("Jobs")), "no port, no button");
    let m = MemRunLog::demo();
    let mut h = with_jobs(&m, 1000, 700);
    open_todo(&mut h);
    assert!(h.record().a11y().iter().any(|n| n.name == "Jobs: hidden"));
    for i in 1..6 {
        h.event(&UiEvent::Tick);
        h.tick(i * 1000);
    }
    assert!(m.calls().iter().all(|(c, _)| c != "jobs"), "hidden: the core is not asked: {:?}", m.calls());
}

#[test]
fn the_strip_lists_the_jobs_under_the_assistant_opens_a_log_and_escape_closes_the_log_then_the_strip_then_the_editor_goes_on() {
    let m = MemRunLog::demo();
    let mut h = with_jobs(&m, 1000, 700);
    open_todo(&mut h);
    tap(&mut h, "Jobs: hidden");
    assert!(h.app.jobs_shown());
    h.tick(1000);
    assert!(shows(&mut h, "Build the"), "{:?}", h.record().texts());
    tap(&mut h, "Log");
    assert!(h.app.jobs_open_log().is_some());
    assert_eq!(esc(&mut h), Flow::Stay);
    assert!(h.app.jobs_open_log().is_none() && h.app.jobs_shown(), "the first Esc closes the log only");
    assert_eq!(esc(&mut h), Flow::Stay);
    assert!(!h.app.jobs_shown(), "the second Esc closes the strip");
    assert_eq!(h.app.pane(), Pane::Editor, "and does not leave the editor");
    assert!(!shows(&mut h, "Build the"));
}

#[test]
fn stop_on_the_strip_asks_the_port_once_and_the_strip_stays_inside_the_pane_at_every_size() {
    let m = MemRunLog::demo();
    let mut h = with_jobs(&m, 1000, 700);
    open_todo(&mut h);
    tap(&mut h, "Jobs: hidden");
    h.tick(1000);
    tap(&mut h, "Stop");
    assert_eq!(m.stops(), vec!["j1".to_string()]);
    for (w, hh) in [(360u32, 740u32), (800, 480), (1280, 720)] {
        let mut h = with_jobs(&m, w, hh);
        open_todo(&mut h);
        tap(&mut h, "Assistant");
        tap(&mut h, "Jobs: hidden");
        h.tick(1000);
        let l = h.record();
        assert!(l.a11y().iter().all(|n| !n.name.is_empty()), "{w}x{hh}: every control has a name");
        for o in &l.ops {
            if let Op::Hit(r, _) = o {
                assert!(r.x >= -1.0 && r.right() <= w as f32 + 1.0 && r.bottom() <= hh as f32 + 1.0, "{w}x{hh}: a control sticks out: {r:?}");
            }
        }
    }
}

// KI-45502 (2026-12-19, Lenovo): the chooser's action numbers sat inside the strip's range, so with the Jobs strip present every chooser tap went to the strip.
fn with_jobs_and_models(m: &MemRunLog) -> Host<EditApp> {
    let (port, script) = SharedAssistant::new(vec![]);
    script.borrow_mut().extra_models = vec![iyakki_ui_sdk::assistant::Choice { id: "c1".into(), label: "Claude \u{b7} Sonnet 5.5".into(), ..Default::default() }];
    let app = EditApp::new(Box::new(home())).with_assistant(Box::new(port)).with_jobs(Box::new(m.clone()));
    let mut h = host_of(app, 1280, 720);
    open_todo(&mut h);
    h.event(&UiEvent::Tick);
    h
}

#[test]
fn with_the_jobs_strip_present_a_tap_in_the_model_chooser_reaches_the_chooser() {
    let m = MemRunLog::demo();
    let mut h = with_jobs_and_models(&m);
    let chip = model_chip(&mut h);
    tap(&mut h, &chip);
    assert!(h.app.model_picker_open());
    tap(&mut h, "Cancel");
    assert!(!h.app.model_picker_open(), "Cancel closed the chooser (the strip did not take the tap)");
}

#[test]
fn the_action_numbers_of_the_panes_do_not_overlap() {
    let mut bases = [FILES_BASE, EDITOR_BASE, CHAT_BASE, JOBS_BASE, PICKER_BASE];
    bases.sort_unstable();
    assert!(bases.windows(2).all(|w| w[1] - w[0] >= 1_000), "{bases:?}");
}

#[test]
fn the_assistant_opens_with_its_pane_so_the_model_word_is_not_none_while_models_exist() {
    let m = MemRunLog::demo();
    let mut h = with_jobs_and_models(&m);
    h.event(&UiEvent::Tick);
    assert!(!model_chip(&mut h).contains("none"), "{}", model_chip(&mut h));
}
