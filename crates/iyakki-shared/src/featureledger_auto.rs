//! The core's automation of the feature ledger (docs/development/FEATURE-LEDGER-PLAN.md; rows F-IDE-28, 29, 33, 36 and 37).
//!
//! WHAT: functions over any [`FeatureStore`] that the task manager, the chat tools and the AI IDE call so that nobody types the
//! facts the machine knows: the merge status computed from git by content (`git cherry`), a start that opens the feature and
//! records branch, agent and boot id, a stop that commits the work as WIP before it is recorded, orphans (commits ahead, nobody
//! working) listed first, decisions and the implementation trail (commits, test runs red then green, row changes), the import of
//! `docs/development/LANE-LEDGER.txt` and of unrecorded git branches, restart detection with the resume card, and resume per agent.
//!
//! WHY: on 2026-11-29 four lanes stopped by the usage limit and their work was written again (the plan, section 5).
//!
//! HOW TO REMOVE: delete this file, `featureledger_auto_tests.rs` and the `pub mod featureledger_auto;` line in lib.rs; the model
//! and the stores of `featureledger.rs` do not depend on it.
//!
//! Nothing here starts an agent. A resume only writes a `queued` state; the task manager asks the approvals of a new start.

use crate::featureledger::*;
use serde_json::{json, Value};

/// The result of `git cherry`: the commits of the branch that are not in the upstream by content (`+`) and those that are (`-`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Cherry {
    pub ahead: Vec<String>,
    pub applied: Vec<String>,
}

/// Reads the output of `git cherry <upstream> <branch>`. Lines that are neither `+ hash` nor `- hash` are ignored.
pub fn parse_cherry(out: &str) -> Cherry {
    let mut c = Cherry::default();
    for line in out.lines() {
        let line = line.trim();
        if let Some(h) = line.strip_prefix("+ ") {
            c.ahead.push(h.trim().to_string());
        } else if let Some(h) = line.strip_prefix("- ") {
            c.applied.push(h.trim().to_string());
        }
    }
    c
}

/// The merge status that a cherry result means: nothing on the branch is `open`; any commit missing from the upstream is `ahead`;
/// all of them present is `merged` (whatever way: merge, squash of the same patch, cherry-pick).
pub fn merge_status_of(c: &Cherry) -> MergeStatus {
    if !c.ahead.is_empty() {
        MergeStatus::Ahead(c.ahead.len() as u32)
    } else if let Some(last) = c.applied.last() {
        MergeStatus::Merged { how: "by content (git cherry)".to_string(), hash: last.clone() }
    } else {
        MergeStatus::Open
    }
}

/// The git questions the ledger asks. A fake answers in tests; [`CliGit`] runs the real `git`.
pub trait GitProbe {
    /// The output of `git cherry <upstream> <branch>`.
    fn cherry(&self, upstream: &str, branch: &str) -> Result<String, String>;
    /// Commits everything that changed on `branch` as one WIP commit; `Ok(None)` when the tree is clean, else the short hash.
    fn commit_wip(&self, branch: &str, message: &str) -> Result<Option<String>, String>;
    /// The local branch names.
    fn branches(&self) -> Result<Vec<String>, String>;
    /// The local branches whose tip is an ancestor of `upstream` (already inside it), each with its short tip hash, from ONE git call
    /// (`git for-each-ref --merged`). A branch that sits exactly at the upstream's tip has nothing of its own: it comes with an EMPTY hash and is
    /// recorded `open`, not merged. Default: not supported (an error), and every branch is then asked with `cherry`.
    fn merged_into(&self, _upstream: &str) -> Result<Vec<(String, String)>, String> {
        Err("this git probe cannot list merged branches".into())
    }
    /// F-IDE-71: the commits of `base..branch`, oldest first, one `full-hash<TAB>subject` per line. Default: not supported (an error).
    fn commits(&self, _base: &str, _branch: &str) -> Result<String, String> {
        Err("this git probe cannot list commits".into())
    }
    /// F-IDE-70: the text of `path` at `rev` (`git show rev:path`). Default: not supported (an error).
    fn show_file(&self, _rev: &str, _path: &str) -> Result<String, String> {
        Err("this git probe cannot read a file at a revision".into())
    }
}

/// The real git in a folder (a worktree or a clone).
pub struct CliGit {
    dir: std::path::PathBuf,
}

impl CliGit {
    pub fn new(dir: impl Into<std::path::PathBuf>) -> CliGit {
        CliGit { dir: dir.into() }
    }

    fn run(&self, args: &[&str]) -> Result<String, String> {
        let o = std::process::Command::new("git")
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(&self.dir)
            .output()
            .map_err(|e| format!("git did not start: {e}"))?;
        if o.status.success() {
            Ok(String::from_utf8_lossy(&o.stdout).into_owned())
        } else {
            Err(format!("git {}: {}", args.join(" "), String::from_utf8_lossy(&o.stderr).trim()))
        }
    }
}

impl CliGit {
    /// The branch checked out in the folder (`None` when it is not a repository or HEAD is detached: git says `HEAD`).
    pub fn head_branch(&self) -> Option<String> {
        self.run(&["rev-parse", "--abbrev-ref", "HEAD"]).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty() && s != "HEAD")
    }
}

