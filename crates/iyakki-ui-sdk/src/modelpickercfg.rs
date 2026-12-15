//! F-SDK-MP3 (lane mp3, 2026-12-03): the configuration of the model picker, handed in by the APP at run time. The picker ([`crate::modelpicker`]) is one
//! widget; the app decides what its dialog offers: which sections (kinds of row), which vendor groups are shown or hidden and which opens first, extra rows
//! the app adds (roles, skills, tools, its own models), the words of a row it replaces, single or several choice, the row in use, and whether the
//! keyless group and the Settings row are there. The defaults ([`ModelPickerConfig::default`]) reproduce the chooser as it was before this type existed
//! (models only, the `Settings model` row on top, the Settings row at the bottom).
//!
//! HOW TO REMOVE: delete this file and `modelpickercfg_tests.rs`, the two `mod` lines in `lib.rs` and the `cfg` field of `ModelPicker`.

use crate::assistant::Choice;
use crate::modelpicker::Pick;

/// The router's default strategy id (the same word as `iyakki_shared::router::DEFAULT_STRATEGY`, which this crate does not depend on).
pub const DEFAULT_STRATEGY: &str = "default";

/// A kind of row: each kind is one section of the dialog with its own heading (a section with no row is not drawn).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// The router picks the model for each message (`auto/<strategy>` rows).
    Auto,
    /// The external coding agents and the agent presets, each with its models folded under it.
    Agents,
    /// The models, under their vendor groups (and the Sign in first group).
    Models,
    Roles,
    Skills,
    Tools,
}

impl Kind {
    /// The heading the section is drawn under.
    pub fn heading(self) -> &'static str {
        match self {
            Kind::Auto => "Auto",
            Kind::Agents => "Smart agents",
            Kind::Models => "Models",
            Kind::Roles => "Roles",
            Kind::Skills => "Skills",
            Kind::Tools => "Tools",
        }
    }
}

/// A row the app adds: its own id (unique in the dialog), its words, one muted line, the group it sits in (empty: directly in its section), and whether it
/// can be chosen (a row that cannot be chosen says `reason` when it is used).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtraRow {
    pub kind: Kind,
    pub id: String,
    pub label: String,
    pub muted: String,
    pub group: String,
    pub enabled: bool,
    pub reason: String,
}

impl ExtraRow {
    /// A row of `kind` with `id` and `label`: enabled, no muted line, in no group.
    pub fn new(kind: Kind, id: &str, label: &str) -> ExtraRow {
        ExtraRow { kind, id: id.into(), label: label.into(), muted: String::new(), group: String::new(), enabled: true, reason: String::new() }
    }

    /// The one muted line under the words.
    pub fn muted(mut self, line: &str) -> ExtraRow {
        self.muted = line.into();
        self
    }

    /// The group the row is listed under (a folder inside its section).
    pub fn group(mut self, name: &str) -> ExtraRow {
        self.group = name.into();
        self
    }

    /// The row is shown but cannot be chosen; `why` says so in words.
    pub fn disabled(mut self, why: &str) -> ExtraRow {
        self.enabled = false;
        self.reason = why.into();
        self
    }
}

/// The words of a model the app replaces: its name (the label) and its cost words. Applies to the row with this model id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowOverride {
    pub id: String,
    pub label: Option<String>,
    pub cost: Option<String>,
}

impl RowOverride {
    pub fn new(id: &str) -> RowOverride {
        RowOverride { id: id.into(), label: None, cost: None }
    }

    pub fn label(mut self, words: &str) -> RowOverride {
        self.label = Some(words.into());
        self
    }

    pub fn cost(mut self, words: &str) -> RowOverride {
        self.cost = Some(words.into());
        self
    }
}

