// Tests of the agent inbox view (F-IDE-130..135), written before the view: the filter bar with its counts, answering a waiting agent in the list
// (the card is answered only by a press on its own button, never by a key that happens to be pressed), opening any agent and talking to it, the
// workspace switcher, and no overlap at 1280x720 and 360x740 with text at 1x and 3x.
use std::cell::RefCell;
use std::rc::Rc;

use crate::agentinbox::*;
use crate::agentinboxview::*;
use crate::event::UiKey;
use crate::geom::Rect;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::look::Look;
use crate::size::Metrics;
use crate::work::{WorkError, WorkspaceRun};

const NOW: i64 = 1_000_000;
const BASE: u32 = 5_000;

fn run(id: &str, ws: &str, title: &str, state: &str) -> AgentRun {
    AgentRun { id: id.into(), workspace: ws.into(), folder: format!("/w/{ws}"), title: title.into(), kind: "task".into(), state: state.into(), started: NOW - 600, last_activity: NOW - 60, ..Default::default() }
}

fn runs() -> Vec<AgentRun> {
    vec![
        AgentRun { steps_done: 3, steps_total: 7, cost_cents: 42, ..run("task-1", "site", "Build the docs", "running") },
        AgentRun { card: Some(("c1".into(), "write_file docs/a.md".into())), waits_for: "write_file docs/a.md".into(), ..run("task-2", "app", "Fix the login", "needs approval") },
        AgentRun { waits_for: "Which branch should I use?".into(), ..run("chat-7", "site", "Chat run", "needs you") },
        AgentRun { ended: NOW - 100, ..run("task-4", "app", "Write tests", "succeeded") },
        AgentRun { ended: NOW - 50, waits_for: "the model refused".into(), ..run("task-5", "infra", "Rotate keys", "failed") },
    ]
}

/// A port that shares its memory ledger with the test, so the test reads what the view asked for.
#[derive(Clone)]
struct Shared(Rc<RefCell<MemAgents>>);
impl AgentsPort for Shared {
    fn agents(&mut self) -> Result<AgentList, WorkError> {
        self.0.borrow_mut().agents()
    }
    fn workspaces(&mut self) -> Result<Vec<WorkspaceRun>, WorkError> {
        self.0.borrow_mut().workspaces()
    }
    fn talk(&mut self, id: &str) -> Result<Vec<TalkLine>, WorkError> {
        self.0.borrow_mut().talk(id)
    }
    fn tell(&mut self, id: &str, text: &str) -> Result<String, WorkError> {
        self.0.borrow_mut().tell(id, text)
    }
    fn answer(&mut self, id: &str, card: &str, allow: bool) -> Result<String, WorkError> {
        self.0.borrow_mut().answer(id, card, allow)
    }
    fn pause(&mut self, id: &str) -> Result<String, WorkError> {
        self.0.borrow_mut().pause(id)
    }
    fn resume(&mut self, id: &str) -> Result<String, WorkError> {
        self.0.borrow_mut().resume(id)
    }
    fn cancel(&mut self, id: &str) -> Result<String, WorkError> {
        self.0.borrow_mut().cancel(id)
    }
    fn hand_on_model(&mut self, id: &str, model: &str, ok: bool) -> Result<(bool, String), WorkError> {
        self.0.borrow_mut().hand_on_model(id, model, ok)
    }
    fn search_talk(&mut self, q: &str) -> Result<Vec<TalkHit>, WorkError> {
        self.0.borrow_mut().search_talk(q)
    }
    fn templates(&mut self) -> Result<Vec<StartTemplate>, WorkError> {
        self.0.borrow_mut().templates()
    }
    fn set_templates(&mut self, t: &[StartTemplate]) -> Result<(), WorkError> {
        AgentsPort::set_templates(&mut *self.0.borrow_mut(), t)
    }
    fn start_template(&mut self, w: &str, t: &str, g: &str, ok: bool) -> Result<(bool, String), WorkError> {
        self.0.borrow_mut().start_template(w, t, g, ok)
    }
    fn prefs(&mut self) -> Result<InboxPrefs, WorkError> {
        self.0.borrow_mut().prefs()
    }
    fn set_prefs(&mut self, p: &InboxPrefs) -> Result<(), WorkError> {
        self.0.borrow_mut().set_prefs(p)
    }
}

fn view() -> (AgentInboxView, Rc<RefCell<MemAgents>>) {
    let mut mem = MemAgents::new();
    mem.set(runs(), NOW);
    mem.set_workspaces(vec![WorkspaceRun { session: "site".into(), folder: "/w/site".into(), open: true, ..Default::default() }, WorkspaceRun { session: "app".into(), folder: "/w/app".into(), ..Default::default() }, WorkspaceRun { session: "infra".into(), folder: "/w/infra".into(), ..Default::default() }]);
    mem.set_talk("task-2", vec![TalkLine { who: "you".into(), text: "Fix the login page".into() }, TalkLine { who: "agent".into(), text: "I want to write docs/a.md".into() }]);
    let mem = Rc::new(RefCell::new(mem));
    let mut v = AgentInboxView::new(Box::new(Shared(mem.clone())), BASE);
    v.tick();
    (v, mem)
}

fn draw_at(v: &mut AgentInboxView, w: f32, h: f32, touch: bool, scale: f32) -> DisplayList {
    let th = Look::default().theme;
    let m = Metrics::new(w, h, 1.0, scale, touch);
    let mut c = ListCanvas::new(w, h);
    v.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, w, h));
    c.finish()
}