/// A name git may be given as a branch: letters, digits and `. _ - /`, no leading `-` or `/`, no `..`, at most 200 characters. The ledger is a file a
/// person (or an agent) can write, so a branch name read from it is checked before it reaches git (a name that looks like an option is never passed).
pub fn safe_branch_name(b: &str) -> bool {
    !b.is_empty() && b.len() <= 200 && !b.starts_with(['-', '/', '.']) && !b.contains("..") && !b.ends_with(['/', '.']) && b.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '/'))
}

impl CliGit {
    /// F-IDE-91: merge `branch` into the branch checked out in the folder with a merge commit. Refuses, in words and with nothing changed, when the
    /// name is not a branch name, the folder has uncommitted work, the branch does not exist or is the checked-out one; a conflict is aborted so the
    /// folder is as it was. Returns the checked-out branch and the new head.
    pub fn merge_branch(&self, branch: &str) -> Result<(String, String), String> {
        if !safe_branch_name(branch) {
            return Err(format!("“{branch}” is not a branch name: nothing was merged"));
        }
        let head = self.head_branch().ok_or("the workspace has no branch checked out (or is not a git repository): nothing was merged")?;
        if head == branch {
            return Err(format!("{branch} is the branch checked out in the workspace: nothing was merged"));
        }
        if !self.branches()?.iter().any(|b| b == branch) {
            return Err(format!("the workspace has no branch {branch}: nothing was merged"));
        }
        if !self.run(&["status", "--porcelain"])?.trim().is_empty() {
            return Err(format!("the workspace has uncommitted changes on {head}: commit or put them aside first; nothing was merged"));
        }
        if self.run(&["cherry", &head, branch])?.lines().all(|l| !l.starts_with('+')) {
            return Err(format!("{branch} is already in {head}: nothing to merge"));
        }
        let msg = format!("Merge {branch} into {head}");
        if let Err(e) = self.run(&["-c", "user.name=IYAKKI", "-c", "user.email=iyakki@localhost", "merge", "--no-ff", "-m", &msg, branch]) {
            let _ = self.run(&["merge", "--abort"]);
            return Err(format!("merging {branch} into {head} has a conflict or failed ({}): the merge was undone and nothing was merged", e.lines().next().unwrap_or("").trim()));
        }
        Ok((head, self.run(&["rev-parse", "--short", "HEAD"])?.trim().to_string()))
    }
}

impl GitProbe for CliGit {
    fn cherry(&self, upstream: &str, branch: &str) -> Result<String, String> {
        self.run(&["cherry", upstream, branch])
    }

    fn commit_wip(&self, branch: &str, message: &str) -> Result<Option<String>, String> {
        // only the checked-out branch can be committed to; anything else is refused in words instead of switching branches
        let head = self.run(&["rev-parse", "--abbrev-ref", "HEAD"])?;
        if head.trim() != branch {
            return Err(format!("the folder has {} checked out, not {branch}", head.trim()));
        }
        if self.run(&["status", "--porcelain"])?.trim().is_empty() {
            return Ok(None);
        }
        self.run(&["add", "-A"])?;
        // a machine with no git identity (a fresh install, a build pod) would refuse the commit and the unsaved work would stay unrecorded: the same
        // fallback identity as the merge above, used only when git has none of its own (a person's own name is never replaced)
        let has = |k: &str| self.run(&["config", "--get", k]).is_ok_and(|v| !v.trim().is_empty());
        if has("user.name") && has("user.email") {
            self.run(&["commit", "-q", "-m", message])?;
        } else {
            self.run(&["-c", "user.name=IYAKKI", "-c", "user.email=iyakki@localhost", "commit", "-q", "-m", message])?;
        }
        Ok(Some(self.run(&["rev-parse", "--short", "HEAD"])?.trim().to_string()))
    }

    fn commits(&self, base: &str, branch: &str) -> Result<String, String> {
        self.run(&["log", "--reverse", "--format=%H%x09%s", &format!("{base}..{branch}")])
    }

    fn show_file(&self, rev: &str, path: &str) -> Result<String, String> {
        self.run(&["show", &format!("{rev}:{path}")])
    }

    fn merged_into(&self, upstream: &str) -> Result<Vec<(String, String)>, String> {
        let merged = format!("--merged={upstream}");
        let out = self.run(&["for-each-ref", &merged, "--format=%(refname:short)%09%(objectname:short)", "refs/heads"])?;
        let tip = self.run(&["rev-parse", "--short", upstream]).map(|t| t.trim().to_string()).unwrap_or_default();
        Ok(out.lines().filter_map(|l| l.split_once('\t')).map(|(b, h)| (b.trim().to_string(), if h.trim() == tip { String::new() } else { h.trim().to_string() })).filter(|(b, _)| !b.is_empty()).collect())
    }

    fn branches(&self) -> Result<Vec<String>, String> {
        Ok(self.run(&["for-each-ref", "--format=%(refname:short)", "refs/heads"])?.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect())
    }
}

// ---- event building -----------------------------------------------------------------------------------------------------------

