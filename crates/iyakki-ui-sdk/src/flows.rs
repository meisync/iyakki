//! The Flows screen's port (slice 1 of the FLOWS migration, F-SDK-926): what the FLOWS app may ask of the account's flows environment for the
//! flow list, the run list and one run's page. An SDK app never reads the flow store or the engine itself (the core rule): it is handed a
//! [`FlowsPort`], and the port is the shell's (over the account's flows jobs: drafts, published versions, runs, decisions) or, in a browser tile,
//! the host's. The port knows who is signed in; it formats the times and the step text the way the old tile did (`2m ago`, `2/4`, pretty JSON), so
//! the app holds no clock and no engine model. A change (start, stop, retry, skip, run from here, approve, reject) is the person's own tap, or the
//! assistant's chat tool through the same function; the port writes the audit line.
//!
//! [`MemFlows`] is the in-memory port for tests and the preview: clones share state, so a test keeps a handle while the app owns the other.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

/// The most flows, runs, steps and lines of a step the screen keeps.
pub const MAX_FLOWS: usize = 200;
pub const MAX_RUNS: usize = 100;
pub const MAX_STEPS: usize = 200;
pub const MAX_LINES: usize = 400;

/// How a run stands (the engine's own nine states, with the old tile's words).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunStatus {
    Scheduled,
    Queued,
    Running,
    Blocked,
    Retrying,
    Healing,
    Failed,
    Succeeded,
    Cancelled,
}

impl RunStatus {
    /// The words the old tile showed (`needs you` for a run that waits for the person).
    pub fn label(self) -> &'static str {
        match self {
            RunStatus::Scheduled => "scheduled",
            RunStatus::Queued => "queued",
            RunStatus::Running => "running",
            RunStatus::Blocked => "needs you",
            RunStatus::Retrying => "retrying",
            RunStatus::Healing => "healing",
            RunStatus::Failed => "failed",
            RunStatus::Succeeded => "succeeded",
            RunStatus::Cancelled => "cancelled",
        }
    }
    /// The run is over (it can be run again, not stopped).
    pub fn is_terminal(self) -> bool {
        matches!(self, RunStatus::Failed | RunStatus::Succeeded | RunStatus::Cancelled)
    }
}

/// How one step of a run stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepState {
    Pending,
    Running,
    Retrying,
    Waiting,
    Done,
    Failed,
    Skipped,
    Interrupted,
    Cancelled,
}

impl StepState {
    pub fn label(self) -> &'static str {
        match self {
            StepState::Pending => "pending",
            StepState::Running => "running",
            StepState::Retrying => "retrying",
            StepState::Waiting => "waiting",
            StepState::Done => "done",
            StepState::Failed => "failed",
            StepState::Skipped => "skipped",
            StepState::Interrupted => "interrupted",
            StepState::Cancelled => "cancelled",
        }
    }
}

/// One flow of the account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlowRow {
    pub id: String,
    pub name: String,
    /// One line under the name: `v3 · 5 steps · 2 triggers`, `not published`, `draft changed`.
    pub detail: String,
    /// There is a published version (a run uses it; without one only the draft can run).
    pub published: bool,
}

impl FlowRow {
    pub fn new(id: &str, name: &str, detail: &str, published: bool) -> FlowRow {
        FlowRow { id: id.into(), name: name.into(), detail: detail.into(), published }
    }
}

/// One row of the run list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunRow {
    pub id: String,
    pub flow_id: String,
    pub flow_name: String,
    pub status: RunStatus,
    pub version: u32,
    pub trigger: String,
    /// `just now`, `3m ago`, `2h ago`.
    pub when: String,
}

impl RunRow {
    pub fn new(id: &str, flow_id: &str, flow_name: &str, status: RunStatus, when: &str) -> RunRow {
        RunRow { id: id.into(), flow_id: flow_id.into(), flow_name: flow_name.into(), status, version: 1, trigger: "manual".into(), when: when.into() }
    }
}

/// One step of an open run.
#[derive(Clone, Debug, PartialEq)]
pub struct StepRow {
    pub id: String,
    pub title: String,
    pub state: StepState,
    /// `2/4` when the step may try more than once, else empty.
    pub attempts: String,
    /// Where the step sits in the flow's graph (graph units; two steps at one spot ask for a tidy layout).
    pub x: f32,
    pub y: f32,
    /// When the step began, in milliseconds after the run began, and how long it took (0 for a step that has not ended); for the timing view.
    pub began_ms: u64,
    pub took_ms: u64,
}

impl StepRow {
    pub fn new(id: &str, title: &str, state: StepState) -> StepRow {
        StepRow { id: id.into(), title: title.into(), state, attempts: String::new(), x: 0.0, y: 0.0, began_ms: 0, took_ms: 0 }
    }
    /// The same step placed in the graph.
    pub fn at(mut self, x: f32, y: f32) -> StepRow {
        self.x = x;
        self.y = y;
        self
    }
    /// The same step with its timing.
    pub fn timed(mut self, began_ms: u64, took_ms: u64) -> StepRow {
        self.began_ms = began_ms;
        self.took_ms = took_ms;
        self
    }
}

/// One run opened: the line of its header, how it stands and its steps.
#[derive(Clone, Debug, PartialEq)]
pub struct RunPage {
    pub id: String,
    pub flow_id: String,
    pub flow_name: String,
    pub version: u32,
    pub status: RunStatus,
    pub trigger: String,
    /// `started 3m ago · took 12 s` (or `waiting for you`).
    pub timing: String,
    /// Why the run needs the person (empty when it does not).
    pub blocked: String,
    /// What the run says when it failed (empty otherwise).
    pub error: String,
    /// `3 of 5 steps done`.
    pub progress: String,
    pub steps: Vec<StepRow>,
    /// The arrows between the steps (for the run's graph); empty for a port that does not tell.
    pub edges: Vec<EditEdge>,
}

impl RunPage {
    pub fn new(id: &str, flow_name: &str, status: RunStatus, steps: Vec<StepRow>) -> RunPage {
        RunPage { id: id.into(), flow_id: "f1".into(), flow_name: flow_name.into(), version: 1, status, trigger: "manual".into(), timing: String::new(), blocked: String::new(), error: String::new(), progress: String::new(), steps, edges: Vec::new() }
    }
}

/// The four views of a step (or of the whole run when no step is chosen), as lines of text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StepDetail {
    pub output: Vec<String>,
    pub input: Vec<String>,
    pub log: Vec<String>,
    pub attempts: Vec<String>,
}

/// What a setting of a step holds (the editor shows text, numbers and switches; nested settings stay as they are and are not shown).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PropKind {
    Text,
    Number,
    Bool,
}

/// One setting of a step: its key and its value as text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prop {
    pub key: String,
    pub value: String,
    pub kind: PropKind,
}

impl Prop {
    pub fn new(key: &str, value: &str, kind: PropKind) -> Prop {
        Prop { key: key.into(), value: value.into(), kind }
    }
}

/// F-SDK-8404: whether a setting's name (a dotted path such as `headers.Authorization` counts as a whole) says it holds a credential. Such a setting is shown and
/// changed only as a vault reference ([`is_vault_ref`]); the editor and the port use this one function so they agree. To remove: with `is_vault_ref`.
pub fn is_credential_name(key: &str) -> bool {
    let k = key.to_lowercase();
    ["password", "passwd", "token", "secret", "credential", "authorization", "api_key", "apikey", "api-key"].iter().any(|w| k.contains(w))
}

/// F-SDK-8404: a value that names a vault entry instead of holding the secret (`vault:name`, `uvault:name`, or a `{{secret ...}}` template).
pub fn is_vault_ref(v: &str) -> bool {
    let v = v.trim();
    v.starts_with("vault:") && v.len() > 6 || v.starts_with("uvault:") && v.len() > 7 || v.contains("{{secret")
}

/// F-SDK-8404: the most parts a dotted setting name has (`a.b.c`).
pub const MAX_SETTING_PARTS: usize = 3;

/// F-SDK-8404: an input or an output of a flow (what a run is given, what it hands back).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlowParam {
    pub name: String,
    /// `text`, `number`, `switch` or `json` (any other word the engine holds is shown and kept).
    pub ty: String,
    pub required: bool,
    /// The value used when none is given, as text (JSON text for a `json` input); empty: none.
    pub default: String,
    pub description: String,
}

/// F-SDK-8404: a way a flow starts. `kind` is the engine's label (`manual`, `chat`, `cron`, `interval`, `once`, `calendar`, `file change`, `on failure`, `event`, `webhook`);
/// `detail` says what it waits for in words (the cron line, the seconds, the event name; a webhook never shows its path secret). Only `manual`, `chat`, `cron`, `interval` and
/// `event` can be added in the editor ([`NEW_TRIGGER_KINDS`]); the others are shown, switched on or off and taken away, and keep every setting the engine holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlowTrigger {
    pub id: String,
    pub kind: String,
    pub detail: String,
    pub enabled: bool,
}

