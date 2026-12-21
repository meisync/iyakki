//! F-SDK-312 and F-SDK-1704: what goes with a message (the files, the passages of the person's documents, the tools limit) and the switches the desk offers.
use crate::assistant::*;
use crate::chatdesk::*;
use std::cell::RefCell;
use std::rc::Rc;

#[test]
fn how_long_ago_is_said_in_a_few_words_and_not_at_all_when_the_start_is_not_known() {
    let r = |started| RunRow { started, ..RunRow::plain("r", "completed", "p") };
    assert_eq!(r(1000).age(1010), "just now");
    assert_eq!(r(1000).age(1000 + 5 * 60 + 3), "5 min ago");
    assert_eq!(r(1000).age(1000 + 3 * 3600), "3 h ago");
    assert_eq!(r(1000).age(1000 + 86_400 + 5), "1 day ago");
    assert_eq!(r(1000).age(1000 + 2 * 86_400 + 5), "2 days ago");
    assert_eq!(r(0).age(5000), "", "a start that is not known");
    assert_eq!(r(9000).age(1000), "", "a start in the future (a clock that is wrong)");
    assert_eq!(r(1000).age(0), "", "a host that does not say the date");
}

#[test]
fn a_file_goes_as_its_own_name_and_its_text_cut_with_the_cut_said_and_a_passage_says_where_it_is_from() {
    let f = file_item("notes/deep/a.txt", "short");
    assert_eq!((f.name.as_str(), f.text.as_str(), f.kind), ("File: a.txt", "short", ContextKind::Document), "never the folders");
    let big = "x".repeat(MAX_ITEM_BYTES + 50);
    let f = file_item("b.txt", &big);
    assert!(f.text.len() < big.len() && f.text.ends_with("[the rest of the file is not shown]"), "the cut is said, never silent");
    // a cut never splits a character: a text of three-byte letters is cut on a boundary
    let wide = file_item("w.txt", &"\u{20ac}".repeat(MAX_ITEM_BYTES));
    assert!(wide.text.len() < MAX_ITEM_BYTES + 60 && wide.text.contains("not shown"));
    let exact = file_item("c.txt", &"y".repeat(MAX_ITEM_BYTES));
    assert!(!exact.text.contains("not shown"), "a file that fits is whole");
    let p = passage_item("ops.md", "The deploy key is in the vault.");
    assert_eq!((p.name.as_str(), p.kind), ("My documents: ops.md", ContextKind::Document));
}

/// F-SDK-9936: a picture goes as the text the computer read in it, marked as data, with its own name and size and never its folders.
#[test]
fn a_picture_goes_as_the_text_read_in_it_marked_as_data_and_says_when_nothing_was_read() {
    assert!(is_picture_path("a/b/Scan.PNG") && is_picture_path("x.png") && !is_picture_path("x.png.txt") && !is_picture_path("notes.txt"));
    let p = picture_item("photos/deep/scan.png", 40, 30, "Total 12.50");
    assert_eq!((p.name.as_str(), p.kind), ("Picture: scan.png 40x30", ContextKind::Document));
    assert_eq!(p.text, format!("{PICTURE_MARK}\nTotal 12.50"));
    // the core refuses an item name over 80 bytes: a long file name is cut
    assert!(picture_item(&format!("{}.png", "n".repeat(200)), 4000, 3000, "x").name.len() <= 80);
    let blank = picture_item("b.png", 8, 8, "  \n");
    assert_eq!(blank.text, format!("{PICTURE_MARK}\n(no text was recognised in the picture)"));
    let big = picture_item("c.png", 1, 1, &"w".repeat(MAX_ITEM_BYTES + 50));
    assert!(big.text.len() < MAX_ITEM_BYTES + 160 && big.text.contains("not shown"), "the cut is said");
    // controls other than a line break are dropped, so the picture cannot make the item look like something else
    assert!(picture_item("d.png", 1, 1, "a\u{7}b\nc").text.ends_with("\nab\nc"));
}

#[test]
fn the_tools_limit_is_written_the_way_the_core_reads_it() {
    let o = |tools, names: &[&str]| SendOptions { tools, names: names.iter().map(|s| s.to_string()).collect(), ..Default::default() };
    assert_eq!(limit_text(&o(ToolsMode::All, &[])), "all");
    assert_eq!(limit_text(&o(ToolsMode::Read, &[])), "read");
    assert_eq!(limit_text(&o(ToolsMode::None, &[])), "none");
    assert_eq!(limit_text(&o(ToolsMode::Pick, &["now", "web_fetch"])), "pick:now,web_fetch");
    assert_eq!(TOOLS_LIMIT_ITEM, "iyakki.tools");
}