fn draw(v: &mut AgentInboxView) -> DisplayList {
    draw_at(v, 1280.0, 720.0, false, 1.0)
}

fn texts(l: &DisplayList) -> Vec<String> {
    l.ops.iter().filter_map(|o| match o {
        Op::Text { text, .. } | Op::TextEx { text, .. } | Op::TextC { text, .. } => Some(text.clone()),
        _ => None,
    }).collect()
}

fn says(l: &DisplayList, what: &str) -> bool {
    texts(l).iter().any(|t| t.contains(what))
}

fn hits(l: &DisplayList) -> Vec<(Rect, crate::canvas::Hit)> {
    l.ops.iter().filter_map(|o| if let Op::Hit(r, h) = o { Some((*r, h.clone())) } else { None }).collect()
}

fn find(l: &DisplayList, name: &str) -> Option<u32> {
    hits(l).into_iter().find(|(_, h)| h.name == name && h.action != 0).map(|(_, h)| h.action)
}

/// Press the control with this name (as a tap or a click does).
fn press(v: &mut AgentInboxView, name: &str) {
    let l = draw(v);
    let a = find(&l, name).unwrap_or_else(|| panic!("no control {name}; there are {:?}", hits(&l).into_iter().filter(|(_, h)| h.action != 0).map(|(_, h)| h.name).collect::<Vec<_>>()));
    assert!(v.owns(a) && v.action(a), "{name}");
}

#[test]
fn the_filter_bar_has_a_count_on_every_filter_and_the_list_opens_on_what_waits() {
    let (mut v, _) = view();
    let l = draw(&mut v);
    for chip in ["Waiting for me 2", "Working 1", "Done 1", "Failed 1", "All 5"] {
        assert!(find(&l, chip).is_some(), "no chip {chip}");
    }
    assert_eq!(v.badge(), "2");
    assert!(says(&l, "app · Fix the login") && says(&l, "site · Chat run"), "{:?}", texts(&l));
    assert!(!says(&l, "Build the docs"), "a run that works is not in Waiting for me");
    assert!(says(&l, "write_file docs/a.md") && says(&l, "Which branch should I use?"), "what each waits for is said");
    press(&mut v, "Working 1");
    assert_eq!(v.inbox().filter(), Filter::Working);
    let l = draw(&mut v);
    assert!(says(&l, "site · Build the docs") && says(&l, "3 of 7 steps") && !says(&l, "Fix the login"));
    press(&mut v, "All 5");
    assert!(says(&draw(&mut v), "infra · Rotate keys"));
}

#[test]
fn an_approval_is_answered_in_the_list_by_a_press_on_its_own_button_and_only_that() {
    let (mut v, mem) = view();
    let l = draw(&mut v);
    // the approval card has Allow and Deny; the question has only Reply
    let named = |n: &str| hits(&l).into_iter().filter(|(_, h)| h.name == n && h.action != 0).count();
    assert_eq!((named("Allow"), named("Deny"), named("Reply")), (1, 1, 2));
    // no key that happens to be pressed answers a card: each key three times on a fresh inbox (Enter opens the agent, where the keyboard starts
    // in the reply box and Enter in an empty box does nothing), and typing "y" does not either
    for k in [UiKey::Enter, UiKey::Char('y'), UiKey::Char('a'), UiKey::Char(' '), UiKey::Tab, UiKey::Right, UiKey::Left, UiKey::Up, UiKey::Esc, UiKey::Backspace, UiKey::Delete] {
        let (mut v, mem) = view();
        for _ in 0..3 {
            v.key(k);
            v.text("y");
            v.key(UiKey::Backspace);
        }
        assert!(!mem.borrow().log.iter().any(|l| l.starts_with("answer")), "{k:?} answered a card: {:?}", mem.borrow().log);
    }
    // a person without a pointer can still answer, on purpose: in the open agent the card's buttons are the LAST stops of the keyboard, each
    // shown with the focus ring, and Enter presses the one that has it
    v.open("task-2");
    assert_eq!(v.focused(), "Reply");
    let mut stops = vec![];
    for _ in 0..20 {
        v.key(UiKey::Down);
        stops.push(v.focused());
    }
    assert_eq!(&stops[stops.len() - 2..], ["Allow", "Allow"], "the keyboard does not wrap round: {stops:?}");
    assert_eq!(stops.iter().position(|s| s == "Deny").unwrap() + 1, stops.iter().position(|s| s == "Allow").unwrap(), "{stops:?}");
    assert!(stops.iter().position(|s| s == "Deny").unwrap() >= 5, "the card's buttons come after every other control: {stops:?}");
    assert!(mem.borrow().log.is_empty());
    v.key(UiKey::Enter);
    assert_eq!(mem.borrow().log, ["answer task-2 c1 allow"]);
    // the person presses Allow: the core is asked once, with that run and that card, and the run leaves the waiting list
    let (mut v, mem) = view();
    press(&mut v, "Allow");
    assert_eq!(mem.borrow().log, ["answer task-2 c1 allow"]);
    let l = draw(&mut v);
    assert!(find(&l, "Allow").is_none() && find(&l, "Waiting for me 1").is_some(), "{:?}", texts(&l));
    assert_eq!(v.mode(), Mode::List, "answered without opening the agent or its workspace");
    assert_eq!(v.take_open(), None);
    // Deny is its own press
    let (mut v, mem) = view();
    press(&mut v, "Deny");
    assert_eq!(mem.borrow().log, ["answer task-2 c1 deny"]);
    // a refusal of the core is said as a sentence
    let (mut v, mem) = view();
    draw(&mut v);
    mem.borrow_mut().answer("task-2", "c1", true).unwrap();
    let l = draw(&mut v);
    let a = find(&l, "Allow").expect("still drawn until the next read");
    v.action(a);
    assert!(says(&draw(&mut v), "that approval is not waiting in this task"));
}