/// The kinds of trigger the editor can make (a webhook has a secret and is made on the webhooks page, the stricter choice).
pub const NEW_TRIGGER_KINDS: [&str; 5] = ["manual", "chat", "cron", "interval", "event"];
/// The types an input or an output can be given in the editor.
pub const PARAM_TYPES: [&str; 4] = ["text", "number", "switch", "json"];
/// The most triggers, inputs and outputs a draft carries each.
pub const MAX_META: usize = 32;

/// A name of an input or an output: a letter, then letters, digits and `_`, at most 40.
pub fn param_name_ok(n: &str) -> bool {
    let mut c = n.chars();
    c.next().is_some_and(|f| f.is_ascii_alphabetic()) && n.len() <= 40 && c.all(|x| x.is_ascii_alphanumeric() || x == '_')
}

/// What the editor holds besides the steps and the arrows: how the flow starts, what it is given and what it hands back.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FlowMeta {
    /// True when the port read them (the real one does): a save then writes them. False for a port that holds none, and a save leaves the engine's as they are.
    pub held: bool,
    pub triggers: Vec<FlowTrigger>,
    pub inputs: Vec<FlowParam>,
    pub outputs: Vec<FlowParam>,
}

/// One step of a flow's draft, as the editor holds it.
#[derive(Clone, Debug, PartialEq)]
pub struct EditStep {
    pub id: String,
    /// The kind of step (`http`, `cli`, `approval`, `notify` ...).
    pub kind: String,
    pub name: String,
    pub props: Vec<Prop>,
    /// Where the step sits in the graph (graph units).
    pub x: f32,
    pub y: f32,
}

impl EditStep {
    pub fn new(id: &str, kind: &str, name: &str, props: Vec<Prop>) -> EditStep {
        EditStep { id: id.into(), kind: kind.into(), name: name.into(), props, x: 0.0, y: 0.0 }
    }
    /// The same step placed in the graph.
    pub fn at(mut self, x: f32, y: f32) -> EditStep {
        self.x = x;
        self.y = y;
        self
    }
    /// The words the list shows: the name, else the id.
    pub fn title(&self) -> &str {
        if self.name.is_empty() {
            &self.id
        } else {
            &self.name
        }
    }
}

/// One arrow of a flow's draft: from a step to another, by an output port (`out` unless the step has more), with a condition word (empty for none).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditEdge {
    pub from: String,
    pub to: String,
    pub port: String,
    pub when: String,
}

impl EditEdge {
    pub fn new(from: &str, to: &str) -> EditEdge {
        EditEdge { from: from.into(), to: to.into(), port: "out".into(), when: String::new() }
    }
}

/// A flow's draft as a list of steps. `branching` is true when the steps are not one chain (a condition, a parallel): the editor then does not
/// move steps (the order is the graph's), it still edits their settings, adds at the end and deletes.
#[derive(Clone, Debug, PartialEq)]
pub struct FlowDraft {
    pub id: String,
    pub name: String,
    pub steps: Vec<EditStep>,
    pub branching: bool,
    /// The published version (0: none yet).
    pub version: u32,
    /// The arrows between the steps, as the flow has them now.
    pub edges: Vec<EditEdge>,
    /// The person changed the arrows or placed the steps in the graph: the port then takes `edges` and the positions as they are, and no longer makes
    /// the arrows again from the order of the list.
    pub graph_edited: bool,
    /// F-SDK-8404: the triggers, inputs and outputs of the flow. A port that holds none leaves this empty and keeps what the engine has.
    pub meta: FlowMeta,
}

/// One kind of step that can be added.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KindRow {
    pub id: String,
    pub label: String,
    pub blurb: String,
}

/// One published version of a flow, for the history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionRow {
    pub version: u32,
    /// Who published it (`admin`, `agent:helper`).
    pub by: String,
    /// `3m ago`.
    pub when: String,
    pub label: String,
    /// What was said when it was published.
    pub summary: String,
    /// This is the version that runs now.
    pub current: bool,
}

/// One flow made ready to copy (a template), with what it needs before it works.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TemplateRow {
    pub id: String,
    pub name: String,
    pub summary: String,
    pub needs: Vec<String>,
}

/// One webhook of a flow: the address outside programs call to start it (the secret is never shown here).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HookRow {
    pub id: String,
    pub flow_id: String,
    pub flow_name: String,
    pub enabled: bool,
    /// The published version has the trigger, so the hook can fire.
    pub published: bool,
    /// `open to everyone until 14:30`, empty when only signed calls are taken.
    pub public: String,
    /// `3 calls, the last 3m ago`.
    pub last: String,
}

// ------------------------------------------------------------------ F-SDK-3022 .. 3025 (added 2026-12-02, lane A2): account settings, a webhook's secret shown once,
// node updates, the failure card and the offer to fix it, the pictures and the QA report. To remove any of them: delete its types, its port methods (the defaults
// make a port without them refuse in words) and its page in `iyakki-app-flows`.

/// How a setting changes: a switch, or a number that goes up and down by the port's own step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingKind {
    Toggle,
    Step,
}

/// One account setting of FLOWS (the assistant's switch and daily limit, the notice room, the outside-message policy), as a row of the Settings page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingRow {
    pub id: String,
    /// The page of the old tile it came from: `Assist` or `Messages`.
    pub group: String,
    pub label: String,
    /// The value in words (`on`, `3 a day`, `22:00`).
    pub value: String,
    pub hint: String,
    pub kind: SettingKind,
}

/// What making or renewing a webhook gives back: the address with its secret part, and the signing secret if the hook is signed. The person sees it ONCE.
/// It has no `Clone`, its `Debug` prints no text, and [`HookMade::wipe`] overwrites it; the app keeps it only while the page shows it.
pub struct HookMade {
    pub id: String,
    pub flow: String,
    address: String,
    signing: String,
}

impl HookMade {
    pub fn new(id: &str, flow: &str, address: &str, signing: &str) -> HookMade {
        HookMade { id: id.into(), flow: flow.into(), address: address.into(), signing: signing.into() }
    }
    /// The address outside programs call (its last part is the secret).
    pub fn address(&self) -> &str {
        &self.address
    }
    /// The signing secret, empty when the hook takes unsigned calls.
    pub fn signing(&self) -> &str {
        &self.signing
    }
    /// Overwrite and empty both texts.
    pub fn wipe(&mut self) {
        for s in [&mut self.address, &mut self.signing] {
            *s = "\0".repeat(s.len());
            s.clear();
        }
    }
}

impl std::fmt::Debug for HookMade {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "HookMade({}, hidden)", self.id)
    }
}

/// A step whose kind has a newer version than the one runs use (the engine's `NodeUpdateInfo`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeUpdate {
    pub step: String,
    pub title: String,
    pub kind: String,
    pub to_version: u32,
    /// Runs that wait to start the step with the old definition, and runs that are going.
    pub waiting: u32,
    pub going: u32,
    /// The new definition takes the old settings as they are; when not, the person looks at the step first.
    pub compatible: bool,
}

/// A fix the assistant proposed for a failed step (the engine's heal card), shown on the failed run's page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixCard {
    pub id: String,
    pub step: String,
    pub diagnosis: String,
    /// What would change, in words.
    pub proposal: String,
}

/// F-SDK-9601: the reserved step name that asks `FlowsPort::pictures` for the LIVE picture of the browser session a run has open (the newest frame the engine drew), as one
/// picture whose label is the address the session is on. A run with no session, or that is over, gives none. Never the id of a step.
pub const LIVE_STEP: &str = "@live";

/// A picture of a browser-run step (a screenshot or a comparison with the baseline).
#[derive(Clone, Debug, PartialEq)]
pub struct StepPicture {
    pub label: String,
    pub image: crate::canvas::Image,
}

/// F-SDK-7601: one run a schedule will start: the flow, which trigger, and when in words (`in 3h`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NextRun {
    pub flow_id: String,
    pub flow_name: String,
    pub trigger: String,
    pub when: String,
}

/// The most next runs a page lists.
pub const MAX_NEXT: usize = 100;

/// The most settings, updates, cards and pictures a page lists.
pub const MAX_SETTINGS: usize = 40;
pub const MAX_UPDATES: usize = 100;
pub const MAX_CARDS: usize = 20;
pub const MAX_PICTURES: usize = 12;

