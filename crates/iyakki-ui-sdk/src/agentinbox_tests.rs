// Tests of the agent inbox model (F-IDE-130..135), written before the model: the filters and their counts, what waits for the person first, pins,
// snooze, search, the "needs you" notice, the workspace switcher with its rolled-up progress, the progress strip of a run, the day's digest, and the
// in-memory port that follows the core's rules. No pixels here (the view has its own tests).
use super::*;
use crate::work::{WorkError, WorkspaceRun};

const NOW: i64 = 1_000_000;

fn run(id: &str, ws: &str, title: &str, state: &str) -> AgentRun {
    AgentRun { id: id.into(), workspace: ws.into(), folder: format!("/w/{ws}"), title: title.into(), kind: "task".into(), state: state.into(), started: NOW - 600, last_activity: NOW - 60, ..Default::default() }
}

fn waiting(id: &str, ws: &str, title: &str) -> AgentRun {
    AgentRun { card: Some(("c1".into(), "write_file docs/a.md".into())), waits_for: "write_file docs/a.md".into(), ..run(id, ws, title, "needs approval") }
}

fn many() -> Vec<AgentRun> {
    vec![
        AgentRun { steps_done: 3, steps_total: 7, pct: 42, cost_cents: 42, ..run("task-1", "site", "Build the docs", "running") },
        waiting("task-2", "app", "Fix the login"),
        AgentRun { waits_for: "the build host is full".into(), ..run("task-3", "site", "Deploy", "blocked") },
        AgentRun { ended: NOW - 100, cost_cents: 100, ..run("task-4", "app", "Write tests", "succeeded") },
        AgentRun { ended: NOW - 50, waits_for: "the model refused".into(), ..run("task-5", "infra", "Rotate keys", "failed") },
        run("task-6", "infra", "Lint", "queued"),
        // a run that asks something without an approval card: a question
        AgentRun { waits_for: "Which branch should I use?".into(), ..run("chat-7", "site", "Chat run", "needs you") },
    ]
}

fn inbox() -> Inbox {
    let mut i = Inbox::new();
    i.load(many(), vec![], NOW);
    i
}

fn ids(i: &Inbox) -> Vec<String> {
    i.rows().into_iter().map(|r| r.id).collect()
}

#[test]
fn a_run_is_sorted_into_waiting_working_done_or_failed_and_says_what_it_waits_for() {
    let m = many();
    assert_eq!(m.iter().map(|r| r.bucket()).collect::<Vec<_>>(), vec![Bucket::Working, Bucket::Waiting, Bucket::Waiting, Bucket::Done, Bucket::Failed, Bucket::Working, Bucket::Waiting]);
    assert_eq!((m[1].wait(), m[2].wait(), m[6].wait(), m[0].wait()), (Wait::Approval, Wait::Blocked, Wait::Question, Wait::Nothing));
    // the core's own spelling with an underscore is the same state; cancelled is over, expired and poisoned are failures; paused work is still work
    assert_eq!(run("x", "w", "t", "needs_approval").bucket(), Bucket::Waiting);
    assert_eq!(run("x", "w", "t", "cancelled").bucket(), Bucket::Done);
    assert_eq!(run("x", "w", "t", "expired").bucket(), Bucket::Failed);
    assert_eq!(AgentRun { paused: true, ..run("x", "w", "t", "running") }.bucket(), Bucket::Working);
}

#[test]
fn every_filter_has_its_count_and_the_badge_is_the_number_that_waits_for_the_person() {
    let i = inbox();
    assert_eq!(Filter::ALL.map(|f| f.label()), ["Waiting for me", "Working", "Done", "Failed", "All"]);
    assert_eq!(i.counts(), [3, 2, 1, 1, 7]);
    assert_eq!(i.badge(), "3");
    assert_eq!(i.chip(Filter::Waiting), "Waiting for me 3");
    assert_eq!(i.chip(Filter::Done), "Done 1");
    let mut none = Inbox::new();
    none.load(vec![run("a", "w", "t", "running")], vec![], NOW);
    assert_eq!(none.badge(), "", "nothing waits: no badge");
    assert_eq!(none.chip(Filter::Waiting), "Waiting for me");
}