/// Builds an event from a kind and its fields, adding the common `at`, `by` and `v`.
fn make(kind: &str, at: u64, by: &str, mut body: Value) -> Event {
    let m = body.as_object_mut().expect("an event body is an object");
    m.insert("kind".into(), json!(kind));
    m.insert("at".into(), json!(at));
    m.insert("by".into(), json!(by));
    m.insert("v".into(), json!(SCHEMA_VERSION));
    Event::from_json(&body).expect("an event this module builds parses")
}

fn lerr(e: LedgerError) -> String {
    e.to_string()
}

fn load(store: &dyn FeatureStore, feature: &str) -> Result<Vec<Event>, String> {
    let ev = store.events(feature).map_err(lerr)?;
    if ev.is_empty() {
        return Err(format!("{feature} is not in the ledger yet (a task opens it when it starts)"));
    }
    Ok(ev)
}

// ---- F-IDE-28: start, stop, merge status, orphans -----------------------------------------------------------------------------

/// What the task manager knows when a task starts on a feature.
#[derive(Debug, Clone, PartialEq)]
pub struct StartInfo {
    pub feature: String,
    pub title: String,
    pub summary: String,
    pub branch: String,
    pub base: Option<String>,
    pub agent_kind: String,
    pub model: Option<String>,
    pub session: Option<String>,
    /// The text boot id of this machine start (restart detection).
    pub boot: String,
}

/// A task starts on a feature: opens it if it is new, then writes the branch, the agent and `running` under this boot id
/// (plan section 5: a task cannot start without the ledger knowing its branch and agent).
pub fn record_start(store: &dyn FeatureStore, s: &StartInfo, now: u64) -> Result<(), String> {
    if s.branch.trim().is_empty() {
        return Err("a task needs a branch name before it starts (the ledger records it)".into());
    }
    check_id(&s.feature).map_err(lerr)?;
    let by = "task-manager";
    let known = !store.events(&s.feature).map_err(lerr)?.is_empty();
    if !known {
        store.append(&s.feature, &make("opened", now, by, json!({"feature": s.feature, "title": s.title, "summary": s.summary}))).map_err(lerr)?;
    }
    store.append(&s.feature, &make("branch", now, by, json!({"name": s.branch, "base": s.base}))).map_err(lerr)?;
    store.append(&s.feature, &make("agent", now, by, json!({"agent_kind": s.agent_kind, "model": s.model, "session": s.session}))).map_err(lerr)?;
    store.append(&s.feature, &make("state", now, by, json!({"state": "running", "boot": s.boot}))).map_err(lerr)
}

/// F-FLEET-51: a feature the master planned and handed to a host: opened with its title, the goal and the work it belongs to, with no branch or
/// agent yet (the host's own ledger has those). A feature that is already open is left as it is (the same id again writes nothing).
pub fn record_planned(store: &dyn FeatureStore, feature: &str, title: &str, summary: &str, goal: &str, fields: &[(&str, &str)], by: &str, now: u64) -> Result<bool, String> {
    check_id(feature).map_err(lerr)?;
    if !store.events(feature).map_err(lerr)?.is_empty() {
        return Ok(false);
    }
    let fields: std::collections::BTreeMap<String, String> = fields.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    store.append(feature, &make("opened", now, by, json!({"feature": feature, "title": title, "summary": summary, "goal": goal, "fields": fields}))).map_err(lerr)?;
    store.append(feature, &make("state", now, by, json!({"state": "queued"}))).map_err(lerr)?;
    Ok(true)
}

/// F-IDE-81: the external agent's OWN session id (the one its CLI resumes by), written under the agent and model the feature already has.
/// Written once per id (the same id again writes nothing; returns whether something was written). The task's own name is not a CLI session.
pub fn record_cli_session(store: &dyn FeatureStore, feature: &str, session: &str, now: u64) -> Result<bool, String> {
    let session = session.trim();
    if session.is_empty() {
        return Err("the session id is empty".into());
    }
    let f = fold(&load(store, feature)?);
    let Some(last) = f.agents.last() else { return Err(format!("{feature} has no agent recorded yet")) };
    if last.session.as_deref() == Some(session) {
        return Ok(false);
    }
    store.append(feature, &make("agent", now, "task-manager", json!({"agent_kind": last.agent_kind, "model": last.model, "session": session}))).map_err(lerr)?;
    Ok(true)
}

/// The task ended well.
pub fn record_done(store: &dyn FeatureStore, feature: &str, boot: &str, now: u64) -> Result<(), String> {
    load(store, feature)?;
    store.append(feature, &make("state", now, "task-manager", json!({"state": "done", "boot": boot}))).map_err(lerr)
}

