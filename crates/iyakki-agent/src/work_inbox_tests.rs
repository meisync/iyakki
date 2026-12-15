//! Tests of the core's side of the AI IDE's agent inbox (F-IDE-130, F-IDE-131), written before the code: the runs of every workspace as rows with
//! their steps, times and folder; an approval card answered only with the person's yes, by its own id, by its own person; a message to a run that
//! works and to one that stopped; resume; the conversation. Real `git` in temporary folders, fake runs, the real ledger files; no sleeps.

use std::sync::mpsc::channel;
use std::sync::Arc;

use super::super::*;
use crate::agent::{RunEvent, RunHandle};
use crate::tasks::{RunSpec, Runner, Status};
use crate::work_bg_tests::kit::*;
use crate::work_facet::RealWork;
use iyakki_agent_api::{TaskMgr, WorkApi};
use iyakki_shared::agent::Verdict;

const BIG: fn() -> Option<u64> = || Some(64u64 << 30);

fn open(svc: &Arc<Services>, user: &str, root: &std::path::Path, runner: Runner) -> Arc<dyn TaskMgr> {
    let m = svc.tasks_facet().open_for(user, root, &root.join("FEATURES.md")).unwrap();
    m.set_memory_source(Some(Arc::new(BIG)));
    m.set_runner(runner);
    m
}

/// A run that raises one card (`c1`), waits for the answer, reports the decision and then works until it is let go.
fn asking(runs: Arc<Runs>) -> Runner {
    Arc::new(move |spec: RunSpec| {
        let (etx, erx) = channel();
        let (dtx, drx) = channel::<(String, Verdict)>();
        let h = RunHandle::from_parts(erx, dtx);
        let cancel = h.cancel_flag();
        let runs = runs.clone();
        std::thread::spawn(move || {
            let _ = etx.send(RunEvent::Approval { id: "c1".into(), name: "write_file".into(), summary: format!("write for {}", spec.task.title), detail: String::new() });
            let Ok((cid, v)) = drx.recv() else { return };
            let _ = etx.send(RunEvent::Decision { id: cid, name: "write_file".into(), approved: v != Verdict::Deny, by: "user".into() });
            runs.work(&spec.task.title, &cancel, &etx);
        });
        h
    })
}

fn wid(task: &str) -> String {
    crate::work_mirror::work_id(task)
}

#[test]
fn the_inbox_lists_the_runs_of_every_workspace_with_folder_times_and_kind_and_only_the_persons_own() {
    let (svc, ra, rb, runs) = (svc("inbox-list"), repo("inbox-site"), repo("inbox-app"), Runs::new());
    let (a, b) = (open(&svc, "in-ann", &ra, runs.runner()), open(&svc, "in-ann", &rb, runs.runner()));
    let (ta, tb) = (a.spawn(nt("in site")).unwrap(), b.spawn(nt("in app")).unwrap());
    wait_status(&*a, &ta, Status::Running);
    wait_status(&*b, &tb, Status::Running);
    let facet = RealWork::new(svc.dir());
    let v = facet.agents("in-ann", 50).unwrap();
    assert_eq!(v.agents.len(), 2, "{v:?}");
    assert!(v.now > 1_600_000_000, "the core's clock comes with the read");
    let site = v.agents.iter().find(|x| x.id == wid(&ta)).expect("the run of the first workspace");
    assert_eq!((site.kind.as_str(), site.state.as_str(), site.title.as_str()), ("task", "running", "in site"));
    assert_eq!(site.folder, ra.display().to_string(), "the workspace's folder, so the screen can switch to it");
    assert_eq!(site.workspace, crate::work_mirror::session_name(&ra));
    assert!(site.started > 0 && site.started <= v.now && site.last_activity >= site.started && site.last_activity <= v.now && site.ended == 0, "{site:?}");
    assert_eq!(site.agent, "builtin");
    assert!(v.agents.iter().any(|x| x.id == wid(&tb) && x.folder == rb.display().to_string()));
    // names and numbers: the goal is not in a row
    assert!(!format!("{v:?}").contains("do in site"), "the goal leaked: {v:?}");
    // another person has their own, empty, list; a bad account name is refused
    assert!(facet.agents("in-bob", 50).unwrap().agents.is_empty());
    assert!(facet.agents("../evil", 50).is_err());
    // a run that ended says when
    runs.release(2);
    wait_status(&*a, &ta, Status::Done);
    let v = facet.agents("in-ann", 50).unwrap();
    let site = v.agents.iter().find(|x| x.id == wid(&ta)).unwrap();
    assert!(site.state == "succeeded" && site.ended >= site.started && site.ended > 0, "{site:?}");
}