#[test]
fn the_inbox_opens_on_what_waits_and_each_filter_lists_its_own_runs() {
    let mut i = inbox();
    assert_eq!(i.filter(), Filter::Waiting);
    // approvals first, then questions, then blocked
    assert_eq!(ids(&i), ["task-2", "chat-7", "task-3"]);
    i.set_filter(Filter::Working);
    assert_eq!(ids(&i), ["task-1", "task-6"]);
    i.set_filter(Filter::Done);
    assert_eq!(ids(&i), ["task-4"]);
    i.set_filter(Filter::Failed);
    assert_eq!(ids(&i), ["task-5"]);
    i.set_filter(Filter::All);
    assert_eq!(ids(&i).len(), 7);
    assert_eq!(&ids(&i)[..3], ["task-2", "chat-7", "task-3"], "what waits for the person is first in All too");
}

#[test]
fn a_pinned_run_stays_on_top_and_unpinning_puts_it_back() {
    let mut i = inbox();
    i.set_filter(Filter::All);
    assert!(i.pin("task-5"));
    assert!(i.pinned("task-5"));
    assert_eq!(ids(&i)[0], "task-5");
    assert!(!i.pin("task-5"), "the second press unpins");
    assert_ne!(ids(&i)[0], "task-5");
    assert!(!i.pin("no-such"), "a run that is not there cannot be pinned");
    assert!(!i.pinned("no-such"));
}

#[test]
fn a_snoozed_run_leaves_the_waiting_list_and_the_badge_until_its_time_then_comes_back() {
    let mut i = inbox();
    i.snooze("task-2", 60);
    assert_eq!(i.snoozed_until("task-2"), Some(NOW + 3600));
    assert_eq!(ids(&i), ["chat-7", "task-3"]);
    assert_eq!((i.counts()[0], i.badge()), (2, "2".to_string()));
    // it is still in All, and says so
    i.set_filter(Filter::All);
    assert!(ids(&i).contains(&"task-2".to_string()));
    // time passes: the next read wakes it
    i.set_filter(Filter::Waiting);
    i.load(many(), vec![], NOW + 3601);
    assert_eq!(i.snoozed_until("task-2"), None);
    assert_eq!(i.counts()[0], 3);
    // waking by hand
    i.snooze("task-3", 5);
    i.unsnooze("task-3");
    assert_eq!(i.counts()[0], 3);
    // a run that left the ledger takes its snooze and its pin with it
    i.snooze("task-2", 60);
    i.pin("task-2");
    i.load(vec![run("task-1", "site", "Build the docs", "running")], vec![], NOW + 3700);
    assert!(i.snoozed_until("task-2").is_none() && !i.pinned("task-2"));
}

#[test]
fn search_finds_a_run_by_its_title_workspace_what_it_waits_for_its_last_line_and_the_talk_that_was_read() {
    let mut i = inbox();
    i.set_filter(Filter::All);
    i.set_query("LOGIN");
    assert_eq!(ids(&i), ["task-2"]);
    i.set_query("infra");
    assert_eq!(ids(&i), ["task-5", "task-6"]);
    i.set_query("branch");
    assert_eq!(ids(&i), ["chat-7"]);
    // two words: both must be there
    i.set_query("site deploy");
    assert_eq!(ids(&i), ["task-3"]);
    // the conversation of a run the person opened is searched too
    i.set_query("kubectl");
    assert!(ids(&i).is_empty());
    i.remember_talk("task-1", &[TalkLine { who: "agent".into(), text: "I ran kubectl apply".into() }]);
    assert_eq!(ids(&i), ["task-1"]);
    i.set_query("");
    assert_eq!(ids(&i).len(), 7);
    // the counts are of everything, not of the search
    i.set_query("login");
    assert_eq!(i.counts(), [3, 2, 1, 1, 7]);
}

