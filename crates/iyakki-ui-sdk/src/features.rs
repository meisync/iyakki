//! The features port: what an SDK app is handed so that it can embed the Features screen of the AI IDE (see
//! [`crate::featuresview::FeaturesView`], F-IDE-30). The port is the person's feature ledger seen from the app: the list of features,
//! one feature's whole story, the graph of its tasks, the resume card after a restart, and the few things the person may do (park, merge,
//! import, resume).
//!
//! WHAT: plain data (words and numbers, no model crate) and the [`FeaturesPort`] trait; [`MemFeatures`] is the in-memory port for tests, the
//! SAMPLE pane and the browser preview.
//!
//! WHY: the SDK depends on no agent or ledger code (the core rule: an app reaches the machine through a port it is handed). The shell
//! adapter (`crates/iyakki-apps`) maps the real ledger (`iyakki_shared::featureledger*`) to these types; the graph arrives already laid out
//! (columns, rows, colour words) by the model's own `layout`, so the screen and the chat tools never disagree about what a node is.
//!
//! HOW TO REMOVE: delete this file, `featuresview.rs`, their tests, the two `pub mod` lines in lib.rs, the SAMPLE pane and the adapter.

use std::collections::BTreeMap;

/// One line of the Features list.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct FeatureLine {
    pub id: String,
    pub title: String,
    /// The branch name, empty when none is recorded.
    pub branch: String,
    /// "open", "ahead 3", "merged", "parked", ... in words.
    pub merge: String,
    /// The current agent ("Claude Code", "copilot", ...), empty when none.
    pub agent: String,
    /// "running", "needs you", "interrupted", "done", ... in words, empty when the ledger has no state.
    pub state: String,
    /// Unix seconds of the first start and the last end.
    pub start: Option<u64>,
    pub end: Option<u64>,
    /// Commits ahead of the release and nobody working on them.
    pub orphan: bool,
}

/// What a node of the graph offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeDo {
    Resume,
    Retry,
}

/// One task of the graph, placed on the grid by the model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DagNode {
    pub id: String,
    pub label: String,
    pub col: usize,
    pub row: usize,
    /// The colour class in words: queued, running, needs you, interrupted, failed, done, merged, unknown task.
    pub colour: String,
    /// On the critical path (drawn heavier).
    pub critical: bool,
    /// What the node offers besides opening its page.
    pub offers: Vec<NodeDo>,
}

/// The graph of a feature's tasks: nodes, edges as (from index, to index) and the notes under it (refused cycles).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Dag {
    pub nodes: Vec<DagNode>,
    pub edges: Vec<(usize, usize)>,
    pub cols: usize,
    pub rows: usize,
    pub notes: Vec<String>,
    /// The same graph as an indented list, for a small window.
    pub plain: Vec<String>,
}

/// A decision with its reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecisionLine {
    pub what: String,
    pub why: String,
    pub by: String,
}

/// One feature's whole story.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct FeatureDetail {
    pub line: FeatureLine,
    pub summary: String,
    pub decisions: Vec<DecisionLine>,
    /// How it was implemented: commits, test runs and row changes, one sentence each.
    pub implementation: Vec<String>,
    pub notes: Vec<String>,
    pub agents: Vec<String>,
    pub dag: Dag,
}

/// One interrupted feature on the resume card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardLine {
    pub feature: String,
    pub title: String,
    pub agent: String,
    pub cause: String,
    /// How a resume would go, in a sentence ("continues its own session" or "starts again from the saved plan step").
    pub how: String,
}

/// The four buttons of the resume card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CardChoice {
    All,
    Ticked(Vec<String>),
    Leave,
    NotNow,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FeaturesError {
    /// The core said no, in a sentence for the person.
    Refused(String),
    /// This host has no feature ledger (a preview, a core without one).
    Unavailable,
}