#[test]
fn a_card_is_answered_only_with_the_persons_yes_by_its_own_id_and_its_own_person() {
    let (svc, root, runs) = (svc("inbox-card"), repo("inbox-card"), Runs::new());
    let m = open(&svc, "in-ann", &root, asking(runs.clone()));
    let (no, yes) = (m.spawn(nt("refused")).unwrap(), m.spawn(nt("allowed")).unwrap());
    iyakki_testkit::wait_until(BUDGET, || m.approvals().len() == 2);
    let facet = RealWork::new(svc.dir());
    let v = facet.agents("in-ann", 50).unwrap();
    let row = v.agents.iter().find(|x| x.id == wid(&yes)).unwrap();
    assert_eq!(row.state, "needs_approval");
    assert_eq!(row.card, Some(("c1".to_string(), "write for allowed".to_string())), "the card with its one line");
    assert_eq!(v.agents[0].state, "needs_approval", "what waits for the person is first");
    // without the yes: the question, which names the item and the card's line, and NOTHING is decided
    let q = facet.answer_card("in-ann", &wid(&yes), "c1", true, false).unwrap();
    assert!(!q.done && q.text.contains(&wid(&yes)) && q.text.contains("write for allowed") && q.text.starts_with("Allow"), "{q:?}");
    assert_eq!(m.approvals().len(), 2, "a question answers no card");
    // a card that does not wait there, another person and a made-up item are refused in words, and still nothing is decided
    assert!(facet.answer_card("in-ann", &wid(&yes), "c9", true, true).unwrap_err().contains("not waiting"));
    assert!(facet.answer_card("in-bob", &wid(&yes), "c1", true, true).is_err());
    assert!(facet.answer_card("in-ann", "task-nope", "c1", true, true).is_err());
    assert!(facet.answer_card("in-ann", "chat-r1", "c1", true, true).is_err());
    assert_eq!(m.approvals().len(), 2);
    // the person's yes and the person's no each reach their own run
    let r = facet.answer_card("in-ann", &wid(&yes), "c1", true, true).unwrap();
    assert!(r.done && r.text.starts_with("Allowed"), "{r:?}");
    let r = facet.answer_card("in-ann", &wid(&no), "c1", false, true).unwrap();
    assert!(r.done && r.text.starts_with("Denied"), "{r:?}");
    iyakki_testkit::wait_until(BUDGET, || m.approvals().is_empty());
    wait_status(&*m, &yes, Status::Running);
    wait_status(&*m, &no, Status::Running);
    // the same card cannot be answered twice
    assert!(facet.answer_card("in-ann", &wid(&yes), "c1", true, true).is_err());
    let v = facet.agents("in-ann", 50).unwrap();
    assert!(v.agents.iter().all(|x| x.card.is_none() && x.state == "running"), "{v:?}");
    runs.release(2);
}

