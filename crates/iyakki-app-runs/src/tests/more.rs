//! The tests of the chat tools (F-SDK-282) and of the deferred start of the WASM tile (F-SDK-283).

use super::*;

fn demo_app() -> (MemRuns, RunsApp) {
    let mem = MemRuns::demo();
    (mem.clone(), RunsApp::new(Box::new(mem)))
}

#[test]
fn two_tools_read_and_three_ask_and_every_button_of_the_screen_has_its_tool() {
    let specs = crate::tool_specs();
    let names: Vec<(&str, bool)> = specs.iter().map(|t| (t.name.as_str(), t.ask)).collect();
    assert_eq!(names, vec![("runs_list", false), ("runs_get", false), ("runs_stop", true), ("runs_approve", true), ("runs_deny", true)]);
}

#[test]
fn the_list_tool_says_the_runs_newest_first_with_their_status_and_what_was_asked() {
    let (mem, mut app) = demo_app();
    let said = app.run_tool("runs_list", "{}").unwrap();
    let lines: Vec<&str> = said.lines().collect();
    assert_eq!(lines[0], "3 runs:");
    assert_eq!(lines[1], "r1 [running] Tidy the notes folder and delete the old drafts");
    assert!(lines[3].starts_with("r3 [failed]"), "{said}");
    assert_eq!(calls_of(&mem, "list"), 2, "one read at construction, one by the tool: the screen's own function");
    let empty = MemRuns::new();
    assert_eq!(RunsApp::new(Box::new(empty)).run_tool("runs_list", "{}").unwrap(), "No runs yet.");
}