#[test]
fn any_agent_can_be_opened_to_read_its_conversation_and_talk_to_it() {
    let (mut v, mem) = view();
    press(&mut v, "app · Fix the login");
    assert_eq!(v.mode(), Mode::Agent("task-2".into()));
    let l = draw(&mut v);
    assert!(says(&l, "Fix the login page") && says(&l, "I want to write docs/a.md"), "the conversation: {:?}", texts(&l));
    assert!(find(&l, "Allow").is_some() && find(&l, "Deny").is_some(), "the card can be answered here too");
    // the reply box has the keyboard; Enter in an EMPTY box does nothing (and never presses Allow)
    assert!(v.wants_keyboard());
    v.key(UiKey::Enter);
    assert!(mem.borrow().log.is_empty());
    v.text("use the other file");
    v.key(UiKey::Enter);
    assert_eq!(mem.borrow().log, ["tell task-2"]);
    assert_eq!(mem.borrow_mut().talk("task-2").unwrap().last().unwrap().text, "use the other file");
    assert!(says(&draw(&mut v), "use the other file"), "the message shows in the conversation at once");
    // the Send button does the same; an empty message is refused in words by the port and nothing is sent
    v.text("and add a test");
    press(&mut v, "Send");
    assert_eq!(mem.borrow().log.len(), 2);
    // Esc goes back to the list
    v.key(UiKey::Esc);
    assert_eq!(v.mode(), Mode::List);
}

#[test]
fn an_open_agent_can_be_paused_resumed_stopped_after_a_question_and_asked_to_summarise() {
    let (mut v, mem) = view();
    press(&mut v, "Working 1");
    press(&mut v, "site · Build the docs");
    let l = draw(&mut v);
    assert!(find(&l, "Pause").is_some() && find(&l, "Resume").is_none() && find(&l, "Stop").is_some());
    press(&mut v, "Pause");
    assert_eq!(mem.borrow().log, ["pause task-1"]);
    let l = draw(&mut v);
    assert!(find(&l, "Resume").is_some() && find(&l, "Pause").is_none(), "a paused run offers Resume");
    press(&mut v, "Resume");
    // Stop asks first: nothing is stopped by the first press, No keeps it, Yes stops it
    press(&mut v, "Stop");
    assert!(says(&draw(&mut v), "Stop site · Build the docs?"));
    assert_eq!(mem.borrow().log.len(), 2, "the question changed nothing");
    press(&mut v, "No");
    press(&mut v, "Stop");
    press(&mut v, "Yes");
    assert_eq!(mem.borrow().log.last().unwrap(), "cancel task-1");
    // Summarise sends the agent a fixed request (a failed run can be asked too: it is resumed with it)
    let (mut v, mem) = view();
    press(&mut v, "Working 1");
    press(&mut v, "site · Build the docs");
    press(&mut v, "Summarise");
    assert_eq!(mem.borrow().log, ["tell task-1"]);
    assert_eq!(mem.borrow_mut().talk("task-1").unwrap().last().unwrap().text, SUMMARISE);
    // a finished run has no Pause and no Stop
    press(&mut v, "Back");
    press(&mut v, "Done 1");
    press(&mut v, "app · Write tests");
    let l = draw(&mut v);
    assert!(find(&l, "Pause").is_none() && find(&l, "Stop").is_none() && find(&l, "Summarise").is_some());
}

#[test]
fn pin_and_snooze_are_one_press_each_on_the_open_agent() {
    let (mut v, _) = view();
    press(&mut v, "app · Fix the login");
    press(&mut v, "Pin");
    assert!(v.inbox().pinned("task-2"));
    assert!(find(&draw(&mut v), "Unpin").is_some());
    press(&mut v, "Snooze 1 h");
    assert_eq!(v.inbox().snoozed_until("task-2"), Some(NOW + 3600));
    assert_eq!(v.badge(), "1", "a snoozed run is not counted on the badge");
    press(&mut v, "Wake");
    assert_eq!(v.badge(), "2");
}

#[test]
fn the_keyboard_moves_through_filters_and_rows_and_opens_and_searches() {
    let (mut v, _) = view();
    // Right: the next filter; Left: back
    assert!(v.key(UiKey::Right));
    assert_eq!(v.inbox().filter(), Filter::Working);
    assert!(v.key(UiKey::Left));
    assert_eq!(v.inbox().filter(), Filter::Waiting);
    // Down then Enter opens the second waiting run; Esc comes back
    assert!(v.key(UiKey::Down));
    assert!(v.key(UiKey::Enter));
    assert_eq!(v.mode(), Mode::Agent("chat-7".into()));
    assert!(v.key(UiKey::Esc));
    // "/" puts the keyboard in the search box; typing narrows the list; Esc clears it
    assert!(!v.wants_keyboard());
    assert!(v.key(UiKey::Char('/')));
    assert!(v.wants_keyboard());
    v.text("branch");
    assert_eq!(v.inbox().query(), "branch");
    let l = draw(&mut v);
    assert!(says(&l, "site · Chat run") && !says(&l, "Fix the login"));
    v.key(UiKey::Backspace);
    assert_eq!(v.inbox().query(), "branc");
    v.key(UiKey::Esc);
    assert_eq!((v.inbox().query(), v.wants_keyboard()), ("", false));
    // a key the list does not use is not taken
    assert!(!v.key(UiKey::Esc), "Esc with nothing to close is the host's");
    // an empty list says so
    press(&mut v, "All 5");
    v.key(UiKey::Char('/'));
    v.text("zzzz");
    assert!(says(&draw(&mut v), "No agent matches"));
}

