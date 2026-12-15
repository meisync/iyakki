//! The task manager's link to the feature ledger (F-IDE-60, F-IDE-61).
//!
//! WHAT: a [`LedgerHook`] holds the person's ledger store, a git probe, the upstream branch name and the boot id of this machine start.
//! The task manager ([`crate::tasks::Manager`]) calls it when a task starts, stops or ends, when it commits and when its tests run.
//!
//! WHY: the Features screen and the resume card must know every task's branch, agent, state and commits without the agent saying so
//! (docs/development/FEATURE-LEDGER-PLAN.md section 5). A failure of the ledger (disk full, a refused id) is returned as a sentence and
//! the manager audits it: it never stops or fails a task.
//!
//! HOW TO REMOVE: delete this file, the `ledger` field and the `ledger_*` calls in `tasks.rs`, `set_ledger`, and the test block at the end
//! of `tasks_tests.rs`; nothing else depends on it.

use std::sync::Arc;

use iyakki_shared::featureledger::FeatureStore;
use iyakki_shared::featureledger_auto as auto;
use iyakki_shared::featureledger_auto::GitProbe;

use crate::tasks::Task;

/// The ledger id of a task's feature: one feature per task (a feature that several tasks belong to is a later join in the ledger).
pub fn feature_of(task_id: &str) -> String {
    format!("task-{task_id}")
}

/// The passed and failed counts of a test run, summed over every cargo-style `test result: ... N passed; M failed` line of its output
/// (0, 0 when the output has none: the phase still says red or green by the exit code).
pub fn count_results(text: &str) -> (u32, u32) {
    let (mut p, mut f) = (0u32, 0u32);
    for line in text.lines().filter(|l| l.contains("test result:")) {
        for part in line.split(';') {
            let words: Vec<&str> = part.split_whitespace().collect();
            for w in words.windows(2) {
                if let Ok(n) = w[0].trim_end_matches('.').parse::<u32>() {
                    match w[1] {
                        "passed" => p = p.saturating_add(n),
                        "failed" => f = f.saturating_add(n),
                        _ => {}
                    }
                }
            }
        }
    }
    (p, f)
}

/// The ledger store and git probe the manager writes through. Cheap to clone (two `Arc`s).
#[derive(Clone)]
pub struct LedgerHook {
    pub(crate) store: Arc<dyn FeatureStore + Send + Sync>,
    pub(crate) git: Arc<dyn GitProbe + Send + Sync>,
    pub(crate) upstream: String,
    pub(crate) boot: String,
    /// Why the machine restarted, when the core knows (update, reboot, crash or power cut); `None` gives the ledger's own honest words (unknown).
    pub(crate) cause: Option<String>,
    /// The file that says the first-open import ran (kept beside the ledger).
    pub(crate) marker: Option<std::path::PathBuf>,
    /// F-IDE-74: the person's "resume interrupted work automatically" setting file (kept beside the ledger).
    pub(crate) auto_resume: Option<std::path::PathBuf>,
    /// F-IDE-81: the CLI's own session id of a task's agent, read from the core's session map (None: the agent has none, as the built-in one).
    pub(crate) cli_session: Option<CliSession>,
    /// How long `open_ide` waits for the first branch import before it returns and lets the import finish behind it.
    pub(crate) import_wait: std::time::Duration,
}

/// The markers whose first-open import is running now (one background import per person's ledger).
static IMPORTING: std::sync::Mutex<std::collections::BTreeSet<std::path::PathBuf>> = std::sync::Mutex::new(std::collections::BTreeSet::new());

struct ImportClaim(std::path::PathBuf);

impl ImportClaim {
    fn take(marker: &std::path::Path) -> Option<ImportClaim> {
        let mut g = IMPORTING.lock().unwrap_or_else(|e| e.into_inner());
        g.insert(marker.to_path_buf()).then(|| ImportClaim(marker.to_path_buf()))
    }
}

impl Drop for ImportClaim {
    fn drop(&mut self) {
        IMPORTING.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.0);
    }
}

/// Reads the vendor CLI's session id of a task (see [`LedgerHook::with_cli_session`]).
pub type CliSession = Arc<dyn Fn(&Task) -> Option<String> + Send + Sync>;

impl LedgerHook {
    pub fn new(store: Arc<dyn FeatureStore + Send + Sync>, git: Arc<dyn GitProbe + Send + Sync>, upstream: &str, boot: &str) -> LedgerHook {
        LedgerHook { store, git, upstream: upstream.to_string(), boot: boot.to_string(), cause: None, marker: None, auto_resume: None, cli_session: None, import_wait: std::time::Duration::from_millis(1500) }
    }

    /// The cause of the restart the card shows (update, reboot, crash or power cut).
    pub fn with_cause(mut self, cause: &str) -> LedgerHook {
        self.cause = Some(cause.to_string());
        self
    }