/// What the dialog is told to show: the picker draws it as it is configured. Plain data; build it with the `with_*` and `add_*` methods.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelPickerConfig {
    /// The first line of the dialog (not drawn at a large text size).
    pub title: String,
    /// The second line of the dialog: how to search and close (not drawn at a large text size).
    pub search_hint: String,
    /// The sections offered. A kind not in the list has no rows (and no heading).
    pub kinds: Vec<Kind>,
    /// Vendor groups (their provider names) that are not offered.
    pub hidden_groups: Vec<String>,
    /// When set, only these vendor groups are offered.
    pub shown_groups: Option<Vec<String>>,
    /// The vendor group that opens first (the group of the row in use still opens when this is not set and the row is in one).
    pub open_group: Option<String>,
    /// Rows the app adds.
    pub extra: Vec<ExtraRow>,
    /// Words the app replaces on model rows.
    pub overrides: Vec<RowOverride>,
    /// Several choice: every row has a check box and a `Done` button returns all the ticked rows.
    pub multi: bool,
    /// Rows ticked when the dialog opens (several choice only).
    pub ticked: Vec<Pick>,
    /// The first row, the core's default model (`Settings model` unless the app names it).
    pub default_row: bool,
    /// The words of the first row.
    pub default_label: String,
    /// The row marked `in use` (and whose group opens). None: the default choice the caller gave.
    pub in_use: Option<Pick>,
    /// The keyless group (`Try without a key`) is offered.
    pub keyless: bool,
    /// The row that asks for Settings, Models is at the bottom.
    pub settings_row: bool,
    /// The model router is switched on for the person. Off: the Auto rows are shown but cannot be chosen, and say why.
    pub router_on: bool,
    /// The router strategies offered as Auto rows (`auto/<strategy>`).
    pub auto_strategies: Vec<String>,
    /// The smart agents (the external coding agents and the agent presets), each with its models folded under it.
    pub agents: Vec<SmartAgent>,
    /// F-SDK-9925 (lane PK1): the model ids the person picked last, newest first (the app keeps the list). Empty: no Recent group.
    pub recent: Vec<String>,
    /// F-SDK-9926 (lane PK1): the `Custom model id...` row is offered: the person types an id and the picker checks it.
    pub custom_model: bool,
    /// Zone chips (All, Local, Network, Internet) are drawn and narrow the models to the zone chosen (lane PK2, F-SDK-MP3 zones).
    pub zone_chips: bool,
    /// The zone each model is in, by its choice id. A model with no zone here is shown under every chip.
    pub zones: Vec<(String, Zone)>,
    /// The zone chosen when the dialog opens (None: All).
    pub zone: Option<Zone>,
    /// Models the active key cannot use are hidden (lane PK2, the footer says how many and why).
    pub hide_unusable: bool,
    /// MP-READY (owner 2026-12-11): the chooser lists only models that are ready to use; what needs a sign-in or an install is not a row, it is in the
    /// Manage models dialog. True by default; `with_ready_only(false)` brings the old `Sign in first` groups back (a caller that wants to show them).
    pub ready_only: bool,
    /// The choice ids the active key cannot use (the app supplies them).
    pub unusable: Vec<String>,
    /// The words that say why those models are hidden, after the count in the footer.
    pub unusable_reason: String,
    /// The hardware-fit hint of the focused model is drawn (its words come from [`ModelNote::fit`]).
    pub hardware_fit: bool,
    /// The `Model id:` line of the focused model is drawn (its words come from [`ModelNote::model_id`]).
    pub model_id_line: bool,
    /// The words the app gives each model for the two lines above.
    pub notes: Vec<ModelNote>,
    /// AG1 (2026-12-03): the words of the `Use this agent` button (the app may change them with [`ModelPickerConfig::use_agent_words`]).
    pub use_agent_words: String,
}

/// F-SDK-9925 (lane PK1): how many models the Recent group shows (the app's list is cut to this, newest first).
pub const RECENT_MAX: usize = 5;
/// F-SDK-9926 (lane PK1): the longest model id the `Custom model id...` row accepts, in characters.
pub const CUSTOM_MODEL_MAX: usize = 200;
/// F-SDK-9927 (lane PK1): the id of the `Same as chat` row. An app adds it as an [`ExtraRow`] with this id; the picker puts it on top and picking it
/// returns `Pick::SameAsChat`. Only the first row with this id is used, on top; no kind section draws it.
pub const SAME_AS_CHAT_ID: &str = "same-as-chat";
/// The id of the `Custom model id...` row (its tree node).
pub const CUSTOM_ROW_ID: &str = "custom/model";

