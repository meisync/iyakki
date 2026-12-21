use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

fn tool(app: &str, name: &str, ask: bool) -> ProgramTool {
    ProgramTool { app: app.into(), name: name.into(), description: format!("{name} does a thing"), schema: r#"{"type":"object"}"#.into(), ask }
}

fn broker() -> (Arc<ToolBroker>, Arc<AtomicU64>) {
    let now = Arc::new(AtomicU64::new(1_000));
    let n2 = now.clone();
    (Arc::new(ToolBroker::with_clock(Arc::new(move || n2.load(Ordering::SeqCst)), Duration::from_secs(5))), now)
}

/// A stand-in for the program: polls until it gets a call, answers it, and returns what it was asked.
fn program_answers(b: Arc<ToolBroker>, user: &'static str, answer: Result<String, String>) -> std::thread::JoinHandle<ToolCall> {
    std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(c) = b.next_call(user) {
                b.answer(user, &c.id, answer).unwrap();
                return c;
            }
            assert!(Instant::now() < deadline, "no call came");
            std::thread::yield_now();
        }
    })
}

#[test]
fn the_names_carry_the_app_so_two_apps_with_one_tool_name_never_clash() {
    let (b, _) = broker();
    assert_eq!(b.publish("ann", &[tool("pdf", "status", false), tool("voice", "status", false), tool("pdf", "open", true)]).unwrap(), 3);
    let l = b.listed("ann");
    let names: Vec<&str> = l.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["pdf__status", "voice__status", "pdf__open"]);
    assert!(l[2].ask && !l[0].ask, "what the program said about asking is kept, never lowered");
    assert_eq!(l[0].app, "pdf");
}

#[test]
fn a_program_that_is_not_there_offers_nothing_and_comes_back_by_polling() {
    let (b, now) = broker();
    assert!(b.listed("ann").is_empty(), "nothing was ever published");
    b.publish("ann", &[tool("pdf", "status", false)]).unwrap();
    assert_eq!(b.listed("ann").len(), 1);
    now.fetch_add(AWAY_MS + 1, Ordering::SeqCst);
    assert!(b.listed("ann").is_empty(), "the program stopped polling: its tools are absent, not stale");
    assert!(b.call("ann", "pdf__status", "{}").is_err());
    assert!(b.next_call("ann").is_none());
    assert_eq!(b.listed("ann").len(), 1, "a poll says it is back");
}

#[test]
fn a_tool_that_does_not_fit_is_left_out_and_counted_not_cut_quietly() {
    let (b, _) = broker();
    let long = ProgramTool { description: "x".repeat(MAX_DESCRIPTION + 1), ..tool("pdf", "long", false) };
    let bad_schema = ProgramTool { schema: "{not json".into(), ..tool("pdf", "schema", false) };
    let array_schema = ProgramTool { schema: "[]".into(), ..tool("pdf", "array", false) };
    let list = [tool("pdf", "ok", false), tool("pdf", "bad name!", false), tool("p df", "x", false), tool("a__b", "x", false), long, bad_schema, array_schema, tool("pdf", "ok", true), tool(&"a".repeat(33), "x", false), tool(&"a".repeat(30), &"b".repeat(40), false)];
    assert_eq!(ToolBroker::problems(&list).len(), 8, "each refusal has its sentence");
    assert_eq!(b.publish("ann", &list).unwrap(), 1, "the one good tool is taken; the second `ok` is a duplicate");
    assert_eq!(b.listed("ann")[0].name, "pdf__ok");
    assert!(b.audit().iter().any(|l| l.contains("1 tools, 9 left out")), "{:?}", b.audit());
    let many: Vec<ProgramTool> = (0..MAX_TOOLS + 5).map(|i| tool("pdf", &format!("t{i}"), false)).collect();
    assert_eq!(b.publish("ann", &many).unwrap(), MAX_TOOLS);
}