    /// Where the first-open import remembers it ran.
    pub fn with_marker(mut self, marker: std::path::PathBuf) -> LedgerHook {
        self.marker = Some(marker);
        self
    }

    /// How long the first open waits for the branch import (the rest finishes behind it).
    pub fn with_import_wait(mut self, d: std::time::Duration) -> LedgerHook {
        self.import_wait = d;
        self
    }

    /// F-IDE-81: where the CLI's own session id of a task is read from.
    pub fn with_cli_session(mut self, f: CliSession) -> LedgerHook {
        self.cli_session = Some(f);
        self
    }

    /// F-IDE-81: write the CLI's own session id of the task into the ledger when it is known and new. Never fails the task: trouble is returned as a sentence.
    pub fn sync_cli_session(&self, t: &Task, now: u64) -> Result<(), String> {
        let Some(read) = &self.cli_session else { return Ok(()) };
        match read(t) {
            Some(id) if !id.trim().is_empty() => auto::record_cli_session(&*self.store, &feature_of(&t.id), &id, now).map(|_| ()),
            _ => Ok(()),
        }
    }

    /// Where the person's automatic-resume setting is kept.
    pub fn with_auto_resume(mut self, path: std::path::PathBuf) -> LedgerHook {
        self.auto_resume = Some(path);
        self
    }

    /// F-IDE-63 / F-IDE-64: the AI IDE opens. The first time the lane ledger text and the unrecorded branches are imported; every time the
    /// restart is detected and the resume card is made. Needs a marker (see [`LedgerHook::with_marker`]).
    pub fn open_ide(&self, lane_text: Option<&str>, now: u64) -> Result<crate::ideledger::SessionReport, String> {
        let marker = self.marker.as_ref().ok_or("this ledger has no place to remember the first import")?;
        let mut r = crate::ideledger::SessionReport::default();
        if !marker.exists() {
            r.first_open = true;
            // the lane ledger is a file: in at once. The branches are asked of git, which can take minutes on a repository with thousands of
            // them: that import runs on its own thread, the open waits a short while for it and then returns with `import_pending`.
            let lanes = match lane_text {
                Some(t) => auto::import_lane_ledger(&*self.store, t, now)?,
                None => auto::ImportReport::default(),
            };
            r.import = Some(lanes);
            match ImportClaim::take(marker) {
                None => r.import_pending = true,
                Some(claim) => {
                    let (store, git, upstream, marker2) = (self.store.clone(), self.git.clone(), self.upstream.clone(), marker.clone());
                    let (tx, rx) = std::sync::mpsc::channel();
                    let spawned = std::thread::Builder::new().name("ledger-import".into()).spawn(move || {
                        let _claim = claim;
                        let b = auto::import_branches_all(&*store, &*git, &upstream, now).unwrap_or_else(|e| auto::ImportReport { skipped: vec![format!("branches: {e}")], ..Default::default() });
                        if let Some(dir) = marker2.parent() {
                            let _ = std::fs::create_dir_all(dir);
                        }
                        // the marker is written after the import: a failed write is tried again at the next open
                        let w = std::fs::write(&marker2, format!("imported at {now}\n")).map_err(|e| format!("{}: {e}", marker2.display()));
                        let _ = tx.send((b, w));
                    });
                    if let Err(e) = spawned {
                        return Err(format!("the branch import could not start: {e}"));
                    }
                    match rx.recv_timeout(self.import_wait) {
                        Ok((b, w)) => {
                            w?;
                            r.import = r.import.take().map(|l| crate::ideledger::sum(l, b));
                        }
                        Err(_) => r.import_pending = true,
                    }
                }
            }
        }
        r.interrupted = auto::detect_restart(&*self.store, &self.boot, Some(self.cause.as_deref().unwrap_or("unknown (power cut or crash)")), now)?;
        r.card = auto::resume_card(&*self.store)?;
        Ok(r)
    }

    /// F-IDE-64: every task that was running under an older boot id is marked interrupted. Returns the features marked.
    pub fn detect_restart(&self, now: u64) -> Result<Vec<String>, String> {
        auto::detect_restart(&*self.store, &self.boot, self.cause.as_deref(), now)
    }

    /// A task starts (or resumes): opens the feature when it is new, then writes branch, agent and `running` under this boot id.
    pub fn started(&self, t: &Task, now: u64) -> Result<(), String> {
        let model = (!t.model.is_empty()).then(|| t.model.clone());
        let info = auto::StartInfo { feature: feature_of(&t.id), title: t.title.clone(), summary: t.goal.clone(), branch: t.branch.clone(), base: (!t.base.is_empty()).then(|| t.base.clone()), agent_kind: t.agent.clone(), model, session: Some(self.cli_session.as_ref().and_then(|f| f(t)).filter(|s| !s.trim().is_empty()).unwrap_or_else(|| t.session.clone())), boot: self.boot.clone() };
        auto::record_start(&*self.store, &info, now)
    }