/// Recomputes the merge status from git by content and writes a `merge` event only when it differs from the recorded one.
/// Returns the new status when one was written. An error names the branch git could not answer for.
pub fn refresh_merge(store: &dyn FeatureStore, git: &dyn GitProbe, feature: &str, upstream: &str, now: u64) -> Result<Option<MergeStatus>, String> {
    let f = fold(&load(store, feature)?);
    let branch = f.branch.as_ref().map(|b| b.name.clone()).ok_or_else(|| format!("{feature} has no branch recorded"))?;
    let out = git.cherry(upstream, &branch).map_err(|e| format!("cannot compute the merge status of {branch}: {e}"))?;
    let mut status = merge_status_of(&parse_cherry(&out));
    // `git cherry` prints nothing when every commit of the branch is already an ancestor of the upstream (a fast-forward or a merge
    // commit): a branch that was ahead before and shows nothing now is merged, not open
    if status == MergeStatus::Open && matches!(f.merge, MergeStatus::Ahead(_)) {
        status = MergeStatus::Merged { how: "merged (the release holds every commit)".to_string(), hash: String::new() };
    }
    if status == f.merge {
        return Ok(None);
    }
    let body = match &status {
        MergeStatus::Open => json!({"status": "open"}),
        MergeStatus::Ahead(n) => json!({"status": "ahead", "ahead": n}),
        MergeStatus::Merged { how, hash } => json!({"status": "merged", "how": how, "hash": hash}),
        _ => unreachable!("git cherry gives open, ahead or merged only"),
    };
    store.append(feature, &make("merge", now, "core", body)).map_err(lerr)?;
    Ok(Some(status))
}

/// A task stops (usage limit, crash, the person). The work is committed as WIP FIRST and recorded, then the stop is written, so a
/// stop never loses work. A failed WIP commit is written as a note and the stop is still recorded.
pub fn record_stop(store: &dyn FeatureStore, git: &dyn GitProbe, feature: &str, reason: &str, boot: &str, upstream: &str, now: u64) -> Result<(), String> {
    let f = fold(&load(store, feature)?);
    if let Some(b) = &f.branch {
        match git.commit_wip(&b.name, &format!("WIP: stopped by {reason}")) {
            Ok(Some(hash)) => {
                store.append(feature, &make("implementation", now, "core", json!({"item": "commit", "hash": hash, "subject": format!("WIP: stopped by {reason}")}))).map_err(lerr)?;
            }
            Ok(None) => {}
            Err(e) => {
                store.append(feature, &make("note", now, "core", json!({"text": format!("the WIP commit before the stop failed: {e}")}))).map_err(lerr)?;
            }
        }
    }
    store.append(feature, &make("state", now, "task-manager", json!({"state": "stopped", "reason": reason, "boot": boot}))).map_err(lerr)?;
    // the stop leaves the feature `ahead` until merged: best effort, a git failure must not undo the record
    let _ = refresh_merge(store, git, feature, upstream, now);
    Ok(())
}

/// Recomputes the merge status of every feature that has a branch (at the start of the IDE and every hour). Errors are returned per
/// feature, never fatal.
pub fn refresh_all(store: &dyn FeatureStore, git: &dyn GitProbe, upstream: &str, now: u64) -> Vec<(String, String)> {
    let mut errs = Vec::new();
    for id in store.features().unwrap_or_default() {
        if let Err(e) = refresh_merge(store, git, &id, upstream, now) {
            errs.push((id, e));
        }
    }
    errs
}

/// One line of the Features list.
#[derive(Debug, Clone, PartialEq)]
pub struct FeatureRow {
    pub feature: Feature,
    /// Commits ahead of the release and nobody working on them.
    pub orphan: bool,
}

fn is_active(f: &Feature) -> bool {
    matches!(f.state, Some(StateName::Running) | Some(StateName::NeedsYou) | Some(StateName::Queued))
}

/// Every feature, folded; orphans first, then the rest by id.
pub fn list_rows(store: &dyn FeatureStore) -> Result<Vec<FeatureRow>, String> {
    let mut rows = Vec::new();
    for id in store.features().map_err(lerr)? {
        let f = fold(&store.events(&id).map_err(lerr)?);
        let f = if f.id.is_empty() { Feature { id: id.clone(), ..f } } else { f };
        let orphan = matches!(f.merge, MergeStatus::Ahead(n) if n > 0) && !is_active(&f);
        rows.push(FeatureRow { feature: f, orphan });
    }
    rows.sort_by(|a, b| b.orphan.cmp(&a.orphan).then_with(|| a.feature.id.cmp(&b.feature.id)));
    Ok(rows)
}

// ---- F-IDE-29: decisions and the implementation trail -------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Default)]
pub struct DecisionInput {
    pub what: String,
    pub why: String,
    pub alternatives: Vec<String>,
    pub links: Vec<String>,
}

/// Records a decision with its reason. `who` is the person or `agent:<name>`. A decision without a reason is refused.
pub fn decide(store: &dyn FeatureStore, feature: &str, d: &DecisionInput, who: &str, now: u64) -> Result<(), String> {
    load(store, feature)?;
    if d.what.trim().is_empty() {
        return Err("say what was decided".into());
    }
    if d.why.trim().is_empty() {
        return Err("say why it was decided (a decision without its reason is not recorded)".into());
    }
    store.append(feature, &make("decision", now, who, json!({"what": d.what.trim(), "why": d.why.trim(), "alternatives": d.alternatives, "decided_by": who, "links": d.links}))).map_err(lerr)
}

