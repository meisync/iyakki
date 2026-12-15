//! The real feature-ledger facet (F-IDE-72, decision D-1202-1): [`iyakki_agent_api::FeatureLedger`] over each person's own ledger.
//!
//! WHAT: `rows` and `card` read the ledger of the account named in the call (`featuretools::open_person_ledger`: the person's own home, a name
//! that is not an account is refused); `change` writes a decision, a note, a park or a resume/leave choice, but only after the yes
//! (`confirmed`), as the account itself (`decided_by` is the account, never a name the screen sends), and refuses text that holds a credential
//! (`notes::refuse_secret`, the same rule as the chat tools). Without the yes it answers the question ([`iyakki_agent_api::question`]) and writes nothing.
//!
//! WHY: the Features screen lives in the UI program; the ledger is the core's. One facet, one set of rules, for the screen and the chat tools.
//!
//! NOT HERE (new rows): merge (runs git after the question), the import button (needs the person's workspace folder through the file rules).
//!
//! HOW TO REMOVE: delete this file, `featuresledger_facet_tests.rs` and the `pub mod` line in lib.rs, then the wire (see facets_ledger.rs).

use std::path::{Path, PathBuf};

use iyakki_agent_api::{auto_resume_question, question, FeatureLedger, LedgerAutoResume, LedgerCard, LedgerChange, LedgerDetail, LedgerGroup, LedgerNode, LedgerReply, LedgerRow};
use iyakki_shared::featureledger::{check_id, Event, FeatureStore, MergeStatus, StateName, SCHEMA_VERSION};
use iyakki_shared::featureledger_auto as auto;
use iyakki_shared::featureledger_dag::{layout, plain_list, NodeAction};

/// The most text one decision, note or reason may hold.
const MAX_TEXT: usize = 4000;
/// The largest FEATURES.md the feature map reads.
const MAX_FEATURES_FILE: u64 = 8 * 1024 * 1024;

/// Where the account's own policy comes from (F-IDE-106): the composition root gives the accounts' policy of the machine. `None` for a name: the
/// policy cannot be read now.
pub type PolicySource = std::sync::Arc<dyn Fn(&str) -> Option<iyakki_sec::policy::Policy> + Send + Sync>;

pub struct RealFeatureLedger {
    data: PathBuf,
    /// F-IDE-106: the account's own policy; without it only the roots decide (a program that has no accounts at hand).
    policy: Option<PolicySource>,
    /// The boot id to compare with (None: this machine start's own, read from the kernel); tests name one.
    boot: Option<String>,
}

impl RealFeatureLedger {
    /// Over the core's data folder (each person's ledger is under their own home there).
    pub fn new(data: &Path) -> RealFeatureLedger {
        RealFeatureLedger { data: data.to_path_buf(), policy: None, boot: None }
    }

    /// The same ledger that applies the account's own read and write folders (its policy) to the remembered workspace (F-IDE-106).
    pub fn with_policy(mut self, source: PolicySource) -> RealFeatureLedger {
        self.policy = Some(source);
        self
    }

    /// The same ledger with a named boot id (tests; the real core reads the kernel's).
    pub fn with_boot(mut self, boot: &str) -> RealFeatureLedger {
        self.boot = Some(boot.to_string());
        self
    }

    /// The workspace the person's AI IDE opened last (F-IDE-91), or the sentence that says what to do.
    ///
    /// F-IDE-98: the remembered folder is checked again at the moment of use against the account's file roots and its policy (the folder was
    /// allowed when the IDE passed it; the person may have taken it out of their list, or the path may lead elsewhere now): where the path leads,
    /// after links are followed, must be inside the roots, and a merge needs a granted host folder to be writable. `write`: a merge.
    fn workspace(&self, user: &str, store: &iyakki_shared::featureledger::FileStore, write: bool) -> Result<PathBuf, String> {
        let ws = crate::ideledger::remembered_workspace(store.root()).ok_or_else(|| "the core does not know your workspace yet: Open the AI IDE on your workspace first; nothing was done".to_string())?;
        let real = std::fs::canonicalize(&ws).map_err(|e| format!("your workspace cannot be read now ({e}); nothing was done"))?;
        // the roots are the person's home, the workspaces on their list and the host folders they granted; with the account's own policy (F-IDE-106) its
        // narrower read folders count as roots, and a folder that is not the person's home must also be one the policy lets the account read (and, for a
        // merge, write): the person's list does not widen what the account may do. A granted host folder keeps its own read-only rule.
        let policy = match &self.policy {
            Some(source) => source(user).ok_or_else(|| "your account's policy cannot be read now: nothing was done".to_string())?,
            None => iyakki_sec::policy::Role::Guest.template(),
        };
        let roots = crate::scope::file_roots(&policy, user, &self.data);
        let granted_read_only = roots.mount_of(&real).is_some_and(|m| write && !m.write);
        let refused = || "the workspace the AI IDE opened is not inside the folders you allowed (or not for this change): open the AI IDE on a workspace of yours again; nothing was done".to_string();
        if !roots.contains(&real) || granted_read_only {
            return Err(refused());
        }
        if self.policy.is_some() && roots.mount_of(&real).is_none() && !real.starts_with(&roots.home) {
            let text = real.to_string_lossy();
            if !policy.allows_read(user, &text) {
                return Err(refused());
            }
            if write && !policy.allows_write(user, &text) {
                return Err("your account may read but not change files in the workspace the AI IDE opened: a merge needs a folder your account may write; nothing was done".to_string());
            }
        }
        Ok(real)
    }