/// F-SDK-9926 (lane PK1): the plain rule for a typed model id: non-empty, no spaces, at most [`CUSTOM_MODEL_MAX`] characters. Refused with one sentence in
/// words (the first rule it breaks is the one named).
pub fn check_custom_model_id(id: &str) -> Result<(), String> {
    if id.is_empty() {
        return Err("The model id is empty: type the id of the model.".into());
    }
    if id.chars().any(char::is_whitespace) {
        return Err("A model id cannot have spaces: type it exactly as the provider writes it.".into());
    }
    if id.chars().count() > CUSTOM_MODEL_MAX {
        return Err(format!("A model id is at most {CUSTOM_MODEL_MAX} characters long."));
    }
    Ok(())
}

/// A zone a model runs in (lane PK2): on this computer, on the local network, or on the internet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Zone {
    Local,
    Network,
    Internet,
}

impl Zone {
    /// The word on the chip and in the words of the model.
    pub fn word(self) -> &'static str {
        match self {
            Zone::Local => "Local",
            Zone::Network => "Network",
            Zone::Internet => "Internet",
        }
    }

    /// The place of this zone in the group order when `chosen` is the zone the person picked: the chosen zone first, then the others in the order
    /// Local, Network, Internet (wrapping round). With no zone chosen the order is Local, Network, Internet.
    pub fn rank_from(self, chosen: Option<Zone>) -> usize {
        let order = |z: Zone| match z {
            Zone::Local => 0,
            Zone::Network => 1,
            Zone::Internet => 2,
        };
        let start = chosen.map(order).unwrap_or(0);
        (order(self) + 3 - start) % 3
    }
}

/// The words the app gives a model for the focused row (lane PK2): the hardware-fit hint and the model id line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelNote {
    pub id: String,
    pub fit: String,
    pub model_id: String,
}

impl ModelNote {
    pub fn new(id: &str) -> ModelNote {
        ModelNote { id: id.into(), fit: String::new(), model_id: String::new() }
    }

    /// The hardware-fit hint, in the app's words (e.g. `Fits this computer: needs 8 GB`).
    pub fn with_fit(mut self, words: &str) -> ModelNote {
        self.fit = words.into();
        self
    }

    /// The text after `Model id:` (the app's own id for the model).
    pub fn with_model_id(mut self, id: &str) -> ModelNote {
        self.model_id = id.into();
        self
    }
}

/// The login button an agent row shows (lane PK2): the app's words and its action id. A tap returns `Pick::Login(action)`; the picker contacts nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentLogin {
    pub label: String,
    pub action: String,
}

/// The words of the Auto row (F-SDK-MP3 step 2).
pub const AUTO_WORDS: &str = "Auto: the router picks the best model for each message";
/// The words that say why the Auto row cannot be chosen while the router is off.
pub const AUTO_OFF_REASON: &str = "Turn on the model router in Settings to use Auto";

/// An agent the dialog lists under `Smart agents`: its id (never with a `/`), its words, its models (folded under it) and whether it can be chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SmartAgent {
    pub id: String,
    pub label: String,
    pub models: Vec<Choice>,
    pub enabled: bool,
    pub reason: String,
    /// A login button on the row (lane PK2), when the agent has one.
    pub login: Option<AgentLogin>,
}

impl SmartAgent {
    pub fn new(id: &str, label: &str) -> SmartAgent {
        SmartAgent { id: id.into(), label: label.into(), models: Vec::new(), enabled: true, reason: String::new(), login: None }
    }

    /// A login button on the row: the app's words and the action id it gets back in `Pick::Login`.
    pub fn with_login(mut self, label: &str, action: &str) -> SmartAgent {
        self.login = Some(AgentLogin { label: label.into(), action: action.into() });
        self
    }

    /// Claude Code, the external coding agent (id `claude-code`).
    pub fn claude_code() -> SmartAgent {
        SmartAgent::new("claude-code", "Claude Code")
    }

    /// GitHub Copilot, the external coding agent (id `copilot`).
    pub fn copilot() -> SmartAgent {
        SmartAgent::new("copilot", "GitHub Copilot")
    }