/// Records a free note.
pub fn add_note(store: &dyn FeatureStore, feature: &str, text: &str, who: &str, now: u64) -> Result<(), String> {
    load(store, feature)?;
    if text.trim().is_empty() {
        return Err("the note is empty".into());
    }
    store.append(feature, &make("note", now, who, json!({"text": text.trim()}))).map_err(lerr)
}

/// Records a commit of the feature's work.
pub fn record_commit(store: &dyn FeatureStore, feature: &str, hash: &str, subject: &str, files: &[String], by: &str, now: u64) -> Result<(), String> {
    load(store, feature)?;
    store.append(feature, &make("implementation", now, by, json!({"item": "commit", "hash": hash, "subject": subject, "files": files}))).map_err(lerr)
}

/// Records one test run: the exact command, `red` or `green`, the counts and the host.
#[allow(clippy::too_many_arguments)]
pub fn record_test_run(store: &dyn FeatureStore, feature: &str, command: &str, phase: &str, passed: u32, failed: u32, host: &str, by: &str, now: u64) -> Result<(), String> {
    load(store, feature)?;
    if phase != "red" && phase != "green" {
        return Err(format!("a test run is `red` or `green`, not `{phase}`"));
    }
    store.append(feature, &make("implementation", now, by, json!({"item": "test_run", "command": command, "phase": phase, "passed": passed, "failed": failed, "host": host}))).map_err(lerr)
}

/// F-SDK-7411: the tokens an agent reported for the task it was working on (a running total). Nothing is written for zero (the agent reported none:
/// `feature_progress` then says `tokens unknown`, never an estimate), and a feature the ledger does not know is refused.
pub fn record_tokens(store: &dyn FeatureStore, feature: &str, tokens: u64, by: &str, now: u64) -> Result<(), String> {
    load(store, feature)?;
    if tokens == 0 {
        return Err("the agent reported no tokens, so none are written".into());
    }
    store.append(feature, &make("implementation", now, by, json!({"item": "tokens", "tokens": tokens}))).map_err(lerr)
}

/// Records a change of a FEATURES.md row: (Impl, Test) before and after.
pub fn record_row_change(store: &dyn FeatureStore, feature: &str, row: &str, before: (u32, u32), after: (u32, u32), by: &str, now: u64) -> Result<(), String> {
    load(store, feature)?;
    store.append(feature, &make("implementation", now, by, json!({"item": "row_change", "row": row, "impl_before": before.0, "test_before": before.1, "impl_after": after.0, "test_after": after.1}))).map_err(lerr)
}

// ---- F-IDE-70 / F-IDE-71: the facts of a task, written by the core when it ends -------------------------------------------------

/// What [`record_task_facts`] wrote. `notes` names what git could not answer (nothing is hidden; nothing fails).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TaskFacts {
    pub commits: usize,
    pub row_changes: usize,
    pub notes: Vec<String>,
}

/// The `(impl, test)` numbers of every row of a FEATURES.md text, by row id: the first `N/M` cell after the id of a `| F-... |` line.
pub fn parse_row_numbers(text: &str) -> std::collections::BTreeMap<String, (u32, u32)> {
    let mut m = std::collections::BTreeMap::new();
    for line in text.lines() {
        let cells: Vec<&str> = line.split('|').map(|c| c.trim()).collect();
        // cells[0] is the empty text before the first bar
        let Some(id) = cells.get(1).filter(|c| c.starts_with("F-")) else { continue };
        let nums = cells.iter().skip(2).find_map(|c| {
            let (a, b) = c.split_once('/')?;
            Some((a.parse::<u32>().ok()?, b.parse::<u32>().ok()?))
        });
        if let Some(n) = nums {
            m.insert((*id).to_string(), n);
        }
    }
    m
}

fn same_commit(a: &str, b: &str) -> bool {
    !a.is_empty() && !b.is_empty() && (a.starts_with(b) || b.starts_with(a))
}

/// When a task ends or stops: records every commit of the task's branch (`git log base..branch`) once by hash, and every FEATURES.md row
/// whose (Impl, Test) differs between `base` and the branch as a `row_change` (a row new on the branch counts from 0/0), once per
/// before/after pair. Written by the core itself ("core"), so nobody types them. A git answer that fails is a line in `notes` and no
/// event is written for it: the ledger must not fill with noise. Only a feature missing from the ledger is an error.
pub fn record_task_facts(store: &dyn FeatureStore, git: &dyn GitProbe, feature: &str, upstream: &str, features_path: &str, now: u64) -> Result<TaskFacts, String> {
    let f = fold(&load(store, feature)?);
    let mut r = TaskFacts::default();
    let Some(b) = f.branch.as_ref() else {
        r.notes.push(format!("{feature} has no branch recorded, nothing to read from git"));
        return Ok(r);
    };
    let base = b.base.clone().filter(|x| !x.is_empty()).unwrap_or_else(|| upstream.to_string());
    match git.commits(&base, &b.name) {
        Ok(out) => {
            let mut known: Vec<String> = f.implementation.iter().filter(|i| i.item == "commit").filter_map(|i| i.hash.clone()).collect();
            for line in out.lines() {
                let (hash, subject) = line.split_once('\t').unwrap_or((line, ""));
                let hash = hash.trim();
                if hash.is_empty() || known.iter().any(|k| same_commit(k, hash)) {
                    continue;
                }
                record_commit(store, feature, hash, subject.trim(), &[], "core", now)?;
                known.push(hash.to_string());
                r.commits += 1;
            }
        }
        Err(e) => r.notes.push(format!("cannot list the commits of {}: {e}", b.name)),
    }
    match (git.show_file(&base, features_path), git.show_file(&b.name, features_path)) {
        (Ok(before), Ok(after)) => {
            let (before, after) = (parse_row_numbers(&before), parse_row_numbers(&after));
            for (row, a) in &after {
                let was = before.get(row).copied().unwrap_or((0, 0));
                let done = f.implementation.iter().any(|i| i.item == "row_change" && i.row.as_deref() == Some(row) && i.impl_before == Some(was.0) && i.test_before == Some(was.1) && i.impl_after == Some(a.0) && i.test_after == Some(a.1));
                if was != *a && !done {
                    record_row_change(store, feature, row, was, *a, "core", now)?;
                    r.row_changes += 1;
                }
            }
        }
        _ => r.notes.push(format!("cannot read {features_path} at {base} and {}: no row change is recorded", b.name)),
    }
    Ok(r)
}

