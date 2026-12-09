//! The workspace chat's own agent run as a work item of the core's ledger (F-IDE-107; design docs/development/IDE-BACKGROUND-CORE-DESIGN.md).
//!
//! WHAT: the AI IDE's chat runs in the UI program, not in the core. The run tells the core where it stands ([`report`]: running, waiting for a card, paused,
//! done, failed, stopped), the core keeps that as a small file per run (`<data>/chatruns/<person>/<run>.json`) and mirrors it as the item `chat-<run>` in
//! the person's ledger, in the session (workspace) it works in, the way `work_jobs.rs` mirrors a job: it shows in `work_digest`, `work_status`, `work_items`
//! and the Background line, wherever the ledger is read ([`sync`], from `Hub::sync`).
//!
//! THROUGH THE LEDGER: `cancel` and `pause` (each asked first by `WorkApi`) cannot stop another program's thread, so they become a REQUEST the run reads
//! between its steps ([`control`]: `go`, `pause`, `stop`) and answers by reporting `paused` or `stopped`; until it answers the item says what is true (it still
//! runs). `forget` removes a FINISHED run. A card the run waits on is shown as the item's card and waits for a person: nothing here answers it, and time never
//! does. A run the core lost track of (the file says it was reported in an earlier start of the core) ends as interrupted, in words, never stays running.
//!
//! RULES: names and numbers only (a line is redacted and cut: no goal, no prompt, no answer); a person reaches only their own runs; a run id is plain
//! characters (at most 48), so it is never a path. The report is additive core API (`WorkApi::chat_run_report`, `chat_run_control`).
//!
//! HOW TO REMOVE: delete this file and `work_chat_tests.rs`, the `mod` line, the `work_chat::` calls in `work_hub.rs` (`sync`, `cancel`, `pause`, `forget`), the
//! two methods in `work_facet.rs` and `ChatRunView`/the two `WorkApi` methods in `iyakki_agent_api::facets_work` and `iyakki_ui_rpc::served_work`.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use iyakki_agent_api::ChatRunView;
use serde::{Deserialize, Serialize};

use crate::work_ledger::{for_user, name_of, SnapState, TaskSnap};

/// The prefix of the work id of a chat run.
pub const PREFIX: &str = "chat-";
const MAX_RUN: usize = 48;
/// Finished runs kept per person (the oldest go first).
const KEEP_FINISHED: usize = 30;
/// Messages kept for a run that has not taken them yet.
pub const MAX_MESSAGES: usize = 8;

/// The work id of a run.
pub fn work_id(run: &str) -> String {
    format!("{PREFIX}{run}")
}

/// The run of a work id made by [`work_id`].
pub fn run_of(work: &str) -> Option<&str> {
    work.strip_prefix(PREFIX).filter(|j| !j.is_empty())
}