#[test]
fn the_person_is_told_once_when_a_run_starts_to_wait_and_not_again_for_the_same_card() {
    let mut i = Inbox::new();
    i.load(vec![run("task-1", "site", "Build the docs", "running")], vec![], NOW);
    assert_eq!(i.take_notice(), None);
    i.load(vec![waiting("task-1", "site", "Build the docs")], vec![], NOW + 5);
    let n = i.take_notice().expect("a notice");
    assert_eq!(n.text, "site · Build the docs waits for you: write_file docs/a.md");
    assert!(n.sound);
    assert_eq!(i.take_notice(), None, "taken once");
    i.load(vec![waiting("task-1", "site", "Build the docs")], vec![], NOW + 10);
    assert_eq!(i.take_notice(), None, "the same card is not news");
    // a NEW card of the same run is news
    let mut again = waiting("task-1", "site", "Build the docs");
    again.card = Some(("c2".into(), "run_command make".into()));
    again.waits_for = "run_command make".into();
    i.load(vec![again], vec![], NOW + 15);
    assert!(i.take_notice().unwrap().text.ends_with("run_command make"));
    // several at once: one notice with the number; a snoozed run does not ring
    let mut j = Inbox::new();
    j.load(vec![run("a", "w", "A", "running"), run("b", "w", "B", "running"), run("c", "w", "C", "running")], vec![], NOW);
    j.snooze("c", 60);
    j.load(vec![waiting("a", "w", "A"), waiting("b", "w", "B"), waiting("c", "w", "C")], vec![], NOW + 1);
    assert_eq!(j.take_notice().unwrap().text, "2 agents wait for you");
    // what already waits when the inbox is first read is said once, without the sound (the person just opened it)
    let mut k = Inbox::new();
    k.load(vec![waiting("a", "w", "A")], vec![], NOW);
    let first = k.take_notice().unwrap();
    assert!(!first.sound && first.text.contains("waits for you"));
}

#[test]
fn the_progress_strip_says_steps_elapsed_last_activity_what_it_waits_for_and_the_cost() {
    let r = AgentRun { steps_done: 3, steps_total: 7, cost_cents: 42, ..run("task-1", "site", "Build the docs", "running") };
    assert_eq!(r.name(), "site · Build the docs");
    assert_eq!(r.strip(NOW), "running · 3 of 7 steps · 10 min · last activity 1 min ago · 0.42 spent");
    assert_eq!(r.fraction(), Some(3.0 / 7.0));
    // steps unknown: the percent when the core gave one, else nothing
    let p = AgentRun { pct: 40, ..run("t", "w", "T", "running") };
    assert_eq!(p.strip(NOW), "running · 40% · 10 min · last activity 1 min ago");
    assert_eq!(p.fraction(), Some(0.4));
    assert_eq!(run("t", "w", "T", "queued").fraction(), None);
    // what it waits for; a paused run says so; a run that ended says how long it took
    let w = waiting("task-2", "app", "Fix the login");
    assert_eq!(w.strip(NOW), "needs approval · 10 min · last activity 1 min ago · waits for: write_file docs/a.md");
    assert!(AgentRun { paused: true, ..run("t", "w", "T", "running") }.strip(NOW).starts_with("paused · "));
    let d = AgentRun { ended: NOW - 300, ..run("t", "w", "T", "succeeded") };
    assert_eq!(d.strip(NOW), "succeeded · took 5 min");
    // a run with no title is named by its id; times the core did not give are left out
    let bare = AgentRun { id: "job-9".into(), workspace: "w".into(), state: "running".into(), ..Default::default() };
    assert_eq!((bare.name(), bare.strip(NOW)), ("w · job-9".to_string(), "running".to_string()));
    assert_eq!((span(45), span(60), span(3599), span(7800), span(200_000), span(-5)), ("45 s".into(), "1 min".into(), "59 min".into(), "2 h 10 min".into(), "2 d".into(), "0 s".to_string()));
}

fn space(session: &str, open: bool) -> WorkspaceRun {
    WorkspaceRun { session: session.into(), folder: format!("/w/{session}"), open, ..Default::default() }
}