// ---- F-IDE-33: import ---------------------------------------------------------------------------------------------------------------------

/// What an import did.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ImportReport {
    pub imported: usize,
    /// Lines whose feature was in the ledger already (an import never adds twice).
    pub already: usize,
    /// Lines refused, each with its reason.
    pub skipped: Vec<String>,
    /// Branches left for the next pass (one pass asks `git cherry` for at most [`CHERRY_CAP`] branches).
    pub left: usize,
}

/// The ledger id of a lane's branch: `lane-` and the branch name with `/` written as `--`.
pub fn lane_feature_id(branch: &str) -> String {
    let body: String = branch.chars().map(|c| if c == '/' { "--".to_string() } else if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' { c.to_string() } else { "_".to_string() }).collect();
    format!("lane-{body}")
}

/// Imports `docs/development/LANE-LEDGER.txt` (`branch<TAB>state<TAB>note` per line, `#` comments): each lane becomes a feature with
/// its branch and merge status, so no lane of 2026-11-29 is lost. A line with an unknown state or an empty note is skipped and named.
pub fn import_lane_ledger(store: &dyn FeatureStore, text: &str, now: u64) -> Result<ImportReport, String> {
    let mut r = ImportReport::default();
    for line in text.lines() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = line.splitn(3, '\t').collect();
        let (branch, state, note) = (parts[0].trim(), parts.get(1).map(|s| s.trim()).unwrap_or(""), parts.get(2).map(|s| s.trim()).unwrap_or(""));
        if !["merged", "superseded", "parked", "site", "open"].contains(&state) {
            r.skipped.push(format!("{branch}: unknown state `{state}`"));
            continue;
        }
        if note.is_empty() {
            r.skipped.push(format!("{branch}: no note"));
            continue;
        }
        let id = lane_feature_id(branch);
        if !store.events(&id).map_err(lerr)?.is_empty() {
            r.already += 1;
            continue;
        }
        let by = "import:lane-ledger";
        let fields = if state == "site" { json!({"kind": "site"}) } else { json!({}) };
        store.append(&id, &make("opened", now, by, json!({"feature": id, "title": branch, "summary": note, "fields": fields}))).map_err(lerr)?;
        store.append(&id, &make("branch", now, by, json!({"name": branch}))).map_err(lerr)?;
        let merge = match state {
            "merged" => Some(json!({"status": "merged", "how": "lane ledger", "hash": note})),
            "superseded" => Some(json!({"status": "superseded", "superseded_by": note})),
            "parked" => Some(json!({"status": "parked", "why": note})),
            _ => None,
        };
        if let Some(m) = merge {
            store.append(&id, &make("merge", now, by, m)).map_err(lerr)?;
        }
        if state == "open" {
            store.append(&id, &make("state", now, by, json!({"state": "running"}))).map_err(lerr)?;
        }
        if state == "site" {
            store.append(&id, &make("note", now, by, json!({"text": format!("not product code: {note}")}))).map_err(lerr)?;
        }
        r.imported += 1;
    }
    Ok(r)
}

/// The most branches one import pass asks `git cherry` about, one git process each. A repository can have thousands of branches; the rest are
/// imported by the next pass and the report says how many are left. Branches already inside the upstream need no cherry (see [`GitProbe::merged_into`]).
pub const CHERRY_CAP: usize = 100;

/// Imports the local git branches that no feature records (today's branches), with their merge status read from git by content.
/// One pass: branches that are ancestors of the upstream come from one git call; at most [`CHERRY_CAP`] other branches are asked one by one;
/// `left` in the report says how many wait for the next pass.
pub fn import_branches(store: &dyn FeatureStore, git: &dyn GitProbe, upstream: &str, now: u64) -> Result<ImportReport, String> {
    import_pass(store, git, upstream, now, CHERRY_CAP, &mut std::collections::HashSet::new())
}

