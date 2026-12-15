//! The core's feature ledger as the Features screen of the AI IDE reads and changes it (F-IDE-72, decision D-1202-1).
//!
//! WHAT: plain data ([`LedgerRow`], [`LedgerCard`], [`LedgerReply`]) and the trait [`FeatureLedger`] with a refusing default for every call.
//! The real one (`iyakki_agent::featuresledger_facet::RealFeatureLedger`) works over the signed-in person's own ledger; the wire is
//! `iyakki_ui_rpc::served_featureledger` (the object `CoreFeatureLedger`).
//!
//! RULES (the plan the owner approved): every call acts for one signed-in account (`user`) and sees only that account's own ledger; a
//! CHANGE (decide, note, park, resume) asks first: without `confirmed` it only returns the question ([`question`]) and writes nothing,
//! and with it the change is written and audited by name. No git runs here (merge is a separate, later row).
//!
//! HOW TO REMOVE: delete this file, the `pub mod`/`pub use` lines in lib.rs, `served_featureledger.rs` in iyakki-ui-rpc (and its lines in
//! lib.rs, served.rs, served_person.rs), `featuresledger_facet.rs` in iyakki-agent and the `feature_ledger` field of `RpcRoots`.

/// The text a screen shows when the core has no ledger to give.
pub const LEDGER_UNAVAILABLE: &str = "unavailable: this core does not serve a feature ledger";

/// One line of the Features list.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LedgerRow {
    pub id: String,
    pub title: String,
    /// The branch name, empty when none is recorded.
    pub branch: String,
    /// The merge status in words ("open", "ahead by 3", "merged (...)", "parked: why").
    pub merge: String,
    /// The current agent kind, empty when none.
    pub agent: String,
    /// The state in words ("running", "needs you", "interrupted", "done", ...), empty when none.
    pub state: String,
    /// Commits ahead of the release with nobody working on them.
    pub orphan: bool,
    pub start: Option<u64>,
    pub end: Option<u64>,
}

/// One interrupted feature of the resume card.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LedgerCard {
    pub feature: String,
    pub title: String,
    pub agent: String,
    pub cause: String,
    /// How a resume would go, in a sentence.
    pub how: String,
}

/// The answer to a change: `done` false means "this is the question, nothing was changed".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LedgerReply {
    pub done: bool,
    pub text: String,
}

/// The sort of change a screen asks for (the words are the audit event's tail: `features.decide` ...).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LedgerChange {
    Decide,
    Note,
    Park,
    /// Resume every interrupted feature (`ids` empty) or the listed ones.
    Resume,
    /// Leave the interrupted features stopped.
    Leave,
}

impl LedgerChange {
    pub fn word(self) -> &'static str {
        match self {
            LedgerChange::Decide => "decide",
            LedgerChange::Note => "note",
            LedgerChange::Park => "park",
            LedgerChange::Resume => "resume",
            LedgerChange::Leave => "leave",
        }
    }
}

/// The question the person answers before a change. It names the feature and the kind of change and NEVER repeats the typed text (the text
/// may hold a secret; the person sees it in the box they typed it in).
pub fn question(change: LedgerChange, feature: &str, ids: &[String]) -> String {
    match change {
        LedgerChange::Decide => format!("Record a decision on {feature} in your ledger?"),
        LedgerChange::Note => format!("Add a note to {feature} in your ledger?"),
        LedgerChange::Park => format!("Park {feature}? It stays in the ledger as parked, with your reason."),
        LedgerChange::Resume if ids.is_empty() => "Queue every interrupted feature to resume? Nothing starts until the approvals of a new start are answered.".to_string(),
        LedgerChange::Resume => format!("Queue to resume: {}? Nothing starts until the approvals of a new start are answered.", ids.join(", ")),
        LedgerChange::Leave => "Leave the interrupted features stopped?".to_string(),
    }
}

