//! The Mobile view's parts end to end in one process (F-MOB-45, 46, 47): the AI IDE's phone app on the SDK host at 360 x 740 and
//! 740 x 360, its port the phone's side of a link, the lines carried by hand to the computer's side over the SDK's in-memory inbox.
//! No socket: what is proven is the framing, the scope checks on both ends, the audit, and the app's layout. Pictures are written only
//! when `IYAKKI_MOBILE_SHOTS` names an existing folder.
use iyakki_mobile_apps::ide::{IdePhoneApp, ID};
use iyakki_mobile_apps::remote::{Link, RemoteAgents, Shared, ASKING};
use iyakki_mobile_apps::scope::{needed, Scope, ScopeSet};
use iyakki_mobile_apps::serve::serve_agents;
use iyakki_mobile_apps::wire::{agents_body, agents_read, hits_body, hits_read, prefs_body, prefs_read, spaces_body, spaces_read, subtasks_body, subtasks_read, talk_body, talk_read, templates_body, templates_read, Answer, Call};
use iyakki_ui_sdk::agentinbox::{AgentList, AgentRun, AgentsPort, InboxPrefs, MemAgents, StartTemplate, Subtask, TalkHit, TalkLine};
use iyakki_ui_sdk::work::WorkError;
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::DisplayList;
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::work::WorkspaceRun;

fn run(id: &str, space: &str, title: &str, state: &str) -> AgentRun {
    AgentRun { id: id.into(), workspace: space.into(), folder: format!("/home/u/{space}"), title: title.into(), kind: "task".into(), state: state.into(), steps_done: 2, steps_total: 5, pct: 40, started: 900, last_activity: 990, agent: "coder".into(), ..AgentRun::default() }
}

/// A computer with three runs in two workspaces: one waits on an approval card, one works, one is done.
fn computer() -> MemAgents {
    let mut m = MemAgents::new();
    let mut waits = run("task-1", "shop", "Add the checkout page", "needs approval");
    waits.waits_for = "your answer".into();
    waits.card = Some(("card-7".into(), "run the tests".into()));
    let mut done = run("task-3", "blog", "Fix the feed", "succeeded");
    done.ended = 950;
    m.set(vec![waits, run("task-2", "shop", "Write\tthe \\ tests\nfor it", "running"), done], 1000);
    m.set_workspaces(vec![WorkspaceRun { session: "shop".into(), running: 1, waiting: 1, open: true, folder: "/home/u/shop".into(), ..WorkspaceRun::default() }, WorkspaceRun { session: "blog".into(), folder: "/home/u/blog".into(), ..WorkspaceRun::default() }]);
    m.set_talk("task-2", vec![TalkLine { who: "agent".into(), text: "I wrote three tests.".into() }]);
    m
}

/// Carry every waiting call to the computer and its answer back, until nothing waits. Gives the audit lines.
fn carry(link: &Shared, computer: &mut MemAgents, scopes: ScopeSet) -> Vec<String> {
    let mut audit = Vec::new();
    for _ in 0..8 {
        let out = link.borrow_mut().take_out();
        if out.is_empty() {
            break;
        }
        for line in out {
            let answer = serve_agents(computer, scopes, &line, &mut |a, d| audit.push(format!("{a} {d}")));
            link.borrow_mut().put(&answer);
        }
    }
    audit
}