/// This start of the core (process id and start time): a run reported in another start is lost.
pub fn boot() -> String {
    // flaky-ok: one value per process, set once and never changed
    static BOOT: OnceLock<String> = OnceLock::new();
    BOOT.get_or_init(|| format!("{}-{}", std::process::id(), iyakki_shared::jobs::now_ms())).clone()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Rec {
    run: String,
    workspace: String,
    title: String,
    state: String,
    text: String,
    pct: u8,
    card: Option<(String, String)>,
    /// What the person asked of the run: `go`, `pause` or `stop`.
    control: String,
    /// F-IDE-142: the person's answer to the card the run waits on (card id, allowed), kept until the run takes it.
    #[serde(default)]
    answer: Option<(String, bool)>,
    /// F-IDE-142: the person's messages for the run, kept until the run takes them.
    #[serde(default)]
    messages: Vec<String>,
    boot: String,
    updated_ms: u64,
}

fn is_final(state: &str) -> bool {
    matches!(state, "done" | "failed" | "stopped" | "interrupted")
}

fn valid_run(run: &str) -> bool {
    !run.is_empty() && run.len() <= MAX_RUN && run.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn folder(data: &Path, user: &str) -> Result<PathBuf, String> {
    if !iyakki_sec::policy::valid_username(user) {
        return Err(format!("“{user}” is not a valid account name"));
    }
    Ok(data.join("chatruns").join(user))
}

/// The file of a run of this person.
pub fn file_of(data: &Path, user: &str, run: &str) -> Result<PathBuf, String> {
    if !valid_run(run) {
        return Err("a run name is letters, digits, - and _ (at most 48 characters)".into());
    }
    Ok(folder(data, user)?.join(format!("{run}.json")))
}

fn read(data: &Path, user: &str, run: &str) -> Option<Rec> {
    serde_json::from_str(&std::fs::read_to_string(file_of(data, user, run).ok()?).ok()?).ok()
}

fn write(data: &Path, user: &str, r: &Rec) -> Result<(), String> {
    let f = file_of(data, user, &r.run)?;
    std::fs::create_dir_all(f.parent().ok_or("no folder")?).map_err(|e| format!("cannot keep the run: {e}"))?;
    let tmp = f.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec(r).map_err(|e| e.to_string())?).map_err(|e| format!("cannot keep the run: {e}"))?;
    std::fs::rename(&tmp, &f).map_err(|e| format!("cannot keep the run: {e}"))
}

fn all(data: &Path, user: &str) -> Vec<Rec> {
    let Ok(dir) = folder(data, user) else { return vec![] };
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    rd.flatten().filter(|e| e.path().extension().is_some_and(|x| x == "json")).filter_map(|e| serde_json::from_str(&std::fs::read_to_string(e.path()).ok()?).ok()).collect()
}

/// One plain line: credentials redacted, control characters and line ends turned into spaces, cut to `max` bytes.
fn line(s: &str, max: usize) -> String {
    let t: String = crate::bugs::redact(s).chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let t = t.trim();
    let mut end = t.len().min(max);
    while !t.is_char_boundary(end) {
        end -= 1;
    }
    t[..end].to_string()
}

fn snap_of(r: &Rec) -> TaskSnap {
    let state = match r.state.as_str() {
        "running" => SnapState::Running,
        "needs_you" => SnapState::NeedsYou,
        "paused" => SnapState::Paused,
        "done" => SnapState::Done,
        "failed" => SnapState::Failed,
        "stopped" => SnapState::Discarded,
        // a run the core lost track of ends as failed, in words (a chat run has no saved place to go on from)
        _ => SnapState::Failed,
    };
    TaskSnap { id: work_id(&r.run), title: line(&r.title, 80), workspace: if r.workspace.is_empty() { "chat".into() } else { r.workspace.clone() }, rows: vec![], branch: String::new(), state, text: r.text.clone(), pct: r.pct, cost_cents: 0, tokens: 0, card: if state == SnapState::NeedsYou { r.card.clone() } else { None }, needs_secret: false }
}

/// The run tells the core where it stands. Refused: a bad name or state. Writes the run's file and brings the ledger up to date.
pub fn report(data: &Path, user: &str, v: &ChatRunView) -> Result<(), String> {
    if !matches!(v.state.as_str(), "running" | "needs_you" | "paused" | "done" | "failed" | "stopped") {
        return Err(format!("“{}” is not a run state (running, needs_you, paused, done, failed, stopped)", v.state));
    }
    let old = read(data, user, &v.run);
    file_of(data, user, &v.run)?;
    // a request stays until the run answers it: a stop for good, a pause until the run reports that it paused and then runs again
    let control = match (&old, v.state.as_str()) {
        (Some(o), "running" | "needs_you") if o.control == "pause" && o.state == "paused" => "go".to_string(),
        (Some(o), _) if is_final(&v.state) && o.control != "go" => "go".to_string(),
        (Some(o), _) => o.control.clone(),
        _ => "go".to_string(),
    };
    let rec = Rec {
        run: v.run.clone(),
        workspace: name_of(&v.workspace, 128),
        title: line(&v.title, 80),
        state: v.state.clone(),
        text: line(&v.text, 200),
        pct: v.pct.min(100),
        card: v.card.as_ref().map(|(i, t)| (name_of(i, 64), line(t, 200))),
        control,
        // an answer or a message the run has not taken yet stays; an answer to a card that is gone with the run's next state is dropped
        answer: old.as_ref().and_then(|o| o.answer.clone()).filter(|_| matches!(v.state.as_str(), "needs_you")),
        messages: old.as_ref().map(|o| o.messages.clone()).unwrap_or_default(),
        boot: boot(),
        updated_ms: iyakki_shared::jobs::now_ms(),
    };
    write(data, user, &rec)?;
    sync(data, user);
    Ok(())
}

/// What the person asked of the run: `go`, `pause` or `stop` (`go` for a run the core does not know).
pub fn control(data: &Path, user: &str, run: &str) -> Result<String, String> {
    file_of(data, user, run)?;
    Ok(read(data, user, run).map_or_else(|| "go".to_string(), |r| r.control))
}

/// F-IDE-142: what the person sent to the run since it last looked: the answer to its card and messages, once.
pub fn take_inbox(data: &Path, user: &str, run: &str) -> Result<iyakki_agent_api::ChatRunInbox, String> {
    file_of(data, user, run)?;
    let Some(mut r) = read(data, user, run) else { return Ok(Default::default()) };
    if r.answer.is_none() && r.messages.is_empty() {
        return Ok(Default::default());
    }
    let got = iyakki_agent_api::ChatRunInbox { answer: r.answer.take(), messages: std::mem::take(&mut r.messages) };
    write(data, user, &r)?;
    Ok(got)
}

/// The person's yes or no to the card the run waits on, kept for the run (once). The card must be the one that waits now.
pub fn answer(data: &Path, user: &str, work: &str, card: &str, allow: bool) -> Result<(), String> {
    let mut r = mine(data, user, work)?;
    if r.state != "needs_you" || r.card.as_ref().map(|c| c.0.as_str()) != Some(card) || r.answer.is_some() {
        return Err("that approval is not waiting in this run".into());
    }
    r.answer = Some((card.to_string(), allow));
    write(data, user, &r)?;
    log::info!("work.answer: {work} card answered {} through the agent inbox", if allow { "yes" } else { "no" });
    Ok(())
}

/// The summary line of the card a chat run waits on (for the question).
pub fn waiting_card(data: &Path, user: &str, work: &str) -> Option<(String, String)> {
    mine(data, user, work).ok().filter(|r| r.state == "needs_you").and_then(|r| r.card)
}

/// A message for the run, kept (cleaned, cut) until the run takes it. A finished run takes none; at most [`MAX_MESSAGES`] wait.
pub fn tell(data: &Path, user: &str, work: &str, text: &str) -> Result<(), String> {
    let mut r = mine(data, user, work)?;
    if is_final(&r.state) {
        return Err(format!("{work} is over already: start a new chat run in its workspace"));
    }
    if r.messages.len() >= MAX_MESSAGES {
        return Err(format!("{MAX_MESSAGES} messages are waiting for {work} already: it takes them between its steps"));
    }
    r.messages.push(line(text, 2000));
    write(data, user, &r)?;
    log::info!("work.tell: {work} was sent a message of {} characters through the agent inbox", text.chars().count());
    Ok(())
}

/// Bring the person's ledger up to date with their chat runs (cheap: an unchanged run writes nothing). A ledger failure is logged, never raised.
pub fn sync(data: &Path, user: &str) {
    let Ok(ledger) = for_user(data, user) else { return };
    let mut runs = all(data, user);
    for r in &mut runs {
        if !is_final(&r.state) && r.boot != boot() {
            r.state = "interrupted".into();
            r.text = "lost: the core restarted while the run was going".into();
            r.control = "go".into();
            if let Err(e) = write(data, user, r) {
                log::warn!("chat run {}: {e}", r.run);
            }
        }
        if let Err(e) = ledger.observe(&snap_of(r)) {
            log::warn!("work ledger: mirroring chat run {}: {e}", r.run);
        }
    }
    // the oldest finished runs go
    let mut done: Vec<&Rec> = runs.iter().filter(|r| is_final(&r.state)).collect();
    if done.len() > KEEP_FINISHED {
        done.sort_by_key(|r| r.updated_ms);
        for r in &done[..done.len() - KEEP_FINISHED] {
            if let Ok(f) = file_of(data, user, &r.run) {
                let _ = std::fs::remove_file(f);
            }
        }
    }
}

fn mine(data: &Path, user: &str, work: &str) -> Result<Rec, String> {
    let run = run_of(work).ok_or_else(|| format!("no chat run behind {work}"))?;
    read(data, user, run).ok_or_else(|| format!("no chat run behind {work} in your runs"))
}

/// `cancel` for a chat run: the request to stop, read by the run between its steps.
pub fn cancel(data: &Path, user: &str, work: &str) -> Result<(), String> {
    let mut r = mine(data, user, work)?;
    if is_final(&r.state) {
        return Err(format!("{work} is over already"));
    }
    r.control = "stop".into();
    write(data, user, &r)?;
    log::info!("work.cancel: {work} asked to stop through the ledger");
    Ok(())
}

/// `pause` for a chat run: the request to pause where it is, read by the run between its steps.
pub fn pause(data: &Path, user: &str, work: &str) -> Result<(), String> {
    let mut r = mine(data, user, work)?;
    if is_final(&r.state) {
        return Err(format!("{work} is over already"));
    }
    if r.control == "stop" {
        return Err(format!("{work} was asked to stop: it cannot be paused too"));
    }
    r.control = "pause".into();
    write(data, user, &r)?;
    log::info!("work.pause: {work} asked to pause through the ledger");
    Ok(())
}

/// `forget` for a chat run: a finished run leaves the list; one that still runs must be stopped first.
pub fn forget(data: &Path, user: &str, work: &str) -> Result<(), String> {
    let r = mine(data, user, work)?;
    if !is_final(&r.state) {
        return Err(format!("{work} still runs: stop it first (workspace_task_stop), then forget it"));
    }
    std::fs::remove_file(file_of(data, user, &r.run)?).map_err(|e| format!("cannot drop the run: {e}"))
}

#[cfg(test)]
#[path = "work_chat_tests.rs"]
mod tests;