/// The feature ledger of one signed-in person. Every method names the account; a core that serves no ledger refuses in words.
pub trait FeatureLedger: Send + Sync {
    /// Every feature of the person's ledger, orphans first.
    fn rows(&self, _user: &str) -> Result<Vec<LedgerRow>, String> {
        Err(LEDGER_UNAVAILABLE.into())
    }
    /// The interrupted features (empty: no card).
    fn card(&self, _user: &str) -> Result<Vec<LedgerCard>, String> {
        Err(LEDGER_UNAVAILABLE.into())
    }
    /// F-IDE-83: what a person finds after signing in. The core marks the work that ran under an older boot as interrupted (with the cause of this
    /// restart: update, crash or power cut, or reboot) and gives the card. This is the core's own bookkeeping, not a change the person asked for, so
    /// it asks nothing; it writes only the "interrupted" marks the AI IDE's own opening writes too, and only in the account's own ledger.
    fn restart_card(&self, _user: &str) -> Result<Vec<LedgerCard>, String> {
        Err(LEDGER_UNAVAILABLE.into())
    }
    /// A change. `feature` is the feature id (empty for resume and leave); `what` and `why` are the typed words of decide, `what` alone is the
    /// text of a note or the reason of a park; `ids` the features to resume (empty: all). Without `confirmed` the answer is the question.
    #[allow(clippy::too_many_arguments)]
    fn change(&self, _user: &str, _change: LedgerChange, _feature: &str, _what: &str, _why: &str, _ids: &[String], _confirmed: bool) -> Result<LedgerReply, String> {
        Err(LEDGER_UNAVAILABLE.into())
    }
    /// One feature's whole story and its task graph, laid out by the model's own `layout` (F-IDE-85). The account's own ledger only.
    fn detail(&self, _user: &str, _feature: &str) -> Result<LedgerDetail, String> {
        Err(LEDGER_UNAVAILABLE.into())
    }
    /// Merge a feature's branch (F-IDE-86). Without `confirmed` the answer is the question and nothing runs. Only the feature id comes from
    /// the screen: the branch and the target are read from the ledger, never from text the screen (or an agent's words) sends.
    fn merge(&self, _user: &str, _feature: &str, _confirmed: bool) -> Result<LedgerReply, String> {
        Err(LEDGER_UNAVAILABLE.into())
    }
    /// Import the lane ledger and the unrecorded branches of the person's workspace (F-IDE-86). Without `confirmed`: the question.
    fn import(&self, _user: &str, _confirmed: bool) -> Result<LedgerReply, String> {
        Err(LEDGER_UNAVAILABLE.into())
    }
    /// F-SDK-7411: the open rows of the FEATURES.md of the workspace the person's AI IDE opened (F-IDE-91), grouped by their depends-on links in the
    /// order to do them. Read-only: nothing is written and nothing asks. A workspace without the file answers [`NO_FEATURE_FILE`].
    fn groups(&self, _user: &str) -> Result<Vec<LedgerGroup>, String> {
        Err(LEDGER_UNAVAILABLE.into())
    }
    /// The person's setting "resume interrupted work automatically after a restart" (F-IDE-80): off with nobody named when never set.
    fn auto_resume(&self, _user: &str) -> Result<LedgerAutoResume, String> {
        Err(LEDGER_UNAVAILABLE.into())
    }
    /// Keep the setting. Turning it on names at least one agent (an "on" with nobody named is refused). It asks first: without `confirmed`
    /// the answer is the question and nothing is written.
    fn set_auto_resume(&self, _user: &str, _on: bool, _agents: &[String], _confirmed: bool) -> Result<LedgerReply, String> {
        Err(LEDGER_UNAVAILABLE.into())
    }
}

/// One open row of the feature map (F-SDK-7411) as the core answers it: the group number (1 is first to do), the row id, its status word,
/// its title and what it waits for as the words to show (`F-A-03 (planned)`).
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct LedgerGroup {
    pub group: usize,
    pub id: String,
    pub status: String,
    pub title: String,
    pub waits_for: Vec<String>,
}

/// The sentence when the opened workspace has no FEATURES.md (the screen shows these very words).
pub const NO_FEATURE_FILE: &str = "no feature file in this workspace";

/// The setting of F-IDE-80: whether interrupted work resumes by itself after a restart, and which agents may.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct LedgerAutoResume {
    pub enabled: bool,
    pub agents: Vec<String>,
}

/// The question before the setting changes: names the agents, never any other text. A resumed agent still asks the approvals of a new start.
pub fn auto_resume_question(on: bool, agents: &[String]) -> String {
    if on {
        format!("Let {} resume interrupted work by itself after a restart? Each one still asks the approvals of a new start.", agents.join(", "))
    } else {
        "Stop resuming interrupted work by itself after a restart?".to_string()
    }
}

/// One task of the graph, placed on the grid (columns and rows from `iyakki_shared::featureledger_dag::layout`).
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct LedgerNode {
    pub id: String,
    pub label: String,
    pub col: usize,
    pub row: usize,
    /// The colour class in words: queued, running, needs you, interrupted, failed, done, merged, unknown task.
    pub colour: String,
    pub critical: bool,
    pub resume: bool,
    pub retry: bool,
}

/// One feature's story: the row, the summary, decisions (what, why, by), implementation sentences, notes, agents and the laid-out graph.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct LedgerDetail {
    pub id: String,
    pub title: String,
    pub branch: String,
    pub merge: String,
    pub agent: String,
    pub state: String,
    pub orphan: bool,
    pub start: Option<u64>,
    pub end: Option<u64>,
    pub summary: String,
    pub decisions: Vec<(String, String, String)>,
    pub implementation: Vec<String>,
    pub notes: Vec<String>,
    pub agents: Vec<String>,
    pub nodes: Vec<LedgerNode>,
    pub edges: Vec<(usize, usize)>,
    pub cols: usize,
    pub rows: usize,
    pub graph_notes: Vec<String>,
    /// The same graph as an indented list for a small window.
    pub plain: Vec<String>,
}

/// The question before a merge (names the feature only; never repeats screen text).
pub fn merge_question(feature: &str) -> String {
    format!("Merge the branch of {feature} into the release branch? The core runs git only after your yes.")
}

/// The question before an import.
pub fn import_question() -> String {
    "Read the lane ledger and the unrecorded branches of your workspace into your ledger?".to_string()
}

/// A core with no ledger: every call refuses in words (the default of the trait).
pub struct NoLedger;
impl FeatureLedger for NoLedger {}
