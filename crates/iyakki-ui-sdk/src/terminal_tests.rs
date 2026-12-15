use super::*;

fn open_term() -> MemTerminal {
    let mut t = MemTerminal::new();
    t.open().unwrap();
    t
}

fn open_screen(t: &mut MemTerminal, cols: usize, rows: usize) {
    let q = t.screen_open(cols, rows).unwrap();
    t.screen_decide(&q.call, true).unwrap();
}

#[test]
fn opening_the_memory_terminal_gives_a_dollar_prompt_and_its_banner() {
    let mut t = MemTerminal::new();
    assert_eq!(t.open(), Ok(Opened { prompt: "$".into(), banner: "Memory terminal.".into() }));
}

#[test]
fn an_unavailable_terminal_refuses_to_open_or_run() {
    let mut t = MemTerminal::unavailable();
    assert_eq!(t.open(), Err(TermError::Unavailable));
    assert_eq!(t.run("ls"), Err(TermError::Unavailable));
}

#[test]
fn a_line_cannot_run_before_the_terminal_is_open() {
    let mut t = MemTerminal::new();
    assert_eq!(t.run("ls"), Err(TermError::Refused("that terminal is not open".into())));
}

#[test]
fn a_blank_line_is_refused() {
    let mut t = open_term();
    assert_eq!(t.run("   "), Err(TermError::Refused("a command line is one line without control characters".into())));
}

#[test]
fn a_line_with_a_control_character_is_refused() {
    let mut t = open_term();
    assert!(matches!(t.run("ls\u{7}"), Err(TermError::Refused(_))));
    assert!(matches!(t.run("ls\npwd"), Err(TermError::Refused(_))));
}

#[test]
fn a_line_longer_than_the_limit_is_refused_and_one_at_the_limit_is_not() {
    let mut t = open_term();
    let long = format!("echo {}", "a".repeat(MAX_LINE));
    assert!(matches!(t.run(&long), Err(TermError::Refused(_))));
    let at_limit = format!("echo {}", "a".repeat(MAX_LINE - 5));
    assert_eq!(at_limit.len(), MAX_LINE);
    assert!(t.run(&at_limit).is_ok());
}

#[test]
fn echo_answers_with_its_words_and_no_question() {
    let mut t = open_term();
    let r = t.run("echo hi there").unwrap();
    assert_eq!(r.text, "hi there");
    assert_eq!(r.prompt, "$");
    assert!(!r.clear);
    assert!(r.question.is_none());
}

#[test]
fn clear_answers_with_an_empty_text_and_the_clear_flag() {
    let mut t = open_term();
    let r = t.run("clear").unwrap();
    assert_eq!(r.text, "");
    assert!(r.clear);
}

#[test]
fn other_read_only_commands_echo_their_line_back() {
    let mut t = open_term();
    assert_eq!(t.run("pwd").unwrap().text, "ran: pwd");
    assert_eq!(t.run("cat /etc").unwrap().text, "ran: cat /etc");
}

#[test]
fn a_read_only_word_with_a_redirect_or_pipe_asks_first() {
    let mut t = open_term();
    let r = t.run("echo a > b").unwrap();
    let q = r.question.expect("a question");
    assert_eq!(q.call, "c1");
    assert_eq!(q.summary, "Run in your terminal: echo a > b");
    assert_eq!(r.text, "");
    t.decide(&q.call, false).unwrap();
    let r2 = t.run("ls | wc").unwrap();
    assert_eq!(r2.question.map(|q| q.call), Some("c2".to_string()));
}

#[test]
fn a_word_that_only_starts_like_a_read_only_command_asks_first() {
    let mut t = open_term();
    assert!(t.run("echoes done").unwrap().question.is_some());
}

#[test]
fn a_line_cannot_run_while_a_question_waits() {
    let mut t = open_term();
    t.run("rm file").unwrap();
    assert_eq!(t.run("ls"), Err(TermError::Refused("answer the waiting question first".into())));
}

#[test]
fn saying_no_runs_nothing() {
    let mut t = open_term();
    let q = t.run("rm file").unwrap().question.unwrap();
    let r = t.decide(&q.call, false).unwrap();
    assert_eq!(r.text, "Not run: you said no.");
    assert!(t.ran.is_empty());
}