fn phone(link: &Shared, w: u32, h: u32, text: f32) -> Host<IdePhoneApp> {
    let mut hst = Host::new(IdePhoneApp::new(Box::new(RemoteAgents::new(link.clone()))), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    hst.touch = true;
    hst.text_scale = text;
    hst.resize(w as f32, h as f32);
    hst
}

fn words(l: &DisplayList) -> String {
    l.texts().join("\n")
}

fn controls(l: &DisplayList) -> Vec<(String, Rect)> {
    l.unclipped_hits().into_iter().filter(|(_, h)| matches!(h.role, Role::Button | Role::Tab)).map(|(r, h)| (h.name, r)).collect()
}

#[test]
fn the_default_scopes_of_a_phone_read_and_write_to_agents_and_nothing_else() {
    let d = ScopeSet::phone_default();
    assert!(d.has(Scope::WorkRead) && d.has(Scope::WorkAnswer) && !d.has(Scope::WorkControl) && !d.has(Scope::WorkApprove));
    assert_eq!(d.text(), "work.read work.answer");
    assert_eq!(ScopeSet::parse("work.read work.answer"), d);
    assert_eq!(ScopeSet::parse("work.everything root WORK.READ"), ScopeSet::none(), "a word this version does not know gives nothing");
    assert_eq!(ScopeSet::parse(&ScopeSet::none().with(Scope::WorkApprove).text()), ScopeSet::none().with(Scope::WorkApprove));
    // which call needs which: reading is read, a message is answer, pause and stop are control, a card is approve; no other call exists
    assert_eq!((needed("agents.agents"), needed("agents.talk"), needed("agents.tell")), (Some(Scope::WorkRead), Some(Scope::WorkRead), Some(Scope::WorkAnswer)));
    assert_eq!((needed("agents.pause"), needed("agents.cancel"), needed("agents.answer")), (Some(Scope::WorkControl), Some(Scope::WorkControl), Some(Scope::WorkApprove)));
    assert_eq!((needed("files.read"), needed("agents.shell"), needed("")), (None, None, None));
}

#[test]
fn a_call_and_an_answer_survive_the_wire_with_tabs_line_breaks_and_backslashes_inside() {
    let c = Call { id: 7, name: "agents.tell".into(), args: vec!["task-2".into(), "line one\nline\ttwo \\ three".into()] };
    assert!(!c.line().contains('\n'), "a call is one line");
    assert_eq!(Call::parse(&c.line()).unwrap(), c);
    for bad in ["", "call", "call x agents.agents", "call 1 Agents.Agents", "tell 1 agents.agents", "call 1 agents.agents\nmore"] {
        assert!(Call::parse(bad).is_err(), "{bad:?} is not a call");
    }
    assert!(Call::parse(&format!("call 1 agents.tell\t{}", "x".repeat(20_000))).is_err(), "a call over the bound is refused");
    assert!(Call::parse(&format!("call 1 agents.tell{}", "\ta".repeat(9))).is_err());
    let no = Answer::no(7, "agents.tell", "scope", "This phone may not\twrite.");
    assert_eq!(Answer::parse(&no.text()).unwrap(), no);
    assert!(Answer::parse("hello").is_err());
    // the inbox's own types, field by field
    let mut m = computer();
    let list = m.agents().unwrap();
    assert_eq!(agents_read(&agents_body(&list)), list);
    assert_eq!(agents_read(&[]), AgentList::default());
    let spaces = m.workspaces().unwrap();
    assert_eq!(spaces_read(&spaces_body(&spaces)), spaces);
    let talk = vec![TalkLine { who: "you".into(), text: "do\tit\nnow".into() }];
    assert_eq!(talk_read(&talk_body(&talk)), talk);
    let prefs = InboxPrefs { pins: vec!["task-1".into()], snoozed: vec![("task-2".into(), 4000)], recents: vec!["shop".into(), "blog".into()] };
    assert_eq!(prefs_read(&prefs_body(&prefs)), prefs);
    assert_eq!(prefs_read(&prefs_body(&InboxPrefs::default())), InboxPrefs::default());
}

#[test]
fn the_computers_side_checks_the_devices_scope_before_the_port_and_audits_by_names_only() {
    let mut m = computer();
    let mut audit: Vec<String> = Vec::new();
    let ask = |m: &mut MemAgents, scopes: ScopeSet, line: &str, audit: &mut Vec<String>| Answer::parse(&serve_agents(m, scopes, line, &mut |a, d| audit.push(format!("{a} {d}")))).unwrap();
    let phone = ScopeSet::phone_default();
    // a device with nothing reads nothing
    let a = ask(&mut m, ScopeSet::none(), "call 1 agents.agents", &mut audit);
    assert_eq!(a.result.unwrap_err().0, "scope");
    // the default: reads and a message go through
    assert!(ask(&mut m, phone, "call 2 agents.agents", &mut audit).result.is_ok());
    let told = ask(&mut m, phone, "call 3 agents.tell\ttask-2\tthe secret plan is 12345", &mut audit);
    assert_eq!(told.result.unwrap(), ["Sent to task-2."]);
    assert_eq!(m.talk("task-2").unwrap().last().unwrap().text, "the secret plan is 12345");
    // the default does NOT pause, stop or answer a card, and the port was never touched
    for line in ["call 4 agents.pause\ttask-2", "call 5 agents.cancel\ttask-2", "call 6 agents.answer\ttask-1\tcard-7\tallow"] {
        let a = ask(&mut m, phone, line, &mut audit);
        assert_eq!(a.result.unwrap_err().0, "scope", "{line}");
    }
    let list = m.agents().unwrap();
    assert!(!list.runs[1].paused && list.runs[0].card.is_some(), "nothing changed on the computer");
    // with the person's permission for this device each goes through, and the port's own refusal comes back in its words
    let all = phone.with(Scope::WorkControl).with(Scope::WorkApprove);
    assert_eq!(ask(&mut m, all, "call 7 agents.pause\ttask-2", &mut audit).result.unwrap(), ["Paused task-2."]);
    assert_eq!(ask(&mut m, all, "call 8 agents.answer\ttask-1\tcard-7\tdeny", &mut audit).result.unwrap(), ["Denied for task-1."]);
    let again = ask(&mut m, all, "call 9 agents.answer\ttask-1\tcard-7\tallow", &mut audit);
    assert_eq!(again.result.unwrap_err(), ("refused".to_string(), "that approval is not waiting in this task".to_string()));
    // what does not exist, what is malformed, what has the wrong shape
    assert_eq!(ask(&mut m, all, "call 10 agents.shell\trm", &mut audit).result.unwrap_err().0, "unknown");
    assert_eq!(ask(&mut m, all, "nonsense", &mut audit).result.unwrap_err().0, "bad_request");
    assert_eq!(ask(&mut m, all, "call 11 agents.answer\ttask-1\tcard-7\tmaybe", &mut audit).result.unwrap_err().0, "bad_request");
    assert_eq!(ask(&mut m, all, "call 12 agents.tell\ttask-2", &mut audit).result.unwrap_err().0, "bad_request");
    assert_eq!(ask(&mut m, all, &format!("call 13 agents.tell\ttask-2\t{}", "x".repeat(9000)), &mut audit).result.unwrap_err().0, "bad_request");
    // the audit: every write and every scope refusal, by the call's name and the run; never the message, never the card's words
    let text = audit.join("\n");
    assert!(text.contains("mobile.call agents.tell task-2 done") && text.contains("mobile.call.refused agents.answer task-1 lacks work.approve") && text.contains("mobile.call agents.pause task-2 done"), "{text}");
    assert!(!text.contains("12345") && !text.contains("secret") && !text.contains("run the tests"), "{text}");
    assert!(!text.contains("agents.agents task") && audit.iter().filter(|l| l.contains("agents.agents")).count() == 1, "reads are not audited one by one, only the refused one: {text}");
}

#[test]
fn the_phones_ide_shows_the_computers_runs_after_one_round_trip_at_both_ways_up() {
    for (w, h) in [(360u32, 740u32), (740, 360)] {
        let mut m = computer();
        let link = Link::shared(ScopeSet::phone_default());
        let mut host = phone(&link, w, h, 1.0);
        // before the computer answered: it says it is asking, and exactly the reads it needs wait in the queue
        host.tick(0);
        let first = host.record();
        assert!(words(&first).contains(ASKING), "{w}x{h}: {}", words(&first));
        assert!(link.borrow().answered() == 0);
        carry(&link, &mut m, ScopeSet::phone_default());
        assert!(link.borrow().answered() >= 1);
        host.app.inbox().reload();
        carry(&link, &mut m, ScopeSet::phone_default());
        host.app.inbox().reload();
        let l = host.record();
        let shown = words(&l).replace('\n', " ");
        assert!(shown.contains("Add the checkout page") && shown.contains("shop"), "{w}x{h}: the computer's runs are on the phone: {shown}");
        assert!(!shown.contains(ASKING), "{w}x{h}: the asking sentence is gone once the computer answered: {shown}");
        assert_eq!(host.app.badge(), "1", "one run waits for the person");
        let all = controls(&l);
        assert!(!all.is_empty());
        for (name, r) in &all {
            assert!(r.x >= -0.01 && r.y >= -0.01 && r.x + r.w <= w as f32 + 0.01 && r.y + r.h <= h as f32 + 0.01, "{w}x{h}: {name} leaves the pane: {r:?}");
            assert!(r.w >= 43.9 && r.h >= 43.9, "{w}x{h}: {name} is too small for a finger: {r:?}");
        }
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                let apart = a.1.x + a.1.w <= b.1.x + 0.5 || b.1.x + b.1.w <= a.1.x + 0.5 || a.1.y + a.1.h <= b.1.y + 0.5 || b.1.y + b.1.h <= a.1.y + 0.5;
                assert!(apart, "{w}x{h}: {} and {} overlap: {:?} {:?}", a.0, b.0, a.1, b.1);
            }
        }
        if let Some(dir) = std::env::var_os("IYAKKI_MOBILE_SHOTS").map(std::path::PathBuf::from).filter(|d| d.is_dir()) {
            let mut g = iyakki_uikit::gfx::Gfx::new(w, h);
            g.clear(Look::default().theme.bg_top);
            {
                let mut c = iyakki_ui_sdk::raster::RasterCanvas::new(&mut g, iyakki_uikit::ui::R { x: 0.0, y: 0.0, w: w as f32, h: h as f32 }, 1.0);
                l.replay(&mut c);
            }
            g.save_png(&dir.join(format!("mobile-view-ide-inbox-{w}x{h}.png"))).expect("a picture is written");
        }
    }
}