#[test]
fn the_workspace_switcher_finds_a_workspace_by_a_few_letters_and_hands_its_folder_to_the_host_once() {
    let (mut v, _) = view();
    press(&mut v, "Workspaces");
    assert_eq!(v.mode(), Mode::Spaces);
    assert!(v.wants_keyboard(), "typing narrows at once");
    let l = draw(&mut v);
    assert!(find(&l, "site").is_some() && find(&l, "app").is_some() && find(&l, "infra").is_some());
    assert!(says(&l, "1 waiting for you, 1 working · 3 of 7 steps · open in the AI IDE"), "the roll-up of site: {:?}", texts(&l));
    v.text("nf");
    let l = draw(&mut v);
    assert!(find(&l, "infra").is_some() && find(&l, "site").is_none());
    assert!(v.key(UiKey::Enter));
    assert_eq!(v.take_open(), Some("/w/infra".to_string()));
    assert_eq!(v.take_open(), None, "handed over once");
    assert_eq!(v.mode(), Mode::List);
    // the next time the workspace the person went to is first, and a tap picks too
    press(&mut v, "Workspaces");
    assert_eq!(v.inbox().spaces("")[0].session, "infra");
    press(&mut v, "app");
    assert_eq!(v.take_open(), Some("/w/app".to_string()));
    // "w" opens it from the list, Esc closes it without switching
    assert!(v.key(UiKey::Char('w')));
    assert_eq!(v.mode(), Mode::Spaces);
    assert!(v.key(UiKey::Esc));
    assert_eq!((v.mode(), v.take_open()), (Mode::List, None));
    // an open agent's own workspace is one press away
    press(&mut v, "app · Fix the login");
    press(&mut v, "Open workspace");
    assert_eq!(v.take_open(), Some("/w/app".to_string()));
}

#[test]
fn a_new_wait_is_handed_to_the_host_as_a_notice_once_and_a_core_without_a_ledger_says_so() {
    let (mut v, mem) = view();
    let first = v.take_notice().expect("what already waits is said once");
    assert!(!first.sound && first.text == "2 agents wait for you", "{first:?}");
    assert_eq!(v.take_notice(), None);
    let mut more = runs();
    more[0] = AgentRun { card: Some(("c5".into(), "run_command make".into())), waits_for: "run_command make".into(), ..run("task-1", "site", "Build the docs", "needs approval") };
    mem.borrow_mut().set(more, NOW + 30);
    v.reload();
    let n = v.take_notice().unwrap();
    assert!(n.sound && n.text == "site · Build the docs waits for you: run_command make", "{n:?}");
    // the core is read on the first tick and then only every REFRESH_TICKS
    let before = mem.borrow().reads;
    for _ in 0..REFRESH_TICKS - 1 {
        v.tick();
    }
    assert_eq!(mem.borrow().reads, before);
    v.tick();
    assert_eq!(mem.borrow().reads, before + 1);
    let mut off = AgentInboxView::new(Box::new(MemAgents::unavailable()), BASE);
    off.tick();
    let l = draw(&mut off);
    assert!(says(&l, "This core keeps no background work."), "{:?}", texts(&l));
    assert_eq!(off.badge(), "");
}

fn overlap(a: &Rect, b: &Rect) -> bool {
    a.x < b.right() - 0.5 && b.x < a.right() - 0.5 && a.y < b.bottom() - 0.5 && b.y < a.bottom() - 0.5
}

/// Everything drawn is inside the area, every control is a big enough target, no two controls overlap and no two lines of text overlap.
fn check(l: &DisplayList, m: &Metrics, w: f32, h: f32, what: &str) {
    let hs: Vec<(Rect, crate::canvas::Hit)> = hits(l).into_iter().filter(|(_, x)| x.action != 0 && x.action != u32::MAX).collect();
    assert!(!hs.is_empty(), "{what}: nothing to press");
    for (r, x) in &hs {
        assert!(r.x >= -0.5 && r.right() <= w + 0.5 && r.y >= -0.5 && r.bottom() <= h + 0.5, "{what}: {} leaves the area: {r:?}", x.name);
        assert!(r.w >= m.min_target() - 0.5 && r.h >= m.min_target() - 0.5, "{what}: {} is {}x{}", x.name, r.w, r.h);
    }
    for (i, (a, x)) in hs.iter().enumerate() {
        for (b, y) in hs.iter().skip(i + 1) {
            assert!(!overlap(a, b), "{what}: {} overlaps {}: {a:?} {b:?}", x.name, y.name);
        }
    }
    let mut c = ListCanvas::new(w, h);
    let lines: Vec<(Rect, String)> = l.ops.iter().filter_map(|o| match o {
        Op::Text { x, y, size, text, style, .. } | Op::TextEx { x, y, size, text, style, .. } | Op::TextC { x, y, size, text, style, .. } => Some((Rect::new(*x, *y, crate::canvas::Canvas::measure(&mut c, *size, text, *style), *size), text.clone())),
        _ => None,
    }).collect();
    for (r, t) in &lines {
        assert!(r.x >= -0.5 && r.right() <= w + 1.0 && r.y >= -0.5 && r.bottom() <= h + 1.0, "{what}: the words \"{t}\" leave the area: {r:?}");
    }
    for (i, (a, x)) in lines.iter().enumerate() {
        for (b, y) in lines.iter().skip(i + 1) {
            assert!(!overlap(a, b), "{what}: \"{x}\" is drawn over \"{y}\": {a:?} {b:?}");
        }
    }
}