/// Passes until no branch is left (a branch git refused is said once in `skipped` and not asked again).
pub fn import_branches_all(store: &dyn FeatureStore, git: &dyn GitProbe, upstream: &str, now: u64) -> Result<ImportReport, String> {
    let mut tried = std::collections::HashSet::new();
    let mut total = ImportReport::default();
    let mut first = true;
    loop {
        let r = import_pass(store, git, upstream, now, CHERRY_CAP, &mut tried)?;
        let left = r.left;
        // `already` of a later pass counts the branches the earlier passes wrote: only the first pass's count is the true one
        total.imported += r.imported;
        if std::mem::take(&mut first) {
            total.already = r.already;
        }
        total.skipped.extend(r.skipped);
        total.left = left;
        if left == 0 {
            return Ok(total);
        }
    }
}

fn import_pass(store: &dyn FeatureStore, git: &dyn GitProbe, upstream: &str, now: u64, cap: usize, tried: &mut std::collections::HashSet<String>) -> Result<ImportReport, String> {
    let mut r = ImportReport::default();
    // None when the probe cannot say (every branch is then asked with cherry, as before)
    let merged: std::collections::HashMap<String, String> = git.merged_into(upstream).map(|v| v.into_iter().collect()).unwrap_or_default();
    let mut asked = 0usize;
    for branch in git.branches()? {
        if branch == upstream || tried.contains(&branch) {
            continue;
        }
        let id = lane_feature_id(&branch);
        if !store.events(&id).map_err(lerr)?.is_empty() {
            r.already += 1;
            continue;
        }
        let by = "import:git";
        let body = if let Some(hash) = merged.get(&branch) {
            if hash.is_empty() {
                json!({"status": "open"})
            } else {
                json!({"status": "merged", "how": "inside the upstream (git branch --merged)", "hash": hash})
            }
        } else {
            if asked >= cap {
                r.left += 1;
                continue;
            }
            asked += 1;
            tried.insert(branch.clone());
            let cherry = match git.cherry(upstream, &branch) {
                Ok(c) => c,
                Err(e) => {
                    r.skipped.push(format!("{branch}: {e}"));
                    continue;
                }
            };
            match merge_status_of(&parse_cherry(&cherry)) {
                MergeStatus::Ahead(n) => json!({"status": "ahead", "ahead": n}),
                MergeStatus::Merged { how, hash } => json!({"status": "merged", "how": how, "hash": hash}),
                _ => json!({"status": "open"}),
            }
        };
        store.append(&id, &make("opened", now, by, json!({"feature": id, "title": branch, "summary": "a branch found in git that the ledger did not know"}))).map_err(lerr)?;
        store.append(&id, &make("branch", now, by, json!({"name": branch}))).map_err(lerr)?;
        store.append(&id, &make("merge", now, by, body)).map_err(lerr)?;
        r.imported += 1;
    }
    Ok(r)
}

// ---- F-IDE-36: restart detection and the resume card ---------------------------------------------------------------------------------

/// At the start of the core: every feature whose last state is running or needs-you under an older boot id gets an `interrupted`
/// state with the place it stopped (branch, last commit, session, last progress text) and the cause. Returns the features marked.
/// A second call writes nothing new (the last state is no longer running).
pub fn detect_restart(store: &dyn FeatureStore, boot: &str, cause: Option<&str>, now: u64) -> Result<Vec<String>, String> {
    let mut hit = Vec::new();
    for id in store.features().map_err(lerr)? {
        let ev = store.events(&id).map_err(lerr)?;
        if !interrupted_since(&ev, boot) {
            continue;
        }
        let f = fold(&ev);
        let last_commit = f.implementation.iter().rev().find(|i| i.item == "commit").and_then(|i| i.hash.clone());
        let plan_step = f.progress.as_ref().and_then(|p| p.text.clone().or_else(|| p.left.clone()));
        let session = f.agents.last().and_then(|a| a.session.clone());
        let place = json!({"plan_step": plan_step, "session_id": session, "branch": f.branch.as_ref().map(|b| b.name.clone()), "last_commit": last_commit});
        let cause = cause.unwrap_or("unknown (power cut or crash)");
        store.append(&id, &make("state", now, "core", json!({"state": "interrupted", "cause": cause, "boot": boot, "place": place}))).map_err(lerr)?;
        hit.push(id);
    }
    Ok(hit)
}

/// One interrupted feature on the card.
#[derive(Debug, Clone, PartialEq)]
pub struct CardItem {
    pub feature: String,
    pub title: String,
    pub agent_kind: String,
    pub place: Place,
    pub cause: String,
    /// How a resume would go (per agent, see [`resume_mode`]).
    pub mode: ResumeMode,
}

/// The card shown after sign-in and when the AI IDE opens.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ResumeCard {
    pub items: Vec<CardItem>,
}

impl ResumeCard {
    /// "3 tasks were running when this computer restarted"
    pub fn title(&self) -> String {
        let n = self.items.len();
        format!("{n} task{} {} running when this computer restarted", if n == 1 { "" } else { "s" }, if n == 1 { "was" } else { "were" })
    }
}