/// The most versions, templates and webhooks the screen lists.
pub const MAX_VERSIONS: usize = 100;
pub const MAX_TEMPLATES: usize = 60;
pub const MAX_HOOKS: usize = 100;
/// The most characters of a flow's exported text the screen takes in or gives out.
pub const MAX_EXPORT: usize = 400_000;

/// The most steps, settings, kinds and characters of a value the editor keeps.
pub const MAX_EDIT_STEPS: usize = 200;
pub const MAX_PROPS: usize = 40;
pub const MAX_KINDS: usize = 80;
pub const MAX_VALUE: usize = 2000;

/// Why a call failed, as one sentence for the person; the app shows it and never swallows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlowsError(pub String);

impl FlowsError {
    pub fn new(sentence: &str) -> FlowsError {
        FlowsError(sentence.into())
    }
    pub fn sentence(&self) -> &str {
        &self.0
    }
}

/// What the app may ask of the flows environment. The port knows who is signed in and writes the audit lines itself.
pub trait FlowsPort {
    /// The account's flows, by name.
    fn flows(&mut self) -> Result<Vec<FlowRow>, FlowsError>;
    /// The account's runs, newest first (only one flow's when `flow` is given).
    fn runs(&mut self, flow: Option<&str>) -> Result<Vec<RunRow>, FlowsError>;
    /// One run: its header and its steps.
    fn run(&mut self, id: &str) -> Result<RunPage, FlowsError>;
    /// The output, input, log and attempts of one step of a run (the whole run when `step` is `None`).
    fn detail(&mut self, run: &str, step: Option<&str>) -> Result<StepDetail, FlowsError>;
    /// Start a run of a flow (its draft when `draft` or when it has no published version); the new run's id. The person's own tap.
    fn start(&mut self, flow: &str, draft: bool) -> Result<String, FlowsError>;
    /// Stop a run that goes on.
    fn cancel(&mut self, run: &str) -> Result<(), FlowsError>;
    /// Try a failed step again.
    fn retry(&mut self, run: &str, step: &str) -> Result<(), FlowsError>;
    /// Go on without a failed or waiting step.
    fn skip(&mut self, run: &str, step: &str) -> Result<(), FlowsError>;
    /// Run again from a step.
    fn rerun_from(&mut self, run: &str, step: &str) -> Result<(), FlowsError>;
    /// Answer a step that waits for the person.
    fn decide(&mut self, run: &str, step: &str, approve: bool) -> Result<(), FlowsError>;
    /// The draft of a flow as steps (the editor, F-SDK-1540). Default: a port with no editor says so.
    fn draft(&mut self, _flow: &str) -> Result<FlowDraft, FlowsError> {
        Err(FlowsError::new("The editor is not available here."))
    }
    /// The kinds of step a person may add.
    fn kinds(&mut self) -> Result<Vec<KindRow>, FlowsError> {
        Ok(Vec::new())
    }
    /// Write the draft (a published version changes only by `publish`). The port refuses what is not valid, in a sentence.
    fn save_draft(&mut self, _draft: &FlowDraft) -> Result<(), FlowsError> {
        Err(FlowsError::new("The editor is not available here."))
    }
    /// Publish the saved draft as the next version; the version number. The app asks the person first.
    fn publish(&mut self, _flow: &str) -> Result<u32, FlowsError> {
        Err(FlowsError::new("The editor is not available here."))
    }
    /// What the assistant (an agent) changed in the draft since it was last published, one sentence each; the publish dialog lists them (KI-1715).
    fn agent_changes(&mut self, _flow: &str) -> Result<Vec<String>, FlowsError> {
        Ok(Vec::new())
    }
    /// The published versions of a flow, newest first (F-SDK-1161).
    fn history(&mut self, _flow: &str) -> Result<Vec<VersionRow>, FlowsError> {
        Err(FlowsError::new("The history is not available here."))
    }
    /// Make an old version the draft and publish it again as the next version; the new version number. The app asks the person first.
    fn rollback(&mut self, _flow: &str, _to: u32) -> Result<u32, FlowsError> {
        Err(FlowsError::new("The history is not available here."))
    }
    /// The flow as text a person can keep or send (the engine's own file form); never a secret.
    fn export(&mut self, _flow: &str) -> Result<String, FlowsError> {
        Err(FlowsError::new("Export is not available here."))
    }
    /// Make a draft from exported text; the id of the new flow. A text the engine does not understand is refused in words.
    fn import(&mut self, _text: &str) -> Result<String, FlowsError> {
        Err(FlowsError::new("Import is not available here."))
    }
    /// The templates a person can start from.
    fn templates(&mut self) -> Result<Vec<TemplateRow>, FlowsError> {
        Ok(Vec::new())
    }
    /// Make a draft from a template (its schedule stays off until the person turns it on); the id of the new flow.
    fn from_template(&mut self, _template: &str, _name: &str) -> Result<String, FlowsError> {
        Err(FlowsError::new("Templates are not available here."))
    }
    /// Make an empty draft with one step; the id of the new flow.
    fn new_flow(&mut self, _name: &str) -> Result<String, FlowsError> {
        Err(FlowsError::new("Making a flow is not available here."))
    }
    /// Delete a flow with its versions and runs. The app asks the person first and says what goes.
    fn delete_flow(&mut self, _flow: &str) -> Result<(), FlowsError> {
        Err(FlowsError::new("Deleting a flow is not available here."))
    }
    /// The webhooks of the account (of one flow when given).
    fn hooks(&mut self, _flow: Option<&str>) -> Result<Vec<HookRow>, FlowsError> {
        Ok(Vec::new())
    }
    /// Turn a webhook on or off.
    fn set_hook(&mut self, _hook: &str, _on: bool) -> Result<(), FlowsError> {
        Err(FlowsError::new("Webhooks are not available here."))
    }
    /// F-SDK-3022: the account's settings of FLOWS (the assistant's switch and limit, the messages policy).
    fn settings(&mut self) -> Result<Vec<SettingRow>, FlowsError> {
        Ok(Vec::new())
    }
    /// F-SDK-3022: change one setting by one step (`up` switches on or raises). The person's own tap; the port audits it.
    fn change_setting(&mut self, _id: &str, _up: bool) -> Result<(), FlowsError> {
        Err(FlowsError::new("The settings are not available here."))
    }
    /// F-SDK-3022: make a webhook for a flow. The secret comes back once, in the answer, and nowhere else.
    fn create_hook(&mut self, _flow: &str) -> Result<HookMade, FlowsError> {
        Err(FlowsError::new("Webhooks are not available here."))
    }
    /// F-SDK-3022: make a new secret for a webhook (the old address stops working). The app asks first.
    fn regenerate_hook(&mut self, _hook: &str) -> Result<HookMade, FlowsError> {
        Err(FlowsError::new("Webhooks are not available here."))
    }
    /// F-SDK-3022: what a webhook is, in lines, without its secret.
    fn hook_open(&mut self, _hook: &str) -> Result<Vec<String>, FlowsError> {
        Err(FlowsError::new("Webhooks are not available here."))
    }
    /// F-SDK-3023: the steps of a flow whose kind has a newer version.
    fn node_updates(&mut self, _flow: &str) -> Result<Vec<NodeUpdate>, FlowsError> {
        Ok(Vec::new())
    }
    /// F-SDK-3023: apply the update of one step, or (`None`) of every step whose update is compatible; what happened, in a sentence. The app asks first.
    fn apply_node_update(&mut self, _flow: &str, _step: Option<&str>) -> Result<String, FlowsError> {
        Err(FlowsError::new("Step updates are not available here."))
    }
    /// F-SDK-3024: the fixes the assistant proposed for a run.
    fn fix_cards(&mut self, _run: &str) -> Result<Vec<FixCard>, FlowsError> {
        Ok(Vec::new())
    }
    /// F-SDK-3024: approve or reject a proposed fix (approving changes the flow: the app asks first).
    fn decide_fix(&mut self, _run: &str, _card: &str, _approve: bool) -> Result<(), FlowsError> {
        Err(FlowsError::new("Fixes are not available here."))
    }
    /// F-SDK-3024: the request to give the assistant for a failed run: the failure written short (the step, the error, the last log lines; the engine's own redacted
    /// summary, never an input value or a secret) and the ask to find the cause and propose a fix without changing anything unasked. The app hands it to its assistant.
    fn ask_fix(&mut self, _run: &str) -> Result<String, FlowsError> {
        Err(FlowsError::new("The assistant is not available here."))
    }
    /// F-SDK-3025: the pictures a browser-run step made.
    fn pictures(&mut self, _run: &str, _step: &str) -> Result<Vec<StepPicture>, FlowsError> {
        Ok(Vec::new())
    }
    /// F-SDK-7601: the runs the schedules will start next, soonest first.
    fn next_runs(&mut self) -> Result<Vec<NextRun>, FlowsError> {
        Ok(Vec::new())
    }
    /// F-SDK-3025: the QA report of a run, as lines (the engine's report text).
    fn qa_report(&mut self, _run: &str) -> Result<Vec<String>, FlowsError> {
        Err(FlowsError::new("This run has no QA report."))
    }
}