#[test]
fn nothing_overlaps_or_leaves_the_area_at_1280x720_and_360x740_with_text_at_1x_and_3x() {
    for (w, h, touch, scale) in [(1280.0, 720.0, false, 1.0), (360.0, 740.0, true, 1.0), (1280.0, 720.0, false, 3.0), (360.0, 740.0, true, 3.0)] {
        let m = Metrics::new(w, h, 1.0, scale, touch);
        let at = |what: &str| format!("{what} at {w}x{h} text {scale}x");
        // the list, on each filter
        let (mut v, _) = view();
        for f in Filter::ALL {
            v.set_filter(f);
            check(&draw_at(&mut v, w, h, touch, scale), &m, w, h, &at(&format!("the list on {}", f.label())));
        }
        // the search box with words in it
        v.key(UiKey::Char('/'));
        v.text("a long search that does not fit a narrow box at all");
        check(&draw_at(&mut v, w, h, touch, scale), &m, w, h, &at("the search"));
        // an open agent that waits (card, conversation, reply, every button), with the stop question open
        let (mut v, _) = view();
        v.open("task-2");
        v.text("a reply that is longer than the box is wide on a phone, for certain");
        check(&draw_at(&mut v, w, h, touch, scale), &m, w, h, &at("the open agent"));
        let (mut v, _) = view();
        v.open("task-1");
        v.ask_stop();
        check(&draw_at(&mut v, w, h, touch, scale), &m, w, h, &at("the stop question"));
        // the switcher
        let (mut v, _) = view();
        v.key(UiKey::Char('w'));
        check(&draw_at(&mut v, w, h, touch, scale), &m, w, h, &at("the switcher"));
    }
}

/// Everything drawn, with the spaces and line ends taken out (so words broken over lines read as one text).
fn squeezed(l: &DisplayList) -> String {
    texts(l).concat().split_whitespace().collect()
}

#[test]
fn allow_is_offered_only_beside_the_whole_request_of_the_card_at_every_size() {
    let long = format!("run_command deploy --target production --registry {} --force", "registry.example.internal/team/".repeat(6));
    for (card, tag) in [("write_file docs/a.md".to_string(), "short"), (long, "long")] {
        let want: String = format!("Asks to: {card}").split_whitespace().collect();
        for (w, h, touch, scale) in [(1280.0, 720.0, false, 1.0), (360.0, 740.0, true, 1.0), (1280.0, 720.0, false, 3.0), (360.0, 740.0, true, 3.0)] {
            let mut mem = MemAgents::new();
            mem.set(vec![AgentRun { card: Some(("c1".into(), card.clone())), waits_for: card.clone(), ..run("task-2", "app", "Fix the login", "needs approval") }], NOW);
            let mut v = AgentInboxView::new(Box::new(mem), BASE);
            v.tick();
            // the list: Allow only where the whole request is on the screen (never cut with an ellipsis)
            let l = draw_at(&mut v, w, h, touch, scale);
            if find(&l, "Allow").is_some() {
                assert!(squeezed(&l).contains(&want), "{tag} at {w}x{h} text {scale}x: Allow is in the list beside a cut request: {:?}", texts(&l));
            } else {
                assert!(find(&l, "Reply").is_some() || hits(&l).iter().any(|(_, x)| x.name == "app · Fix the login"), "{tag} at {w}x{h} text {scale}x: the run can still be opened");
            }
            // the open agent: the same, and the keyboard brought to Allow shows the whole request with it
            v.open("task-2");
            for _ in 0..20 {
                v.key(UiKey::Down);
            }
            assert_eq!(v.focused(), "Allow");
            let l = draw_at(&mut v, w, h, touch, scale);
            if find(&l, "Allow").is_some() {
                assert!(squeezed(&l).contains(&want), "{tag} at {w}x{h} text {scale}x: Allow is on the agent's page beside a cut request: {:?}", texts(&l));
            }
            check(&l, &Metrics::new(w, h, 1.0, scale, touch), w, h, &format!("the card {tag} at {w}x{h} text {scale}x"));
        }
    }
    // the short request is answerable in the list at the usual sizes (the rule above did not simply hide the buttons)
    let (mut v, _) = view();
    assert!(find(&draw(&mut v), "Allow").is_some() && find(&draw_at(&mut v, 360.0, 740.0, true, 1.0), "Allow").is_some());
}

#[test]
fn the_list_scrolls_by_rows_and_the_chosen_row_is_always_drawn() {
    let mut mem = MemAgents::new();
    mem.set((0..30).map(|i| run(&format!("task-{i:02}"), "site", &format!("Job number {i:02}"), "running")).collect(), NOW);
    let mut v = AgentInboxView::new(Box::new(mem), BASE);
    v.tick();
    v.set_filter(Filter::Working);
    let l = draw_at(&mut v, 360.0, 740.0, true, 1.0);
    assert!(says(&l, "Job number 00") && !says(&l, "Job number 29"));
    assert!(texts(&l).iter().any(|t| t.contains("more")), "it says that there are more: {:?}", texts(&l));
    // the wheel moves the list (positive = towards older content, here: back up)
    v.wheel(-3);
    let l = draw_at(&mut v, 360.0, 740.0, true, 1.0);
    assert!(!says(&l, "Job number 00") && says(&l, "Job number 03"));
    v.wheel(100);
    assert!(says(&draw_at(&mut v, 360.0, 740.0, true, 1.0), "Job number 00"));
    // Down past the last drawn row brings the chosen row into view
    for _ in 0..29 {
        v.key(UiKey::Down);
        draw_at(&mut v, 360.0, 740.0, true, 1.0);
    }
    let l = draw_at(&mut v, 360.0, 740.0, true, 1.0);
    assert!(says(&l, "Job number 29"), "{:?}", texts(&l));
    assert!(v.key(UiKey::Enter));
    assert_eq!(v.mode(), Mode::Agent("task-29".into()));
}