#[test]
fn a_message_reaches_a_run_that_works_and_starts_a_finished_one_again_and_its_words_are_in_no_question() {
    let (svc, root, runs) = (svc("inbox-tell"), repo("inbox-tell"), Runs::new());
    let m = open(&svc, "in-ann", &root, runs.runner());
    let t = m.spawn(nt("docs")).unwrap();
    wait_status(&*m, &t, Status::Running);
    let facet = RealWork::new(svc.dir());
    // asks first, and the question never repeats what was typed
    let q = facet.tell("in-ann", &wid(&t), "CANARY use the other file", false).unwrap();
    assert!(!q.done && q.text.contains(&wid(&t)) && !q.text.contains("CANARY"), "{q:?}");
    assert_eq!(runs.count(), 1);
    // no words, too many words, another person: refused
    assert!(facet.tell("in-ann", &wid(&t), "   ", true).is_err());
    assert!(facet.tell("in-ann", &wid(&t), &"x".repeat(iyakki_agent_api::MAX_TELL + 1), true).is_err());
    assert!(facet.tell("in-bob", &wid(&t), "hello", true).is_err());
    assert!(facet.tell("in-ann", "chat-r1", "hello", true).is_err());
    // with the yes: the run stops at its step and starts again with the message
    let r = facet.tell("in-ann", &wid(&t), "CANARY use the other file", true).unwrap();
    assert!(r.done && !r.text.contains("CANARY"), "{r:?}");
    iyakki_testkit::wait_until(BUDGET, || runs.count() == 2);
    wait_status(&*m, &t, Status::Running);
    // the conversation of the run is its person's: it has what the run was asked, and nobody else reads it
    let talk = facet.talk("in-ann", &wid(&t), 50).unwrap();
    assert!(talk.iter().any(|l| l.who == "you"), "{talk:?}");
    assert!(facet.talk("in-bob", &wid(&t), 50).is_err());
    assert!(facet.talk("in-ann", "task-nope", 50).is_err());
    // a finished run starts again with a message
    runs.release(1);
    wait_status(&*m, &t, Status::Done);
    assert!(facet.tell("in-ann", &wid(&t), "one more thing", true).unwrap().done);
    iyakki_testkit::wait_until(BUDGET, || runs.count() == 3);
    runs.release(1);
    wait_status(&*m, &t, Status::Done);
}

#[test]
fn resume_asks_first_then_lets_a_paused_run_go_on_and_what_cannot_be_resumed_says_why() {
    let (svc, root, runs) = (svc("inbox-resume"), repo("inbox-resume"), Runs::new());
    let m = open(&svc, "in-ann", &root, runs.runner());
    let t = m.spawn(nt("long")).unwrap();
    wait_status(&*m, &t, Status::Running);
    let facet = RealWork::new(svc.dir());
    assert!(facet.resume("in-ann", &wid(&t), true).unwrap_err().contains("running"), "a run that works is not resumed");
    assert!(facet.pause("in-ann", &wid(&t), true).unwrap().done);
    wait_status(&*m, &t, Status::Paused);
    let q = facet.resume("in-ann", &wid(&t), false).unwrap();
    assert!(!q.done && q.text.contains(&wid(&t)), "{q:?}");
    assert_eq!(status(&*m, &t), Status::Paused, "the question changed nothing");
    assert!(facet.resume("in-bob", &wid(&t), true).is_err());
    assert!(facet.resume("in-ann", &wid(&t), true).unwrap().done);
    wait_status(&*m, &t, Status::Running);
    assert!(facet.resume("in-ann", "job-j1", true).unwrap_err().contains("job"));
    assert!(facet.resume("in-ann", "chat-r1", true).unwrap_err().contains("own window"));
    runs.release(1);
    wait_status(&*m, &t, Status::Done);
}