#[derive(Default)]
struct Mem {
    flows: Vec<FlowRow>,
    runs: Vec<RunRow>,
    pages: Vec<RunPage>,
    details: Vec<(String, String, StepDetail)>,
    calls: Vec<(String, String)>,
    errors: VecDeque<String>,
    audit: Vec<(String, String)>,
    next: u32,
    drafts: Vec<FlowDraft>,
    /// (flow, version row, the draft as it was published)
    versions: Vec<(String, VersionRow, FlowDraft)>,
    agent: Vec<(String, Vec<String>)>,
    templates: Vec<TemplateRow>,
    hooks: Vec<HookRow>,
    /// F-SDK-3022 .. 3025: what the memory port answers for the new calls.
    settings: Vec<SettingRow>,
    secrets: u32,
    updates: Vec<(String, NodeUpdate)>,
    fixes: Vec<(String, FixCard)>,
    pictures: Vec<(String, String, StepPicture)>,
    qa: Vec<(String, Vec<String>)>,
    upcoming: Vec<NextRun>,
}

/// An in-memory port: flows, runs and pages you set, errors you queue (each is the answer of the next call), and a record of every call and
/// audit line. Clones share state.
#[derive(Clone, Default)]
pub struct MemFlows(Rc<RefCell<Mem>>);

impl MemFlows {
    pub fn new() -> MemFlows {
        MemFlows::default()
    }

    /// A made-up account for the preview: two flows, three runs (one fails, one waits for the person).
    pub fn demo() -> MemFlows {
        let m = MemFlows::new();
        m.set_flows(vec![FlowRow::new("f1", "Morning report", "v3 · 3 steps · 1 trigger", true), FlowRow::new("f2", "Backup the notes", "not published · 2 steps", false)]);
        m.set_runs(vec![
            RunRow::new("run1", "f1", "Morning report", RunStatus::Blocked, "just now"),
            RunRow::new("run2", "f1", "Morning report", RunStatus::Failed, "3m ago"),
            RunRow::new("run3", "f2", "Backup the notes", RunStatus::Succeeded, "2h ago"),
        ]);
        let mut p1 = RunPage::new("run1", "Morning report", RunStatus::Blocked, vec![StepRow::new("a", "Read the calendar", StepState::Done).at(0.0, 0.0).timed(0, 40), StepRow::new("b", "Ask before sending", StepState::Waiting).at(0.0, 110.0).timed(60, 0), StepRow::new("c", "Send the mail", StepState::Pending).at(0.0, 220.0)]);
        p1.edges = vec![EditEdge::new("a", "b"), EditEdge::new("b", "c")];
        p1.version = 3;
        p1.timing = "started just now · waiting for you".into();
        p1.blocked = "Sending the mail needs your answer.".into();
        p1.progress = "1 of 3 steps done".into();
        m.set_page(p1);
        m.set_detail("run1", Some("a"), StepDetail { output: vec!["{".into(), "  \"events\": 3".into(), "}".into()], input: vec!["(nothing)".into()], log: vec!["read 3 events".into()], attempts: vec!["attempt 1 of 1 - took 40 ms".into()] });
        m.set_detail("run1", Some("b"), StepDetail { output: vec!["(nothing)".into()], input: vec!["{".into(), "  \"to\": \"team\"".into(), "}".into()], log: vec!["waiting for the person".into()], attempts: vec!["(no attempts yet)".into()] });
        m.set_detail("run1", None, StepDetail { output: vec!["(nothing)".into()], input: vec!["(nothing)".into()], log: vec!["[a] read 3 events".into()], attempts: vec!["No fixes were applied in this run.".into()] });
        let mut p3 = RunPage::new("run3", "Backup the notes", RunStatus::Succeeded, vec![StepRow::new("a", "Copy the notes", StepState::Done), StepRow::new("b", "Check the copy", StepState::Done)]);
        p3.flow_id = "f2".into();
        p3.progress = "2 of 2 steps done".into();
        p3.timing = "started 2h ago · took 4 s".into();
        m.set_page(p3);
        let mut p2 = RunPage::new("run2", "Morning report", RunStatus::Failed, vec![StepRow::new("a", "Read the calendar", StepState::Done), StepRow::new("b", "Ask before sending", StepState::Failed)]);
        p2.error = "the mail server did not answer".into();
        p2.timing = "started 3m ago · took 12 s".into();
        p2.progress = "1 of 2 steps done".into();
        p2.steps[1].attempts = "3/3".into();
        m.set_page(p2);
        m.set_detail("run2", Some("b"), StepDetail { output: vec!["error: the mail server did not answer".into()], input: vec!["(nothing)".into()], log: vec!["no answer".into()], attempts: vec!["attempt 3 of 3 - failed (retryable): no answer".into()] });
        let d1 = FlowDraft {
            id: "f1".into(),
            name: "Morning report".into(),
            steps: vec![
                EditStep::new("a", "http", "Read the calendar", vec![Prop::new("url", "https://calendar.local/today", PropKind::Text), Prop::new("timeout", "30", PropKind::Number)]).at(0.0, 0.0),
                EditStep::new("b", "approval", "Ask before sending", vec![Prop::new("message", "Send the report?", PropKind::Text)]).at(0.0, 110.0),
                EditStep::new("c", "notify", "Send the mail", vec![Prop::new("to", "team", PropKind::Text), Prop::new("urgent", "false", PropKind::Bool)]).at(0.0, 220.0),
            ],
            branching: false,
            version: 3,
            edges: vec![EditEdge::new("a", "b"), EditEdge::new("b", "c")],
            graph_edited: false,
            meta: FlowMeta::default(),
        };
        m.set_draft(d1.clone());
        for (v, by, when, summary) in [(1, "admin", "3d ago", "first version"), (2, "agent:helper", "2d ago", "the agent added the approval step"), (3, "admin", "1h ago", "send to the team")] {
            let mut snap = d1.clone();
            snap.version = v;
            if v == 1 {
                snap.steps.truncate(1);
                snap.edges.clear();
            }
            m.0.borrow_mut().versions.push(("f1".into(), VersionRow { version: v, by: by.into(), when: when.into(), label: String::new(), summary: summary.into(), current: v == 3 }, snap));
        }
        m.set_draft(FlowDraft { id: "f2".into(), name: "Backup the notes".into(), steps: vec![EditStep::new("a", "cli", "Copy the notes", vec![Prop::new("command", "cp -r notes backup", PropKind::Text)]).at(0.0, 0.0), EditStep::new("b", "cli", "Check the copy", vec![]).at(0.0, 110.0)], branching: false, version: 0, edges: vec![EditEdge::new("a", "b")], graph_edited: false, meta: FlowMeta::default() });
        m.0.borrow_mut().templates = vec![
            TemplateRow { id: "daily-report".into(), name: "Daily report".into(), summary: "Collect a few numbers every morning and mail them".into(), needs: vec!["a mail account".into()] },
            TemplateRow { id: "backup".into(), name: "Backup a folder".into(), summary: "Copy a folder somewhere else every night".into(), needs: vec![] },
        ];
        m.0.borrow_mut().hooks = vec![HookRow { id: "h1".into(), flow_id: "f1".into(), flow_name: "Morning report".into(), enabled: true, published: true, public: String::new(), last: "2 calls, the last 3m ago".into() }];
        m
    }

    /// F-SDK-3022: the settings `settings` answers.
    pub fn set_settings(&self, v: Vec<SettingRow>) {
        self.0.borrow_mut().settings = v;
    }
    /// F-SDK-3022 (tests only): the secret the memory port made last for a hook; a real port never gives one back.
    pub fn last_secret(&self) -> String {
        let n = self.0.borrow().secrets;
        if n == 0 {
            String::new()
        } else {
            format!("whsec-test-{n:04}")
        }
    }
    /// F-SDK-3023: the updates `node_updates` answers for a flow.
    pub fn set_node_updates(&self, flow: &str, v: Vec<NodeUpdate>) {
        let mut m = self.0.borrow_mut();
        m.updates.retain(|u| u.0 != flow);
        m.updates.extend(v.into_iter().map(|u| (flow.to_string(), u)));
    }
    /// F-SDK-3024: the fixes `fix_cards` answers for a run.
    pub fn set_fix_cards(&self, run: &str, v: Vec<FixCard>) {
        let mut m = self.0.borrow_mut();
        m.fixes.retain(|u| u.0 != run);
        m.fixes.extend(v.into_iter().map(|u| (run.to_string(), u)));
    }
    /// F-SDK-7601: the runs `next_runs` answers.
    pub fn set_next_runs(&self, v: Vec<NextRun>) {
        self.0.borrow_mut().upcoming = v;
    }
    /// F-SDK-3025: the pictures of one step of a run, and the QA report of a run.
    pub fn set_pictures(&self, run: &str, step: &str, v: Vec<StepPicture>) {
        let mut m = self.0.borrow_mut();
        m.pictures.retain(|u| !(u.0 == run && u.1 == step));
        m.pictures.extend(v.into_iter().map(|u| (run.to_string(), step.to_string(), u)));
    }
    pub fn set_qa_report(&self, run: &str, lines: Vec<String>) {
        let mut m = self.0.borrow_mut();
        m.qa.retain(|u| u.0 != run);
        m.qa.push((run.to_string(), lines));
    }