    fn store(&self, user: &str) -> Result<std::sync::Arc<iyakki_shared::featureledger::FileStore>, String> {
        crate::featuretools::open_person_ledger(&self.data, user)
    }
}

fn merge_word(m: &MergeStatus) -> String {
    match m {
        MergeStatus::Open => "open".into(),
        MergeStatus::Ahead(n) => format!("ahead by {n}"),
        MergeStatus::Merged { how, hash } => format!("merged ({how}{})", if hash.is_empty() { String::new() } else { format!(" {hash}") }),
        MergeStatus::Superseded { by } => format!("superseded by {by}"),
        MergeStatus::Parked { why } => format!("parked: {why}"),
        MergeStatus::Abandoned { why } => format!("abandoned: {why}"),
    }
}

fn state_word(s: Option<StateName>) -> &'static str {
    match s {
        Some(StateName::Queued) => "queued",
        Some(StateName::Running) => "running",
        Some(StateName::NeedsYou) => "needs you",
        Some(StateName::Stopped) => "stopped",
        Some(StateName::Interrupted) => "interrupted",
        Some(StateName::Done) => "done",
        None => "",
    }
}

/// A `merge` event with the status `merged` (once: a feature already recorded as merged gets nothing new).
fn mark_merged(store: &dyn FeatureStore, feature: &str, how: &str, hash: &str, user: &str) -> Result<(), String> {
    let f = iyakki_shared::featureledger::fold(&store.events(feature).map_err(|e| e.to_string())?);
    if matches!(f.merge, MergeStatus::Merged { .. }) {
        return Ok(());
    }
    let ev = Event::from_json(&serde_json::json!({"kind": "merge", "at": now(), "by": user, "v": SCHEMA_VERSION, "status": "merged", "how": how, "hash": hash})).map_err(|e| e.to_string())?;
    store.append(feature, &ev).map_err(|e| e.to_string())
}

fn now() -> u64 {
    crate::clock::now_unix().max(0) as u64
}

/// Text a change carries: not empty, not too long, no credential.
fn typed(text: &str, what: &str) -> Result<String, String> {
    let t = text.trim();
    if t.is_empty() {
        return Err(format!("say {what}"));
    }
    if t.chars().count() > MAX_TEXT {
        return Err(format!("{what} is too long (at most {MAX_TEXT} characters)"));
    }
    iyakki_shared::notes::refuse_secret(t)?;
    Ok(t.to_string())
}

impl FeatureLedger for RealFeatureLedger {
    fn rows(&self, user: &str) -> Result<Vec<LedgerRow>, String> {
        let store = self.store(user)?;
        Ok(auto::list_rows(&*store)?
            .into_iter()
            .map(|r| {
                let f = r.feature;
                LedgerRow {
                    id: f.id.clone(),
                    title: f.title.clone(),
                    branch: f.branch.as_ref().map(|b| b.name.clone()).unwrap_or_default(),
                    merge: merge_word(&f.merge),
                    agent: f.agents.last().map(|a| a.agent_kind.clone()).unwrap_or_default(),
                    state: state_word(f.state).to_string(),
                    orphan: r.orphan,
                    start: f.start,
                    end: f.end,
                }
            })
            .collect())
    }