    /// The models the agent offers, folded under its row.
    pub fn with_models(mut self, models: Vec<Choice>) -> SmartAgent {
        self.models = models;
        self
    }

    /// The agent is shown but cannot be chosen; `why` says so in words.
    pub fn disabled(mut self, why: &str) -> SmartAgent {
        self.enabled = false;
        self.reason = why.into();
        self
    }
}

impl Default for ModelPickerConfig {
    fn default() -> ModelPickerConfig {
        ModelPickerConfig {
            title: "Choose the model for the next message".into(),
            search_hint: "Type to search \u{b7} Enter or a tap chooses \u{b7} Esc closes".into(),
            kinds: vec![Kind::Models],
            hidden_groups: Vec::new(),
            shown_groups: None,
            open_group: None,
            extra: Vec::new(),
            overrides: Vec::new(),
            multi: false,
            ticked: Vec::new(),
            default_row: true,
            default_label: "Settings model".into(),
            in_use: None,
            keyless: true,
            settings_row: true,
            router_on: false,
            auto_strategies: vec![DEFAULT_STRATEGY.into()],
            agents: Vec::new(),
            recent: Vec::new(),
            custom_model: false,
            zone_chips: false,
            zones: Vec::new(),
            zone: None,
            hide_unusable: false,
            ready_only: true,
            unusable: Vec::new(),
            unusable_reason: "the active key cannot use them".into(),
            hardware_fit: false,
            model_id_line: false,
            notes: Vec::new(),
            use_agent_words: "Use this agent".into(),
        }
    }
}

impl ModelPickerConfig {
    pub fn with_title(mut self, title: &str) -> ModelPickerConfig {
        self.title = title.into();
        self
    }

    pub fn with_search_hint(mut self, hint: &str) -> ModelPickerConfig {
        self.search_hint = hint.into();
        self
    }

    pub fn with_kinds(mut self, kinds: &[Kind]) -> ModelPickerConfig {
        self.kinds = kinds.to_vec();
        self
    }

    pub fn hide_group(mut self, name: &str) -> ModelPickerConfig {
        self.hidden_groups.push(name.into());
        self
    }

    pub fn show_only_groups(mut self, names: &[&str]) -> ModelPickerConfig {
        self.shown_groups = Some(names.iter().map(|n| n.to_string()).collect());
        self
    }

    pub fn open_first(mut self, name: &str) -> ModelPickerConfig {
        self.open_group = Some(name.into());
        self
    }

    pub fn add_row(mut self, row: ExtraRow) -> ModelPickerConfig {
        self.extra.push(row);
        self
    }

    pub fn override_row(mut self, o: RowOverride) -> ModelPickerConfig {
        self.overrides.push(o);
        self
    }

    pub fn several(mut self, on: bool) -> ModelPickerConfig {
        self.multi = on;
        self
    }

    pub fn tick(mut self, p: Pick) -> ModelPickerConfig {
        self.ticked.push(p);
        self
    }

    pub fn with_default_row(mut self, on: bool, label: &str) -> ModelPickerConfig {
        self.default_row = on;
        self.default_label = label.into();
        self
    }

    pub fn in_use(mut self, p: Pick) -> ModelPickerConfig {
        self.in_use = Some(p);
        self
    }

    pub fn keyless(mut self, on: bool) -> ModelPickerConfig {
        self.keyless = on;
        self
    }

    pub fn settings(mut self, on: bool) -> ModelPickerConfig {
        self.settings_row = on;
        self
    }

    /// The router's state and the strategies offered as Auto rows (`auto/<strategy>`).
    pub fn with_router(mut self, on: bool, strategies: &[&str]) -> ModelPickerConfig {
        self.router_on = on;
        self.auto_strategies = strategies.iter().map(|s| s.to_string()).collect();
        self
    }

    /// F-SDK-9925 (lane PK1): the Recent group, newest first (the model ids the app keeps; only the first [`RECENT_MAX`] that the choices know are shown).
    pub fn with_recent(mut self, ids: &[&str]) -> ModelPickerConfig {
        self.recent = ids.iter().map(|s| s.to_string()).collect();
        self
    }