#[test]
fn a_message_to_an_agent_reaches_the_computer_and_what_the_phone_may_not_do_is_said_at_once() {
    let mut m = computer();
    let link = Link::shared(ScopeSet::phone_default());
    let mut port = RemoteAgents::new(link.clone());
    // a write is queued and its outcome is the computer's own sentence
    assert_eq!(port.tell("task-2", "please add one more test").unwrap(), "Sent to the computer.");
    assert!(port.tell("task-2", "   ").is_err());
    let audit = carry(&link, &mut m, ScopeSet::phone_default());
    assert_eq!(link.borrow_mut().take_said(), ["Sent to task-2."]);
    assert_eq!(m.talk("task-2").unwrap().last().unwrap().text, "please add one more test");
    assert!(audit.iter().any(|l| l == "mobile.call agents.tell task-2 done"), "{audit:?}");
    // after the write the conversation was read again by itself
    assert_eq!(port.talk("task-2").unwrap().last().unwrap().text, "please add one more test");
    // what this phone may not do never leaves the phone
    link.borrow_mut().take_out();
    assert!(port.pause("task-2").unwrap_err().words().contains("may not pause"));
    assert!(port.answer("task-1", "card-7", true).unwrap_err().words().contains("approval cards"));
    assert!(link.borrow_mut().take_out().is_empty(), "nothing was sent");
    // a phone that claims more than the computer gave it is still refused there (the computer's check is the one that counts)
    let liar = Link::shared(ScopeSet::phone_default().with(Scope::WorkApprove));
    let mut port = RemoteAgents::new(liar.clone());
    assert_eq!(port.answer("task-1", "card-7", true).unwrap(), "Sent to the computer.");
    carry(&liar, &mut m, ScopeSet::phone_default());
    assert!(liar.borrow_mut().take_said()[0].contains("may not answer approval cards"));
    assert!(m.agents().unwrap().runs[0].card.is_some(), "the card still waits on the computer");
    // an answer nobody asked for, a damaged one and a dropped connection change nothing and break nothing
    liar.borrow_mut().put("ok 999 agents.agents\n0");
    liar.borrow_mut().put("garbage");
    liar.borrow_mut().dropped();
    assert!(liar.borrow_mut().take_out().is_empty());
}