    fn card(&self, user: &str) -> Result<Vec<LedgerCard>, String> {
        let store = self.store(user)?;
        Ok(auto::resume_card(&*store)?
            .items
            .into_iter()
            .map(|i| LedgerCard {
                how: match &i.mode {
                    auto::ResumeMode::ContinueSession { .. } => "continues its own session".to_string(),
                    auto::ResumeMode::FromPlanStep { sentence, .. } if !sentence.is_empty() => sentence.clone(),
                    auto::ResumeMode::FromPlanStep { .. } => "starts again from the saved plan step".to_string(),
                },
                feature: i.feature,
                title: i.title,
                agent: i.agent_kind,
                cause: i.cause,
            })
            .collect())
    }

    fn restart_card(&self, user: &str) -> Result<Vec<LedgerCard>, String> {
        let store = self.store(user)?;
        let boot = self.boot.clone().unwrap_or_else(crate::ideledger::boot_id);
        let cause = crate::ideledger::restart_cause_at(&iyakki_core_local::LocalCrashLog, &self.data.join(iyakki_core_api::crashlog::LOG_SUBDIR), &self.data.join(crate::ideledger::UPDATE_MARKER), &boot);
        auto::detect_restart(&*store, &boot, Some(cause), now())?;
        self.card(user)
    }

    fn change(&self, user: &str, change: LedgerChange, feature: &str, what: &str, why: &str, ids: &[String], confirmed: bool) -> Result<LedgerReply, String> {
        let store = self.store(user)?;
        // the checks come first, so a question is never asked about a change that would be refused
        let needs_feature = matches!(change, LedgerChange::Decide | LedgerChange::Note | LedgerChange::Park);
        if needs_feature {
            check_id(feature).map_err(|e| e.to_string())?;
            if store.events(feature).map_err(|e| e.to_string())?.is_empty() {
                return Err(format!("{feature} is not in the ledger"));
            }
        }
        let (what, why) = match change {
            LedgerChange::Decide => (typed(what, "what was decided")?, typed(why, "why it was decided (a decision without its reason is not recorded)")?),
            LedgerChange::Note => (typed(what, "the note")?, String::new()),
            LedgerChange::Park => (typed(what, "why it is parked")?, String::new()),
            _ => (String::new(), String::new()),
        };
        if !confirmed {
            return Ok(LedgerReply { done: false, text: question(change, feature, ids) });
        }
        let t = now();
        let text = match change {
            LedgerChange::Decide => {
                auto::decide(&*store, feature, &auto::DecisionInput { what, why, alternatives: Vec::new(), links: Vec::new() }, user, t)?;
                format!("Recorded the decision on {feature}.")
            }
            LedgerChange::Note => {
                auto::add_note(&*store, feature, &what, user, t)?;
                format!("Added the note to {feature}.")
            }
            LedgerChange::Park => {
                // a `merge` event with the status `parked`: the feature stays in the ledger, the reason is kept, the history is not touched
                let ev = Event::from_json(&serde_json::json!({"kind": "merge", "at": t, "by": user, "v": SCHEMA_VERSION, "status": "parked", "why": what})).map_err(|e| e.to_string())?;
                store.append(feature, &ev).map_err(|e| e.to_string())?;
                format!("Parked {feature}.")
            }
            LedgerChange::Resume | LedgerChange::Leave => {
                let card = auto::resume_card(&*store)?;
                let choice = match (change, ids.is_empty()) {
                    (LedgerChange::Leave, _) => auto::ResumeChoice::Leave,
                    (_, true) => auto::ResumeChoice::All,
                    (_, false) => auto::ResumeChoice::Ticked(ids.to_vec()),
                };
                let out = auto::apply_choice(&*store, &card, &choice, user, t)?;
                if change == LedgerChange::Leave {
                    format!("Left {} stopped.", out.left.len())
                } else if out.queued.is_empty() {
                    "Nothing was queued: none of those features is interrupted.".to_string()
                } else {
                    format!("Queued {} to resume: {}. Nothing has started: starting an agent asks the approvals of a new start.", out.queued.len(), out.queued.join(", "))
                }
            }
        };
        Ok(LedgerReply { done: true, text })
    }