    /// The draft `draft` answers for this flow (replaces the one with the same id).
    pub fn set_draft(&self, d: FlowDraft) {
        let mut m = self.0.borrow_mut();
        m.drafts.retain(|x| x.id != d.id);
        m.drafts.push(d);
    }
    /// The draft as saved now.
    pub fn saved_draft(&self, flow: &str) -> Option<FlowDraft> {
        self.0.borrow().drafts.iter().find(|d| d.id == flow).cloned()
    }

    /// Changes an agent made to the flow's draft since it was published (what `agent_changes` answers).
    pub fn set_agent_changes(&self, flow: &str, v: Vec<String>) {
        let mut m = self.0.borrow_mut();
        m.agent.retain(|a| a.0 != flow);
        m.agent.push((flow.into(), v));
    }
    /// The webhooks `hooks` answers.
    pub fn set_hooks(&self, v: Vec<HookRow>) {
        self.0.borrow_mut().hooks = v;
    }

    pub fn set_flows(&self, v: Vec<FlowRow>) {
        self.0.borrow_mut().flows = v;
    }
    pub fn set_runs(&self, v: Vec<RunRow>) {
        self.0.borrow_mut().runs = v;
    }
    /// The page `run` answers for this run (replaces the one with the same id).
    pub fn set_page(&self, p: RunPage) {
        let mut m = self.0.borrow_mut();
        m.pages.retain(|x| x.id != p.id);
        m.pages.push(p);
    }
    /// The detail `detail` answers for this run and step (`None`: the whole run).
    pub fn set_detail(&self, run: &str, step: Option<&str>, d: StepDetail) {
        let mut m = self.0.borrow_mut();
        let key = step.unwrap_or("").to_string();
        m.details.retain(|x| !(x.0 == run && x.1 == key));
        m.details.push((run.into(), key, d));
    }
    /// The next call (whatever it is) fails with this sentence; several are used one after the other.
    pub fn fail_next(&self, sentence: &str) {
        self.0.borrow_mut().errors.push_back(sentence.into());
    }
    /// Every call so far: (method, argument).
    pub fn calls(&self) -> Vec<(String, String)> {
        self.0.borrow().calls.clone()
    }
    /// The audit lines so far: (action, subject).
    pub fn audit(&self) -> Vec<(String, String)> {
        self.0.borrow().audit.clone()
    }
    fn begin(&self, method: &str, arg: &str) -> Result<(), FlowsError> {
        let mut m = self.0.borrow_mut();
        m.calls.push((method.into(), arg.into()));
        match m.errors.pop_front() {
            Some(e) => Err(FlowsError(e)),
            None => Ok(()),
        }
    }
    fn set_status(&self, run: &str, st: RunStatus) {
        let mut m = self.0.borrow_mut();
        for r in m.runs.iter_mut().filter(|r| r.id == run) {
            r.status = st;
        }
        for p in m.pages.iter_mut().filter(|p| p.id == run) {
            p.status = st;
        }
    }
    fn step_to(&self, run: &str, step: &str, st: StepState) -> Result<(), FlowsError> {
        let mut m = self.0.borrow_mut();
        let p = m.pages.iter_mut().find(|p| p.id == run).ok_or_else(|| FlowsError::new("no such run"))?;
        let s = p.steps.iter_mut().find(|s| s.id == step).ok_or_else(|| FlowsError::new("no such step"))?;
        s.state = st;
        Ok(())
    }
}