#[test]
fn saying_yes_runs_the_line_and_records_it() {
    let mut t = open_term();
    let q = t.run("rm file").unwrap().question.unwrap();
    let r = t.decide(&q.call, true).unwrap();
    assert_eq!(r.text, "done: rm file");
    assert_eq!(t.ran.iter().cloned().collect::<Vec<_>>(), vec!["rm file".to_string()]);
}

#[test]
fn a_decision_for_a_question_that_is_not_waiting_is_refused() {
    let mut t = open_term();
    assert_eq!(t.decide("c9", true), Err(TermError::Refused("there is no such question waiting".into())));
    let q = t.run("rm file").unwrap().question.unwrap();
    t.decide(&q.call, true).unwrap();
    assert_eq!(t.decide(&q.call, true), Err(TermError::Refused("there is no such question waiting".into())));
}

#[test]
fn read_only_lines_are_kept_in_order() {
    let mut t = open_term();
    t.run("pwd").unwrap();
    t.run("whoami").unwrap();
    assert_eq!(t.ran.iter().cloned().collect::<Vec<_>>(), vec!["pwd".to_string(), "whoami".to_string()]);
}

#[test]
fn closing_the_terminal_stops_it_and_drops_a_waiting_question() {
    let mut t = open_term();
    t.run("rm file").unwrap();
    t.close();
    assert_eq!(t.run("ls"), Err(TermError::Refused("that terminal is not open".into())));
}

#[test]
fn a_terminal_error_says_its_own_sentence_or_the_unavailable_one() {
    assert_eq!(TermError::Refused("no".into()).sentence(), "no");
    assert_eq!(TermError::Unavailable.sentence(), "The terminal is not available here.");
}

#[test]
fn a_whole_session_is_refused_for_sizes_outside_one_to_300_by_one_to_100() {
    let mut t = MemTerminal::new();
    let msg = "a terminal is 1 to 300 columns by 1 to 100 rows";
    assert_eq!(t.screen_open(0, 10).err(), Some(TermError::Refused(msg.into())));
    assert_eq!(t.screen_open(301, 10).err(), Some(TermError::Refused(msg.into())));
    assert_eq!(t.screen_open(80, 101).err(), Some(TermError::Refused(msg.into())));
    assert_eq!(t.screen_open(80, 0).err(), Some(TermError::Refused(msg.into())));
}

#[test]
fn an_unavailable_terminal_refuses_a_whole_session() {
    let mut t = MemTerminal::unavailable();
    assert_eq!(t.screen_open(80, 24).err(), Some(TermError::Unavailable));
}

#[test]
fn asking_for_a_session_gives_a_question_that_names_the_session() {
    let mut t = MemTerminal::new();
    let q = t.screen_open(80, 24).unwrap();
    assert_eq!(q.call, "pc1");
    assert!(q.summary.starts_with("Open a full terminal?"));
}

#[test]
fn keys_wait_until_the_person_says_yes() {
    let mut t = MemTerminal::new();
    t.screen_open(80, 24).unwrap();
    assert_eq!(t.screen_key(ScreenKey::Enter, false, false), Err(TermError::Refused("the terminal waits for your yes".into())));
}

#[test]
fn a_no_to_the_session_question_closes_it() {
    let mut t = MemTerminal::new();
    let q = t.screen_open(80, 24).unwrap();
    t.screen_decide(&q.call, false).unwrap();
    assert_eq!(t.screen_frame().err(), Some(TermError::Refused("that terminal is not open".into())));
}

#[test]
fn a_decision_for_the_wrong_session_question_is_refused() {
    let mut t = MemTerminal::new();
    t.screen_open(80, 24).unwrap();
    assert_eq!(t.screen_decide("pc9", true), Err(TermError::Refused("there is no such question waiting".into())));
}

#[test]
fn the_session_logs_each_key_with_its_ctrl_flag_and_each_text() {
    let mut t = MemTerminal::new();
    open_screen(&mut t, 80, 24);
    t.screen_key(ScreenKey::Char('a'), false, false).unwrap();
    t.screen_key(ScreenKey::Char('c'), true, false).unwrap();
    t.screen_text("ls").unwrap();
    assert_eq!(t.screen_log, vec!["key:Char('a')", "key:Char('c')+ctrl", "text:ls"]);
}

#[test]
fn ctrl_with_a_letter_types_nothing_and_backspace_removes_one_character() {
    let mut t = MemTerminal::new();
    open_screen(&mut t, 80, 24);
    t.screen_text("abc").unwrap();
    t.screen_key(ScreenKey::Char('x'), true, false).unwrap();
    t.screen_key(ScreenKey::Backspace, false, false).unwrap();
    let f = t.screen_frame().unwrap();
    assert_eq!(f.cells[0].iter().take(7).map(|c| c.ch).collect::<String>(), "mem$ ab");
    assert_eq!(f.cursor, (7, 0));
}