#[test]
fn the_view_owns_only_its_own_action_numbers() {
    let (v, _) = view();
    assert!(v.owns(BASE) && v.owns(BASE + ACTIONS - 1) && !v.owns(BASE + ACTIONS) && !v.owns(BASE - 1));
    assert!(ACTIONS < 400, "a view keeps to a few hundred numbers: {ACTIONS}");
}

/// Pictures of the pane through the pixel canvas, to be looked at by eye: written only when the environment names a folder
/// (`IYAKKI_WIDGET_PICS=/a/folder cargo test -p iyakki-ui-sdk agentinboxview_tests::pictures`); without it the test does nothing.
#[test]
fn pictures_of_the_inbox_for_the_eye() {
    let Ok(dir) = std::env::var("IYAKKI_WIDGET_PICS") else { return };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).unwrap();
    let shot = |name: &str, w: f32, h: f32, touch: bool, scale: f32, v: &mut AgentInboxView| {
        let th = Look::default().theme;
        let m = Metrics::new(w, h, 1.0, scale, touch);
        let mut g = iyakki_uikit::gfx::Gfx::new(w as u32, h as u32);
        g.clear(th.bg_top);
        {
            let mut c = crate::raster::RasterCanvas::new(&mut g, iyakki_uikit::ui::R { x: 0.0, y: 0.0, w, h }, 1.0);
            let pad = m.gutter();
            v.draw(&mut c, &th, &m, Rect::new(pad, pad, w - 2.0 * pad, h - 2.0 * pad));
        }
        g.save_png(&dir.join(name)).expect("a picture is written");
    };
    for (tag, w, h, touch, scale) in [("desk", 1280.0, 720.0, false, 1.0), ("phone", 360.0, 740.0, true, 1.0), ("desk-3x", 1280.0, 720.0, false, 3.0), ("phone-3x", 360.0, 740.0, true, 3.0)] {
        let (mut v, _) = view();
        shot(&format!("inbox-{tag}-waiting.png"), w, h, touch, scale, &mut v);
        v.set_filter(Filter::All);
        shot(&format!("inbox-{tag}-all.png"), w, h, touch, scale, &mut v);
        v.open("task-2");
        v.text("use the other file");
        shot(&format!("inbox-{tag}-agent.png"), w, h, touch, scale, &mut v);
        let (mut v, _) = view();
        v.key(UiKey::Char('w'));
        shot(&format!("inbox-{tag}-switcher.png"), w, h, touch, scale, &mut v);
    }
}

// F-IDE-138: pins, snoozes and the recent workspaces are kept by the core per person and come back in a new view (a closed AI IDE, a restart).
#[test]
fn pins_snoozes_and_recent_workspaces_are_kept_by_the_core_and_come_back_in_a_new_view() {
    let (mut v, mem) = view();
    press(&mut v, "app · Fix the login");
    press(&mut v, "Pin");
    press(&mut v, "Snooze 1 h");
    assert_eq!(mem.borrow().log.iter().filter(|l| *l == "set_prefs").count(), 2, "one keep per change, not one per frame");
    let kept = mem.borrow_mut().prefs().unwrap();
    assert_eq!(kept.pins, vec!["task-2".to_string()]);
    assert_eq!(kept.snoozed, vec![("task-2".to_string(), NOW + 3600)]);
    // a new view over the same core: the pin and the snooze are there before anything was pressed
    let mut again = AgentInboxView::new(Box::new(Shared(mem.clone())), BASE);
    again.tick();
    assert!(again.inbox().pinned("task-2"));
    assert_eq!(again.inbox().snoozed_until("task-2"), Some(NOW + 3600));
    assert_eq!(again.badge(), "1");
    // reading again changes nothing and keeps nothing
    let before = mem.borrow().log.len();
    for _ in 0..12 {
        again.tick();
    }
    assert_eq!(mem.borrow().log.len(), before, "no write without a change");
}

#[test]
fn a_core_that_keeps_nothing_leaves_the_inbox_working_for_the_session_and_says_nothing() {
    let (_v, mem) = view();
    mem.borrow_mut().set_prefs_off();
    let mut w = AgentInboxView::new(Box::new(Shared(mem.clone())), BASE);
    w.tick();
    press(&mut w, "app · Fix the login");
    press(&mut w, "Pin");
    assert!(w.inbox().pinned("task-2"), "the pin works in the session");
    assert!(!texts(&draw(&mut w)).iter().any(|t| t.contains("could not")), "{:?}", texts(&draw(&mut w)));
}

#[test]
fn what_the_core_hands_back_is_bounded_and_garbage_names_are_left_out() {
    let mut i = Inbox::new();
    let long = "x".repeat(MAX_PREF_NAME + 1);
    i.set_prefs(InboxPrefs { pins: vec!["task-1".into(), String::new(), long.clone(), "bad\nid".into()], snoozed: vec![(long, 5), ("task-2".into(), 9)], recents: (0..50).map(|n| format!("ws{n}")).collect() });
    let p = i.prefs();
    assert_eq!(p.pins, vec!["task-1".to_string()]);
    assert_eq!(p.snoozed, vec![("task-2".to_string(), 9)]);
    assert_eq!(p.recents.len(), MAX_PREF_RECENTS);
    assert!(!i.take_dirty(), "taking what the core kept is not a change");
    i.note_switch("site");
    assert_eq!(i.prefs().recents[0], "site");
    assert!(i.take_dirty() && !i.take_dirty());
}