#[test]
fn the_switcher_lists_workspaces_recent_first_then_what_waits_and_rolls_up_their_progress() {
    let mut i = Inbox::new();
    i.load(many(), vec![space("app", false), space("infra", false), space("site", true), space("empty", false)], NOW);
    let names = |i: &Inbox, q: &str| i.spaces(q).into_iter().map(|s| s.session).collect::<Vec<_>>();
    // nothing switched to yet: the ones with something waiting first (most first), then by name
    assert_eq!(names(&i, ""), ["site", "app", "empty", "infra"]);
    i.note_switch("infra");
    i.note_switch("empty");
    assert_eq!(names(&i, ""), ["empty", "infra", "site", "app"], "the workspaces the person went to last come first");
    i.note_switch("infra");
    assert_eq!(names(&i, "")[..2], ["infra", "empty"]);
    // typing a few letters narrows it: a part of the name, or its letters in order
    assert_eq!(names(&i, "nf"), ["infra"]);
    assert_eq!(names(&i, "ST"), ["site"], "s..t in order, any case");
    assert_eq!(names(&i, "pp"), ["app"]);
    assert!(names(&i, "zzz").is_empty());
    // the roll-up of one workspace
    let site = i.spaces("site").remove(0);
    assert_eq!((site.waiting, site.working, site.done, site.failed, site.open), (2, 1, 0, 0, true));
    assert_eq!((site.steps_done, site.steps_total), (3, 7));
    assert_eq!(site.line(), "2 waiting for you, 1 working · 3 of 7 steps · open in the AI IDE");
    assert_eq!(site.folder, "/w/site");
    let app = i.spaces("app").remove(0);
    assert_eq!(app.line(), "1 waiting for you, 1 done · in the background");
    assert_eq!(i.spaces("empty").remove(0).line(), "nothing running · in the background");
    // a workspace the core did not list but that has runs is still there (its folder from a run)
    let mut j = Inbox::new();
    j.load(many(), vec![], NOW);
    assert_eq!(j.spaces("").len(), 3);
    assert_eq!(j.spaces("infra")[0].folder, "/w/infra");
}

#[test]
fn the_digest_says_the_last_day_in_one_line() {
    let mut i = inbox();
    assert_eq!(i.digest(), "Last 24 h: 1 finished, 1 failed · now 3 waiting for you, 2 working · 1.42 spent");
    // a run that ended two days ago is not of today; nothing at all: nothing to say
    let old = AgentRun { ended: NOW - 200_000, ..run("o", "w", "Old", "succeeded") };
    i.load(vec![old], vec![], NOW);
    assert_eq!(i.digest(), "");
}

#[test]
fn the_memory_port_follows_the_cores_rules() {
    let mut p = MemAgents::new();
    p.set(many(), NOW);
    p.set_talk("task-2", vec![TalkLine { who: "you".into(), text: "fix it".into() }]);
    assert_eq!(p.agents().unwrap().now, NOW);
    assert_eq!(p.talk("task-2").unwrap().len(), 1);
    assert!(matches!(p.talk("nope"), Err(WorkError::Refused(_))));
    // a message must have words; it is added to the talk
    assert_eq!(p.tell("task-2", "  "), Err(WorkError::Refused("write the message first".into())));
    assert!(p.tell("task-2", "use the other file").unwrap().contains("task-2"));
    assert_eq!(p.talk("task-2").unwrap().last().unwrap().text, "use the other file");
    // only the card that waits can be answered; the answer lets the run go on
    assert_eq!(p.answer("task-2", "c9", true), Err(WorkError::Refused("that approval is not waiting in this task".into())));
    assert_eq!(p.answer("task-1", "c1", true), Err(WorkError::Refused("that approval is not waiting in this task".into())));
    assert!(p.answer("task-2", "c1", false).is_ok());
    let a = p.agents().unwrap().runs.into_iter().find(|r| r.id == "task-2").unwrap();
    assert_eq!((a.state.as_str(), a.card), ("running", None));
    // pause a run that works, resume one that is paused, stop one that is not over
    assert!(p.pause("task-4").is_err(), "a finished run cannot be paused");
    assert!(p.pause("task-1").is_ok());
    assert!(p.agents().unwrap().runs.iter().any(|r| r.id == "task-1" && r.paused));
    assert!(p.resume("task-6").is_err(), "a run that is not paused or over cannot be resumed");
    assert!(p.resume("task-1").is_ok());
    assert!(p.resume("task-5").is_ok(), "a failed run can be tried again");
    assert!(p.cancel("task-4").is_err());
    assert!(p.cancel("task-1").is_ok());
    assert_eq!(p.log, ["tell task-2", "answer task-2 c1 deny", "pause task-1", "resume task-1", "resume task-5", "cancel task-1"], "what was asked, without the typed words");
    // a core with no ledger
    let mut off = MemAgents::unavailable();
    assert_eq!(off.agents().unwrap_err(), WorkError::Unavailable);
    assert_eq!(off.tell("a", "b").unwrap_err(), WorkError::Unavailable);
}