#[test]
fn a_call_goes_to_the_program_with_the_apps_own_name_and_the_answer_comes_back() {
    let (b, _) = broker();
    b.publish("ann", &[tool("pdf", "pdf_view_open", true)]).unwrap();
    let p = program_answers(b.clone(), "ann", Ok("Page 3 is shown.".into()));
    let r = b.call("ann", "pdf__pdf_view_open", r#"{"path":"/home/ann/a.pdf"}"#);
    let c = p.join().unwrap();
    assert_eq!(r.unwrap(), "Page 3 is shown.");
    assert_eq!((c.app.as_str(), c.tool.as_str(), c.args.as_str()), ("pdf", "pdf_view_open", r#"{"path":"/home/ann/a.pdf"}"#), "the app is called by its own name, without the prefix");
    let a = b.audit().join("\n");
    assert!(a.contains("call ann pdf:pdf_view_open done") && !a.contains("a.pdf") && !a.contains("Page 3"), "names only, never the arguments or the answer: {a}");
}

#[test]
fn an_app_that_refuses_gives_the_assistant_its_reason_and_the_audit_says_failed() {
    let (b, _) = broker();
    b.publish("ann", &[tool("pdf", "goto", false)]).unwrap();
    let p = program_answers(b.clone(), "ann", Err("a page number is needed".into()));
    assert_eq!(b.call("ann", "pdf__goto", "{}").unwrap_err(), "a page number is needed");
    p.join().unwrap();
    assert!(b.audit().iter().any(|l| l == "call ann pdf:goto failed"));
}

#[test]
fn a_call_nobody_answers_gives_up_and_leaves_nothing_waiting() {
    let now = Arc::new(AtomicU64::new(1_000));
    let n2 = now.clone();
    let b = ToolBroker::with_clock(Arc::new(move || n2.load(Ordering::SeqCst)), Duration::from_millis(60));
    b.publish("ann", &[tool("pdf", "goto", false)]).unwrap();
    let e = b.call("ann", "pdf__goto", "{}").unwrap_err();
    assert!(e.contains("did not answer in time"), "{e}");
    assert!(b.next_call("ann").is_none(), "the abandoned call is not handed out later");
}

#[test]
fn only_the_listed_names_of_this_person_can_be_called_and_only_their_own_calls_answered() {
    let (b, _) = broker();
    b.publish("ann", &[tool("pdf", "goto", false)]).unwrap();
    b.publish("gus", &[tool("voice", "say", false)]).unwrap();
    assert!(b.call("gus", "pdf__goto", "{}").unwrap_err().contains("not offered"), "gus cannot reach ann's app");
    assert!(b.call("ann", "goto", "{}").is_err(), "an unprefixed name is not a tool");
    assert!(b.call("ann", "pdf__nothing", "{}").is_err());
    assert_eq!(b.listed("gus").iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["voice__say"]);
    // a call of ann's cannot be answered by gus, nor by an invented id
    let ann = b.clone();
    let waiting = std::thread::spawn(move || ann.call("ann", "pdf__goto", "{}"));
    let deadline = Instant::now() + Duration::from_secs(5);
    let call = loop {
        if let Some(c) = b.next_call("ann") {
            break c;
        }
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    };
    assert!(b.answer("gus", &call.id, Ok("forged".into())).is_err());
    assert!(b.answer("ann", "tc999", Ok("forged".into())).is_err());
    b.answer("ann", &call.id, Ok("real".into())).unwrap();
    assert_eq!(waiting.join().unwrap().unwrap(), "real");
    assert!(b.answer("ann", &call.id, Ok("twice".into())).is_err(), "a call is answered once");
}

#[test]
fn arguments_are_json_and_bounded_and_the_queue_is_bounded() {
    let (b, _) = broker();
    b.publish("ann", &[tool("pdf", "goto", false)]).unwrap();
    assert!(b.call("ann", "pdf__goto", "{not json").unwrap_err().contains("JSON"));
    assert!(b.call("ann", "pdf__goto", &format!("\"{}\"", "x".repeat(MAX_ARGS))).unwrap_err().contains("at most"));
    // calls handed to the program and not answered yet count as waiting: the next one is refused at once
    let b2 = Arc::new(ToolBroker::with_clock(Arc::new(|| 1_000), Duration::from_secs(10)));
    b2.publish("ann", &[tool("pdf", "goto", false)]).unwrap();
    let workers: Vec<_> = (0..MAX_WAITING).map(|_| {
        let b = b2.clone();
        std::thread::spawn(move || b.call("ann", "pdf__goto", "{}"))
    }).collect();
    let mut taken = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(5);
    while taken.len() < MAX_WAITING {
        match b2.next_call("ann") {
            Some(c) => taken.push(c),
            None => {
                assert!(Instant::now() < deadline, "the calls never arrived");
                std::thread::yield_now();
            }
        }
    }
    let e = b2.call("ann", "pdf__goto", "{}").unwrap_err();
    assert!(e.contains("too many") && e.contains("try again"), "{e}");
    for c in taken {
        b2.answer("ann", &c.id, Ok("done".into())).unwrap();
    }
    for w in workers {
        assert_eq!(w.join().unwrap().unwrap(), "done");
    }
}

#[test]
fn a_long_answer_is_cut_at_a_character_with_a_note() {
    let (b, _) = broker();
    b.publish("ann", &[tool("pdf", "read", false)]).unwrap();
    let p = program_answers(b.clone(), "ann", Ok("é".repeat(MAX_ANSWER)));
    let r = b.call("ann", "pdf__read", "{}").unwrap();
    p.join().unwrap();
    assert!(r.len() < MAX_ANSWER + 40 && r.ends_with("[the answer was cut]"), "{}", r.len());
}

#[test]
fn a_core_with_no_such_facet_says_so_in_words() {
    let n = NoAppTools;
    assert_eq!(n.publish("ann", &[]).unwrap_err(), NO_APP_TOOLS);
    assert!(n.next_call("ann").is_none());
    assert_eq!(n.answer("ann", "x", Ok(String::new())).unwrap_err(), NO_APP_TOOLS);
}

/// KI-32100: the shell's own `app_open` and `tales_show` come LAST in the shell's list; when the open and closed apps already fill [`MAX_TOOLS`] they were the ones left out,
/// and the chat answered `shell__app_open is not offered by an open app`. The program's own tools (app `shell`) are taken first and never lose their place to an app's.
#[test]
fn the_shells_own_tools_keep_their_place_when_the_apps_fill_the_list() {
    let (b, _) = broker();
    let mut list: Vec<ProgramTool> = (0..MAX_TOOLS + 20).map(|i| tool(&format!("app{}", i / 30), &format!("t{i}"), false)).collect();
    list.push(tool(SHELL_APP, "tales_show", true));
    list.push(tool(SHELL_APP, "app_open", true));
    assert_eq!(b.publish("ann", &list).unwrap(), MAX_TOOLS, "the cap holds");
    let names: Vec<String> = b.listed("ann").into_iter().map(|t| t.name).collect();
    assert!(names.contains(&"shell__app_open".to_string()), "app_open is offered while the apps fill the list");
    assert!(names.contains(&"shell__tales_show".to_string()), "tales_show is offered while the apps fill the list");
    assert_eq!(names.len(), MAX_TOOLS);
    // and a call to it reaches the program
    let p = program_answers(b.clone(), "ann", Ok("Tales is in front.".into()));
    assert_eq!(b.call("ann", "shell__app_open", r#"{"app":"tales"}"#).unwrap(), "Tales is in front.");
    assert_eq!(p.join().unwrap().tool, "app_open");
}

#[test]
fn a_list_that_leaves_tools_out_says_so_in_the_audit_with_the_count() {
    let (b, _) = broker();
    let many: Vec<ProgramTool> = (0..MAX_TOOLS + 3).map(|i| tool("pdf", &format!("t{i}"), false)).collect();
    b.publish("ann", &many).unwrap();
    assert!(b.audit().iter().any(|l| l.contains("3 left out")), "{:?}", b.audit());
}

/// KI-36802: the HP run published 231 tools and 150 were taken; the PDF, Board, Tales and chat-mode tools were not among them. The broker takes more, and
/// when a list is still too long the priority apps come before the rest.
#[test]
fn a_list_of_231_tools_offers_the_pdf_board_tales_and_chat_approval_tools() {
    let (b, _) = broker();
    let mut list: Vec<ProgramTool> = (0..200).map(|i| tool(&format!("app{}", i / 20), &format!("t{i}"), false)).collect();
    for (app, name) in [("pdf", "tales_pdf"), ("pdf", "pdf_view_open"), ("board", "board_add"), ("tales", "tales_list"), ("chat", "chat_approvals_set")] {
        list.push(tool(app, name, true));
    }
    list.extend((0..26).map(|i| tool("late", &format!("x{i}"), false)));
    assert_eq!(list.len(), 231);
    b.publish("ann", &list).unwrap();
    let names: Vec<String> = b.listed("ann").into_iter().map(|t| t.name).collect();
    for must in ["pdf__tales_pdf", "pdf__pdf_view_open", "board__board_add", "tales__tales_list", "chat__chat_approvals_set"] {
        assert!(names.contains(&must.to_string()), "{must} is offered: {} of 231 taken", names.len());
    }
    assert_eq!(names.len(), 231, "231 tools fit");
}

#[test]
fn when_the_list_is_longer_than_the_cap_the_priority_apps_stay_and_the_dropped_ones_are_named() {
    let (b, _) = broker();
    let mut list: Vec<ProgramTool> = (0..MAX_TOOLS + 20).map(|i| tool("filler", &format!("t{i}"), false)).collect();
    list.push(tool("pdf", "tales_pdf", true));
    list.push(tool("chat", "chat_approvals_set", true));
    b.publish("ann", &list).unwrap();
    let names: Vec<String> = b.listed("ann").into_iter().map(|t| t.name).collect();
    assert!(names.contains(&"pdf__tales_pdf".to_string()) && names.contains(&"chat__chat_approvals_set".to_string()));
    assert_eq!(names.len(), MAX_TOOLS);
    let audit = b.audit().join("\n");
    assert!(audit.contains("22 left out") && audit.contains("filler__t"), "the line names what was dropped: {audit}");
}