fn subtasks() -> Vec<Subtask> {
    vec![
        Subtask { id: "s1".into(), title: "Write\tthe tests".into(), state: "working".into(), waits_for: String::new(), owner: "coder".into() },
        Subtask { id: "s2".into(), title: "Run them".into(), state: "waiting".into(), waits_for: "s1".into(), owner: "coder".into() },
    ]
}

fn starts() -> Vec<StartTemplate> {
    vec![StartTemplate { id: "t1".into(), workspace: "shop".into(), title: "Daily check".into(), goal: "run the\nsuite and say \\ what failed".into() }]
}

// F-MOB-48: the AI IDE's subtask level (F-IDE-150), the search of conversations (F-IDE-139) and the saved starts (F-IDE-141) ride the same
// scoped path: a read needs work.read, a message about a subtask needs work.answer; keeping or starting a saved start does not exist for a phone.
#[test]
fn the_subtask_level_the_search_and_the_saved_starts_ride_the_same_scoped_path() {
    // the bodies survive the wire with tabs, line breaks and backslashes inside
    assert_eq!(subtasks_read(&subtasks_body(&subtasks())), subtasks());
    assert_eq!(templates_read(&templates_body(&starts())), starts());
    let hits = vec![TalkHit { id: "task-2".into(), snippet: "I wrote\tthree tests.".into() }];
    assert_eq!(hits_read(&hits_body(&hits)), hits);
    // which call needs which
    assert_eq!((needed("agents.subtasks"), needed("agents.search_talk"), needed("agents.templates")), (Some(Scope::WorkRead), Some(Scope::WorkRead), Some(Scope::WorkRead)));
    assert_eq!(needed("agents.tell_subtask"), Some(Scope::WorkAnswer));
    assert_eq!((needed("agents.set_templates"), needed("agents.start_template")), (None, None), "a phone does not keep or start saved starts");

    let mut m = computer();
    m.set_subtasks("task-2", subtasks());
    m.set_templates(starts());
    let mut audit: Vec<String> = Vec::new();
    let ask = |m: &mut MemAgents, scopes: ScopeSet, line: &str, audit: &mut Vec<String>| Answer::parse(&serve_agents(m, scopes, line, &mut |a, d| audit.push(format!("{a} {d}")))).unwrap();
    let reader = ScopeSet::none().with(Scope::WorkRead);
    // a device with nothing gets nothing, and the port is not touched
    for line in ["call 1 agents.subtasks\ttask-2", "call 2 agents.search_talk\tthree", "call 3 agents.templates", "call 4 agents.tell_subtask\ttask-2\ts1\thello"] {
        assert_eq!(ask(&mut m, ScopeSet::none(), line, &mut audit).result.unwrap_err().0, "scope", "{line}");
    }
    // a device that only reads: the three reads, not the message
    assert_eq!(subtasks_read(&ask(&mut m, reader, "call 5 agents.subtasks\ttask-2", &mut audit).result.unwrap()), subtasks());
    assert_eq!(hits_read(&ask(&mut m, reader, "call 6 agents.search_talk\tthree tests", &mut audit).result.unwrap())[0].id, "task-2");
    assert_eq!(templates_read(&ask(&mut m, reader, "call 7 agents.templates", &mut audit).result.unwrap()), starts());
    assert_eq!(ask(&mut m, reader, "call 8 agents.tell_subtask\ttask-2\ts1\tthe secret is 12345", &mut audit).result.unwrap_err().0, "scope");
    assert!(m.log.iter().all(|l| !l.starts_with("tell_subtask")), "{:?}", m.log);
    // the default of a phone: the message goes through, and the port's own refusal comes back in its words
    let phone = ScopeSet::phone_default();
    assert_eq!(ask(&mut m, phone, "call 9 agents.tell_subtask\ttask-2\ts1\tthe secret is 12345", &mut audit).result.unwrap(), ["Sent to the agent that works task-2, about s1."]);
    assert!(m.log.contains(&"tell_subtask task-2 s1".to_string()));
    assert_eq!(ask(&mut m, phone, "call 10 agents.tell_subtask\ttask-2\tnope\thello", &mut audit).result.unwrap_err(), ("refused".to_string(), "no subtask nope in task-2".to_string()));
    // shapes and bounds
    assert_eq!(ask(&mut m, phone, "call 11 agents.subtasks", &mut audit).result.unwrap_err().0, "bad_request");
    assert_eq!(ask(&mut m, phone, "call 12 agents.tell_subtask\ttask-2\ts1", &mut audit).result.unwrap_err().0, "bad_request");
    assert_eq!(ask(&mut m, phone, &format!("call 13 agents.tell_subtask\ttask-2\ts1\t{}", "x".repeat(9000)), &mut audit).result.unwrap_err().0, "bad_request");
    assert_eq!(ask(&mut m, phone, &format!("call 14 agents.search_talk\t{}", "x".repeat(300)), &mut audit).result.unwrap_err().0, "bad_request");
    assert_eq!(ask(&mut m, phone, "call 15 agents.set_templates\tx", &mut audit).result.unwrap_err().0, "unknown");
    // a core that cannot search says so in the code a phone falls back on
    m.set_search_off();
    assert_eq!(ask(&mut m, phone, "call 16 agents.search_talk\tthree", &mut audit).result.unwrap_err().0, "unavailable");
    // the audit: the write and the scope refusals by names only; never the words written, never the words searched for
    let text = audit.join("\n");
    assert!(text.contains("mobile.call agents.tell_subtask task-2 done") && text.contains("mobile.call.refused agents.tell_subtask task-2 lacks work.answer"), "{text}");
    assert!(!text.contains("12345") && !text.contains("secret") && !text.contains("three"), "{text}");
}