#[test]
fn the_chat_can_ask_the_ide_to_show_a_workspace_of_the_person_and_the_request_is_taken_once() {
    let (svc, ra, rb, runs) = (svc("inbox-open"), repo("inbox-open-site"), repo("inbox-open-app"), Runs::new());
    let (_a, _b) = (open(&svc, "in-ann", &ra, runs.runner()), open(&svc, "in-ann", &rb, runs.runner()));
    let facet = RealWork::new(svc.dir());
    let app = crate::work_mirror::session_name(&rb);
    assert_eq!(facet.take_open("in-ann").unwrap(), None, "nothing was asked");
    let q = facet.ask_open("in-ann", &app, false).unwrap();
    assert!(!q.done && q.text.contains(&app), "{q:?}");
    assert_eq!(facet.take_open("in-ann").unwrap(), None, "a question keeps no request");
    // a workspace that is not the person's own is refused, also for a person who has none
    assert!(facet.ask_open("in-ann", "no-such-workspace", true).unwrap_err().contains("no workspace"));
    assert!(facet.ask_open("in-bob", &app, true).is_err());
    assert!(facet.ask_open("in-ann", &app, true).unwrap().done);
    assert_eq!(facet.take_open("in-bob").unwrap(), None, "another person's screen does not get it");
    assert_eq!(facet.take_open("in-ann").unwrap(), Some(rb.display().to_string()));
    assert_eq!(facet.take_open("in-ann").unwrap(), None, "taken once");
}

// F-IDE-139: a search over the conversations of the person's OWN runs finds a run by what was said in it (opened in the inbox or not), never another
// person's run, skips a line that looks like a credential, and is bounded.
#[test]
fn a_search_over_conversations_finds_the_persons_own_runs_only_and_never_a_credential_line() {
    let (svc, root, runs) = (svc("inbox-search"), repo("inbox-search"), Runs::new());
    let m = open(&svc, "in-ann", &root, runs.runner());
    let t = m.spawn(nt("docs")).unwrap();
    wait_status(&*m, &t, Status::Running);
    let facet = RealWork::new(svc.dir());
    // the first line of a run is its task: it is in the conversation as soon as the run starts
    iyakki_testkit::wait_until(BUDGET, || !facet.search_talk("in-ann", "ISOLATED copy", 10).unwrap().is_empty());
    let hits = facet.search_talk("in-ann", "ISOLATED copy", 10).unwrap();
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert_eq!(hits[0].work, wid(&t));
    assert!(hits[0].snippet.to_lowercase().contains("isolated copy") && hits[0].snippet.chars().count() <= iyakki_agent_api::MAX_TALK_SNIPPET, "{hits:?}");
    assert!(facet.search_talk("in-ann", "do docs", 10).unwrap().iter().all(|h| h.work == wid(&t)));
    // words that are in no line, an empty search and a long one
    assert!(facet.search_talk("in-ann", "nothing of the sort", 10).unwrap().is_empty());
    assert!(facet.search_talk("in-ann", "   ", 10).is_err());
    assert!(facet.search_talk("in-ann", &"x ".repeat(80), 10).is_err());
    // another person sees none of it; a name that is not an account is refused
    assert!(facet.search_talk("in-bob", "isolated copy", 10).unwrap().is_empty());
    assert!(facet.search_talk("../evil", "isolated copy", 10).is_err());
    // a run whose first line carries a credential is never given, though the words match
    let secret = m.spawn(iyakki_shared::tasks::NewTask { title: "keys".into(), goal: "use token=abcdefghijklmnop0123456789 for the job".into(), ..Default::default() }).unwrap();
    iyakki_testkit::wait_until(BUDGET, || facet.talk("in-ann", &wid(&secret), 400).map(|l| l.iter().any(|x| x.text.contains("abcdefghij"))).unwrap_or(false));
    let again = facet.search_talk("in-ann", "isolated copy", 10).unwrap();
    assert!(again.iter().all(|h| h.work != wid(&secret) && !h.snippet.contains("abcdefghij")), "{again:?}");
    assert_eq!(again.len(), 1, "{again:?}");
    runs.release(3);
}