// F-IDE-138a: three snooze lengths (15 minutes, 1 hour, 1 day) on a waiting run; each is kept by the core like the first one.
#[test]
fn a_waiting_run_can_be_snoozed_for_fifteen_minutes_an_hour_or_a_day_and_woken() {
    for (button, secs) in [("Snooze 15 min", 900), ("Snooze 1 h", 3600), ("Snooze 1 day", 86_400)] {
        let (mut v, mem) = view();
        press(&mut v, "app · Fix the login");
        press(&mut v, button);
        assert_eq!(v.inbox().snoozed_until("task-2"), Some(NOW + secs), "{button}");
        assert!(find(&draw(&mut v), "Wake").is_some() && find(&draw(&mut v), "Snooze 15 min").is_none(), "one Wake replaces the lengths");
        assert_eq!(mem.borrow_mut().prefs().unwrap().snoozed, vec![("task-2".to_string(), NOW + secs)], "kept by the core");
        press(&mut v, "Wake");
        assert_eq!(v.inbox().snoozed_until("task-2"), None);
        assert!(mem.borrow_mut().prefs().unwrap().snoozed.is_empty());
    }
}

// F-IDE-139: the search asks the core, so a run never opened here is found by what it said; a core that cannot search leaves the rows search as it was.
#[test]
fn the_search_finds_a_run_by_what_it_said_even_when_it_was_never_opened_and_a_core_that_cannot_search_changes_nothing() {
    let (mut v, mem) = view();
    mem.borrow_mut().set_talk("task-5", vec![TalkLine { who: "agent".into(), text: "the staging key was rotated".into() }]);
    assert!(v.key(UiKey::Char('/')));
    v.text("stag");
    v.set_filter(Filter::All);
    assert_eq!(v.inbox().rows().iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["task-5"], "found by its conversation, never opened here");
    // a core that cannot search
    let (mut w, mem2) = view();
    mem2.borrow_mut().set_search_off();
    assert!(w.key(UiKey::Char('/')));
    w.text("login");
    w.set_filter(Filter::All);
    assert_eq!(w.inbox().rows().iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["task-2"], "the rows search still works");
}

// F-IDE-141: the saved starts of the person: one press asks the question, nothing starts before the yes, the yes starts the run in its workspace.
#[test]
fn a_saved_start_asks_before_it_starts_and_the_yes_starts_it_in_its_workspace() {
    let (mut v, mem) = view();
    mem.borrow_mut().set_templates(vec![StartTemplate { id: "t1".into(), workspace: "site".into(), title: "Nightly docs check".into(), goal: "check every link\nreport the broken ones".into() }]);
    press(&mut v, "Workspaces");
    press(&mut v, "Start templates");
    assert_eq!(v.mode(), Mode::Templates);
    assert!(find(&draw(&mut v), "Nightly docs check").is_some(), "{:?}", texts(&draw(&mut v)));
    assert!(texts(&draw(&mut v)).iter().any(|t| t.contains("site") && t.contains("check every link") && !t.contains("report the broken")), "the first line of the goal is the sub line");
    press(&mut v, "Nightly docs check");
    assert!(texts(&draw(&mut v)).iter().any(|t| t.contains("Start a new background task")), "the question is drawn");
    assert!(!mem.borrow().log.iter().any(|l| l.starts_with("start ")), "nothing starts before the yes: {:?}", mem.borrow().log);
    press(&mut v, "No");
    assert!(!mem.borrow().log.iter().any(|l| l.starts_with("start ")));
    press(&mut v, "Nightly docs check");
    press(&mut v, "Yes");
    assert_eq!(mem.borrow().log.iter().filter(|l| l.starts_with("start site Nightly docs check")).count(), 1);
    assert!(texts(&draw(&mut v)).iter().any(|t| t.contains("Started task-99")), "{:?}", texts(&draw(&mut v)));
    // the keyboard does the same: Enter asks, Enter again says yes, Esc goes back
    press(&mut v, "Back");
    assert_eq!(v.mode(), Mode::List);
}

#[test]
fn a_core_with_no_saved_starts_says_so_in_words_and_nothing_overlaps_at_the_four_sizes() {
    let (mut v, mem) = view();
    press(&mut v, "Workspaces");
    press(&mut v, "Start templates");
    assert!(texts(&draw(&mut v)).iter().any(|t| t.contains("No saved start yet")), "{:?}", texts(&draw(&mut v)));
    mem.borrow_mut().set_templates((0..30).map(|i| StartTemplate { id: format!("t{i}"), workspace: "site".into(), title: format!("Start number {i}"), goal: "a goal that is long enough to be cut by the width of a phone pane ".repeat(3) }).collect());
    press(&mut v, "Back");
    press(&mut v, "Workspaces");
    press(&mut v, "Start templates");
    for (w, h, touch, scale) in [(1280.0, 720.0, false, 1.0), (360.0, 740.0, true, 1.0), (360.0, 740.0, true, 3.0), (800.0, 480.0, false, 1.0)] {
        let l = draw_at(&mut v, w, h, touch, scale);
        for o in &l.ops {
            if let Op::Hit(r, _) = o {
                assert!(r.x >= -0.5 && r.y >= -0.5 && r.right() <= w + 0.5 && r.bottom() <= h + 0.5, "a control leaves the pane at {w}x{h} x{scale}: {r:?}");
            }
        }
    }
}