fn cfg() -> SessionConfig {
    SessionConfig { conversation: "c".into(), title: "Chat".into(), context: vec![ContextItem::new(ContextKind::Form, "form", "the app's own context")], ..Default::default() }
}

fn with_extras() -> (WithExtras, Rc<RefCell<ScriptedAssistant>>, SharedExtras) {
    let (port, handle) = SharedAssistant::new(vec![Turn::say("a"), Turn::say("b"), Turn::say("c"), Turn::say("d")]);
    let extras: SharedExtras = Rc::default();
    let mut p = WithExtras::new(Box::new(port), extras.clone());
    p.open(&cfg()).unwrap();
    (p, handle, extras)
}

fn seen_items(h: &Rc<RefCell<ScriptedAssistant>>) -> Vec<String> {
    h.borrow().seen.iter().map(|s| s.split("context=[").nth(1).unwrap_or("").trim_end_matches(']').to_string()).collect()
}

#[test]
fn files_and_the_limit_travel_in_the_conversations_context_after_the_apps_own_and_only_when_they_changed() {
    let (mut p, h, extras) = with_extras();
    // nothing extra: the app's own context only
    p.send("one").unwrap();
    assert_eq!(seen_items(&h)[0], "Form form: the app's own context");
    // a file and a limit
    *extras.borrow_mut() = Extras { limit: "read".into(), items: vec![file_item("a.txt", "file text")], ..Default::default() };
    p.send("two").unwrap();
    let s = &seen_items(&h)[1];
    assert!(s.starts_with("Form form: the app's own context | Document File: a.txt: file text"), "{s}");
    assert!(s.ends_with("Other iyakki.tools: read"), "{s}");
    // all tools is no limit; the file and the limit are taken away when they are not in the slot any more
    *extras.borrow_mut() = Extras { limit: "all".into(), items: vec![], ..Default::default() };
    p.send("three").unwrap();
    assert_eq!(seen_items(&h)[2], "Form form: the app's own context");
    // an app that changes its own context later keeps the extras of the message
    *extras.borrow_mut() = Extras { limit: "none".into(), items: vec![], ..Default::default() };
    p.send("four").unwrap();
    p.set_context(&[ContextItem::new(ContextKind::Selection, "sel", "chosen")]).unwrap();
    p.send("five").unwrap();
    // the model was not shown the limit as data: the core reads it; the app's new context replaced the old one
    assert!(h.borrow().seen.last().unwrap().contains("Selection sel: chosen") && h.borrow().seen.last().unwrap().contains("iyakki.tools: none"));
}

#[test]
fn the_approval_mode_and_the_agent_switch_travel_as_reserved_words_and_only_when_the_person_chose_one() {
    assert_eq!((APPROVALS_ITEM, AGENT_ITEM), ("iyakki.approvals", "iyakki.agent"));
    let (mut p, h, extras) = with_extras();
    p.send("one").unwrap();
    assert!(!seen_items(&h)[0].contains("iyakki."), "the person has said nothing: nothing is sent");
    *extras.borrow_mut() = Extras { approvals: "session".into(), agent: "off".into(), ..Default::default() };
    p.send("two").unwrap();
    let s = &seen_items(&h)[1];
    assert!(s.contains("Other iyakki.approvals: session") && s.contains("Other iyakki.agent: off"), "{s}");
    // the same again is not sent twice; a new word is
    p.send("three").unwrap();
    assert_eq!(seen_items(&h)[2], *s, "the same words are still there and not sent again");
    *extras.borrow_mut() = Extras { approvals: "ask".into(), agent: "on".into(), ..Default::default() };
    p.send("four").unwrap();
    assert!(seen_items(&h)[3].contains("iyakki.approvals: ask") && seen_items(&h)[3].contains("iyakki.agent: on"));
}

struct Strict {
    inner: ScriptedAssistant,
    sent: Rc<RefCell<usize>>,
}

impl AssistantPort for Strict {
    fn open(&mut self, cfg: &SessionConfig) -> AssistResult<bool> {
        self.inner.open(cfg)
    }
    fn set_context(&mut self, ctx: &[ContextItem]) -> AssistResult<()> {
        if ctx.len() > 2 {
            return Err(AssistError::Refused("That is too much to send with one message.".into()));
        }
        self.inner.set_context(ctx)
    }
    fn send(&mut self, text: &str) -> AssistResult<()> {
        *self.sent.borrow_mut() += 1;
        self.inner.send(text)
    }
}