// F-IDE-150: the subtasks (plan rows) of a run with the agent that works it, and a message about one of them; only the person's own run, only a row the run
// has, and the words are in no audit line.
#[test]
fn the_subtasks_of_a_run_are_its_plan_rows_and_a_message_about_one_goes_to_the_agent_that_works_it() {
    let (svc, root, runs) = (svc("inbox-subtasks"), repo("inbox-subtasks"), Runs::new());
    let board = "# Feature board\n\n| ID | Feature | Status | Tests | Started | Finished | Notes |\n|---|---|---|---|---|---|---|\n| F-A-1 | Write the parser | planned |  |  |  |  |\n| F-A-2 | Write the printer | planned |  |  |  |  |\n| F-B-1 | Not this run | planned |  |  |  |  |\n";
    std::fs::write(root.join("FEATURES.md"), board).unwrap();
    let m = open(&svc, "in-ann", &root, runs.runner());
    let t = m.spawn(iyakki_shared::tasks::NewTask { title: "parser".into(), goal: "do parser".into(), rows: vec!["F-A-1".into(), "F-A-2".into()], ..Default::default() }).unwrap();
    wait_status(&*m, &t, Status::Running);
    let facet = RealWork::new(svc.dir());
    let v = facet.subtasks("in-ann", &wid(&t)).unwrap();
    assert_eq!(v.work, wid(&t));
    let ids: Vec<&str> = v.subtasks.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["F-A-1", "F-A-2"], "only the rows the run owns: {v:?}");
    assert!(v.subtasks.iter().all(|s| !s.owner.is_empty()), "{v:?}");
    assert_eq!(v.subtasks[0].title, "Write the parser");
    assert!(v.subtasks[0].state == "working" || v.subtasks[0].state == "open", "{v:?}");
    // another person, an unknown run, a bad name
    assert!(facet.subtasks("in-bob", &wid(&t)).is_err());
    assert!(facet.subtasks("in-ann", "task-nope").is_err());
    assert!(facet.subtasks("../evil", &wid(&t)).is_err());
    // a message asks first; the words are in no question; a row the run does not have is refused
    let q = facet.tell_subtask("in-ann", &wid(&t), "F-A-2", "CANARY use a hand written parser", false).unwrap();
    assert!(!q.done && q.text.contains("F-A-2") && !q.text.contains("CANARY"), "{q:?}");
    assert_eq!(runs.count(), 1, "nothing was sent");
    assert!(facet.tell_subtask("in-ann", &wid(&t), "F-B-1", "hello", true).unwrap_err().contains("no subtask"));
    assert!(facet.tell_subtask("in-ann", &wid(&t), "F-A-2", "   ", true).is_err());
    assert!(facet.tell_subtask("in-bob", &wid(&t), "F-A-2", "hello", true).is_err());
    assert!(facet.tell_subtask("in-ann", "chat-r1", "F-A-2", "hello", true).unwrap_err().contains("own window"));
    // with the yes the run stops at its step and goes on with the message, which names the subtask
    let r = facet.tell_subtask("in-ann", &wid(&t), "F-A-2", "CANARY use a hand written parser", true).unwrap();
    assert!(r.done && !r.text.contains("CANARY"), "{r:?}");
    iyakki_testkit::wait_until(BUDGET, || runs.count() == 2);
    runs.release(3);
}

// F-IDE-151 (decision D-IDE-151), written first: a run is handed to another model on this computer from the inbox. The run keeps its work item and
// starts again with the changed model; what moves is the goal and the working copy's changes as a patch; the conversation does not; the question
// comes first and the words of the goal and the patch are in no audit line.

type Seen = Arc<std::sync::Mutex<Vec<RunSpec>>>;
type Lines = Arc<std::sync::Mutex<Vec<String>>>;