/// The interrupted features, in id order. Empty when none (no card is shown).
pub fn resume_card(store: &dyn FeatureStore) -> Result<ResumeCard, String> {
    let mut items = Vec::new();
    for id in store.features().map_err(lerr)? {
        let f = fold(&store.events(&id).map_err(lerr)?);
        if f.state != Some(StateName::Interrupted) {
            continue;
        }
        let place = f.place.clone().unwrap_or_default();
        let agent_kind = f.agents.last().map(|a| a.agent_kind.clone()).unwrap_or_default();
        items.push(CardItem { feature: id.clone(), title: f.title.clone(), mode: resume_mode(&agent_kind, &place), agent_kind, place, cause: f.stop_reason.clone().unwrap_or_default() });
    }
    Ok(ResumeCard { items })
}

/// The four buttons of the card.
#[derive(Debug, Clone, PartialEq)]
pub enum ResumeChoice {
    All,
    Ticked(Vec<String>),
    Leave,
    NotNow,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ChoiceOutcome {
    pub queued: Vec<String>,
    pub left: Vec<String>,
    /// True when something was queued: the task manager asks the approvals of a new start before it runs it.
    pub needs_approval: bool,
}

/// Applies the person's choice. Resume writes `queued` (never starts an agent), Leave writes `stopped` with a reason, Not now
/// writes nothing (the card comes back at the next opening).
pub fn apply_choice(store: &dyn FeatureStore, card: &ResumeCard, choice: &ResumeChoice, who: &str, now: u64) -> Result<ChoiceOutcome, String> {
    let mut out = ChoiceOutcome::default();
    for item in &card.items {
        match choice {
            ResumeChoice::NotNow => {}
            ResumeChoice::Leave => {
                store.append(&item.feature, &make("state", now, who, json!({"state": "stopped", "reason": "left stopped by the person after a restart"}))).map_err(lerr)?;
                out.left.push(item.feature.clone());
            }
            ResumeChoice::All => queue(store, item, who, now, &mut out)?,
            ResumeChoice::Ticked(ids) => {
                if ids.contains(&item.feature) {
                    queue(store, item, who, now, &mut out)?
                }
            }
        }
    }
    out.needs_approval = !out.queued.is_empty();
    Ok(out)
}

fn queue(store: &dyn FeatureStore, item: &CardItem, who: &str, now: u64, out: &mut ChoiceOutcome) -> Result<(), String> {
    store.append(&item.feature, &make("state", now, who, json!({"state": "queued"}))).map_err(lerr)?;
    out.queued.push(item.feature.clone());
    Ok(())
}

// ---- F-IDE-37: resume per agent --------------------------------------------------------------------------------------------------------

/// How an interrupted task goes on.
#[derive(Debug, Clone, PartialEq)]
pub enum ResumeMode {
    /// The agent continues its own session.
    ContinueSession { session: String },
    /// The agent starts again from the saved plan step; `sentence` says why, in words, for the card.
    FromPlanStep { step: String, sentence: String },
}

/// The agents that can continue their own session (Claude Code and the GitHub Copilot CLI by session id, the built-in assistant by
/// its saved run). Any other agent starts again from the saved plan step, and the card says so.
const SESSION_AGENTS: [&str; 3] = ["claude-code", "copilot", "built-in"];

pub fn resume_mode(agent_kind: &str, place: &Place) -> ResumeMode {
    let step = place.plan_step.clone().unwrap_or_default();
    let at = if step.is_empty() { "the start of its saved plan".to_string() } else { format!("the saved plan step “{step}”") };
    if SESSION_AGENTS.contains(&agent_kind) {
        return match &place.session_id {
            // F-IDE-81: a session named after the task (`task-<id>`) is the manager's own label, which no vendor CLI can resume: only the built-in
            // assistant keeps sessions by that name
            Some(s) if agent_kind != "built-in" && s.starts_with("task-") => ResumeMode::FromPlanStep { sentence: format!("{agent_kind} has no saved session for this task; it starts again from {at}."), step },
            Some(s) if !s.is_empty() => ResumeMode::ContinueSession { session: s.clone() },
            _ => ResumeMode::FromPlanStep { sentence: format!("{agent_kind} has no saved session for this task; it starts again from {at}."), step },
        };
    }
    let who = if agent_kind.is_empty() { "this agent" } else { agent_kind };
    ResumeMode::FromPlanStep { sentence: format!("{who} cannot continue its own session; it starts again from {at}."), step }
}

/// The per-person setting: resume interrupted work by itself after a restart. OFF by default; only the named agents, each still
/// bound by its approvals.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AutoResume {
    pub enabled: bool,
    pub agents: Vec<String>,
}

/// The features of the card that the setting lets resume without asking: none when it is off or names no agent.
pub fn auto_resume_candidates(card: &ResumeCard, s: &AutoResume) -> Vec<String> {
    if !s.enabled {
        return Vec::new();
    }
    card.items.iter().filter(|i| s.agents.contains(&i.agent_kind)).map(|i| i.feature.clone()).collect()
}

#[cfg(test)]
#[path = "featureledger_auto_tests.rs"]
mod tests;

// Real-folder and real-git runs of the ledger (lane test-b, 2026-12-10): the same functions as the tests above, on the file store in a
// temporary folder and on a real git repository.
#[cfg(test)]
#[path = "featureledger_real_tests.rs"]
mod real_tests;