// F-IDE-150: the memory port gives the subtasks of a run of the person and refuses a message about one the run does not have.
#[test]
fn the_memory_port_lists_the_subtasks_of_a_run_and_a_message_names_one_it_has() {
    let mut m = MemAgents::new();
    m.set(vec![AgentRun { id: "task-1".into(), workspace: "site".into(), state: "running".into(), ..Default::default() }], 1000);
    m.set_subtasks("task-1", vec![Subtask { id: "F-A-1".into(), title: "Write the parser".into(), state: "working".into(), owner: "builtin".into(), ..Default::default() }]);
    let v = m.subtasks("task-1").unwrap();
    assert_eq!((v[0].id.as_str(), v[0].state.as_str(), v[0].owner.as_str()), ("F-A-1", "working", "builtin"));
    assert!(m.subtasks("task-9").is_err(), "a run the core does not list");
    assert!(m.tell_subtask("task-1", "F-A-1", "use a table").unwrap().contains("F-A-1"));
    assert_eq!(m.log.last().map(String::as_str), Some("tell_subtask task-1 F-A-1"), "the words are not in the log");
    assert!(m.tell_subtask("task-1", "F-Z-9", "x").is_err());
    assert!(m.tell_subtask("task-1", "F-A-1", "  ").is_err());
    assert_eq!(MemAgents::unavailable().subtasks("task-1"), Err(WorkError::Unavailable));
}

// F-IDE-151: the in-memory port follows the core's rules for handing a stopped run to another model.
#[test]
fn the_memory_port_hands_a_stopped_run_to_another_model_after_the_question_and_refuses_what_the_core_refuses() {
    let mut m = MemAgents::new();
    m.set(vec![AgentRun { model: "model-old".into(), paused: true, ..run("task-1", "site", "Build", "running") }, run("task-2", "site", "Live", "running"), run("task-3", "site", "Old", "succeeded")], NOW);
    // the question changes nothing and holds no goal
    let (done, q) = m.hand_on_model("task-1", "model-new", false).unwrap();
    assert!(!done && q.contains("task-1") && q.contains("model-new"), "{q}");
    assert!(m.log.is_empty());
    // refused: a run that works, the same model, no model, a run that is not there
    assert!(m.hand_on_model("task-2", "model-new", true).unwrap_err().words().contains("pause"));
    assert!(m.hand_on_model("task-1", "model-old", true).unwrap_err().words().contains("already"));
    assert!(m.hand_on_model("task-1", "  ", true).is_err());
    assert!(m.hand_on_model("task-9", "model-new", true).is_err());
    assert!(MemAgents::unavailable().hand_on_model("task-1", "m", true).is_err());
    // with the yes the same run starts again with the new model
    let (done, said) = m.hand_on_model("task-1", "model-new", true).unwrap();
    assert!(done && said.contains("model-new"), "{said}");
    assert_eq!(m.log, ["hand_on_model task-1 model-new"]);
    let r = m.agents().unwrap().runs.into_iter().find(|r| r.id == "task-1").unwrap();
    assert_eq!((r.model.as_str(), r.paused, r.state.as_str()), ("model-new", false, "queued"));
    // a finished run can be handed on too
    assert!(m.hand_on_model("task-3", "model-new", true).unwrap().0);
}