#[test]
fn enter_moves_the_typed_line_into_the_history_and_puts_a_new_prompt_below() {
    let mut t = MemTerminal::new();
    open_screen(&mut t, 80, 24);
    t.screen_text("ls").unwrap();
    t.screen_key(ScreenKey::Enter, false, false).unwrap();
    let f = t.screen_frame().unwrap();
    assert_eq!(f.cells[0].iter().take(7).map(|c| c.ch).collect::<String>(), "mem$ ls");
    assert_eq!(f.cells[1].iter().take(7).map(|c| c.ch).collect::<String>(), "ran: ls");
    assert_eq!(f.cursor, (5, 2));
    assert!(f.cursor_visible);
    assert_eq!(f.history, 0);
}

#[test]
fn a_frame_has_the_size_it_was_opened_with() {
    let mut t = MemTerminal::new();
    open_screen(&mut t, 80, 24);
    let f = t.screen_frame().unwrap();
    assert_eq!((f.cols, f.rows, f.cells.len()), (80, 24, 24));
    assert!(f.cells.iter().all(|row| row.len() == 80));
    assert_eq!(f.back, 0);
}

#[test]
fn a_resize_is_logged_and_clamped_to_the_limits() {
    let mut t = MemTerminal::new();
    open_screen(&mut t, 80, 24);
    t.screen_resize(500, 200).unwrap();
    let f = t.screen_frame().unwrap();
    assert_eq!((f.cols, f.rows), (300, 100));
    assert_eq!(t.screen_log.last().map(String::as_str), Some("size:500x200"));
}

#[test]
fn scrolling_back_is_clamped_to_the_history_and_hides_the_cursor() {
    let mut t = MemTerminal::new();
    open_screen(&mut t, 80, 24);
    t.screen_text("ls").unwrap();
    t.screen_key(ScreenKey::Enter, false, false).unwrap();
    t.screen_scroll(-5).unwrap();
    assert_eq!(t.screen_frame().unwrap().back, 0);
    t.screen_scroll(100).unwrap();
    let f = t.screen_frame().unwrap();
    assert_eq!(f.back, 3);
    assert!(!f.cursor_visible);
    t.screen_scroll(-1).unwrap();
    assert_eq!(t.screen_frame().unwrap().back, 2);
}

#[test]
fn closing_the_session_ends_it() {
    let mut t = MemTerminal::new();
    open_screen(&mut t, 80, 24);
    t.screen_close();
    assert_eq!(t.screen_text("x"), Err(TermError::Refused("that terminal is not open".into())));
}

#[test]
fn a_pod_session_needs_a_namespace_and_a_pod() {
    let mut t = MemTerminal::new();
    let bad = PodSession { pod: "p1".into(), ..PodSession::default() };
    assert_eq!(t.screen_open_pod(80, 24, &bad).err(), Some(TermError::Refused("name the namespace and the pod".into())));
    assert!(t.pods.is_empty());
}

#[test]
fn a_pod_session_names_the_pod_in_its_question_and_is_recorded() {
    let mut t = MemTerminal::new();
    let pod = PodSession { namespace: "iy".into(), pod: "p1".into(), ..PodSession::default() };
    let q = t.screen_open_pod(80, 24, &pod).unwrap();
    assert!(q.summary.contains("inside pod p1 (namespace iy)"));
    assert_eq!(t.pods, vec![pod]);
}

#[test]
fn a_pod_session_survives_the_item_text_round_trip() {
    let s = PodSession { kubeconfig: "/home/pat/.kube/config".into(), context: "c1".into(), namespace: "iy".into(), pod: "p1".into(), container: "".into(), shell: "/bin/sh".into() };
    let item = s.to_item();
    assert_eq!(PodSession::from_item(&item), Some(s));
}

#[test]
fn a_pod_session_item_with_an_extra_part_or_no_prefix_is_not_read() {
    let s = PodSession { namespace: "iy".into(), pod: "p1".into(), ..PodSession::default() };
    assert_eq!(PodSession::from_item(&format!("{}\nextra", s.to_item())), None);
    assert_eq!(PodSession::from_item("not a pod item"), None);
}