/// Runs that note every spec they were started with and, on the first start, write `file` into the run's own working copy.
fn noting(runs: Arc<Runs>, seen: Seen, file: &'static str, body: String) -> Runner {
    Arc::new(move |spec: RunSpec| {
        let (etx, erx) = channel();
        let (dtx, _drx) = channel::<(String, Verdict)>();
        let h = RunHandle::from_parts(erx, dtx);
        let cancel = h.cancel_flag();
        let runs = runs.clone();
        if seen.lock().unwrap().is_empty() {
            std::fs::write(spec.tree.join(file), &body).unwrap();
        }
        seen.lock().unwrap().push(spec.clone());
        std::thread::spawn(move || runs.work(&spec.task.title, &cancel, &etx));
        h
    })
}

/// A run of the agent `claude-code` with the model `model-old` that wrote `file`, got a message (so it has a conversation) and works again (two starts).
fn working_run(tag: &str, file: &'static str, body: String) -> (Arc<Services>, Arc<dyn TaskMgr>, String, Arc<Runs>, Seen, Lines) {
    let (svc, root, runs) = (svc(tag), repo(tag), Runs::new());
    let seen: Seen = Arc::new(std::sync::Mutex::new(vec![]));
    let m = open(&svc, "in-ann", &root, noting(runs.clone(), seen.clone(), file, body));
    let lines: Lines = Arc::new(std::sync::Mutex::new(vec![]));
    let l2 = lines.clone();
    m.set_hooks(iyakki_agent_api::TaskHooksIn { audit: Some(Arc::new(move |k, d| l2.lock().unwrap().push(format!("{k} {d}")))), ..Default::default() });
    let t = m.spawn(iyakki_shared::tasks::NewTask { title: "docs".into(), goal: "write the GOALWORDS page".into(), agent: "claude-code".into(), model: "model-old".into(), ..Default::default() }).unwrap();
    wait_status(&*m, &t, Status::Running);
    iyakki_testkit::wait_until(BUDGET, || runs.count() == 1);
    let facet = RealWork::new(svc.dir());
    assert!(facet.tell("in-ann", &wid(&t), "CONVO-CANARY please be careful", true).unwrap().done);
    iyakki_testkit::wait_until(BUDGET, || runs.count() == 2);
    wait_status(&*m, &t, Status::Running);
    (svc, m, t, runs, seen, lines)
}