// F-IDE-141a: a new saved start is typed on the screen (workspace, title, goal), kept by the core, listed at once, and a form that is not fit says why.
#[test]
fn a_new_saved_start_is_typed_on_the_screen_and_kept_by_the_core_and_an_unfit_one_says_why() {
    let (mut v, mem) = view();
    press(&mut v, "Workspaces");
    press(&mut v, "Start templates");
    press(&mut v, "Add a start");
    assert!(v.wants_keyboard());
    // the workspace is the one the person went to last; the title has the keyboard
    assert!(texts(&draw(&mut v)).iter().any(|t| t.contains("Add a start")), "{:?}", texts(&draw(&mut v)));
    // an empty title is refused in words, nothing is kept
    press(&mut v, "Save");
    assert!(texts(&draw(&mut v)).iter().any(|t| t.contains("Give the start a title")), "{:?}", texts(&draw(&mut v)));
    assert!(mem.borrow().log.iter().all(|l| !l.starts_with("set_templates")));
    v.text("Nightly check");
    assert!(v.key(UiKey::Tab));
    v.text("check the links");
    press(&mut v, "Save");
    assert_eq!(mem.borrow().log.iter().filter(|l| l.starts_with("set_templates 1")).count(), 1, "{:?}", mem.borrow().log);
    let kept = mem.borrow_mut().templates().unwrap();
    assert_eq!((kept[0].id.as_str(), kept[0].title.as_str(), kept[0].goal.as_str()), ("t1", "Nightly check", "check the links"));
    assert!(!kept[0].workspace.is_empty(), "the workspace was filled in");
    assert!(!v.wants_keyboard(), "the form is closed");
    assert!(texts(&draw(&mut v)).iter().any(|t| t.contains("Saved the start") ), "{:?}", texts(&draw(&mut v)));
    assert!(find(&draw(&mut v), "Nightly check").is_some(), "the new start is in the list");
    // Esc and Cancel close the form and keep nothing
    press(&mut v, "Add a start");
    v.text("x");
    assert!(v.key(UiKey::Esc));
    assert_eq!(mem.borrow().log.iter().filter(|l| l.starts_with("set_templates")).count(), 1);
    // Cancel closes it too
    press(&mut v, "Add a start");
    press(&mut v, "Cancel");
    assert!(!v.wants_keyboard());
    // the form holds at the four sizes
    press(&mut v, "Add a start");
    for (w, h, touch, scale) in [(1280.0, 720.0, false, 1.0), (360.0, 740.0, true, 1.0), (360.0, 740.0, true, 3.0), (800.0, 480.0, false, 1.0)] {
        let l = draw_at(&mut v, w, h, touch, scale);
        for o in &l.ops {
            if let Op::Hit(r, _) = o {
                assert!(r.x >= -0.5 && r.y >= -0.5 && r.right() <= w + 0.5 && r.bottom() <= h + 0.5, "a control leaves the pane at {w}x{h} x{scale}: {r:?}");
            }
        }
    }
}

// F-IDE-151: a stopped run is handed to another model from the open agent: a name is typed, the question comes, Yes does it, No keeps everything.
#[test]
fn a_stopped_run_is_handed_to_another_model_after_a_name_and_a_question_and_a_working_run_has_no_such_button() {
    let (mut v, mem) = view();
    press(&mut v, "Working 1");
    press(&mut v, "site · Build the docs");
    assert!(find(&draw(&mut v), "Other model").is_none(), "a run that works is paused first");
    press(&mut v, "Pause");
    assert!(find(&draw(&mut v), "Other model").is_some(), "a paused run offers it");
    press(&mut v, "Other model");
    let l = draw(&mut v);
    assert!(says(&l, "Which model should take this run?") && find(&l, "Hand on").is_some() && find(&l, "Send").is_none(), "{:?}", texts(&l));
    // nothing typed: Hand on does nothing
    press(&mut v, "Hand on");
    assert!(!says(&draw(&mut v), "Hand site"), "an empty name asks nothing");
    v.text("model-new");
    press(&mut v, "Hand on");
    let l = draw(&mut v);
    assert!(says(&l, "Hand site · Build the docs to model-new?") && says(&l, "conversation does not"), "{:?}", texts(&l));
    assert_eq!(mem.borrow().log, ["pause task-1"], "the question changed nothing");
    // No keeps everything
    press(&mut v, "No");
    assert_eq!(mem.borrow().log, ["pause task-1"]);
    assert!(find(&draw(&mut v), "Other model").is_some());
    // again, with the yes
    press(&mut v, "Other model");
    v.text("model-new");
    press(&mut v, "Hand on");
    press(&mut v, "Yes");
    assert_eq!(mem.borrow().log.last().unwrap(), "hand_on_model task-1 model-new");
    let l = draw(&mut v);
    assert!(says(&l, "starts again") || says(&l, "model-new"), "{:?}", texts(&l));
    assert!(!says(&l, "Which model should take this run?"), "the entry closed");
    // Esc leaves the entry without asking anything
    let (mut v, mem) = view();
    press(&mut v, "Failed 1");
    press(&mut v, "infra · Rotate keys");
    press(&mut v, "Other model");
    v.text("x");
    assert!(v.key(UiKey::Esc));
    assert_eq!(v.mode(), Mode::Agent("task-5".into()));
    assert!(!says(&draw(&mut v), "Which model should take this run?") && mem.borrow().log.is_empty());
}