#[test]
fn the_get_tool_shows_the_lines_and_the_waiting_question_and_an_unknown_run_is_refused_in_words() {
    let (_, mut app) = demo_app();
    let said = app.run_tool("runs_get", r#"{"id":"r1"}"#).unwrap();
    assert!(said.starts_with("Run r1 is running."), "{said}");
    assert!(said.contains("tool list_files ok: 12 files") && said.contains("Waiting: run_command wants to delete the old drafts (4 files) (question c9)"), "{said}");
    let done = app.run_tool("runs_get", r#"{"id":"r2"}"#).unwrap();
    assert!(done.contains("Nothing waits for an answer."), "{done}");
    assert_eq!(app.run_tool("runs_get", r#"{"id":"zz"}"#).unwrap_err(), "no such run");
    assert!(app.run_tool("runs_get", "{}").unwrap_err().contains("run's id"));
}

#[test]
fn the_stop_tool_stops_a_run_that_goes_on_with_the_screens_own_call_and_refuses_one_that_does_not() {
    let (mem, mut app) = demo_app();
    let said = app.run_tool("runs_stop", r#"{"id":"r1"}"#).unwrap();
    assert_eq!(said, "Asked run r1 to stop.");
    assert_eq!(calls_of(&mem, "stop"), 1);
    assert_eq!(mem.audit(), vec![("runs.tile.stop".to_string(), "r1".to_string())]);
    assert!(app.runs().iter().any(|r| r.id == "r1" && r.status == "stopped"), "the screen shows what the tool did");
    let err = app.run_tool("runs_stop", r#"{"id":"r2"}"#).unwrap_err();
    assert!(err.contains("not going on"), "{err}");
    assert_eq!(calls_of(&mem, "stop"), 1, "a finished run is not asked to stop");
}

#[test]
fn approve_and_deny_answer_the_named_question_or_the_first_one_once_and_say_what_they_answered() {
    let mem = MemRuns::new();
    mem.set_rows(list_of(2));
    mem.set_view(RunView::new("r0", "running", &["you: clean up"]).asking(vec![Pending::new("c9", "run_command", "delete the old files"), Pending::new("c10", "web_fetch", "fetch a page")]));
    let mut app = RunsApp::new(Box::new(mem.clone()));
    let said = app.run_tool("runs_deny", r#"{"run":"r0","call":"c10"}"#).unwrap();
    assert_eq!(said, "Denied the question of run r0: fetch a page");
    let said = app.run_tool("runs_approve", r#"{"run":"r0"}"#).unwrap();
    assert_eq!(said, "Approved the question of run r0: delete the old files", "no call named: the first one, as the screen's button");
    assert_eq!(
        mem.audit(),
        vec![("runs.tile.decide".to_string(), "run=r0 call=c10 verdict=deny".to_string()), ("runs.tile.decide".to_string(), "run=r0 call=c9 verdict=approve".to_string())]
    );
    assert_eq!(app.run_tool("runs_approve", r#"{"run":"r0"}"#).unwrap_err(), "Nothing waits for an answer in that run.", "a question is answered once");
    assert_eq!(app.run_tool("runs_deny", r#"{"run":"r0","call":"c9"}"#).unwrap_err(), "No such waiting question.");
    assert_eq!(calls_of(&mem, "decide"), 2, "a refused answer never reached the port");
}

#[test]
fn a_port_that_fails_gives_the_screens_sentence_and_an_unknown_tool_is_refused() {
    let mem = MemRuns::demo();
    let mut app = RunsApp::new(Box::new(mem.clone()));
    mem.fail_next("your account may not use the chat");
    assert_eq!(app.run_tool("runs_list", "{}").unwrap_err(), "your account may not use the chat");
    assert!(app.run_tool("runs_delete", "{}").unwrap_err().contains("no tool"));
}

#[test]
fn a_deferred_app_asks_nothing_until_its_first_heartbeat_then_reads_the_list() {
    let mem = MemRuns::demo();
    let mut h = Host::new(RunsApp::deferred(Box::new(mem.clone())), Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    assert!(mem.calls().is_empty(), "nothing is asked while the app is made");
    h.tick(100);
    assert_eq!(calls_of(&mem, "list"), 1);
    assert!(has_text(&h.record(), "Tidy the notes"), "{:?}", h.record().texts());
}

// ---- F-SDK-284: the keyboard walk reaches the three buttons that have no key

fn key_of(h: &mut Host<RunsApp>, k: UiKey) -> Flow {
    h.event(&UiEvent::Key(k))
}

fn walk_to(h: &mut Host<RunsApp>, name: &str) {
    for _ in 0..12 {
        key_of(h, UiKey::Tab);
        h.record();
        if h.walk_name().as_deref() == Some(name) {
            return;
        }
    }
    panic!("the walk never reached {name}: {:?}", h.walk_name());
}

#[test]
fn the_keyboard_alone_reaches_approve_deny_and_stop_with_tab_and_enter_and_no_letter_does() {
    let mem = MemRuns::new();
    let mut h = open_with_question(&mem, 800, 480);
    h.record();
    for c in ['a', 'y', 'd', 'n', 's'] {
        key(&mut h, c);
    }
    assert_eq!(calls_of(&mem, "decide") + calls_of(&mem, "stop"), 0, "no letter answers or stops");
    walk_to(&mut h, "Approve");
    key_of(&mut h, UiKey::Enter);
    assert_eq!(calls_of(&mem, "decide"), 1, "Tab to Approve, then Enter: the person's own press answers the first question");
    assert_eq!(mem.audit().last().map(|a| a.1.as_str()), Some("run=r0 call=c9 verdict=approve"));
    h.record();
    walk_to(&mut h, "Stop");
    key_of(&mut h, UiKey::Char(' '));
    assert_eq!(calls_of(&mem, "stop"), 1, "Space on the focused Stop asks the run to stop");
}

#[test]
fn esc_first_takes_the_ring_away_and_then_leaves_the_run() {
    let mem = MemRuns::new();
    let mut h = open_with_question(&mem, 800, 480);
    h.record();
    walk_to(&mut h, "Deny");
    assert_eq!(key_of(&mut h, UiKey::Esc), Flow::Stay);
    assert_eq!(h.walk_name(), None);
    assert!(h.app.open_run().is_some(), "the run is still open");
    key_of(&mut h, UiKey::Esc);
    assert!(h.app.open_run().is_none(), "the second Esc goes back to the list");
}

#[test]
fn a_drag_over_a_line_of_an_open_run_selects_it_and_ctrl_c_copies_it_and_the_shell_is_told_to_send_the_moves_ki_22201() {
    use iyakki_ui_sdk::event::Mods;
    let mem = MemRuns::new();
    mem.set_rows(list_of(1));
    mem.set_view(RunView::new("r0", "done", &["answer: alpha beta gamma delta"]));
    let mut h = host(&mem, 1280, 720);
    tap(&mut h, "task number 0");
    // the shell sends the moves of a held press only to an app that says it wants them (Chat says it for its hover; Runs draws none)
    assert!(h.wants_text_select() && h.wants_hover(), "an app that selects with the mouse is sent the moves while the button is held");
    let l = h.record();
    let (x, y) = l.ops.iter().find_map(|o| if let Op::Text { x, y, text, .. } = o { text.contains("alpha").then_some((*x, *y)) } else { None }).expect("the line is drawn");
    h.mouse(x + 1.0, y + 4.0, Phase::Down, 0);
    h.mouse(x + 60.0, y + 4.0, Phase::Move, 40);
    h.mouse(x + 140.0, y + 4.0, Phase::Move, 80);
    h.mouse(x + 140.0, y + 4.0, Phase::Up, 120);
    h.record();
    h.key(UiKey::Char('c'), Mods::CTRL);
    let got = mem.clipboard().unwrap_or_default();
    assert!(!got.is_empty(), "Ctrl+C after the drag copied something: {got:?}");
}