    /// F-IDE-85: the whole story of one feature of the account's own ledger, the graph laid out by the model's own `layout` (the same
    /// columns, rows and colour words the chat tools and the plain list use).
    fn detail(&self, user: &str, feature: &str) -> Result<LedgerDetail, String> {
        let store = self.store(user)?;
        check_id(feature).map_err(|e| e.to_string())?;
        let ev = store.events(feature).map_err(|e| e.to_string())?;
        if ev.is_empty() {
            return Err(format!("{feature} is not in the ledger"));
        }
        let f = iyakki_shared::featureledger::fold(&ev);
        let l = layout(&f.graph);
        let implementation = f
            .implementation
            .iter()
            .map(|i| match i.item.as_str() {
                "commit" => format!("commit {} {}", i.hash.as_deref().unwrap_or("?"), i.subject.as_deref().unwrap_or("")).trim().to_string(),
                "test_run" => format!("test run [{}] {} ({} passed, {} failed)", i.phase.as_deref().unwrap_or("?"), i.command.as_deref().unwrap_or("?"), i.passed.unwrap_or(0), i.failed.unwrap_or(0)),
                "row_change" => format!("row {} Impl {} to {}, Test {} to {}", i.row.as_deref().unwrap_or("?"), i.impl_before.unwrap_or(0), i.impl_after.unwrap_or(0), i.test_before.unwrap_or(0), i.test_after.unwrap_or(0)),
                other => other.to_string(),
            })
            .collect();
        Ok(LedgerDetail {
            id: f.id.clone(),
            title: f.title.clone(),
            branch: f.branch.as_ref().map(|b| b.name.clone()).unwrap_or_default(),
            merge: merge_word(&f.merge),
            agent: f.agents.last().map(|a| a.agent_kind.clone()).unwrap_or_default(),
            state: state_word(f.state).to_string(),
            orphan: false,
            start: f.start,
            end: f.end,
            summary: f.summary.clone(),
            decisions: f.decisions.iter().map(|d| (d.what.clone(), d.why.clone().unwrap_or_default(), d.decided_by.clone().unwrap_or_else(|| d.by.clone()))).collect(),
            implementation,
            notes: f.notes.iter().map(|n| format!("{}: {}", n.by, n.text)).collect(),
            agents: f.agents.iter().map(|a| format!("{}{}", a.agent_kind, a.model.as_ref().map(|m| format!(" ({m})")).unwrap_or_default())).collect(),
            nodes: l.nodes.iter().map(|n| LedgerNode { id: n.id.clone(), label: n.label.clone(), col: n.col, row: n.row, colour: n.colour.word().to_string(), critical: n.critical, resume: n.actions.contains(&NodeAction::Resume), retry: n.actions.contains(&NodeAction::Retry) }).collect(),
            edges: l.edges.clone(),
            cols: l.cols,
            rows: l.rows,
            graph_notes: l.notes.clone(),
            plain: plain_list(&f.graph),
        })
    }

    /// F-IDE-91: merge the feature's branch into the branch checked out in the workspace the person's AI IDE opened. The question comes first and
    /// nothing runs before the yes. Only the feature id comes from the screen: the branch is read from the account's own ledger and checked as a
    /// branch name, the folder is the one the core remembered, and git refuses (in words, nothing changed) a dirty workspace or a conflict.
    fn merge(&self, user: &str, feature: &str, confirmed: bool) -> Result<LedgerReply, String> {
        let store = self.store(user)?;
        check_id(feature).map_err(|e| e.to_string())?;
        let ev = store.events(feature).map_err(|e| e.to_string())?;
        if ev.is_empty() {
            return Err(format!("{feature} is not in the ledger"));
        }
        let branch = iyakki_shared::featureledger::fold(&ev).branch.map(|b| b.name).filter(|b| !b.is_empty()).ok_or_else(|| format!("{feature} has no branch recorded: nothing was merged"))?;
        let ws = self.workspace(user, &store, true)?;
        if !confirmed {
            return Ok(LedgerReply { done: false, text: iyakki_agent_api::merge_question(feature) });
        }
        let git = auto::CliGit::new(&ws);
        let (head, hash) = match git.merge_branch(&branch) {
            Ok(x) => x,
            Err(e) if e.contains("already in") => {
                // the ledger catches up with git, and the person is told it was already merged
                let head = git.head_branch().unwrap_or_default();
                mark_merged(&*store, feature, &format!("already in {head}"), "", user)?;
                return Ok(LedgerReply { done: true, text: format!("{feature} was already merged: {e}") });
            }
            Err(e) => return Err(e),
        };
        // `git cherry` is empty once a branch is in the release, which the ledger reads as "open" unless it was ahead before: the merge is written as what it is
        mark_merged(&*store, feature, &format!("merged into {head}"), &hash, user)?;
        Ok(LedgerReply { done: true, text: format!("Merged {branch} into {head} ({hash}).") })
    }