    /// F-SDK-9926 (lane PK1): the `Custom model id...` row on or off.
    pub fn with_custom_model(mut self, on: bool) -> ModelPickerConfig {
        self.custom_model = on;
        self
    }

    /// A smart agent listed under `Smart agents`.
    pub fn add_agent(mut self, a: SmartAgent) -> ModelPickerConfig {
        self.agents.push(a);
        self
    }

    /// AG1 (2026-12-03): the words of the `Use this agent` button under the tree (it picks the agent of the focused row). The app may change them;
    /// the default is `Use this agent`. HOW TO REMOVE: the field, this builder and the `use_agent_words` read in `modelpicker.rs`.
    pub fn use_agent_words(mut self, words: &str) -> ModelPickerConfig {
        self.use_agent_words = words.into();
        self
    }

    /// Zone chips on or off (lane PK2). Off: no chips, no zone filter.
    pub fn zone_chips(mut self, on: bool) -> ModelPickerConfig {
        self.zone_chips = on;
        self
    }

    /// The zone a model is in (by its choice id).
    pub fn zone_of(mut self, id: &str, zone: Zone) -> ModelPickerConfig {
        self.zones.push((id.into(), zone));
        self
    }

    /// The zone the dialog opens on (None: All).
    pub fn choose_zone(mut self, zone: Option<Zone>) -> ModelPickerConfig {
        self.zone = zone;
        self
    }

    /// Hide the models the active key cannot use (`ids`); the footer says how many were hidden and `why`.
    /// MP-READY: list only ready models (the default) or also the ones that need a sign-in, in groups of their own.
    pub fn with_ready_only(mut self, on: bool) -> ModelPickerConfig {
        self.ready_only = on;
        self
    }

    pub fn hide_unusable(mut self, on: bool, ids: &[&str], why: &str) -> ModelPickerConfig {
        self.hide_unusable = on;
        self.unusable = ids.iter().map(|s| s.to_string()).collect();
        self.unusable_reason = why.into();
        self
    }

    /// The hardware-fit hint of the focused model is drawn (on or off).
    pub fn hardware_fit(mut self, on: bool) -> ModelPickerConfig {
        self.hardware_fit = on;
        self
    }

    /// The `Model id:` line of the focused model is drawn (on or off).
    pub fn model_id_line(mut self, on: bool) -> ModelPickerConfig {
        self.model_id_line = on;
        self
    }

    /// The app's words for one model's hint and id line.
    pub fn model_note(mut self, n: ModelNote) -> ModelPickerConfig {
        self.notes.push(n);
        self
    }
}

/// Keeps the choice the overrides name as the app wants it written: a typed choice's name and cost, or an untyped choice's label.
pub fn apply_overrides(choices: &mut [Choice], overrides: &[RowOverride]) {
    for ch in choices.iter_mut() {
        for o in overrides.iter().filter(|o| o.id == ch.id) {
            if let Some(l) = &o.label {
                if ch.is_typed() {
                    ch.name = l.clone();
                } else {
                    ch.label = l.clone();
                }
            }
            if let Some(c) = &o.cost {
                ch.cost = c.clone();
            }
        }
    }
}

/// The id of the section node of `k` in the tree (`sec/<heading in lower case>`).
pub(crate) fn section_id(k: Kind) -> String {
    format!("sec/{}", k.heading().to_lowercase().replace(' ', "-"))
}

/// Whether `k` is one of the kinds the config offers.
pub(crate) fn offers(cfg: &ModelPickerConfig, k: Kind) -> bool {
    cfg.kinds.contains(&k)
}

/// Whether a vendor group named `name` is offered under this config (the keyless group counts as hidden when `keyless` is off).
pub(crate) fn group_offered(cfg: &ModelPickerConfig, name: &str) -> bool {
    if cfg.hidden_groups.iter().any(|h| h == name) {
        return false;
    }
    if !cfg.keyless && name == "Try without a key" {
        return false;
    }
    cfg.shown_groups.as_ref().is_none_or(|s| s.iter().any(|x| x == name))
}