    /// F-SDK-7411: the tokens the task's agent reported so far, written when the task ends or stops. Only an external agent's own report counts (Claude
    /// Code, Copilot and custom agents give vendor counts; the built-in model's are the core's own estimates and are never written as a report), and a
    /// task whose agent reported none writes nothing.
    pub fn tokens(&self, t: &Task, now: u64) -> Result<(), String> {
        if t.tokens == 0 || matches!(t.agent.as_str(), "" | "builtin") {
            return Ok(());
        }
        auto::record_tokens(&*self.store, &feature_of(&t.id), t.tokens, "task-manager", now)
    }

    /// The task ended well.
    pub fn finished(&self, t: &Task, now: u64) -> Result<(), String> {
        let _ = self.sync_cli_session(t, now);
        let _ = self.tokens(t, now);
        auto::record_done(&*self.store, &feature_of(&t.id), &self.boot, now)?;
        self.facts(t, now)
    }

    /// F-IDE-70 / F-IDE-71: the commits and FEATURES.md row changes of the task's branch, read from the task's own tree (never the
    /// workspace), recorded once. Best effort: git trouble is returned as a sentence and the manager audits it.
    fn facts(&self, t: &Task, now: u64) -> Result<(), String> {
        let probe = auto::CliGit::new(&t.tree);
        auto::record_task_facts(&*self.store, &probe, &feature_of(&t.id), &self.upstream, "FEATURES.md", now).map(|_| ())
    }

    /// The task stopped (usage limit, crash, the person, a pause): its tree is committed as WIP first, then the stop is written.
    pub fn stopped(&self, t: &Task, reason: &str, now: u64) -> Result<(), String> {
        let _ = self.sync_cli_session(t, now);
        let _ = self.tokens(t, now);
        let probe = auto::CliGit::new(&t.tree);
        auto::record_stop(&*self.store, &probe, &feature_of(&t.id), reason, &self.boot, &self.upstream, now)?;
        self.facts(t, now)
    }

    /// A commit the manager made for the task.
    pub fn committed(&self, t: &Task, hash: &str, subject: &str, files: &[String], now: u64) -> Result<(), String> {
        auto::record_commit(&*self.store, &feature_of(&t.id), hash, subject, files, "task-manager", now)
    }

    /// A test run of the task: red when the exit code was not 0.
    pub fn tested(&self, t: &Task, command: &str, ok: bool, output: &str, now: u64) -> Result<(), String> {
        let (passed, failed) = count_results(output);
        auto::record_test_run(&*self.store, &feature_of(&t.id), command, if ok { "green" } else { "red" }, passed, failed, "this computer", "task-manager", now)
    }

    /// `refresh_all`: the merge status of every feature that has a branch. Returns the errors per feature.
    pub fn refresh(&self, now: u64) -> Vec<(String, String)> {
        auto::refresh_all(&*self.store, &*self.git, &self.upstream, now)
    }
}

/// The hook of one person's workspace: their own ledger under their home data folder, the version control of the workspace folder, the branch
/// checked out there as the upstream (`main` when it cannot be read), this machine start's boot id. A person whose folder cannot hold a ledger
/// gets `None` (no ledger is kept, nothing fails).
pub fn person_hook(data_dir: &std::path::Path, user: &str, workspace: &std::path::Path) -> Option<LedgerHook> {
    let store = crate::featuretools::open_person_ledger(data_dir, user).ok()?;
    let marker = store.root().join(".imported");
    let auto_resume = store.root().join("auto-resume.json");
    // F-IDE-75: the cause of this restart from the core's own log folder and the update flow's marker (`update-applied` in the data folder)
    let cause = crate::ideledger::restart_cause_at(&iyakki_core_local::LocalCrashLog, &data_dir.join(iyakki_core_api::crashlog::LOG_SUBDIR), &data_dir.join(crate::ideledger::UPDATE_MARKER), &crate::ideledger::boot_id());
    // F-IDE-91: the workspace this person's AI IDE opened, for the Features screen's Merge and Import
    if let Err(e) = crate::ideledger::remember_workspace(store.root(), workspace) {
        log::warn!("feature ledger: remembering the workspace: {e}");
    }
    let head = auto::CliGit::new(workspace).head_branch();
    let upstream = head.filter(|b| !b.is_empty() && b != "HEAD").unwrap_or_else(|| "main".to_string());
    Some(LedgerHook::new(store, Arc::new(auto::CliGit::new(workspace)), &upstream, &crate::ideledger::boot_id()).with_marker(marker).with_auto_resume(auto_resume).with_cause(cause))
}