    /// F-SDK-7411: the feature map. Reads `FEATURES.md` of the workspace the person's AI IDE opened (the folder the core remembered, F-IDE-91),
    /// only a plain file (a link is not followed, a folder is not a file) of at most 8 MB, and writes nothing. Nothing in the answer comes from
    /// the screen: not a path, not a row id. A workspace without the file answers `NO_FEATURE_FILE`.
    fn groups(&self, user: &str) -> Result<Vec<LedgerGroup>, String> {
        let store = self.store(user)?;
        let ws = self.workspace(user, &store, false)?;
        let path = ws.join("FEATURES.md");
        let meta = match std::fs::symlink_metadata(&path) {
            Ok(m) if m.is_file() => m,
            _ => return Err(iyakki_agent_api::NO_FEATURE_FILE.to_string()),
        };
        if meta.len() > MAX_FEATURES_FILE {
            return Err(format!("the feature file of this workspace is too large to read here (more than {} MB)", MAX_FEATURES_FILE / (1024 * 1024)));
        }
        let text = std::fs::read_to_string(&path).map_err(|e| format!("the feature file of this workspace could not be read: {e}"))?;
        let board = iyakki_shared::featureboard::Board::parse(&text);
        Ok(crate::featuregroups::group_rows(&board).into_iter().map(|r| LedgerGroup { group: r.group, id: r.id, status: r.status, title: r.title, waits_for: r.waits_for }).collect())
    }

    /// F-IDE-80: the person's setting file `auto-resume.json` in their own ledger folder (`load_auto_resume`, the file the core reads at the AI IDE's start).
    fn auto_resume(&self, user: &str) -> Result<LedgerAutoResume, String> {
        let store = self.store(user)?;
        let s = crate::ideledger::load_auto_resume(&store.root().join("auto-resume.json"));
        Ok(LedgerAutoResume { enabled: s.enabled, agents: s.agents })
    }

    /// F-IDE-80: asks first, then `save_auto_resume` (which refuses "on" with nobody named). Agent names are plain words: a name with a
    /// space, a slash or more than 40 characters is refused, so the file can never carry text that looks like a command.
    fn set_auto_resume(&self, user: &str, on: bool, agents: &[String], confirmed: bool) -> Result<LedgerReply, String> {
        let store = self.store(user)?;
        if agents.len() > 16 || agents.iter().any(|a| a.is_empty() || a.len() > 40 || !a.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))) {
            return Err("an agent is named by a short plain word (letters, digits, - _ .), at most 16 of them".into());
        }
        if on && agents.is_empty() {
            return Err("name at least one agent that may resume by itself, or leave this off".into());
        }
        if !confirmed {
            return Ok(LedgerReply { done: false, text: auto_resume_question(on, agents) });
        }
        crate::ideledger::save_auto_resume(&store.root().join("auto-resume.json"), &iyakki_shared::featureledger_auto::AutoResume { enabled: on, agents: if on { agents.to_vec() } else { Vec::new() } })?;
        Ok(LedgerReply { done: true, text: if on { "Automatic resume is on.".into() } else { "Automatic resume is off.".into() } })
    }

    /// F-IDE-91: the Import button. Question first; then the lane ledger file of the workspace the AI IDE opened (read through the folder, a
    /// missing file is only said) and the branches nobody recorded, each added once.
    fn import(&self, user: &str, confirmed: bool) -> Result<LedgerReply, String> {
        let store = self.store(user)?;
        let ws = self.workspace(user, &store, false)?;
        if !confirmed {
            return Ok(LedgerReply { done: false, text: iyakki_agent_api::import_question() });
        }
        let lanes = std::fs::read_to_string(ws.join("docs/development/LANE-LEDGER.txt")).ok();
        let git = auto::CliGit::new(&ws);
        let upstream = git.head_branch().unwrap_or_else(|| "main".to_string());
        let r = crate::ideledger::import_now(&*store, &git, &upstream, lanes.as_deref(), now())?;
        let skipped = if r.skipped.is_empty() { String::new() } else { format!("; skipped: {}", r.skipped.join("; ")) };
        Ok(LedgerReply { done: true, text: format!("Import done: {} imported, {} already known{skipped}.", r.imported, r.already) })
    }
}

#[cfg(test)]
#[path = "featuresledger_facet_tests.rs"]
mod tests;