impl FeaturesError {
    pub fn sentence(&self) -> String {
        match self {
            FeaturesError::Refused(s) => s.clone(),
            FeaturesError::Unavailable => "The feature ledger is not available here.".into(),
        }
    }
}

/// One open row of the feature map (F-SDK-7411): the row's group number (1 is first to do), its id, status word, title, and what it waits
/// for, as the words to show (`F-A-03 (planned)`). Read-only data; the port builds it from the planner, never from the file itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeatureGroup {
    pub group: usize,
    pub id: String,
    pub status: String,
    pub title: String,
    pub waits_for: Vec<String>,
}

pub trait FeaturesPort {
    /// Every feature, orphans first.
    fn list(&mut self) -> Result<Vec<FeatureLine>, FeaturesError>;
    /// One feature's whole story.
    fn detail(&mut self, id: &str) -> Result<FeatureDetail, FeaturesError>;
    /// The interrupted features (empty: no card).
    fn card(&mut self) -> Result<Vec<CardLine>, FeaturesError> {
        Ok(Vec::new())
    }
    /// The person's choice on the card; the answer says what happened (nothing starts without the approvals of a new start).
    fn choose(&mut self, _c: &CardChoice) -> Result<String, FeaturesError> {
        Err(FeaturesError::Unavailable)
    }
    /// Resume or retry one task of a feature.
    fn node(&mut self, _feature: &str, _node: &str, _what: NodeDo) -> Result<String, FeaturesError> {
        Err(FeaturesError::Unavailable)
    }
    /// Park a feature with the person's reason.
    fn park(&mut self, _id: &str, _why: &str) -> Result<String, FeaturesError> {
        Err(FeaturesError::Unavailable)
    }
    /// Merge a feature (the core asks the person first where merging needs it).
    fn merge(&mut self, _id: &str) -> Result<String, FeaturesError> {
        Err(FeaturesError::Unavailable)
    }
    /// Import the lane ledger and the unrecorded branches again (the button of the screen).
    fn import(&mut self) -> Result<String, FeaturesError> {
        Err(FeaturesError::Unavailable)
    }
    /// The open rows grouped by their depends-on links, in the order to do them (the feature map). Read-only.
    fn groups(&mut self) -> Result<Vec<FeatureGroup>, FeaturesError> {
        Err(FeaturesError::Unavailable)
    }
}

/// An in-memory ledger: `put` features, `set_card` the interrupted ones. A port with no ledger is [`MemFeatures::unavailable`]. It records
/// what the person did in `log`, so a test can read it.
#[derive(Default)]
pub struct MemFeatures {
    features: BTreeMap<String, FeatureDetail>,
    card: Vec<CardLine>,
    off: bool,
    groups: Vec<FeatureGroup>,
    /// What the person asked for, as sentences ("park F-1: reason", "resume F-1 T2", "choice All", "import", "merge F-1").
    pub log: Vec<String>,
}

impl MemFeatures {
    pub fn new() -> MemFeatures {
        MemFeatures::default()
    }

    /// The feature map the port answers with (`groups`).
    pub fn set_groups(&mut self, groups: Vec<FeatureGroup>) {
        self.groups = groups;
    }

    pub fn unavailable() -> MemFeatures {
        MemFeatures { off: true, ..MemFeatures::default() }
    }

    pub fn put(&mut self, d: FeatureDetail) {
        self.features.insert(d.line.id.clone(), d);
    }

    pub fn set_card(&mut self, c: Vec<CardLine>) {
        self.card = c;
    }

    fn check(&self) -> Result<(), FeaturesError> {
        if self.off { Err(FeaturesError::Unavailable) } else { Ok(()) }
    }
}

impl FeaturesPort for MemFeatures {
    fn groups(&mut self) -> Result<Vec<FeatureGroup>, FeaturesError> {
        self.check()?;
        Ok(self.groups.clone())
    }
    fn list(&mut self) -> Result<Vec<FeatureLine>, FeaturesError> {
        self.check()?;
        let mut v: Vec<FeatureLine> = self.features.values().map(|d| d.line.clone()).collect();
        v.sort_by(|a, b| b.orphan.cmp(&a.orphan).then_with(|| a.id.cmp(&b.id)));
        Ok(v)
    }