impl FlowsPort for MemFlows {
    fn flows(&mut self) -> Result<Vec<FlowRow>, FlowsError> {
        self.begin("flows", "")?;
        Ok(self.0.borrow().flows.clone())
    }
    fn runs(&mut self, flow: Option<&str>) -> Result<Vec<RunRow>, FlowsError> {
        self.begin("runs", flow.unwrap_or(""))?;
        Ok(self.0.borrow().runs.iter().filter(|r| flow.is_none_or(|f| r.flow_id == f)).cloned().collect())
    }
    fn run(&mut self, id: &str) -> Result<RunPage, FlowsError> {
        self.begin("run", id)?;
        self.0.borrow().pages.iter().find(|p| p.id == id).cloned().ok_or_else(|| FlowsError::new("no such run"))
    }
    fn detail(&mut self, run: &str, step: Option<&str>) -> Result<StepDetail, FlowsError> {
        self.begin("detail", &format!("{run} {}", step.unwrap_or("-")))?;
        let key = step.unwrap_or("");
        Ok(self.0.borrow().details.iter().find(|d| d.0 == run && d.1 == key).map(|d| d.2.clone()).unwrap_or_default())
    }
    fn start(&mut self, flow: &str, draft: bool) -> Result<String, FlowsError> {
        self.begin("start", &format!("{flow} {}", if draft { "draft" } else { "published" }))?;
        let mut m = self.0.borrow_mut();
        let f = m.flows.iter().find(|f| f.id == flow).cloned().ok_or_else(|| FlowsError::new("no such flow"))?;
        m.next += 1;
        let id = format!("new{}", m.next);
        m.runs.insert(0, RunRow::new(&id, flow, &f.name, RunStatus::Running, "just now"));
        let page = RunPage::new(&id, &f.name, RunStatus::Running, vec![StepRow::new("a", "First step", StepState::Running)]);
        m.pages.push(page);
        m.audit.push(("flows.tile.start".into(), format!("{flow} {id}")));
        Ok(id)
    }
    fn cancel(&mut self, run: &str) -> Result<(), FlowsError> {
        self.begin("cancel", run)?;
        if !self.0.borrow().pages.iter().any(|p| p.id == run && !p.status.is_terminal()) {
            return Err(FlowsError::new("that run is not going on"));
        }
        self.set_status(run, RunStatus::Cancelled);
        self.0.borrow_mut().audit.push(("flows.tile.cancel".into(), run.into()));
        Ok(())
    }
    fn retry(&mut self, run: &str, step: &str) -> Result<(), FlowsError> {
        self.begin("retry", &format!("{run} {step}"))?;
        self.step_to(run, step, StepState::Running)?;
        self.set_status(run, RunStatus::Running);
        self.0.borrow_mut().audit.push(("flows.tile.retry".into(), format!("{run} {step}")));
        Ok(())
    }
    fn skip(&mut self, run: &str, step: &str) -> Result<(), FlowsError> {
        self.begin("skip", &format!("{run} {step}"))?;
        self.step_to(run, step, StepState::Skipped)?;
        self.0.borrow_mut().audit.push(("flows.tile.skip".into(), format!("{run} {step}")));
        Ok(())
    }
    fn rerun_from(&mut self, run: &str, step: &str) -> Result<(), FlowsError> {
        self.begin("rerun_from", &format!("{run} {step}"))?;
        self.step_to(run, step, StepState::Pending)?;
        self.set_status(run, RunStatus::Running);
        self.0.borrow_mut().audit.push(("flows.tile.rerun".into(), format!("{run} {step}")));
        Ok(())
    }
    fn decide(&mut self, run: &str, step: &str, approve: bool) -> Result<(), FlowsError> {
        self.begin("decide", &format!("{run} {step} {}", if approve { "approve" } else { "reject" }))?;
        let waiting = self.0.borrow().pages.iter().any(|p| p.id == run && p.steps.iter().any(|s| s.id == step && s.state == StepState::Waiting));
        if !waiting {
            return Err(FlowsError::new("that step is not waiting for you"));
        }
        self.step_to(run, step, if approve { StepState::Done } else { StepState::Failed })?;
        self.set_status(run, if approve { RunStatus::Running } else { RunStatus::Failed });
        self.0.borrow_mut().audit.push(("flows.tile.decide".into(), format!("{run} {step} {}", if approve { "approve" } else { "reject" })));
        Ok(())
    }
    fn draft(&mut self, flow: &str) -> Result<FlowDraft, FlowsError> {
        self.begin("draft", flow)?;
        self.0.borrow().drafts.iter().find(|d| d.id == flow).cloned().ok_or_else(|| FlowsError::new("no such flow"))
    }
    fn kinds(&mut self) -> Result<Vec<KindRow>, FlowsError> {
        self.begin("kinds", "")?;
        let k = |id: &str, label: &str, blurb: &str| KindRow { id: id.into(), label: label.into(), blurb: blurb.into() };
        Ok(vec![k("http", "HTTP request", "Call a web address"), k("cli", "Command", "Run an allowed program"), k("approval", "Ask a person", "Wait for a yes or a no"), k("notify", "Notify", "Tell the person")])
    }
    fn save_draft(&mut self, draft: &FlowDraft) -> Result<(), FlowsError> {
        self.begin("save_draft", &draft.id)?;
        let mut ids: Vec<&str> = draft.steps.iter().map(|s| s.id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        if ids.len() != draft.steps.len() {
            return Err(FlowsError::new("Two steps have the same id."));
        }
        if let Some(p) = draft.steps.iter().flat_map(|s| s.props.iter()).find(|p| p.kind == PropKind::Number && p.value.trim().parse::<f64>().is_err()) {
            return Err(FlowsError(format!("{} is not a number.", p.key)));
        }
        for e in &draft.edges {
            if !ids.contains(&e.from.as_str()) || !ids.contains(&e.to.as_str()) {
                return Err(FlowsError(format!("An arrow goes from {} to {}, and one of them is not a step.", e.from, e.to)));
            }
            if e.from == e.to {
                return Err(FlowsError::new("A step cannot point to itself."));
            }
        }
        let mut m = self.0.borrow_mut();
        let n = draft.steps.len();
        if !m.drafts.iter().any(|d| d.id == draft.id) {
            return Err(FlowsError::new("no such flow"));
        }
        m.drafts.retain(|d| d.id != draft.id);
        m.drafts.push(draft.clone());
        for f in m.flows.iter_mut().filter(|f| f.id == draft.id) {
            f.detail = format!("{} · {n} steps · draft changed", if draft.version > 0 { format!("v{}", draft.version) } else { "not published".to_string() });
        }
        m.audit.push(("flows.tile.save".into(), draft.id.clone()));
        Ok(())
    }
    fn publish(&mut self, flow: &str) -> Result<u32, FlowsError> {
        self.begin("publish", flow)?;
        let mut m = self.0.borrow_mut();
        let d = m.drafts.iter_mut().find(|d| d.id == flow).ok_or_else(|| FlowsError::new("no such flow"))?;
        if d.steps.is_empty() {
            return Err(FlowsError::new("A flow with no steps cannot be published."));
        }
        d.version += 1;
        let (v, n, snap) = (d.version, d.steps.len(), d.clone());
        for f in m.flows.iter_mut().filter(|f| f.id == flow) {
            f.published = true;
            f.detail = format!("v{v} · {n} steps");
        }
        for row in m.versions.iter_mut().filter(|r| r.0 == flow) {
            row.1.current = false;
        }
        m.versions.push((flow.into(), VersionRow { version: v, by: "admin".into(), when: "just now".into(), label: String::new(), summary: "published from the FLOWS app".into(), current: true }, snap));
        m.agent.retain(|a| a.0 != flow);
        m.audit.push(("flows.tile.publish".into(), format!("{flow} v{v}")));
        Ok(v)
    }
    fn agent_changes(&mut self, flow: &str) -> Result<Vec<String>, FlowsError> {
        self.begin("agent_changes", flow)?;
        Ok(self.0.borrow().agent.iter().find(|a| a.0 == flow).map(|a| a.1.clone()).unwrap_or_default())
    }
    fn history(&mut self, flow: &str) -> Result<Vec<VersionRow>, FlowsError> {
        self.begin("history", flow)?;
        let m = self.0.borrow();
        if !m.drafts.iter().any(|d| d.id == flow) {
            return Err(FlowsError::new("no such flow"));
        }
        let mut v: Vec<VersionRow> = m.versions.iter().filter(|r| r.0 == flow).map(|r| r.1.clone()).collect();
        v.sort_by_key(|r| std::cmp::Reverse(r.version));
        v.truncate(MAX_VERSIONS);
        Ok(v)
    }
    fn rollback(&mut self, flow: &str, to: u32) -> Result<u32, FlowsError> {
        self.begin("rollback", &format!("{flow} {to}"))?;
        let mut m = self.0.borrow_mut();
        let snap = m.versions.iter().find(|r| r.0 == flow && r.1.version == to).map(|r| r.2.clone()).ok_or_else(|| FlowsError(format!("version {to} is not there")))?;
        let cur = m.drafts.iter().find(|d| d.id == flow).map(|d| d.version).unwrap_or(0);
        let next = cur + 1;
        let mut d = snap;
        d.version = next;
        let n = d.steps.len();
        m.drafts.retain(|x| x.id != flow);
        m.drafts.push(d.clone());
        for f in m.flows.iter_mut().filter(|f| f.id == flow) {
            f.published = true;
            f.detail = format!("v{next} · {n} steps");
        }
        for row in m.versions.iter_mut().filter(|r| r.0 == flow) {
            row.1.current = false;
        }
        m.versions.push((flow.into(), VersionRow { version: next, by: "admin".into(), when: "just now".into(), label: String::new(), summary: format!("went back to version {to}"), current: true }, d));
        m.audit.push(("flows.tile.rollback".into(), format!("{flow} v{to} -> v{next}")));
        Ok(next)
    }
    fn export(&mut self, flow: &str) -> Result<String, FlowsError> {
        self.begin("export", flow)?;
        let m = self.0.borrow();
        let d = m.drafts.iter().find(|d| d.id == flow).ok_or_else(|| FlowsError::new("no such flow"))?;
        let mut t = format!("flow {}\n", d.name);
        for s in &d.steps {
            t.push_str(&format!("step {} {} {}\n", s.id, s.kind, s.name));
        }
        for e in &d.edges {
            t.push_str(&format!("edge {} {}\n", e.from, e.to));
        }
        Ok(t)
    }
    fn import(&mut self, text: &str) -> Result<String, FlowsError> {
        self.begin("import", &format!("{} chars", text.chars().count()))?;
        if text.chars().count() > MAX_EXPORT {
            return Err(FlowsError::new("That text is too long to be a flow."));
        }
        let mut lines = text.split(['\n', ';']).map(str::trim);
        let name = lines.next().and_then(|l| l.strip_prefix("flow ")).map(str::trim).filter(|n| !n.is_empty()).ok_or_else(|| FlowsError::new("This is not an exported flow: the first line must be `flow NAME`."))?;
        let mut steps = Vec::new();
        let mut edges = Vec::new();
        for l in lines {
            let w: Vec<&str> = l.splitn(4, ' ').collect();
            match w.as_slice() {
                ["step", id, kind, rest @ ..] => steps.push(EditStep::new(id, kind, rest.first().copied().unwrap_or(""), vec![])),
                ["edge", a, b] => edges.push(EditEdge::new(a, b)),
                [""] => {}
                _ => return Err(FlowsError(format!("I could not read this line: {}", l.chars().take(60).collect::<String>()))),
            }
        }
        let mut m = self.0.borrow_mut();
        m.next += 1;
        let id = format!("imp{}", m.next);
        m.flows.push(FlowRow::new(&id, name, &format!("not published · {} steps", steps.len()), false));
        m.drafts.push(FlowDraft { id: id.clone(), name: name.into(), steps, branching: false, version: 0, edges, graph_edited: false, meta: FlowMeta::default() });
        m.audit.push(("flows.tile.import".into(), id.clone()));
        Ok(id)
    }
    fn templates(&mut self) -> Result<Vec<TemplateRow>, FlowsError> {
        self.begin("templates", "")?;
        Ok(self.0.borrow().templates.clone())
    }
    fn from_template(&mut self, template: &str, name: &str) -> Result<String, FlowsError> {
        self.begin("from_template", &format!("{template} {name}"))?;
        let mut m = self.0.borrow_mut();
        let t = m.templates.iter().find(|t| t.id == template).cloned().ok_or_else(|| FlowsError(format!("there is no template `{template}`")))?;
        m.next += 1;
        let id = format!("tpl{}", m.next);
        let title = if name.trim().is_empty() { t.name.clone() } else { name.trim().to_string() };
        m.flows.push(FlowRow::new(&id, &title, "not published · 1 steps", false));
        m.drafts.push(FlowDraft { id: id.clone(), name: title, steps: vec![EditStep::new("step1", "notify", "Hello", vec![])], branching: false, version: 0, edges: vec![], graph_edited: false, meta: FlowMeta::default() });
        m.audit.push(("flows.tile.from_template".into(), format!("{template} {id}")));
        Ok(id)
    }
    fn new_flow(&mut self, name: &str) -> Result<String, FlowsError> {
        self.begin("new_flow", name)?;
        let name = name.trim();
        if name.is_empty() {
            return Err(FlowsError::new("A flow needs a name."));
        }
        let mut m = self.0.borrow_mut();
        m.next += 1;
        let id = format!("new-flow{}", m.next);
        m.flows.push(FlowRow::new(&id, name, "not published · 1 steps", false));
        m.drafts.push(FlowDraft { id: id.clone(), name: name.into(), steps: vec![EditStep::new("step1", "notify", "Hello from FLOWS", vec![])], branching: false, version: 0, edges: vec![], graph_edited: false, meta: FlowMeta::default() });
        m.audit.push(("flows.tile.new".into(), id.clone()));
        Ok(id)
    }
    fn delete_flow(&mut self, flow: &str) -> Result<(), FlowsError> {
        self.begin("delete_flow", flow)?;
        let mut m = self.0.borrow_mut();
        if !m.flows.iter().any(|f| f.id == flow) {
            return Err(FlowsError::new("no such flow"));
        }
        if m.runs.iter().any(|r| r.flow_id == flow && !r.status.is_terminal()) {
            return Err(FlowsError::new("That flow has a run that goes on. Stop it first."));
        }
        m.flows.retain(|f| f.id != flow);
        m.drafts.retain(|d| d.id != flow);
        m.runs.retain(|r| r.flow_id != flow);
        m.versions.retain(|r| r.0 != flow);
        m.audit.push(("flows.tile.delete".into(), flow.into()));
        Ok(())
    }
    fn hooks(&mut self, flow: Option<&str>) -> Result<Vec<HookRow>, FlowsError> {
        self.begin("hooks", flow.unwrap_or(""))?;
        Ok(self.0.borrow().hooks.iter().filter(|h| flow.is_none_or(|f| h.flow_id == f)).cloned().take(MAX_HOOKS).collect())
    }
    fn set_hook(&mut self, hook: &str, on: bool) -> Result<(), FlowsError> {
        self.begin("set_hook", &format!("{hook} {}", if on { "on" } else { "off" }))?;
        let mut m = self.0.borrow_mut();
        let h = m.hooks.iter_mut().find(|h| h.id == hook).ok_or_else(|| FlowsError::new("no such webhook"))?;
        h.enabled = on;
        m.audit.push(("flows.tile.hook".into(), format!("{hook} {}", if on { "on" } else { "off" })));
        Ok(())
    }
    // F-SDK-3022 .. 3025: the memory port. Every call is recorded by its arguments, never with a secret; a made-up secret exists only in the answer of the call.
    fn settings(&mut self) -> Result<Vec<SettingRow>, FlowsError> {
        self.begin("settings", "")?;
        Ok(self.0.borrow().settings.iter().take(MAX_SETTINGS).cloned().collect())
    }
    fn change_setting(&mut self, id: &str, up: bool) -> Result<(), FlowsError> {
        let word = if up { "up" } else { "down" };
        self.begin("change_setting", &format!("{id} {word}"))?;
        let mut m = self.0.borrow_mut();
        let r = m.settings.iter_mut().find(|r| r.id == id).ok_or_else(|| FlowsError::new("no such setting"))?;
        match r.kind {
            SettingKind::Toggle => r.value = if up { "on".into() } else { "off".into() },
            SettingKind::Step => {
                let digits: String = r.value.chars().take_while(|c| c.is_ascii_digit()).collect();
                let n: u32 = digits.parse().unwrap_or(0);
                let n = if up { n + 1 } else { n.saturating_sub(1) };
                r.value = format!("{n}{}", &r.value[digits.len()..]);
            }
        }
        m.audit.push(("flows.tile.setting".into(), format!("{id} {word}")));
        Ok(())
    }
    fn create_hook(&mut self, flow: &str) -> Result<HookMade, FlowsError> {
        self.begin("create_hook", flow)?;
        let mut m = self.0.borrow_mut();
        let f = m.flows.iter().find(|f| f.id == flow).cloned().ok_or_else(|| FlowsError::new("no such flow"))?;
        m.secrets += 1;
        let id = format!("h{}", m.hooks.len() + 1);
        m.hooks.push(HookRow { id: id.clone(), flow_id: flow.into(), flow_name: f.name.clone(), enabled: false, published: f.published, public: String::new(), last: "no calls yet".into() });
        m.audit.push(("flows.tile.hook_new".into(), id.clone()));
        let secret = format!("whsec-test-{:04}", m.secrets);
        Ok(HookMade::new(&id, flow, &format!("/hooks/{id}/{secret}"), ""))
    }
    fn regenerate_hook(&mut self, hook: &str) -> Result<HookMade, FlowsError> {
        self.begin("regenerate_hook", hook)?;
        let mut m = self.0.borrow_mut();
        let flow = m.hooks.iter().find(|h| h.id == hook).map(|h| h.flow_id.clone()).ok_or_else(|| FlowsError::new("no such webhook"))?;
        m.secrets += 1;
        m.audit.push(("flows.tile.hook_renew".into(), hook.into()));
        let secret = format!("whsec-test-{:04}", m.secrets);
        Ok(HookMade::new(hook, &flow, &format!("/hooks/{hook}/{secret}"), ""))
    }
    fn hook_open(&mut self, hook: &str) -> Result<Vec<String>, FlowsError> {
        self.begin("hook_open", hook)?;
        let m = self.0.borrow();
        let h = m.hooks.iter().find(|h| h.id == hook).ok_or_else(|| FlowsError::new("no such webhook"))?;
        Ok(vec![format!("Address: /hooks/{}/ (the secret part is not shown; make a new secret to see one)", h.id), format!("Flow: {}", h.flow_name), format!("State: {}", if h.enabled { "on" } else { "off" }), format!("Calls: {}", h.last)])
    }
    fn node_updates(&mut self, flow: &str) -> Result<Vec<NodeUpdate>, FlowsError> {
        self.begin("node_updates", flow)?;
        Ok(self.0.borrow().updates.iter().filter(|u| u.0 == flow).map(|u| u.1.clone()).take(MAX_UPDATES).collect())
    }
    fn apply_node_update(&mut self, flow: &str, step: Option<&str>) -> Result<String, FlowsError> {
        self.begin("apply_node_update", &format!("{flow} {}", step.unwrap_or("all")))?;
        let mut m = self.0.borrow_mut();
        let mine: Vec<NodeUpdate> = m.updates.iter().filter(|u| u.0 == flow).map(|u| u.1.clone()).collect();
        let done: Vec<NodeUpdate> = match step {
            Some(s) => {
                let u = mine.iter().find(|u| u.step == s).ok_or_else(|| FlowsError::new("no such update"))?;
                if !u.compatible {
                    return Err(FlowsError::new("That update needs your look: open the step in the editor first."));
                }
                vec![u.clone()]
            }
            None => mine.into_iter().filter(|u| u.compatible).collect(),
        };
        m.updates.retain(|u| !(u.0 == flow && done.iter().any(|d| d.step == u.1.step)));
        m.audit.push(("flows.tile.node_update".into(), format!("{flow} {}", step.unwrap_or("all"))));
        Ok(match step {
            Some(_) => format!("Updated {}.", done[0].title),
            None => format!("Updated {} step(s).", done.len()),
        })
    }
    fn fix_cards(&mut self, run: &str) -> Result<Vec<FixCard>, FlowsError> {
        self.begin("fix_cards", run)?;
        Ok(self.0.borrow().fixes.iter().filter(|f| f.0 == run).map(|f| f.1.clone()).take(MAX_CARDS).collect())
    }
    fn decide_fix(&mut self, run: &str, card: &str, approve: bool) -> Result<(), FlowsError> {
        self.begin("decide_fix", &format!("{run} {card} {}", if approve { "approve" } else { "reject" }))?;
        let mut m = self.0.borrow_mut();
        if !m.fixes.iter().any(|f| f.0 == run && f.1.id == card) {
            return Err(FlowsError::new("no such fix"));
        }
        m.fixes.retain(|f| !(f.0 == run && f.1.id == card));
        m.audit.push(("flows.tile.fix".into(), format!("{run} {card} {}", if approve { "approve" } else { "reject" })));
        Ok(())
    }
    fn ask_fix(&mut self, run: &str) -> Result<String, FlowsError> {
        self.begin("ask_fix", run)?;
        let mut m = self.0.borrow_mut();
        let why = m.pages.iter().find(|p| p.id == run).map(|p| p.error.clone()).unwrap_or_default();
        m.audit.push(("flows.tile.ask_fix".into(), run.into()));
        Ok(format!("Run {run} failed: {why}. Find out why and propose a fix. Change nothing without asking me."))
    }
    fn pictures(&mut self, run: &str, step: &str) -> Result<Vec<StepPicture>, FlowsError> {
        self.begin("pictures", &format!("{run} {step}"))?;
        Ok(self.0.borrow().pictures.iter().filter(|p| p.0 == run && p.1 == step).map(|p| p.2.clone()).take(MAX_PICTURES).collect())
    }
    fn next_runs(&mut self) -> Result<Vec<NextRun>, FlowsError> {
        self.begin("next_runs", "")?;
        Ok(self.0.borrow().upcoming.iter().take(MAX_NEXT).cloned().collect())
    }
    fn qa_report(&mut self, run: &str) -> Result<Vec<String>, FlowsError> {
        self.begin("qa_report", run)?;
        self.0.borrow().qa.iter().find(|q| q.0 == run).map(|q| q.1.clone()).ok_or_else(|| FlowsError::new("This run has no QA report."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statuses_read_in_the_old_tiles_words() {
        assert_eq!(RunStatus::Blocked.label(), "needs you");
        assert_eq!(StepState::Done.label(), "done");
        assert!(RunStatus::Failed.is_terminal() && !RunStatus::Retrying.is_terminal());
    }

    #[test]
    fn the_memory_port_answers_changes_and_fails_on_request() {
        let mut p = MemFlows::demo();
        assert_eq!(p.flows().unwrap().len(), 2);
        assert_eq!(p.runs(None).unwrap().len(), 3);
        assert_eq!(p.runs(Some("f2")).unwrap().len(), 1);
        assert_eq!(p.run("zz").unwrap_err().sentence(), "no such run");
        p.fail_next("down");
        assert_eq!(p.flows().unwrap_err().sentence(), "down");
        assert!(p.flows().is_ok(), "one failure is used once");
        assert!(p.start("nope", false).is_err(), "no such flow");
        let id = p.start("f2", false).unwrap();
        assert_eq!(p.run(&id).unwrap().status, RunStatus::Running);
        p.decide("run1", "b", true).unwrap();
        assert!(p.decide("run1", "b", true).is_err(), "a question is answered once");
        p.retry("run2", "b").unwrap();
        assert_eq!(p.run("run2").unwrap().steps[1].state, StepState::Running);
        p.cancel("run2").unwrap();
        assert!(p.cancel("run2").is_err());
        assert_eq!(p.audit().len(), 4);
    }

    #[test]
    fn the_memory_port_keeps_drafts_checks_them_and_publishes_the_next_version() {
        let mut p = MemFlows::demo();
        let mut d = p.draft("f1").unwrap();
        assert_eq!((d.steps.len(), d.version, d.branching), (3, 3, false));
        assert_eq!(p.draft("zz").unwrap_err().sentence(), "no such flow");
        assert_eq!(p.kinds().unwrap().len(), 4);
        d.steps.push(EditStep::new("a", "cli", "again", vec![]));
        assert_eq!(p.save_draft(&d).unwrap_err().sentence(), "Two steps have the same id.");
        d.steps.pop();
        d.steps[0].props[1].value = "many".into();
        assert_eq!(p.save_draft(&d).unwrap_err().sentence(), "timeout is not a number.");
        d.steps[0].props[1].value = "45".into();
        p.save_draft(&d).unwrap();
        assert_eq!(p.saved_draft("f1").unwrap().steps[0].props[1].value, "45");
        assert!(p.flows().unwrap()[0].detail.contains("draft changed"));
        assert_eq!(p.publish("f1").unwrap(), 4);
        assert_eq!(p.flows().unwrap()[0].detail, "v4 · 3 steps");
        d.steps.clear();
        d.edges.clear();
        p.save_draft(&d).unwrap();
        assert_eq!(p.publish("f1").unwrap_err().sentence(), "A flow with no steps cannot be published.");
        assert_eq!(p.audit().iter().filter(|a| a.0 == "flows.tile.save" || a.0 == "flows.tile.publish").count(), 3);
    }

    #[test]
    fn the_memory_port_keeps_arrows_checks_them_and_a_publish_adds_a_version_to_the_history() {
        let mut p = MemFlows::demo();
        let mut d = p.draft("f1").unwrap();
        assert_eq!((d.edges.len(), d.graph_edited), (2, false));
        d.edges.push(EditEdge::new("a", "zz"));
        assert!(p.save_draft(&d).unwrap_err().sentence().contains("not a step"));
        d.edges.pop();
        d.edges.push(EditEdge::new("b", "b"));
        assert_eq!(p.save_draft(&d).unwrap_err().sentence(), "A step cannot point to itself.");
        d.edges.pop();
        d.edges.push(EditEdge::new("a", "c"));
        d.graph_edited = true;
        p.save_draft(&d).unwrap();
        assert_eq!(p.saved_draft("f1").unwrap().edges.len(), 3);
        assert_eq!(p.history("f1").unwrap().iter().map(|v| v.version).collect::<Vec<_>>(), vec![3, 2, 1], "newest first");
        assert_eq!(p.publish("f1").unwrap(), 4);
        let h = p.history("f1").unwrap();
        assert_eq!((h[0].version, h[0].current, h[1].current), (4, true, false), "only the newest runs");
        assert_eq!(p.history("zz").unwrap_err().sentence(), "no such flow");
    }

    #[test]
    fn rolling_back_makes_the_old_version_the_next_one_and_the_old_steps_come_back() {
        let mut p = MemFlows::demo();
        assert_eq!(p.rollback("f1", 1).unwrap(), 4);
        assert_eq!(p.saved_draft("f1").unwrap().steps.len(), 1, "version 1 had one step");
        assert_eq!(p.saved_draft("f1").unwrap().version, 4);
        assert!(p.history("f1").unwrap()[0].summary.contains("went back to version 1"));
        assert_eq!(p.rollback("f1", 9).unwrap_err().sentence(), "version 9 is not there");
        assert!(p.audit().iter().any(|a| a.0 == "flows.tile.rollback"));
    }

    #[test]
    fn export_then_import_makes_a_new_draft_and_a_bad_text_is_refused_in_words() {
        let mut p = MemFlows::demo();
        let t = p.export("f1").unwrap();
        assert!(t.starts_with("flow Morning report\n") && t.contains("edge a b"));
        let id = p.import(&t).unwrap();
        assert_eq!(p.draft(&id).unwrap().steps.len(), 3);
        assert!(p.flows().unwrap().iter().any(|f| f.id == id));
        assert!(p.import("hello").unwrap_err().sentence().contains("not an exported flow"));
        assert!(p.import("flow X\nwhat is this").unwrap_err().sentence().contains("could not read"));
        assert!(p.import(&"x".repeat(MAX_EXPORT + 1)).unwrap_err().sentence().contains("too long"));
        assert_eq!(p.export("zz").unwrap_err().sentence(), "no such flow");
    }

    #[test]
    fn templates_new_flows_deleting_and_webhooks_follow_their_rules() {
        let mut p = MemFlows::demo();
        assert_eq!(p.templates().unwrap().len(), 2);
        let id = p.from_template("backup", "").unwrap();
        assert_eq!(p.flows().unwrap().iter().find(|f| f.id == id).unwrap().name, "Backup a folder");
        assert!(p.from_template("zz", "").unwrap_err().sentence().contains("no template"));
        assert_eq!(p.new_flow("  ").unwrap_err().sentence(), "A flow needs a name.");
        let n = p.new_flow("Mine").unwrap();
        assert_eq!(p.draft(&n).unwrap().steps.len(), 1);
        p.delete_flow(&n).unwrap();
        assert!(p.draft(&n).is_err());
        assert_eq!(p.delete_flow("f1").unwrap_err().sentence(), "That flow has a run that goes on. Stop it first.");
        assert_eq!(p.hooks(None).unwrap().len(), 1);
        assert_eq!(p.hooks(Some("f2")).unwrap().len(), 0);
        p.set_hook("h1", false).unwrap();
        assert!(!p.hooks(None).unwrap()[0].enabled);
        assert_eq!(p.set_hook("zz", true).unwrap_err().sentence(), "no such webhook");
        p.set_agent_changes("f1", vec!["the agent added a step".into()]);
        assert_eq!(p.agent_changes("f1").unwrap().len(), 1);
        p.publish("f1").unwrap();
        assert!(p.agent_changes("f1").unwrap().is_empty(), "a publish takes the notes with it");
    }
}