#[test]
fn a_run_is_handed_to_another_model_after_a_question_with_its_goal_and_patch_and_without_its_conversation() {
    let (svc, m, t, runs, seen, lines) = working_run("hand-model", "new.txt", "hello\n".into());
    let facet = RealWork::new(svc.dir());
    let w = wid(&t);
    // a run that works is not handed on: pause it first, in words
    assert!(facet.hand_on_model("in-ann", &w, "model-new", true).unwrap_err().contains("pause"), "a working run is paused first");
    assert!(facet.pause("in-ann", &w, true).unwrap().done);
    wait_status(&*m, &t, Status::Paused);
    // the question changes nothing and holds neither the goal nor the changes
    let q = facet.hand_on_model("in-ann", &w, "model-new", false).unwrap();
    assert!(!q.done && q.text.contains(&w) && q.text.contains("model-new"), "{q:?}");
    assert!(!q.text.contains("GOALWORDS") && !q.text.contains("hello"), "{q:?}");
    assert_eq!((status(&*m, &t), m.get(&t).unwrap().model.as_str(), runs.count()), (Status::Paused, "model-old", 2), "the question changed nothing");
    // refused in words: the same model, no model, a bad name, another person, a job, a chat run, a run that is not there
    assert!(facet.hand_on_model("in-ann", &w, "model-old", true).unwrap_err().contains("already"));
    assert!(facet.hand_on_model("in-ann", &w, "  ", true).is_err());
    assert!(facet.hand_on_model("in-ann", &w, "bad\nname", true).is_err());
    assert!(facet.hand_on_model("in-ann", &w, &"m".repeat(200), true).is_err());
    assert!(facet.hand_on_model("in-bob", &w, "model-new", true).is_err());
    assert!(facet.hand_on_model("in-ann", "job-j1", "model-new", true).unwrap_err().contains("job"));
    assert!(facet.hand_on_model("in-ann", "chat-r1", "model-new", true).unwrap_err().contains("own window"));
    assert!(facet.hand_on_model("in-ann", "task-nope", "model-new", true).is_err());
    assert!(facet.hand_on_model("../evil", &w, "model-new", true).is_err());
    assert_eq!(runs.count(), 2, "nothing started");
    // with the yes the same work item starts again with the changed model
    let r = facet.hand_on_model("in-ann", &w, "model-new", true).unwrap();
    assert!(r.done && r.text.contains(&w) && r.text.contains("model-new") && r.text.contains("conversation"), "{r:?}");
    iyakki_testkit::wait_until(BUDGET, || runs.count() == 3);
    wait_status(&*m, &t, Status::Running);
    let task = m.get(&t).unwrap();
    assert_eq!((task.id.as_str(), task.model.as_str(), task.agent.as_str()), (t.as_str(), "model-new", "claude-code"), "the same work item, the new model");
    let (before, now) = {
        let s = seen.lock().unwrap();
        (s[1].clone(), s[2].clone())
    };
    assert_eq!(now.task.model, "model-new");
    assert!(!now.resume, "the run starts again, it does not resume the old conversation");
    assert_ne!(now.task.session, before.task.session, "a vendor session of the old model is not carried over");
    assert!(now.prompt.contains("GOALWORDS") && now.prompt.contains("+++ b/new.txt") && now.prompt.contains("+hello"), "the goal and the patch move: {}", now.prompt);
    assert!(!now.prompt.contains("CONVO-CANARY") && now.interjection.is_none(), "the conversation does not move: {}", now.prompt);
    // the audit names the work item and the models, never the goal or the changes
    let a = lines.lock().unwrap().join("\n");
    assert!(a.contains("work.hand_on_model") && a.contains(&w) && a.contains("model-old") && a.contains("model-new"), "{a}");
    assert!(!a.contains("GOALWORDS") && !a.contains("hello") && !a.contains("CONVO-CANARY"), "{a}");
    runs.release(2);
    wait_status(&*m, &t, Status::Done);
}

#[test]
fn a_run_whose_changes_look_like_a_credential_is_not_handed_to_another_model_and_a_big_patch_stays_in_the_working_copy() {
    let (svc, m, t, runs, _seen, _) = working_run("hand-secret", "key.txt", "token = sk-abcdefghijklmnopqrstuvwxyz0123456789\n".into());
    let facet = RealWork::new(svc.dir());
    assert!(facet.pause("in-ann", &wid(&t), true).unwrap().done);
    wait_status(&*m, &t, Status::Paused);
    let e = facet.hand_on_model("in-ann", &wid(&t), "model-new", true).unwrap_err();
    assert!(e.contains("credential") || e.contains("secret"), "{e}");
    assert_eq!((m.get(&t).unwrap().model.as_str(), runs.count()), ("model-old", 2), "nothing changed");
    // a big patch does not block the hand-on: the working copy is the same folder, the prompt says so
    let (svc, m, t, runs, seen, _) = working_run("hand-big", "big.txt", "x".repeat(9000) + "\n");
    let facet = RealWork::new(svc.dir());
    assert!(facet.pause("in-ann", &wid(&t), true).unwrap().done);
    wait_status(&*m, &t, Status::Paused);
    assert!(facet.hand_on_model("in-ann", &wid(&t), "model-new", true).unwrap().done);
    iyakki_testkit::wait_for_state(BUDGET, || if runs.count() == 3 { Ok(()) } else { Err(format!("{} runs; the task is {:?} {}", runs.count(), m.get(&t).map(|t| (t.status.label(), t.last, t.error)), seen.lock().unwrap().len())) });
    let now = seen.lock().unwrap()[2].clone();
    assert!(now.prompt.contains("working copy") && !now.prompt.contains("xxxxxxxxxxxxxxxxxxxx"), "{}", now.prompt);
    runs.release(2);
}