    fn detail(&mut self, id: &str) -> Result<FeatureDetail, FeaturesError> {
        self.check()?;
        self.features.get(id).cloned().ok_or_else(|| FeaturesError::Refused(format!("{id} is not in the ledger")))
    }

    fn card(&mut self) -> Result<Vec<CardLine>, FeaturesError> {
        self.check()?;
        Ok(self.card.clone())
    }

    fn choose(&mut self, c: &CardChoice) -> Result<String, FeaturesError> {
        self.check()?;
        let n = self.card.len();
        match c {
            CardChoice::All => {
                self.log.push("choice All".into());
                self.card.clear();
                Ok(format!("{n} queued to resume; starting each asks the approvals of a new start"))
            }
            // ticking nothing is refused, never "all" (the real port does the same; found by the conformance contract)
            CardChoice::Ticked(ids) if ids.is_empty() => Err(FeaturesError::Refused("tick the features to resume first".into())),
            CardChoice::Ticked(ids) => {
                self.log.push(format!("choice Ticked {}", ids.join(",")));
                let before = self.card.len();
                self.card.retain(|l| !ids.contains(&l.feature));
                Ok(format!("{} queued to resume", before - self.card.len()))
            }
            CardChoice::Leave => {
                self.log.push("choice Leave".into());
                self.card.clear();
                Ok(format!("{n} left stopped"))
            }
            CardChoice::NotNow => {
                self.log.push("choice NotNow".into());
                Ok("the card comes back at the next opening".into())
            }
        }
    }

    fn node(&mut self, feature: &str, node: &str, what: NodeDo) -> Result<String, FeaturesError> {
        self.check()?;
        let d = self.features.get(feature).ok_or_else(|| FeaturesError::Refused(format!("{feature} is not in the ledger")))?;
        let n = d.dag.nodes.iter().find(|n| n.id == node).ok_or_else(|| FeaturesError::Refused(format!("{node} is not a task of {feature}")))?;
        if !n.offers.contains(&what) {
            return Err(FeaturesError::Refused(format!("{node} is {}: it does not offer that", n.colour)));
        }
        self.log.push(format!("{} {feature} {node}", if what == NodeDo::Resume { "resume" } else { "retry" }));
        Ok(format!("{node} queued; starting it asks the approvals of a new start"))
    }

    fn park(&mut self, id: &str, why: &str) -> Result<String, FeaturesError> {
        self.check()?;
        if why.trim().is_empty() {
            return Err(FeaturesError::Refused("say why you park it: a parked feature keeps its reason".into()));
        }
        let d = self.features.get_mut(id).ok_or_else(|| FeaturesError::Refused(format!("{id} is not in the ledger")))?;
        // the real ledger shows the reason next to the word ("parked: why"), so the fake does too (found by the conformance contract)
        d.line.merge = format!("parked: {}", why.trim());
        self.log.push(format!("park {id}: {}", why.trim()));
        Ok(format!("{id} is parked"))
    }

    fn merge(&mut self, id: &str) -> Result<String, FeaturesError> {
        self.check()?;
        let d = self.features.get_mut(id).ok_or_else(|| FeaturesError::Refused(format!("{id} is not in the ledger")))?;
        if d.line.merge == "merged" {
            return Err(FeaturesError::Refused(format!("{id} is merged already")));
        }
        d.line.merge = "merged".into();
        self.log.push(format!("merge {id}"));
        Ok(format!("{id} is merged"))
    }

    fn import(&mut self) -> Result<String, FeaturesError> {
        self.check()?;
        self.log.push("import".into());
        Ok("imported: nothing new".into())
    }
}
