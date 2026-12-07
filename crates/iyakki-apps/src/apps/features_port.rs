//! The SDK's `FeaturesPort` over the core's feature ledger (F-IDE-87): what the Features screen of the AI IDE and the SAMPLE pane are handed.
//!
//! WHAT: [`CoreFeaturesPort`] maps the agent API's `FeatureLedger` (the facade getter `host_probe().feature_ledger(..)`) to the SDK's plain
//! types for ONE signed-in person. The port only maps; the core decides everything (whose ledger, what a change needs, the audit line).
//!
//! RULES kept here (stricter where the plan was silent):
//! * A change goes to the core with the yes only because the SDK view asked the person first (the park form, the merge question); the core
//!   asks again on the wire when it is served from another program.
//! * `Ticked` with nothing ticked is refused here: an empty id list means "every interrupted feature" to the ledger, so it must never be
//!   sent by a click that chose nothing.
//! * Import has no question in the view, so the port asks it: the first press returns the core's question and arms the port, the second
//!   press (the person's yes) sends the import. Any other call disarms it.
//! * Retrying one task is not served by the ledger (only a whole feature resumes): the answer says so in words.
//!
//! HOW TO REMOVE: delete this file, its `pub mod` line in mod.rs and the pane's `with_features` call in sample.rs / the AI IDE tab.

use std::sync::Arc;

use iyakki_agent_api::{FeatureLedger, LedgerChange, LedgerDetail, LEDGER_UNAVAILABLE};
use iyakki_ui_sdk::features::{CardChoice, CardLine, Dag, DagNode, DecisionLine, FeatureDetail, FeatureGroup, FeatureLine, FeaturesError, FeaturesPort, NodeDo};

pub struct CoreFeaturesPort {
    ledger: Arc<dyn FeatureLedger>,
    user: String,
    /// The import question was shown and the next import press is the person's yes.
    import_armed: bool,
}

impl CoreFeaturesPort {
    /// Over a ledger the core gave (`crate::agent().host_probe().feature_ledger(data_dir)`), for `user`.
    pub fn new(ledger: Arc<dyn FeatureLedger>, user: &str) -> CoreFeaturesPort {
        CoreFeaturesPort { ledger, user: user.to_string(), import_armed: false }
    }
}

/// The core's sentence as the port's error: "no ledger here" is `Unavailable`, anything else a sentence for the person.
fn err(e: String) -> FeaturesError {
    if e == LEDGER_UNAVAILABLE {
        FeaturesError::Unavailable
    } else {
        FeaturesError::Refused(e)
    }
}

fn line_of(r: iyakki_agent_api::LedgerRow) -> FeatureLine {
    FeatureLine { id: r.id, title: r.title, branch: r.branch, merge: r.merge, agent: r.agent, state: r.state, start: r.start, end: r.end, orphan: r.orphan }
}

fn detail_of(d: LedgerDetail) -> FeatureDetail {
    FeatureDetail {
        line: FeatureLine { id: d.id, title: d.title, branch: d.branch, merge: d.merge, agent: d.agent, state: d.state, start: d.start, end: d.end, orphan: d.orphan },
        summary: d.summary,
        decisions: d.decisions.into_iter().map(|(what, why, by)| DecisionLine { what, why, by }).collect(),
        implementation: d.implementation,
        notes: d.notes,
        agents: d.agents,
        dag: Dag {
            nodes: d
                .nodes
                .into_iter()
                .map(|n| {
                    let mut offers = Vec::new();
                    if n.resume {
                        offers.push(NodeDo::Resume);
                    }
                    if n.retry {
                        offers.push(NodeDo::Retry);
                    }
                    DagNode { id: n.id, label: n.label, col: n.col, row: n.row, colour: n.colour, critical: n.critical, offers }
                })
                .collect(),
            edges: d.edges,
            cols: d.cols,
            rows: d.rows,
            notes: d.graph_notes,
            plain: d.plain,
        },
    }
}

impl FeaturesPort for CoreFeaturesPort {
    fn list(&mut self) -> Result<Vec<FeatureLine>, FeaturesError> {
        self.import_armed = false;
        self.ledger.rows(&self.user).map(|v| v.into_iter().map(line_of).collect()).map_err(err)
    }

    fn detail(&mut self, id: &str) -> Result<FeatureDetail, FeaturesError> {
        self.import_armed = false;
        self.ledger.detail(&self.user, id).map(detail_of).map_err(err)
    }

    fn card(&mut self) -> Result<Vec<CardLine>, FeaturesError> {
        self.ledger.card(&self.user).map(|v| v.into_iter().map(|c| CardLine { feature: c.feature, title: c.title, agent: c.agent, cause: c.cause, how: c.how }).collect()).map_err(err)
    }

    fn choose(&mut self, c: &CardChoice) -> Result<String, FeaturesError> {
        self.import_armed = false;
        let (change, ids): (LedgerChange, Vec<String>) = match c {
            CardChoice::All => (LedgerChange::Resume, Vec::new()),
            CardChoice::Ticked(ids) if ids.is_empty() => return Err(FeaturesError::Refused("tick the features to resume first".into())),
            CardChoice::Ticked(ids) => (LedgerChange::Resume, ids.clone()),
            CardChoice::Leave => (LedgerChange::Leave, Vec::new()),
            // "not now" changes nothing: no call reaches the core
            CardChoice::NotNow => return Ok("the card comes back at the next opening".into()),
        };
        self.ledger.change(&self.user, change, "", "", "", &ids, true).map(|r| r.text).map_err(err)
    }

    fn node(&mut self, feature: &str, _node: &str, what: NodeDo) -> Result<String, FeaturesError> {
        self.import_armed = false;
        match what {
            // only a whole feature resumes in the ledger; the answer names it
            NodeDo::Resume => self.ledger.change(&self.user, LedgerChange::Resume, "", "", "", &[feature.to_string()], true).map(|r| r.text).map_err(err),
            NodeDo::Retry => Err(FeaturesError::Refused("retrying one task is not served by this core yet; resume the feature instead".into())),
        }
    }

    fn park(&mut self, id: &str, why: &str) -> Result<String, FeaturesError> {
        self.import_armed = false;
        self.ledger.change(&self.user, LedgerChange::Park, id, why, "", &[], true).map(|r| r.text).map_err(err)
    }

    fn merge(&mut self, id: &str) -> Result<String, FeaturesError> {
        self.import_armed = false;
        // only the feature id goes down: the branch and the target are read from the ledger by the core, never from screen text
        self.ledger.merge(&self.user, id, true).map(|r| r.text).map_err(err)
    }

    /// F-SDK-7411: the feature map of the workspace the IDE opened; the core reads the file, the port only maps. A workspace with no feature
    /// file is the core's own sentence ("no feature file in this workspace"), shown as it is.
    fn groups(&mut self) -> Result<Vec<FeatureGroup>, FeaturesError> {
        self.import_armed = false;
        self.ledger.groups(&self.user).map(|v| v.into_iter().map(|g| FeatureGroup { group: g.group, id: g.id, status: g.status, title: g.title, waits_for: g.waits_for }).collect()).map_err(err)
    }

    fn import(&mut self) -> Result<String, FeaturesError> {
        if !self.import_armed {
            let q = self.ledger.import(&self.user, false).map_err(err)?;
            self.import_armed = !q.done;
            return Ok(format!("{} Press Import again to say yes.", q.text));
        }
        self.import_armed = false;
        self.ledger.import(&self.user, true).map(|r| r.text).map_err(err)
    }
}

#[cfg(test)]
#[path = "features_port_tests.rs"]
mod tests;
