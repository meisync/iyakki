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

use iyakki_agent_api::{auto_resume_question, question, FeatureLedger, LedgerAutoResume, LedgerCard, LedgerChange, LedgerDetail, LedgerNode, LedgerReply, LedgerRow};
use iyakki_shared::featureledger::{check_id, Event, FeatureStore, MergeStatus, StateName, SCHEMA_VERSION};
use iyakki_shared::featureledger_auto as auto;
use iyakki_shared::featureledger_dag::{layout, plain_list, NodeAction};

/// The most text one decision, note or reason may hold.
const MAX_TEXT: usize = 4000;

pub struct RealFeatureLedger {
    data: PathBuf,
}

impl RealFeatureLedger {
    /// Over the core's data folder (each person's ledger is under their own home there).
    pub fn new(data: &Path) -> RealFeatureLedger {
        RealFeatureLedger { data: data.to_path_buf() }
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

    /// F-IDE-86, the part that needs the person's workspace folder through the file rules is NOT built (new row F-IDE-90): the words say so,
    /// after the checks that can be made (the feature must be in the account's own ledger). Nothing runs here and no git is started.
    fn merge(&self, user: &str, feature: &str, _confirmed: bool) -> Result<LedgerReply, String> {
        let store = self.store(user)?;
        check_id(feature).map_err(|e| e.to_string())?;
        if store.events(feature).map_err(|e| e.to_string())?.is_empty() {
            return Err(format!("{feature} is not in the ledger"));
        }
        Err("merging needs your workspace folder through the file rules, which this core does not hold yet: nothing was merged".into())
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

    /// F-IDE-86: the same, for the import button (new row F-IDE-90).
    fn import(&self, user: &str, _confirmed: bool) -> Result<LedgerReply, String> {
        self.store(user)?;
        Err("importing needs your workspace folder through the file rules, which this core does not hold yet: nothing was imported".into())
    }
}

#[cfg(test)]
#[path = "featuresledger_facet_tests.rs"]
mod tests;