#[test]
fn the_phones_port_asks_for_subtasks_search_and_saved_starts_and_never_waits() {
    let mut m = computer();
    m.set_subtasks("task-2", subtasks());
    m.set_templates(starts());
    let link = Link::shared(ScopeSet::phone_default());
    let mut p = RemoteAgents::new(link.clone());
    // before the computer answered: nothing yet, a search falls back on what the inbox has read, and each was asked once
    assert_eq!(p.subtasks("task-2").unwrap(), vec![]);
    assert_eq!(p.subtasks("task-2").unwrap(), vec![]);
    assert_eq!(p.templates().unwrap(), vec![]);
    assert_eq!(p.search_talk("three tests"), Err(WorkError::Unavailable));
    assert_eq!(p.search_talk("three tests"), Err(WorkError::Unavailable));
    let out = link.borrow().waiting_names();
    assert_eq!(out, ["agents.subtasks", "agents.templates", "agents.search_talk"]);
    carry(&link, &mut m, ScopeSet::phone_default());
    assert_eq!(p.subtasks("task-2").unwrap(), subtasks());
    assert_eq!(p.templates().unwrap(), starts());
    assert_eq!(p.search_talk("three tests").unwrap()[0].id, "task-2");
    // other words are another question: asked, and Unavailable until it is answered
    assert_eq!(p.search_talk("nothing like it"), Err(WorkError::Unavailable));
    carry(&link, &mut m, ScopeSet::phone_default());
    assert_eq!(p.search_talk("nothing like it").unwrap(), vec![]);
    // a message about a subtask: sent, the computer's sentence follows; an empty one is not sent; a phone that only reads is told at once
    assert_eq!(p.tell_subtask("task-2", "s1", "  "), Err(WorkError::Refused("write the message first".into())));
    assert_eq!(p.tell_subtask("task-2", "s1", "split it in two").unwrap(), "Sent to the computer.");
    carry(&link, &mut m, ScopeSet::phone_default());
    assert_eq!(link.borrow_mut().take_said(), ["Sent to the agent that works task-2, about s1."]);
    assert!(m.log.contains(&"tell_subtask task-2 s1".to_string()));
    let reader = Link::shared(ScopeSet::none().with(Scope::WorkRead));
    let mut r = RemoteAgents::new(reader.clone());
    assert_eq!(r.tell_subtask("task-2", "s1", "hello"), Err(WorkError::Refused(Scope::WorkAnswer.lacking().to_string())));
    assert!(reader.borrow_mut().take_out().is_empty(), "nothing was sent");
    // saved starts are read-only on a phone
    assert_eq!(p.set_templates(&starts()), Err(WorkError::Unavailable));
    assert_eq!(p.start_template("shop", "Daily check", "x", true), Err(WorkError::Unavailable));
}