#[test]
fn when_the_core_refuses_the_context_the_message_does_not_go_and_the_next_one_tries_again() {
    let sent = Rc::new(RefCell::new(0));
    let extras: SharedExtras = Rc::default();
    let mut p = WithExtras::new(Box::new(Strict { inner: ScriptedAssistant::new(vec![Turn::say("ok")]), sent: sent.clone() }), extras.clone());
    p.open(&cfg()).unwrap();
    *extras.borrow_mut() = Extras { limit: "read".into(), items: vec![file_item("a.txt", "1"), file_item("b.txt", "2")], ..Default::default() };
    let e = p.send("too much").unwrap_err();
    assert_eq!(e.sentence(), "That is too much to send with one message.");
    assert_eq!(*sent.borrow(), 0, "the message did not go");
    // a smaller message goes, and the refusal left nothing half-applied
    *extras.borrow_mut() = Extras { limit: "read".into(), items: vec![], ..Default::default() };
    p.send("smaller").unwrap();
    assert_eq!(*sent.borrow(), 1);
}

#[test]
fn the_in_memory_desk_offers_only_what_it_was_told_keeps_a_switch_and_refuses_what_it_does_not_offer() {
    let d = MemChatDesk::new();
    let mut desk = d.clone();
    assert!(desk.offers().is_empty() && desk.voice().is_none());
    assert_eq!(desk.set_switch(SWITCH_DOCUMENTS, true).unwrap_err().sentence(), "This window cannot do that.");
    d.offer(&[SWITCH_DOCUMENTS]);
    assert_eq!(desk.offers(), [SWITCH_DOCUMENTS]);
    assert!(!desk.switch_on(SWITCH_DOCUMENTS));
    desk.set_switch(SWITCH_DOCUMENTS, true).unwrap();
    assert!(desk.switch_on(SWITCH_DOCUMENTS) && d.switches_on() == [SWITCH_DOCUMENTS]);
    desk.set_switch(SWITCH_DOCUMENTS, false).unwrap();
    assert!(!desk.switch_on(SWITCH_DOCUMENTS));
    d.refuse_switch(Some("Locked."));
    assert_eq!(desk.set_switch(SWITCH_DOCUMENTS, true).unwrap_err().sentence(), "Locked.");
    assert!(d.calls().iter().any(|c| c == "set_switch documents true"));
    // the made-up voice is handed out as the desk's voice and shared with the test
    let v = crate::voice::MemVoice::demo();
    d.set_voice(Some(v.clone()));
    desk.voice().unwrap().read_start("Hello there.", "local", 1.0, 0).unwrap();
    assert!(v.calls().iter().any(|c| c.starts_with("read_start")));
    // the date the host says it is
    d.set_now(77);
    assert_eq!(desk.now(), 77);
}

// F-SDK-7501 (written before the pass-through): the wrapper that adds the Chat's extras to the context hands the port's time left on, instead of the
// trait default that says nothing (which drew no countdown on a real core).
#[test]
fn the_wrapper_hands_the_time_left_of_a_waiting_card_on_to_the_port() {
    let (port, h) = SharedAssistant::new(vec![Turn::call("", "add", "{}"), Turn::say("a")]);
    let mut p = WithExtras::new(Box::new(port), Rc::default());
    p.open(&SessionConfig { tools: vec![crate::assistant::ToolSpec::new("add", "adds", "{\"type\":\"object\"}", true)], ..cfg() }).unwrap();
    p.send("one").unwrap();
    assert_eq!(p.approval_left("call-1"), None, "a port that says nothing says nothing");
    h.borrow_mut().approval_left = Some(123);
    assert_eq!(p.approval_left("call-1"), Some(123));
    assert_eq!(p.approval_left("other"), None);
}

/// Lane picdiag (2026-12-17, KI-34900, written before the code): the Chat tile's port is `WithExtras` around the core's port; a picture the view asks for must reach the inner
/// port (on the Lenovo, pack 1216h, `WithExtras` kept the trait default `NotOffered`, so the core was never asked and no audit line was written).
#[test]
fn a_picture_asked_of_the_chat_with_extras_reaches_the_inner_port() {
    let (mut p, handle, _extras) = with_extras();
    let path = "/var/lib/iyakki/assistant-work/admin/chat/dot.png";
    handle.borrow_mut().pictures.push((path.to_string(), PictureAnswer::Failed("the core answered".into())));
    assert_eq!(p.picture(path), PictureAnswer::Failed("the core answered".into()));
    assert_eq!(handle.borrow().picture_asks, vec![path.to_string()]);
}
