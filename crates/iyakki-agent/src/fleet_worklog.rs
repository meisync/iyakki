//! The work log of a task a host did for a master (F-FLEET-52): when it started and ended, the steps it took and the decisions it made, read from
//! the host's own feature ledger (the one the host's agent writes with `feature_note` and `feature_decide`, F-IDE-29) and sent with the hand-back,
//! so the master reviews the work with the facts in front of it and keeps them on its own feature (F-FLEET-53).
//!
//! The log is only what the host's ledger holds; nothing is made up on the way, and text that looks like a credential is dropped before it leaves.

use serde::{Deserialize, Serialize};

/// One decision of the host: what was decided and why.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkDecision {
    pub what: String,
    pub why: String,
}

/// What the host did, in the order it happened.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkLog {
    /// The host's name in the fleet.
    pub host: String,
    /// Unix seconds of the first `running` and the last end of the task (0: not known).
    pub started: u64,
    pub ended: u64,
    pub steps: Vec<String>,
    pub decisions: Vec<WorkDecision>,
}

use iyakki_shared::featureledger::{fold, Event};

const MAX_STEPS: usize = 40;
const MAX_DECISIONS: usize = 20;
const MAX_TEXT: usize = 240;

fn tidy(s: &str) -> String {
    let t: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    t.trim().chars().take(MAX_TEXT).collect()
}

fn credential(s: &str) -> bool {
    iyakki_shared::notes::refuse_secret(s).is_err()
}

impl WorkLog {
    /// The log of one feature of the host's ledger, from its events in the order they were written. Steps are what the agent noted and
    /// reported (notes, progress lines), the commits and the test runs; decisions come with their reason. A line that looks like a credential is
    /// left out. At most 40 steps and 20 decisions of 240 characters travel.
    pub fn from_events(host: &str, events: &[Event]) -> WorkLog {
        let f = fold(events);
        let mut log = WorkLog { host: tidy(host), started: f.start.unwrap_or(0), ended: f.end.unwrap_or(0), ..Default::default() };
        for e in events {
            let step = match e {
                Event::Note(n) => Some(n.text.clone()),
                Event::Progress(p) => p.text.clone(),
                Event::Implementation(i) if i.item == "commit" => Some(format!("commit {} {}", i.hash.as_deref().unwrap_or("").chars().take(8).collect::<String>(), i.subject.as_deref().unwrap_or(""))),
                Event::Implementation(i) if i.item == "test_run" => Some(format!("tests {} {}", i.command.as_deref().unwrap_or(""), i.extra.get("phase").and_then(|v| v.as_str()).unwrap_or(""))),
                Event::Decision(d) => {
                    let (what, why) = (tidy(&d.what), tidy(d.why.as_deref().unwrap_or("")));
                    if !credential(&what) && !credential(&why) && log.decisions.len() < MAX_DECISIONS {
                        log.decisions.push(WorkDecision { what, why });
                    }
                    None
                }
                _ => None,
            };
            if let Some(s) = step.map(|s| tidy(&s)).filter(|s| !s.is_empty() && !credential(s)) {
                if log.steps.len() < MAX_STEPS {
                    log.steps.push(s);
                }
            }
        }
        log
    }

    /// The log in words for a card or a note: who, when, the steps and the decisions.
    pub fn words(&self) -> String {
        let when = if self.started == 0 { "start not recorded".to_string() } else { format!("started {} (unix), ended {}", self.started, if self.ended == 0 { "not recorded".to_string() } else { self.ended.to_string() }) };
        let steps = if self.steps.is_empty() { "no steps recorded".to_string() } else { self.steps.iter().enumerate().map(|(i, s)| format!("{}. {s}", i + 1)).collect::<Vec<_>>().join(" ") };
        let decisions = if self.decisions.is_empty() { "no decisions recorded".to_string() } else { self.decisions.iter().map(|d| format!("{} (why: {})", d.what, d.why)).collect::<Vec<_>>().join("; ") };
        format!("Work log of {}: {when}. Steps: {steps}. Decisions: {decisions}.", self.host)
    }
}

impl crate::tasks::Manager {
    /// The work log of a task from this computer's own feature ledger (None when the manager has no ledger or the task left nothing in it).
    pub fn work_log(&self, task: &str, host: &str) -> Option<WorkLog> {
        let h = self.ledger()?;
        let events = h.store.events(&crate::tasks_ledger::feature_of(task)).ok()?;
        (!events.is_empty()).then(|| WorkLog::from_events(host, &events))
    }

    /// The feature ledger this manager writes to, for the master's own records of planned and reviewed work.
    pub fn ledger_store(&self) -> Option<std::sync::Arc<dyn iyakki_shared::featureledger::FeatureStore + Send + Sync>> {
        self.ledger().map(|h| h.store.clone())
    }
}