// F-MOB-49: the Mobile view of one computer as the page holds it: frames out, input lines in, call lines out, answers in.
#[test]
fn the_page_view_draws_the_ide_under_the_top_bar_carries_calls_and_hands_back_what_it_cannot_do() {
    use iyakki_mobile_apps::view::PhoneView;
    let mut m = computer();
    let mut v = PhoneView::new("Mac mini\n", "work.read work.answer", 360.0, 740.0, 1.0);
    v.set_clock("14:05 evil");
    // the first frame: the bar with the computer's name, the clock and Back, and the inbox asking the computer
    let first = v.frame();
    assert!(first.starts_with("iyakki-display-list"), "{}", &first[..first.len().min(60)]);
    let l = DisplayList::parse(&first).unwrap();
    let w = words(&l);
    assert!(w.contains("Mac mini") && w.contains("14:05") && !w.contains("evil") && w.contains(ASKING), "{w}");
    assert!(controls(&l).iter().any(|(n, _)| n == "Back"), "{:?}", controls(&l));
    // the view asked which scopes the computer holds for this device, and drawing asked for the runs: the lines wait for the page
    let out = v.take_out();
    assert!(out[0].ends_with(" mobile.scopes") && out.iter().any(|l| l.contains("agents.agents")), "{out:?}");
    assert_eq!(Answer::parse(&serve_agents(&mut m, ScopeSet::none().with(Scope::WorkRead), "call 9 mobile.scopes", &mut |_, _| {})).unwrap().result.unwrap(), ["work.read"]);
    assert!(v.take_out().is_empty());
    assert_eq!(v.answered(), 0);
    let mut audit = Vec::new();
    for line in out {
        v.put(&serve_agents(&mut m, ScopeSet::phone_default(), &line, &mut |a, d| audit.push(format!("{a} {d}"))));
    }
    assert!(v.answered() >= 1);
    // the next frame has the computer's runs
    let l = DisplayList::parse(&v.input("tick 16").unwrap()).unwrap();
    let w = words(&l);
    assert!(w.contains("Add the checkout page") && !w.contains(ASKING), "{w}");
    // everything is inside the pane, also turned on its side
    for (pw, ph, text) in [(360.0, 740.0, 1.0), (740.0, 360.0, 1.0)] {
        let mut big = PhoneView::new("Mac mini", "work.read", pw, ph, text);
        let l = DisplayList::parse(&big.frame()).unwrap();
        for (name, r) in controls(&l) {
            assert!(r.x >= -0.5 && r.y >= -0.5 && r.x + r.w <= pw + 0.5 && r.y + r.h <= ph + 0.5, "{name} at {r:?} is outside {pw}x{ph} at text {text}");
        }
    }
    // Home on the bar is the computer's Remote screen; Back from the list leaves the view; the gear is the page's
    let tap = |v: &mut PhoneView, name: &str| {
        let l = DisplayList::parse(&v.frame()).unwrap();
        let (_, r) = controls(&l).into_iter().find(|(n, _)| n == name).unwrap_or_else(|| panic!("no control {name}"));
        let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        v.input(&format!("ptr 0 down {x} {y} 10")).unwrap();
        v.input(&format!("ptr 0 up {x} {y} 60")).unwrap();
    };
    tap(&mut v, "Home");
    assert_eq!(v.take_asked(), ["remote:"]);
    tap(&mut v, "Back");
    assert_eq!(v.take_asked(), ["app:leave"]);
    assert!(v.take_asked().is_empty());
    // a bad batch applies nothing and says why; a dropped session forgets what waits and keeps what is on the screen
    assert!(v.input("nonsense line").is_err());
    v.dropped();
    assert!(v.take_out().is_empty());
    assert!(words(&DisplayList::parse(&v.frame()).unwrap()).contains("Add the checkout page"));
    // a computer with no name, a pane and a text size out of range are held to the bounds
    let mut odd = PhoneView::new("  ", "work.everything", 1.0e9, 1.0e9, 99.0);
    assert!(words(&DisplayList::parse(&odd.frame()).unwrap()).contains("Computer"));
    assert!(DisplayList::parse(&PhoneView::new("x", "", f32::NAN, f32::NAN, f32::NAN).frame()).is_ok());
}

// F-MOB-49: the module's C-style interface, called as the page calls it (natively here; the built module is driven from node).
#[test]
fn the_modules_interface_opens_the_view_takes_input_hands_out_calls_and_takes_answers() {
    use iyakki_mobile_apps::ffi::*;
    fn give(text: &str) -> (*mut u8, usize) {
        let p = ma_alloc(text.len());
        // SAFETY: `p` is a block of `text.len()` bytes that was just made
        unsafe { std::ptr::copy_nonoverlapping(text.as_ptr(), p, text.len()) };
        (p, text.len())
    }
    fn result() -> String {
        // SAFETY: the module says where its last answer is and how long
        String::from_utf8(unsafe { std::slice::from_raw_parts(ma_result(), ma_result_len()) }.to_vec()).unwrap()
    }
    // before the view is open: an input is an error in words, nothing waits
    let (p, n) = give("tick 1");
    // SAFETY: a block of `ma_alloc`
    unsafe { ma_input(p, n) };
    assert!(result().starts_with("error "), "{}", result());
    assert_eq!((ma_take_out(), ma_take_asked(), ma_take_said(), ma_answered()), (0, 0, 0, 0));
    let (p, n) = give("Mac mini\nwork.read work.answer\n14:05");
    // SAFETY: a block of `ma_alloc`
    let len = unsafe { ma_open(p, n, 360.0, 740.0, 1.0) };
    // SAFETY: it came from `ma_alloc(n)`
    unsafe { ma_free(p, n) };
    let first = result();
    assert_eq!(len, first.len());
    assert!(first.starts_with("iyakki-display-list") && words(&DisplayList::parse(&first).unwrap()).contains("Mac mini"));
    // the calls that wait, one a line; the computer answers; the next frame shows its runs
    assert!(ma_take_out() > 0);
    let out = result();
    let mut m = computer();
    for line in out.lines() {
        let a = serve_agents(&mut m, ScopeSet::phone_default(), line, &mut |_, _| {});
        let (p, n) = give(&a);
        // SAFETY: a block of `ma_alloc`
        unsafe { ma_put(p, n) };
    }
    assert!(ma_answered() >= 1);
    let (p, n) = give("tick 16");
    // SAFETY: a block of `ma_alloc`
    unsafe { ma_input(p, n) };
    assert!(words(&DisplayList::parse(&result()).unwrap()).contains("Add the checkout page"));
    let (p, n) = give("15:00");
    // SAFETY: a block of `ma_alloc`
    unsafe { ma_clock(p, n) };
    assert!(words(&DisplayList::parse(&result()).unwrap()).contains("15:00"));
    ma_dropped();
    assert_eq!(ma_take_out(), 0);
}

// F-MOB-49: the phone learns from the computer what this device may do, so a control it may not use says so at once.
#[test]
fn the_link_takes_the_computers_word_on_the_devices_scopes() {
    let mut m = computer();
    // the page guessed everything; the computer holds read only for this device
    let link = Link::shared(ScopeSet::parse("work.read work.answer work.control work.approve"));
    link.borrow_mut().ask_scopes();
    link.borrow_mut().ask_scopes();
    assert_eq!(link.borrow().waiting_names(), ["mobile.scopes"]);
    let mut p = RemoteAgents::new(link.clone());
    carry(&link, &mut m, ScopeSet::none().with(Scope::WorkRead));
    assert_eq!(link.borrow().scopes(), ScopeSet::none().with(Scope::WorkRead));
    assert_eq!(p.tell("task-2", "hello"), Err(WorkError::Refused(Scope::WorkAnswer.lacking().to_string())));
    assert!(link.borrow_mut().take_out().is_empty(), "nothing was sent");
}
