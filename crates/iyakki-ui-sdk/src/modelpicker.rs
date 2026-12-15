//! F-SDK-8304, F-SDK-7490, F-SDK-8900, F-SDK-5700: the model chooser as ONE widget any app embeds (the AI IDE's assistant, Settings' agents page, the Chat app's
//! own copy will move onto it): the tree of [`crate::modeltree`] with the vendor chips (All, Claude, GPT, Gemini, Local), a search field, a Cancel button, the
//! full name of the model under the cursor wrapped on lines of its own (provider, name, context size, cost: never cut to "Claude ..."), the models that need a
//! sign in in a group apart that is not chosen and says why, and keys (Up and Down, Left and Right fold, Enter chooses, Esc clears the filter and then closes,
//! Tab steps the chips; the app passes Ctrl+1 to Ctrl+5 to [`ModelPicker::vendor_chip`]).
//!
//! AG1 (2026-12-03, owner decision): a tap on a smart-agent row folds or unfolds it and picks nothing; a `Use this agent` button under the tree picks the
//! agent; a tap on one of its models picks the model. Enter on an agent row still chooses the agent. The rule is written at [`agent_row_id`].
//!
//! F-SDK-MP3 (lane mp3, 2026-12-03): the app configures the dialog at run time with [`ModelPickerConfig`] ([`ModelPicker::configure`]): which sections
//! (models, roles, skills, agents, tools, the router's Auto row) are offered, which vendor groups show or hide, the rows the app adds or whose words it
//! replaces, single or several choice (`Done` returns every ticked row), and the row in use. Its search covers every section at once.
//!
//! The widget keeps no model: the app opens it with the core's choices and takes the pick with [`ModelPicker::take_pick`] (or, for a several choice,
//! [`ModelPicker::take_picks`]). It owns the action numbers `base .. base + ACTIONS`. HOW TO REMOVE: delete this file, `modelpicker_tests.rs` and their two
//! `mod` lines; the apps keep their own choosers.

use std::collections::BTreeMap;

use crate::assistant::Choice;
use crate::canvas::{fit, Canvas, Hit, Role, TextStyle};
use crate::chatview::wrap;
use crate::event::UiKey;
use crate::geom::Rect;
use crate::listview::{Select, A_ROW0, ACTIONS as TREE_ACTIONS};
use crate::modelpickercfg::{
    apply_overrides, check_custom_model_id, group_offered, offers, section_id, AgentLogin, Kind, ModelNote, ModelPickerConfig, Zone, AUTO_OFF_REASON, AUTO_WORDS,
    CUSTOM_ROW_ID, RECENT_MAX, SAME_AS_CHAT_ID,
};
use crate::modeltree::{group_heading, model_nodes_named, typed_label, DEFAULT_ROW, NOT_INSTALLED, SETTINGS_ROW, SETTINGS_WORDS, SIGNIN_GROUP, VENDORS};
use crate::size::{Metrics, TypeRole, COMPACT_BELOW, MIN_TOUCH};
use crate::theme::Theme;
use crate::tokens::Space;
use crate::treeview::{Node, TreeView};
use crate::widgets::{self, ButtonSpec, ButtonVariant};

/// The action numbers the widget owns from its base: the tree's, then the five vendor chips, Cancel, Close and Done (F-SDK-MP3 uses the spare slot),
/// then the four zone chips and the agent's login button (lane PK2: `TREE_ACTIONS + 8 ..= TREE_ACTIONS + 12`), then the `Use this agent` button
/// (AG1, 2026-12-03: `TREE_ACTIONS + 13`). AG1 added exactly one number, after the login button, so no earlier number moved.
pub const ACTIONS: u32 = TREE_ACTIONS + 21 + manage::DYN_MAX;

mod manage;

/// MP-READY: the "Manage models" button, the dialog's two tabs (Agents, Models), its Back button and its two links to Settings.
const MANAGE_ACTION: u32 = TREE_ACTIONS + 15;
const TAB_AGENTS_ACTION: u32 = TREE_ACTIONS + 16;
const TAB_MODELS_ACTION: u32 = TREE_ACTIONS + 17;
const BACK_ACTION: u32 = TREE_ACTIONS + 18;
const OPEN_AGENTS_ACTION: u32 = TREE_ACTIONS + 19;
const OPEN_MODELS_ACTION: u32 = TREE_ACTIONS + 20;

/// MP-READY: the tabs of the Manage models dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ManageTab {
    Agents,
    Models,
}

/// MP-CLOSE: the action number of the scrim, the whole area behind the dialog: a tap outside the dialog closes it without a pick, in every app the same way.
const SCRIM_ACTION: u32 = TREE_ACTIONS + 14;

/// AG1 (2026-12-03): the action number of the `Use this agent` button under the tree (drawn while the cursor is on an agent row or one of its models).
const USE_AGENT_ACTION: u32 = TREE_ACTIONS + 13;

/// MP-READY: the empty state when no model is ready yet.
pub const NOTHING_READY: &str = "No model is ready yet. Use Manage models to install or sign in an agent, or to add a model.";

/// MP-CLOSE: the one line every chooser says about closing it.
pub const CLOSE_HINT: &str = "Choose a model to use it. Close, Esc or a tap outside leaves without a change.";
pub const CLOSE_HINT_MULTI: &str = "Tick the rows, then Done. Close, Esc or a tap outside leaves without a change.";

/// From this text size factor the chooser leaves out its heading and hint (the chips and the tree need the room).
pub const COMPACT_TEXT_SCALE: f32 = 2.0;

/// What the person picked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    /// The choice with this id, as the picker returned it before [`Pick::Model`] existed. Kept so the matches of the apps that already use the
    /// picker still compile; the picker returns [`Pick::Model`] now.
    Choice(String),
    /// The row that asks for Settings, Models.
    Settings,
    /// A model, by its choice id (F-SDK-MP3). The first choice is the core's default: its id comes back for the `Settings model` row.
    Model(String),
    /// The router's row `auto/<strategy>` (F-SDK-MP3).
    Auto(String),
    /// A smart agent by its id (F-SDK-MP3), or a model under it as `<agent>/<model id>` (an agent id never has a `/`).
    Agent(String),
    /// A role, skill or tool row the app added: its kind and its id (F-SDK-MP3).
    Item(Kind, String),
    /// F-SDK-9926 (lane PK1): a model id the person typed in the `Custom model id...` row (it passed the plain rule and the app's check).
    Custom(String),
    /// F-SDK-9927 (lane PK1): the `Same as chat` row the app added (see [`crate::modelpickercfg::SAME_AS_CHAT_ID`]).
    SameAsChat,
    /// The login button of an agent row (lane PK2): the action id the app gave it. The picker contacts nothing; the app does the login.
    Login(String),
}

pub struct ModelPicker {
    tree: TreeView,
    base: u32,
    open: bool,
    /// F-SDK-MP3: what the app asked the dialog to show.
    cfg: ModelPickerConfig,
    /// The choices the core gave on open (the overrides are applied when the tree is built).
    choices: Vec<Choice>,
    /// The index of the choice in use when the config names none.
    at: usize,
    /// Tree node id -> what picking that node returns.
    targets: BTreeMap<String, Pick>,
    /// Tree node id -> the words saying why it cannot be chosen.
    disabled: BTreeMap<String, String>,
    /// Tree node id -> the full words written out under the cursor.
    full: BTreeMap<String, String>,
    picked: Option<Pick>,
    /// The ticked rows of a several choice, once `Done` is used (taken with [`ModelPicker::take_picks`]).
    picked_many: Option<Vec<Pick>>,
    note: String,
    /// Where the dialog was drawn last (for [`ModelPicker::tap_outside`]).
    dialog: Rect,
    /// F-SDK-9926 (lane PK1): the id being typed in the `Custom model id...` row (Some while the person types it).
    custom: Option<String>,
    /// F-SDK-9926 (lane PK1): the app's own check for a typed id, run after the plain rule.
    custom_check: Option<Box<dyn Fn(&str) -> Result<(), String>>>,
    /// lane PK2: the zone the chips chose (None: All).
    zone: Option<Zone>,
    /// lane PK2: the footer line that says how many models are hidden and why (empty: none hidden).
    footer: String,
    /// lane PK2: tree node id -> the app's hardware-fit and model id words for that model.
    notes_by_node: BTreeMap<String, ModelNote>,
    /// MP-CLOSE: tree node id (a sign-in group or one of its models) -> the provider it belongs to and whether the agent is not installed at all.
    signin_of: BTreeMap<String, (String, bool)>,
    /// MP-READY: the Manage models dialog is open on this tab (None: the list is shown).
    manage: Option<ManageTab>,
    /// F-SDK-7490n: the port, the rows and the forms of the working Manage models dialog.
    mm: manage::ManageState,
    /// MP-READY: the agents whose models are not ready (provider, not installed at all), kept for the Agents tab.
    setup_needed: Vec<(String, bool)>,
    /// MP-READY: how many models the list offers (the empty state shows at none).
    ready_count: usize,
    /// The app that opened the dialog and the account it works for (log lines only; set with [`ModelPicker::set_caller`]).
    caller: String,
    /// What the last build found, for the log lines `open` writes: the group counts and the hidden count.
    built: String,
    /// The lines the dialog said about itself (see [`ModelPicker::take_log`]); the last 200.
    log: Vec<String>,
}

/// Where the lines of the dialog go besides [`ModelPicker::take_log`]: the program sets this once to its log (the SDK itself does no I/O).
static LOG_SINK: std::sync::OnceLock<fn(&str)> = std::sync::OnceLock::new();

/// Set where the dialog's log lines go (the first call wins). The UI program sets it to its system log so `dev logs --system` shows them.
pub fn set_log_sink(f: fn(&str)) {
    let _ = LOG_SINK.set(f);
}

/// F-SDK-MP1 (lane mp1): the dialog's widest share of a big screen, in logical px (a phone takes the whole width).
pub const MAX_WIDTH: f32 = 560.0;
/// F-SDK-MP1 (lane mp1): the dialog's share of the screen height (centred, so it never fills the whole height).
pub const MAX_HEIGHT_SHARE: f32 = 0.7;

/// F-SDK-MP1 (lane mp1): the dialog's place in `area`: at most [`MAX_WIDTH`] wide and [`MAX_HEIGHT_SHARE`] high, centred; on a phone (narrower than
/// the compact size class) the whole area.
pub fn dialog_rect(area: Rect) -> Rect {
    // a phone, and a small window (under 720 high), take the whole area: the chips, the list and Close need the room
    if area.w < COMPACT_BELOW || area.h < 720.0 {
        return area;
    }
    let w = area.w.min(MAX_WIDTH);
    let h = area.h * MAX_HEIGHT_SHARE;
    Rect::new(area.x + (area.w - w) / 2.0, area.y + (area.h - h) / 2.0, w, h)
}

/// lane PK2: the action numbers of the zone chips (All, Local, Network, Internet) and of the agent's login button, after the spare slot.
const ZONE_ACTIONS: u32 = TREE_ACTIONS + 8;
const LOGIN_ACTION: u32 = ZONE_ACTIONS + 4;
/// lane PK2: the zone chips' words, in the order of their actions.
const ZONE_CHIPS: [&str; 4] = ["All zones", "Local zone", "Network zone", "Internet zone"];

/// The kinds in the order their sections are drawn.
const SECTION_ORDER: [Kind; 6] = [Kind::Auto, Kind::Agents, Kind::Models, Kind::Roles, Kind::Skills, Kind::Tools];

/// What picking a row of `kind` with `id` returns.
fn pick_for(kind: Kind, id: &str) -> Pick {
    match kind {
        Kind::Auto => Pick::Auto(id.into()),
        Kind::Agents => Pick::Agent(id.into()),
        Kind::Models => Pick::Model(id.into()),
        other => Pick::Item(other, id.into()),
    }
}

/// Whether a tree node is a folder (a vendor group, a section, a folder of the app's rows): picking it only opens or closes it.
fn is_folder(id: &str) -> bool {
    id.starts_with("g/") || id.starts_with("sec/") || id.starts_with("xg/")
}

/// AG1 (2026-12-03): the agent id of a smart-agent row (`agent/<id>`, never with a `/` after the id), or None for any other row, such as one of the
/// agent's models (`agent/<id>/<model>`).
///
/// The rule for an agent row (owner decision 2026-12-03, so a touch user reaches the agent's models):
/// - a TAP or click on the row folds or unfolds it and picks nothing (in a several choice it does not tick the row either);
/// - the `Use this agent` button under the tree picks the agent (in a several choice it ticks it), shown while the cursor is on the agent row or on one of
///   its models, so a folded or unfolded row both reach it;
/// - a tap on one of the agent's models picks that model, as before (`Pick::Agent("<agent>/<model>")`);
/// - on the keyboard Enter on the row still CHOOSES the agent (Enter is the choose key everywhere in this picker, and a keyboard user has no other way
///   to pick it), while Right and Left fold and unfold the row as they always did. A disabled agent says why and picks nothing, as before.
fn agent_row_id(id: &str) -> Option<&str> {
    id.strip_prefix("agent/").filter(|a| !a.is_empty() && !a.contains('/'))
}

/// AG1 (2026-12-03): the agent the cursor is on: the agent row itself or one of its models. None on any other row.
fn agent_of_row(id: &str) -> Option<&str> {
    agent_row_id(id).or_else(|| id.strip_prefix("agent/").and_then(|rest| rest.split('/').next()).filter(|a| !a.is_empty()))
}

impl ModelPicker {
    pub fn new(base: u32) -> ModelPicker {
        // F-SDK-MP1: the name of a row is kept whole (the detail goes first) and the dialog draws its own surface
        let mut tree = TreeView::new(base, Select::Single);
        tree.name_first = true;
        tree.plain_surface = true;
        ModelPicker {
            tree,
            base,
            open: false,
            cfg: ModelPickerConfig::default(),
            choices: Vec::new(),
            at: 0,
            targets: BTreeMap::new(),
            disabled: BTreeMap::new(),
            full: BTreeMap::new(),
            picked: None,
            picked_many: None,
            note: String::new(),
            dialog: Rect::new(0.0, 0.0, 0.0, 0.0),
            custom: None,
            custom_check: None,
            zone: None,
            footer: String::new(),
            notes_by_node: BTreeMap::new(),
            signin_of: BTreeMap::new(),
            manage: None,
            mm: manage::ManageState::default(),
            setup_needed: Vec::new(),
            ready_count: 0,
            caller: String::new(),
            built: String::new(),
            log: Vec::new(),
        }
    }

    /// F-SDK-MP3: replace the configuration. An open dialog refreshes at once: the list is rebuilt, and the search text and the cursor row stay (the
    /// cursor goes back to the same row when it is still shown).
    pub fn configure(&mut self, cfg: ModelPickerConfig) {
        let cursor = self.tree.cursor_id();
        self.cfg = cfg;
        self.sync_mode();
        self.build();
        if let Some(id) = cursor {
            self.tree.cursor_to(&id);
        }
    }

    /// lane PK2: the zone the chips have chosen (None: All). Read by the tests and by an app that shows the choice elsewhere.
    pub fn chosen_zone(&self) -> Option<Zone> {
        self.zone
    }

    /// lane PK2: rebuild the tree after a chip changed it, keeping the cursor on the same row when it is still shown.
    fn rebuild_keep_cursor(&mut self) {
        let cursor = self.tree.cursor_id();
        self.build();
        if let Some(id) = cursor {
            self.tree.cursor_to(&id);
        }
    }

    /// F-SDK-MP3: the search text as typed.
    pub fn search_text(&self) -> &str {
        self.tree.pick.filter()
    }

    /// F-SDK-MP3: the id of the tree row under the cursor (a test and a screen reader handle).
    pub fn cursor_row_id(&self) -> Option<String> {
        self.tree.cursor_id()
    }

    /// F-SDK-MP3: the picks of a several choice since the last call: the ticked rows, in the order of the tree, once `Done` was used.
    pub fn take_picks(&mut self) -> Vec<Pick> {
        self.picked_many.take().unwrap_or_default()
    }

    pub fn owns(&self, a: u32) -> bool {
        (self.base..self.base + ACTIONS).contains(&a)
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn close(&mut self) {
        if self.open {
            self.close_by("app");
        } else {
            self.open = false;
        }
    }

    /// Say which app opens the dialog and for whom (`chat`, `default`), for the log lines.
    pub fn set_caller(&mut self, app: &str, account: &str) {
        self.caller = format!("{app} account={account}");
    }

    /// The log lines said since the last call (one line per event, no per-frame lines).
    pub fn take_log(&mut self) -> Vec<String> {
        std::mem::take(&mut self.log)
    }

    /// One line about the dialog: kept (the last 200) and sent to the program's log sink, when it set one.
    fn say(&mut self, what: String) {
        let line = format!("model picker: {what}");
        if let Some(f) = LOG_SINK.get() {
            f(&line);
        }
        if self.log.len() >= 200 {
            self.log.remove(0);
        }
        self.log.push(line);
    }

    /// The dialog closes without a pick, for `why` (`esc`, `close`, `cancel`, `tap_outside`, `app`).
    fn close_by(&mut self, why: &str) {
        self.open = false;
        let managed = self.manage.map_or(String::new(), |t| format!(" in_manage_dialog={t:?}"));
        self.say(format!("closed by={why} picked=none caller={}{managed}", self.caller));
    }

    /// A row was chosen: the pick is kept, the dialog closes and the log says which (a model id, an agent id, an action; never anything typed but a model id).
    fn finish_pick(&mut self, p: Pick) {
        let what = match &p {
            Pick::Choice(id) | Pick::Model(id) => format!("kind=model id={id}"),
            Pick::Settings => "kind=settings_row".to_string(),
            Pick::Auto(id) => format!("kind=auto id={id}"),
            Pick::Agent(id) => format!("kind=agent id={id}"),
            Pick::Item(k, id) => format!("kind={k:?} id={id}"),
            Pick::Custom(id) => format!("kind=custom_model id={id}"),
            Pick::SameAsChat => "kind=same_as_chat".to_string(),
            Pick::Login(a) => format!("kind=login action={a}"),
        };
        self.say(format!("closed by=pick {what} caller={}", self.caller));
        self.picked = Some(p);
        self.open = false;
    }

    /// The line the chooser says when a row cannot be chosen (a model that needs a sign in); empty otherwise.
    pub fn note(&self) -> &str {
        &self.note
    }

    /// Open the chooser over the core's choices; `at` is the one in use (its group is open and it is marked). No choices: it stays shut and says so in the note.
    pub fn open(&mut self, choices: &[Choice], at: usize) -> bool {
        // F-SDK-MP3: the words and the Settings row are the configured ones (the defaults are the old ones)
        let (label, settings) = (self.cfg.default_label.clone(), self.cfg.settings_row);
        self.open_named(choices, at, &label, settings)
    }

    /// [`ModelPicker::open`] with the words of the first row and whether the row that opens Settings, Models is there (not inside Settings itself).
    pub fn open_named(&mut self, choices: &[Choice], at: usize, default_label: &str, settings_row: bool) -> bool {
        // Lane CT1: with no model set up the chooser still opens, on its one row that asks for Settings, Models (no default row, nothing to choose)
        if choices.is_empty() && !settings_row {
            self.note = "No models are offered here.".into();
            self.say(format!("not opened: no choices and no settings row caller={}", self.caller));
            return false;
        }
        self.choices = choices.to_vec();
        self.at = at;
        self.cfg.default_label = default_label.into();
        self.cfg.settings_row = settings_row;
        self.zone = self.cfg.zone;
        self.manage = None;
        self.sync_mode();
        self.tree.pick.set_filter("");
        self.tree.pick.clear_choice();
        self.custom = None;
        let group = self.build();
        self.tree.collapse_all();
        self.expand_sections();
        if let Some(g) = group {
            self.tree.expand(&g);
        }
        // the cursor starts on the row in use (its group is open), else on the first row
        let focus = self.in_use_pick().and_then(|p| self.node_of(&p));
        if !focus.is_some_and(|n| self.tree.cursor_to(&n)) {
            self.tree.cursor_to(DEFAULT_ROW);
        }
        for p in self.cfg.ticked.clone() {
            if let Some(n) = self.node_of(&p) {
                self.tree.select(&n);
            }
        }
        self.picked = None;
        self.picked_many = None;
        self.note = if choices.is_empty() { "No models are offered here. Open Settings, Models to add one.".into() } else { String::new() };
        self.open = true;
        self.log_opened(choices.len(), at);
        true
    }

    /// The lines written when the dialog opens: the opening itself, the groups built with their counts, the ready or not decision of every agent
    /// row with its reason and where it came from, and the empty state.
    fn log_opened(&mut self, n: usize, at: usize) {
        self.say(format!("opened caller={} title={:?} choices={n} at={at} settings_row={} ready_only={} multi={}", self.caller, self.cfg.title, self.cfg.settings_row, self.cfg.ready_only, self.cfg.multi));
        let built = self.built.clone();
        self.say(format!("groups built models_ready={} {built}", self.ready_count));
        for a in self.cfg.agents.clone() {
            self.say(format!("agent row id={} state={} reason={:?} source=agent_state models={}", a.id, if a.enabled { "ready" } else { "not_ready" }, a.reason, a.models.len()));
        }
        for (provider, gone) in self.setup_needed.clone() {
            self.say(format!("agent row id={provider} state=not_ready reason={} source=core_list (the choice list marks it as needing setup)", if gone { "not_installed" } else { "sign_in_first" }));
        }
        if self.ready_count == 0 {
            self.say(format!("empty state shown: no model is ready (setup_needed={})", self.setup_needed.len()));
        }
    }

    /// Lane K2: [`ModelPicker::open_named`] with the group `group` (a provider name, e.g. "Try without a key") open and the cursor on its first row, so a button
    /// that says "try a free model" lands the person right there. No such group in the choices: it stays shut and says so in the note.
    pub fn open_at_group(&mut self, choices: &[Choice], at: usize, default_label: &str, settings_row: bool, group: &str) -> bool {
        if !choices.iter().any(|c| c.provider == group && !c.sign_in) {
            self.note = "No free model is offered here.".into();
            self.say(format!("not opened: no free model in the group {group:?} caller={}", self.caller));
            return false;
        }
        if !self.open_named(choices, at, default_label, settings_row) {
            return false;
        }
        self.tree.collapse_all();
        self.expand_sections();
        let id = format!("g/{group}");
        self.tree.expand(&id);
        if let Some(i) = self.choices.iter().position(|c| c.provider == group && !c.sign_in) {
            self.tree.cursor_to(&i.to_string());
        }
        true
    }

    /// F-SDK-MP2 (lane mp1): a tap outside the dialog closes the chooser (the app passes the pointer's position on a tap it did not
    /// route to a control). True: it closed. A tap inside, or with the chooser shut, does nothing.
    pub fn tap_outside(&mut self, x: f32, y: f32) -> bool {
        if !self.open || self.dialog.contains(x, y) {
            return false;
        }
        self.close_by("tap_outside");
        true
    }

    /// The pick since the last call (the chooser has closed itself when there is one).
    pub fn take_pick(&mut self) -> Option<Pick> {
        self.picked.take()
    }

    /// F-SDK-9926 (lane PK1): the app's own check for a typed model id, run after the plain rule ([`check_custom_model_id`]). Its sentence in words is
    /// shown when it refuses. Plain data in the config cannot hold a closure, so the check is set here, on the picker.
    pub fn set_custom_validator(&mut self, check: impl Fn(&str) -> Result<(), String> + 'static) {
        self.custom_check = Some(Box::new(check));
    }

    /// The tree's mode follows the config: a several choice ticks rows, a single choice picks one.
    fn sync_mode(&mut self) {
        self.tree.pick.mode = if self.cfg.multi { Select::Multi } else { Select::Single };
    }

    /// The row the config marks `in use`, else the choice the caller gave.
    fn in_use_pick(&self) -> Option<Pick> {
        self.cfg.in_use.clone().or_else(|| self.choices.get(self.at).map(|c| Pick::Model(c.id.clone())))
    }

    /// The index of the model in use among the shown choices (`usize::MAX` when the row in use is not a model or is not shown).
    fn resolved_at(&self, shown: &[Choice]) -> usize {
        match &self.cfg.in_use {
            Some(Pick::Model(id)) => shown.iter().position(|c| &c.id == id).unwrap_or(usize::MAX),
            Some(_) => usize::MAX,
            None => self.choices.get(self.at).and_then(|c| shown.iter().position(|k| k.id == c.id)).unwrap_or(usize::MAX),
        }
    }

    /// lane PK2: the login the focused agent row (or one of its models) shows.
    fn login_for_cursor(&self) -> Option<AgentLogin> {
        let id = self.tree.cursor_id()?;
        // MP-CLOSE: an agent whose models need a sign in has ONE Sign in action (Install when it is not there at all), on its header and on its rows
        if let Some((provider, gone)) = self.signin_of.get(&id) {
            return Some(AgentLogin { label: if *gone { "Install".into() } else { "Sign in".into() }, action: format!("signin:{provider}") });
        }
        let agent = id.strip_prefix("agent/")?.split('/').next()?;
        self.cfg.agents.iter().find(|a| a.id == agent).and_then(|a| a.login.clone())
    }

    /// The tree node that picking `p` is.
    fn node_of(&self, p: &Pick) -> Option<String> {
        self.targets.iter().find(|(_, v)| *v == p).map(|(k, _)| k.clone())
    }

    /// Open every section (a section is a folder that starts open).
    fn expand_sections(&mut self) {
        for k in SECTION_ORDER {
            self.tree.expand(&section_id(k));
        }
        // F-SDK-9925 (lane PK1): the Recent group starts open, its rows are the ones the person uses most
        self.tree.expand("g/Recent");
    }

    /// Build the tree from the choices and the config: the targets, the disabled rows, the words under the cursor, and the roots. Returns the vendor
    /// group to open first, if the tree has it.
    fn build(&mut self) -> Option<String> {
        let cfg = self.cfg.clone();
        // lane PK2: the models the active key cannot use are hidden (counted for the footer), and with a zone chosen the models of other zones
        let zone_of = |id: &str| cfg.zones.iter().find(|(i, _)| i == id).map(|(_, z)| *z);
        let mut hidden = 0;
        let mut kept: Vec<Choice> = Vec::new();
        let mut setup: Vec<(String, bool)> = Vec::new();
        for c in &self.choices {
            // MP-READY: what needs a sign-in or an install is not a row; the Manage models dialog lists it
            let needs_setup = c.sign_in || typed_label(c).split(" \u{b7} ").skip(2).any(|p| p.trim().eq_ignore_ascii_case("sign in first"));
            if cfg.ready_only && needs_setup {
                let provider = if c.is_typed() { c.provider.clone() } else { typed_label(c).split(" \u{b7} ").next().unwrap_or("").trim().to_string() };
                let gone = c.name.eq_ignore_ascii_case(NOT_INSTALLED);
                match setup.iter_mut().find(|s| s.0 == provider) {
                    Some(s) => s.1 |= gone,
                    None => setup.push((provider, gone)),
                }
                continue;
            }
            if cfg.hide_unusable && cfg.unusable.contains(&c.id) {
                hidden += 1;
                continue;
            }
            if let (true, Some(z), Some(mz)) = (cfg.zone_chips, self.zone, zone_of(&c.id)) {
                if mz != z {
                    continue;
                }
            }
            kept.push(c.clone());
        }
        self.setup_needed = setup;
        self.footer = match hidden {
            0 => String::new(),
            n => format!("{n} model{} hidden: {}", if n == 1 { "" } else { "s" }, cfg.unusable_reason),
        };
        // the default row is the core's first choice; when the filter removed it there is no default row
        let default_ok = self.choices.first().is_some_and(|c0| kept.first().is_some_and(|k| k.id == c0.id));
        let mut choices = kept;
        apply_overrides(&mut choices, &cfg.overrides);
        self.targets.clear();
        self.disabled.clear();
        self.full.clear();
        self.notes_by_node.clear();
        self.signin_of.clear();
        let in_use = self.in_use_pick();
        let at = self.resolved_at(&choices);
        // the model rows: the default row on top, the vendor groups, the sign-in group (the same rows the chooser always had)
        let (mut model_roots, model_open) = if offers(&cfg, Kind::Models) { model_nodes_named(&choices, at, &cfg.default_label, false) } else { (Vec::new(), None) };
        let mut default_node = None;
        let mut groups = Vec::new();
        for n in model_roots.drain(..) {
            if n.id == DEFAULT_ROW {
                default_node = Some(n);
            } else {
                groups.push(n);
            }
        }
        groups.retain(|g| g.id.strip_prefix("g/").is_none_or(|name| group_offered(&cfg, name)));
        // lane PK2: with zone chips the groups follow the chosen zone (its groups first, then the others in zone order; models with no zone after
        // them); the sign-in group stays last
        if cfg.zone_chips {
            let zone_at = |i: &str| i.parse::<usize>().ok().and_then(|i| choices.get(i)).and_then(|c| zone_of(&c.id));
            let chosen = self.zone;
            groups.sort_by_key(|g| {
                if g.id == "g/signin" {
                    return (1, 0);
                }
                // no zone chosen: the groups keep the order the config gave them
                if chosen.is_none() {
                    return (0, 0);
                }
                let z = g.children.iter().find_map(|c| zone_at(&c.id));
                (0, z.map(|z| z.rank_from(chosen)).unwrap_or(3))
            });
        }
        let group_ids: Vec<String> = groups.iter().map(|g| g.id.clone()).collect();
        self.built = format!(
            "groups=[{}] hidden={hidden} recent={} agents={} auto={}",
            groups.iter().map(|g| format!("{}:{}", g.label, g.children.len())).collect::<Vec<_>>().join(", "),
            cfg.recent.len(),
            cfg.agents.len(),
            cfg.auto_strategies.len()
        );
        for g in &groups {
            if let Some(provider) = g.id.strip_prefix(SIGNIN_GROUP) {
                let gone = g.label.ends_with(NOT_INSTALLED);
                self.signin_of.insert(g.id.clone(), (provider.to_string(), gone));
                for c in &g.children {
                    self.signin_of.insert(c.id.clone(), (provider.to_string(), gone));
                }
            }
        }
        for g in &groups {
            for c in g.children.iter().filter(|c| !c.id.starts_with("signin/")) {
                let Some(ch) = c.id.parse::<usize>().ok().and_then(|i| choices.get(i)) else { continue };
                self.targets.insert(c.id.clone(), Pick::Model(ch.id.clone()));
                self.full.insert(c.id.clone(), typed_label(ch));
                if let Some(n) = cfg.notes.iter().find(|n| n.id == ch.id) {
                    self.notes_by_node.insert(c.id.clone(), n.clone());
                }
            }
        }
        if let Some(ch) = choices.first().filter(|_| cfg.default_row && default_ok && default_node.is_some()) {
            self.targets.insert(DEFAULT_ROW.into(), Pick::Model(ch.id.clone()));
        }
        // the app's own rows and the rows the picker builds, by section (a row in a group sits under a folder of its section)
        // F-SDK-9925 (lane PK1): the Recent group comes first in the models
        let mut recent = if offers(&cfg, Kind::Models) { self.recent_node(&cfg, &choices, in_use.as_ref()) } else { None };
        let mut sections: Vec<(Kind, Vec<Node>)> = Vec::new();
        for k in SECTION_ORDER.into_iter().filter(|k| offers(&cfg, *k)) {
            let mut children = match k {
                Kind::Models => {
                    let mut v: Vec<Node> = recent.take().into_iter().collect();
                    v.extend(std::mem::take(&mut groups));
                    // F-SDK-9926 (lane PK1): the `Custom model id...` row sits after the vendor groups; picking it starts the typing
                    if cfg.custom_model {
                        self.full.insert(CUSTOM_ROW_ID.into(), "Custom model id...".into());
                        v.push(Node::leaf(CUSTOM_ROW_ID, "Custom model id...").with_detail("Type the id of a model"));
                    }
                    v
                }
                Kind::Auto => self.auto_nodes(&cfg, in_use.as_ref()),
                Kind::Agents => self.agent_nodes(&cfg, in_use.as_ref()),
                _ => Vec::new(),
            };
            children.extend(self.extra_nodes(&cfg, k, in_use.as_ref()));
            if !children.is_empty() {
                sections.push((k, children));
            }
        }
        let mut roots = Vec::new();
        // F-SDK-9927 (lane PK1): the `Same as chat` row is the top row, above the default row
        if let Some(top) = self.same_as_chat_node(&cfg, in_use.as_ref()) {
            roots.push(top);
        }
        if let Some(d) = default_node.filter(|_| cfg.default_row && default_ok) {
            roots.push(d);
        }
        if sections.len() <= 1 {
            // one section needs no heading: the chooser looks as it always did
            for (_, c) in sections {
                roots.extend(c);
            }
        } else {
            for (k, c) in sections {
                roots.push(Node::branch(&section_id(k), k.heading(), c).section());
            }
        }
        if cfg.settings_row {
            roots.push(Node::leaf(SETTINGS_ROW, SETTINGS_WORDS));
        }
        self.ready_count = self.targets.iter().filter(|(k, p)| k.as_str() != DEFAULT_ROW && matches!(p, Pick::Model(_))).count();
        self.tree.set_roots(roots);
        // the vendor group the config opens first, else the group of the row in use
        let first = cfg.open_group.as_ref().map(|g| format!("g/{g}")).filter(|id| group_ids.contains(id));
        first.or(model_open.filter(|g| group_ids.contains(g)))
    }

    /// F-SDK-MP3 step 2: the Auto rows, one per router strategy (`auto/<strategy>`). While the router is off each says why it cannot be chosen.
    fn auto_nodes(&mut self, cfg: &ModelPickerConfig, in_use: Option<&Pick>) -> Vec<Node> {
        let mut out = Vec::new();
        for s in &cfg.auto_strategies {
            let id = format!("auto/{s}");
            let p = Pick::Auto(id.clone());
            let detail = if in_use == Some(&p) {
                "in use".to_string()
            } else if !cfg.router_on {
                AUTO_OFF_REASON.to_string()
            } else {
                String::new()
            };
            if !cfg.router_on {
                self.disabled.insert(id.clone(), AUTO_OFF_REASON.to_string());
            }
            self.full.insert(id.clone(), AUTO_WORDS.to_string());
            self.targets.insert(id.clone(), p);
            out.push(Node::leaf(&id, AUTO_WORDS).with_detail(&detail));
        }
        out
    }

    /// F-SDK-MP3 step 2: the smart agents, each a row that picks the agent, with its models folded under it (`agent/<id>/<model>`, picked as
    /// `Pick::Agent("<id>/<model>")`). A disabled agent says why and its models cannot be chosen either.
    fn agent_nodes(&mut self, cfg: &ModelPickerConfig, in_use: Option<&Pick>) -> Vec<Node> {
        let mut out = Vec::new();
        for a in &cfg.agents {
            let id = format!("agent/{}", a.id);
            let p = Pick::Agent(a.id.clone());
            let detail = if !a.enabled {
                a.reason.clone()
            } else if in_use == Some(&p) {
                "in use".to_string()
            } else {
                String::new()
            };
            if !a.enabled {
                self.disabled.insert(id.clone(), a.reason.clone());
            }
            self.full.insert(id.clone(), a.label.clone());
            self.targets.insert(id.clone(), p);
            let mut kids = Vec::new();
            for m in &a.models {
                let mid = format!("agent/{}/{}", a.id, m.id);
                let mp = Pick::Agent(format!("{}/{}", a.id, m.id));
                let words = typed_label(m);
                let mdetail = if !a.enabled {
                    a.reason.clone()
                } else if in_use == Some(&mp) {
                    "in use".to_string()
                } else {
                    String::new()
                };
                if !a.enabled {
                    self.disabled.insert(mid.clone(), a.reason.clone());
                }
                self.full.insert(mid.clone(), words.clone());
                self.targets.insert(mid.clone(), mp);
                kids.push(Node::leaf(&mid, &words).with_detail(&mdetail));
            }
            out.push(Node::branch(&id, &a.label, kids).with_detail(&detail));
        }
        out
    }

    /// The nodes of one kind's own rows, in the order given (a row with a group sits in a folder of that name inside the section).
    fn extra_nodes(&mut self, cfg: &ModelPickerConfig, kind: Kind, in_use: Option<&Pick>) -> Vec<Node> {
        let mut out: Vec<Node> = Vec::new();
        // the `Same as chat` row is placed on top by `same_as_chat_node`, whatever kind the app gave it
        for x in cfg.extra.iter().filter(|x| x.kind == kind && x.id != SAME_AS_CHAT_ID) {
            let p = pick_for(kind, &x.id);
            let detail = if in_use == Some(&p) {
                "in use".to_string()
            } else if x.enabled {
                x.muted.clone()
            } else {
                x.reason.clone()
            };
            let leaf = Node::leaf(&x.id, &x.label).with_detail(&detail);
            if !x.enabled {
                self.disabled.insert(x.id.clone(), x.reason.clone());
            }
            self.full.insert(x.id.clone(), x.label.clone());
            self.targets.insert(x.id.clone(), p);
            if x.group.is_empty() {
                out.push(leaf);
            } else {
                let gid = format!("xg/{}/{}", kind.heading(), x.group);
                match out.iter_mut().find(|n| n.id == gid) {
                    Some(g) => g.children.push(leaf),
                    None => out.push(Node { children: vec![leaf], ..Node::leaf(&gid, &x.group) }),
                }
            }
        }
        out
    }

    /// F-SDK-9925 (lane PK1): the Recent group: the last models the app kept (newest first), at most [`RECENT_MAX`] of those the choices know. A model
    /// that needs a sign in is listed and says so when used. None when no known model is in the list.
    fn recent_node(&mut self, cfg: &ModelPickerConfig, choices: &[Choice], in_use: Option<&Pick>) -> Option<Node> {
        let mut kids = Vec::new();
        for id in &cfg.recent {
            if kids.len() >= RECENT_MAX {
                break;
            }
            let Some(ch) = choices.iter().find(|c| &c.id == id) else { continue };
            let nid = format!("recent/{}", kids.len());
            let p = Pick::Model(ch.id.clone());
            let name = if ch.is_typed() { ch.name.clone() } else { ch.label.clone() };
            let detail = if in_use == Some(&p) { "in use".to_string() } else { String::new() };
            if ch.sign_in {
                self.disabled.insert(nid.clone(), "Sign in first to use that model.".into());
            }
            self.full.insert(nid.clone(), typed_label(ch));
            self.targets.insert(nid.clone(), p);
            kids.push(Node::leaf(&nid, &name).with_detail(&detail));
        }
        if kids.is_empty() {
            return None;
        }
        let heading = group_heading("Recent", kids.len());
        Some(Node { children: kids, ..Node::leaf("g/Recent", &heading) })
    }

    /// F-SDK-9927 (lane PK1): the `Same as chat` row, the app's [`ExtraRow`] whose id is [`SAME_AS_CHAT_ID`]. Picking it returns `Pick::SameAsChat`.
    fn same_as_chat_node(&mut self, cfg: &ModelPickerConfig, in_use: Option<&Pick>) -> Option<Node> {
        let x = cfg.extra.iter().find(|x| x.id == SAME_AS_CHAT_ID)?;
        let p = Pick::SameAsChat;
        let detail = if in_use == Some(&p) {
            "in use".to_string()
        } else if x.enabled {
            x.muted.clone()
        } else {
            x.reason.clone()
        };
        if !x.enabled {
            self.disabled.insert(x.id.clone(), x.reason.clone());
        }
        self.full.insert(x.id.clone(), x.label.clone());
        self.targets.insert(x.id.clone(), p);
        Some(Node::leaf(&x.id, &x.label).with_detail(&detail))
    }

    /// F-SDK-9926 (lane PK1): a key while the person types a custom model id. Esc goes back to the tree (the dialog stays open), Enter checks the id,
    /// Backspace takes one character off; the other keys are kept out of the tree and the chips.
    fn custom_key(&mut self, k: UiKey) -> bool {
        match k {
            UiKey::Esc => {
                self.custom = None;
                self.note.clear();
            }
            UiKey::Backspace => {
                if let Some(b) = self.custom.as_mut() {
                    b.pop();
                }
            }
            UiKey::Enter => self.submit_custom(),
            UiKey::Char(c) => {
                if let Some(b) = self.custom.as_mut() {
                    b.push(c);
                }
            }
            _ => {}
        }
        true
    }

    /// F-SDK-9926 (lane PK1): check the typed id (the plain rule, then the app's check). A refusal is said in the note and the typing goes on; a good id
    /// is the pick, `Pick::Custom(id)`, and closes the dialog.
    fn submit_custom(&mut self) {
        let id = self.custom.clone().unwrap_or_default();
        let verdict = check_custom_model_id(&id).and_then(|()| match &self.custom_check {
            Some(check) => check(&id),
            None => Ok(()),
        });
        match verdict {
            Err(why) => self.note = why,
            Ok(()) => {
                self.custom = None;
                self.note.clear();
                self.finish_pick(Pick::Custom(id));
            }
        }
    }

    /// AG1 (2026-12-03): the `Use this agent` button for agent `agent`: a single choice picks the agent (through the same rule as a row, so a disabled
    /// agent says why); a several choice ticks the agent's row, as Enter does on a row of a several choice.
    fn use_agent(&mut self, agent: &str) {
        let row = format!("agent/{agent}");
        if self.cfg.multi {
            if let Some(why) = self.disabled.get(&row).cloned() {
                self.note = why;
            } else if self.targets.contains_key(&row) {
                self.tree.pick.toggle(&row);
            }
            return;
        }
        self.use_row(&row);
    }

    /// Row `id` of the tree was used.
    fn use_row(&mut self, id: &str) {
        if is_folder(id) {
            return; // a folder only folds or opens: the tree did that
        }
        if id == CUSTOM_ROW_ID {
            self.custom = Some(String::new());
            self.note.clear();
            return;
        }
        // MP-CLOSE: a row that needs a sign in closes the chooser and hands the app the sign-in (`Pick::Login("signin:<provider>")`), never a silent stay-open
        if id.starts_with("signin/") {
            if let Some((provider, _)) = self.signin_of.get(id) {
                let p = Pick::Login(format!("signin:{provider}"));
                self.finish_pick(p);
            }
            return;
        }
        if let Some(why) = self.disabled.get(id) {
            self.note = why.clone();
            return;
        }
        if id == SETTINGS_ROW {
            self.finish_pick(Pick::Settings);
            return;
        }
        if let Some(p) = self.targets.get(id).cloned() {
            self.finish_pick(p);
        }
    }

    /// The id of the row under a tap on the tree's row action `a` (the rows are drawn from the scroll position).
    fn row_at_action(&self, a: u32) -> Option<String> {
        let r = a.checked_sub(self.base + A_ROW0)? as usize;
        self.tree.rows().get(self.tree.pick.scroll + r).map(|x| x.id.clone())
    }

    /// Ctrl+1 to Ctrl+5 (the app sees the chord): the vendor chip `i` (0 is All).
    pub fn vendor_chip(&mut self, i: usize) {
        if self.open {
            self.set_vendor(i);
        }
    }

    /// F-SDK-8903: a chord the app was given while the chooser is open (`UiEvent::KeyMod`): Ctrl+1 to Ctrl+5 are the vendor chips All, Claude, GPT, Gemini and
    /// Local, like a tap on the chip. True when the chord was used; a closed chooser, a digit past the chips, Alt or no Ctrl are not.
    pub fn key_mod(&mut self, k: UiKey, m: crate::event::Mods) -> bool {
        if !self.open || !m.ctrl || m.alt {
            return false;
        }
        let UiKey::Char(c) = k else { return false };
        match c.to_digit(10).and_then(|d| (d as usize).checked_sub(1)).filter(|i| *i < VENDORS.len()) {
            Some(i) => {
                self.set_vendor(i);
                true
            }
            None => false,
        }
    }

    fn set_vendor(&mut self, i: usize) {
        if let Some((_, f)) = VENDORS.get(i) {
            self.tree.set_filter(f);
        }
    }

    fn next_vendor(&mut self) {
        let now = self.tree.pick.filter().to_lowercase();
        let at = VENDORS.iter().position(|(_, f)| *f == now).unwrap_or(0);
        self.set_vendor((at + 1) % VENDORS.len());
    }

    /// A key while the chooser is open. True: it was used.
    pub fn key(&mut self, k: UiKey) -> bool {
        if !self.open {
            return false;
        }
        if self.custom.is_some() {
            return self.custom_key(k);
        }
        // MP-READY: the Manage models dialog has the keys while it is open: Esc goes back to the list, Left and Right (or Tab) change the tab, Enter opens Settings
        if let Some(tab) = self.manage {
            if self.mm_key(k) {
                return true;
            }
            match k {
                UiKey::Esc => self.back_from_manage(),
                UiKey::Left | UiKey::Right | UiKey::Tab => {
                    self.manage = Some(if tab == ManageTab::Agents { ManageTab::Models } else { ManageTab::Agents });
                    self.mm_tab_changed();
                }
                UiKey::Enter => self.manage_link(tab),
                _ => {}
            }
            return true;
        }
        match k {
            UiKey::Esc if self.tree.pick.filter().is_empty() => self.close_by("esc"),
            UiKey::Tab => self.next_vendor(),
            // F-SDK-MP1: Enter on a group row opens it, or closes it when it is open (Right and Left do the same on the tree)
            UiKey::Enter if self.tree.cursor_id().is_some_and(|id| is_folder(&id)) => {
                if let Some(id) = self.tree.cursor_id() {
                    if self.tree.is_open(&id) {
                        self.tree.collapse(&id);
                    } else {
                        self.tree.expand(&id);
                    }
                }
            }
            // F-SDK-MP3: in a several choice Enter ticks the row under the cursor and the dialog stays open
            UiKey::Enter if self.cfg.multi && self.tree.cursor_id().is_some_and(|id| self.targets.contains_key(&id) && !self.disabled.contains_key(&id)) => {
                if let Some(id) = self.tree.cursor_id() {
                    self.tree.pick.toggle(&id);
                }
            }
            k => {
                self.tree.key(k);
                if let Some(id) = self.tree.take_activated() {
                    self.use_row(&id);
                }
            }
        }
        true
    }

    /// MP-READY: the Manage models dialog opens on its Agents tab (the same as a tap on the button).
    pub fn open_manage(&mut self) {
        if self.open {
            self.manage = Some(ManageTab::Agents);
            self.log_manage();
        }
    }

    /// The Manage models button was used: which agents wait for a sign-in or an install.
    fn log_manage(&mut self) {
        let need: Vec<String> = self.setup_needed.iter().map(|(p, gone)| format!("{p}({})", if *gone { "not_installed" } else { "sign_in_first" })).collect();
        self.say(format!("manage models opened caller={} needs_setup=[{}]", self.caller, need.join(", ")));
    }

    /// MP-READY: the tab of the Manage models dialog now open (None: the list of models is shown).
    pub fn manage_tab(&self) -> Option<ManageTab> {
        self.manage
    }

    /// MP-READY: back from the dialog to the list, which is built again (what was set up there shows at once).
    fn back_from_manage(&mut self) {
        self.manage = None;
        self.mm.form = None;
        self.mm.confirm = None;
        self.mm.scroll = 0;
        if std::mem::take(&mut self.mm.changed) {
            self.mm.refresh = true;
        }
        self.rebuild_keep_cursor();
    }

    /// MP-READY: the dialog's one link for a tab: the app opens Settings, Agents or Settings, Models and the chooser closes.
    fn manage_link(&mut self, tab: ManageTab) {
        self.finish_pick(match tab {
            ManageTab::Agents => Pick::Login("manage:agents".into()),
            ManageTab::Models => Pick::Settings,
        });
    }

    /// Typing narrows the tree; the cursor goes to the first model that matches (Enter then chooses it).
    pub fn text(&mut self, t: &str) {
        if self.open {
            // F-SDK-9926 (lane PK1): while a custom id is typed the text goes there, not to the search
            if let Some(b) = self.custom.as_mut() {
                b.push_str(t);
                return;
            }
            if self.manage.is_some() {
                self.mm_text(t);
                return;
            }
            self.tree.text(t);
            self.tree.cursor_to_first_leaf();
        }
    }

    pub fn wheel(&mut self, n: i32) {
        if self.open && self.manage.is_some() {
            self.mm_wheel(n);
        } else if self.open {
            self.tree.wheel(n);
        }
    }

    /// A tap or click on one of the widget's regions. True: it was ours.
    pub fn action(&mut self, a: u32) -> bool {
        if !self.owns(a) {
            return false;
        }
        let rel = a - self.base;
        let done = TREE_ACTIONS + VENDORS.len() as u32 + 2;
        // F-SDK-9926 (lane PK1): while a custom id is typed only Close and Cancel act; the tree and the chips wait
        let (close, cancel) = (TREE_ACTIONS + VENDORS.len() as u32 + 1, TREE_ACTIONS + VENDORS.len() as u32);
        if self.custom.is_some() && rel != close && rel != cancel {
            return true;
        }
        // MP-READY: while the Manage models dialog is open only its own controls, Close, Cancel and the scrim act
        if self.manage.is_some() {
            if (manage::DYN_BASE..manage::DYN_BASE + manage::DYN_MAX).contains(&rel) {
                self.mm_cmd(rel - manage::DYN_BASE);
                return true;
            }
            match rel {
                r if r == MANAGE_ACTION || r == TAB_AGENTS_ACTION => {
                    self.manage = Some(ManageTab::Agents);
                    self.mm_tab_changed();
                }
                r if r == TAB_MODELS_ACTION => {
                    self.manage = Some(ManageTab::Models);
                    self.mm_tab_changed();
                }
                r if r == BACK_ACTION => self.back_from_manage(),
                r if r == OPEN_AGENTS_ACTION => self.manage_link(ManageTab::Agents),
                r if r == OPEN_MODELS_ACTION => self.manage_link(ManageTab::Models),
                r if r == close || r == cancel || r == SCRIM_ACTION => self.close_by(if r == SCRIM_ACTION { "tap_outside" } else if r == close { "close" } else { "cancel" }),
                _ => {}
            }
            return true;
        }
        if rel == MANAGE_ACTION {
            self.manage = Some(ManageTab::Agents);
            self.log_manage();
            return true;
        }
        if self.tree.owns(a) {
            // AG1 (2026-12-03): a tap on an agent row folds or unfolds it and picks nothing (see `agent_row_id`); the cursor goes to the row so the
            // `Use this agent` button shows for it. Its models are not agent rows and keep the rules below.
            if let Some(id) = self.row_at_action(a).filter(|id| agent_row_id(id).is_some()) {
                self.tree.cursor_to(&id);
                if self.tree.is_open(&id) {
                    self.tree.collapse(&id);
                } else {
                    self.tree.expand(&id);
                }
                return true;
            }
            // F-SDK-MP3: in a several choice a tap ticks a row (a folder opens or closes, a row that cannot be chosen says why)
            if self.cfg.multi {
                if let Some(id) = self.row_at_action(a) {
                    self.tree.cursor_to(&id);
                    if is_folder(&id) {
                        if self.tree.is_open(&id) {
                            self.tree.collapse(&id);
                        } else {
                            self.tree.expand(&id);
                        }
                    } else if let Some(why) = self.disabled.get(&id).cloned() {
                        self.note = why;
                    } else if self.targets.contains_key(&id) {
                        self.tree.pick.toggle(&id);
                    }
                    return true;
                }
            }
            self.tree.action(a);
            if let Some(id) = self.tree.take_activated() {
                self.use_row(&id);
            }
        } else if rel == TREE_ACTIONS + VENDORS.len() as u32 + 1 {
            self.close_by("close"); // Close in the top-right corner (F-SDK-MP2: the same as Esc, for a touch screen)
        } else if rel == SCRIM_ACTION {
            self.close_by("tap_outside"); // a tap outside the dialog
        } else if rel == TREE_ACTIONS + VENDORS.len() as u32 {
            self.close_by("cancel"); // Cancel
        } else if self.cfg.zone_chips && rel >= ZONE_ACTIONS && rel < ZONE_ACTIONS + ZONE_CHIPS.len() as u32 {
            // lane PK2: the zone chips: All, Local, Network, Internet
            self.zone = match rel - ZONE_ACTIONS {
                1 => Some(Zone::Local),
                2 => Some(Zone::Network),
                3 => Some(Zone::Internet),
                _ => None,
            };
            self.rebuild_keep_cursor();
        } else if rel == LOGIN_ACTION {
            // lane PK2: the login button of the focused agent row: the app gets the action id; nothing is contacted here
            if let Some(l) = self.login_for_cursor() {
                self.finish_pick(Pick::Login(l.action));
            }
        } else if rel == USE_AGENT_ACTION {
            // AG1 (2026-12-03): the agent of the focused row picks it (a disabled one says why); in a several choice it ticks it
            if let Some(agent) = self.tree.cursor_id().and_then(|id| agent_of_row(&id).map(str::to_string)) {
                self.use_agent(&agent);
            }
        } else if rel == done && self.cfg.multi {
            let ids = self.tree.selection();
            let many: Vec<Pick> = ids.iter().filter_map(|id| self.targets.get(id).cloned()).collect();
            self.say(format!("closed by=done picks={} caller={}", many.len(), self.caller));
            self.picked_many = Some(many);
            self.open = false;
        } else if rel >= TREE_ACTIONS && ((rel - TREE_ACTIONS) as usize) < VENDORS.len() {
            self.set_vendor((rel - TREE_ACTIONS) as usize);
        }
        true
    }

    /// Draw the chooser over `area`: heading and hint (not at a large text size), the chips and Cancel, the tree, and under it the name of the model under the
    /// cursor written out in full.
    pub fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        // F-SDK-MP1: the dialog is at most 70% high and 560 wide, centred, with its own surface; the search line and the chips stay at its top and only
        // the tree below them scrolls. A phone takes the whole area with the gutter the tree itself draws.
        let dialog = dialog_rect(area);
        self.dialog = dialog;
        // MP-CLOSE: the scrim takes a tap anywhere outside the dialog (the dialog's own empty parts take it too, and do nothing)
        c.hit(area, Hit { action: self.base + SCRIM_ACTION, name: "Close the model chooser".into(), role: Role::Button, ..Hit::default() });
        c.hit(dialog, Hit { action: 0, name: "Model chooser".into(), role: Role::Text, ..Hit::default() });
        widgets::panel(c, th, m, dialog);
        let pad = if area.w < COMPACT_BELOW { 0.0 } else { m.gap(Space::Md) };
        let area = dialog.inset(pad);
        let (xs, sm) = (m.gap(Space::Xs), m.gap(Space::Sm));
        let small = m.size(TypeRole::Small);
        // F-SDK-MP2 (lane mp1): Close in the top-right corner, a finger high (a touch screen has no Esc); the heading and the chips start under it
        let close_w = widgets::button_width(c, m, "Close");
        let close_h = m.control_h().max(MIN_TOUCH);
        // at a large text size the Close button joins the chips (the corner row would leave the list no room)
        let big_text = m.text_scale >= COMPACT_TEXT_SCALE;
        let mut below = 0.0;
        if !big_text || self.manage.is_some() {
            widgets::button(c, th, m, Rect::new(area.right() - close_w, area.y, close_w, close_h), "Close", self.base + TREE_ACTIONS + VENDORS.len() as u32 + 1, false);
            below = close_h + xs;
        }
        if let Some(tab) = self.manage {
            self.draw_manage(c, th, m, area, below, tab);
            return;
        }
        if m.text_scale < COMPACT_TEXT_SCALE {
            for line in [self.cfg.title.as_str(), self.cfg.search_hint.as_str()].into_iter().filter(|l| !l.is_empty()) {
                let s = fit(c, small, line, TextStyle::Regular, area.w);
                c.text(area.x, area.y + below, small, th.muted, &s, TextStyle::Regular);
                below += m.leading(small) + xs;
            }
        }
        let now = self.tree.pick.filter().to_lowercase();
        let mut specs: Vec<ButtonSpec> = VENDORS.iter().enumerate().map(|(i, (word, f))| {
            let on = now == *f;
            ButtonSpec { variant: Some(if on { ButtonVariant::Filled } else { ButtonVariant::Tonal }), ..ButtonSpec::new(word, self.base + TREE_ACTIONS + i as u32, on) }
        }).collect();
        // F-SDK-MP3: a several choice has its Done button (action after Close) before Cancel
        if self.cfg.multi {
            specs.push(ButtonSpec { variant: Some(ButtonVariant::Filled), ..ButtonSpec::new("Done", self.base + TREE_ACTIONS + VENDORS.len() as u32 + 2, false) });
        }
        // lane PK2: the zone chips after the vendor chips (the chosen one filled)
        if self.cfg.zone_chips {
            for (i, word) in ZONE_CHIPS.iter().enumerate() {
                let want = if i == 0 { None } else { Some([Zone::Local, Zone::Network, Zone::Internet][i - 1]) };
                let on = self.zone == want;
                specs.push(ButtonSpec { variant: Some(if on { ButtonVariant::Filled } else { ButtonVariant::Tonal }), ..ButtonSpec::new(word, self.base + ZONE_ACTIONS + i as u32, on) });
            }
        }
        if big_text {
            specs.push(ButtonSpec { variant: Some(ButtonVariant::Tonal), ..ButtonSpec::new("Close", self.base + TREE_ACTIONS + VENDORS.len() as u32 + 1, false) });
        }
        specs.push(ButtonSpec { variant: Some(ButtonVariant::Tonal), ..ButtonSpec::new("Manage models", self.base + MANAGE_ACTION, false) });
        specs.push(ButtonSpec { variant: Some(ButtonVariant::Tonal), ..ButtonSpec::new("Cancel", self.base + TREE_ACTIONS + VENDORS.len() as u32, false) });
        let end = widgets::button_flow(c, th, m, Rect::new(area.x, area.y + below, area.w, (area.h - below).max(0.0)), &specs);
        below = (end.bottom - area.y).max(below) + sm;
        // the full name under the cursor, wrapped, one line for each detail
        let label = self.tree.cursor_id().and_then(|id| self.full.get(&id).cloned()).unwrap_or_default();
        let mut lines: Vec<String> = Vec::new();
        // MP-CLOSE: one short line says how to close, at every size
        // at a large text size the Close button in the chips says it; the line would take the list's room
        if !big_text {
            lines.extend(wrap(c, small, TextStyle::Regular, if self.cfg.multi { CLOSE_HINT_MULTI } else { CLOSE_HINT }, area.w - 2.0 * sm));
        }
        // MP-READY: nothing is ready: one empty-state line, with the Manage models button above
        if self.cfg.ready_only && self.ready_count == 0 {
            lines.push(NOTHING_READY.into());
        }
        for part in label.split(" \u{b7} ").filter(|x| !x.trim().is_empty()) {
            lines.extend(wrap(c, small, TextStyle::Regular, part, area.w));
        }
        // F-SDK-MP3: a row that cannot be chosen says why under the cursor, in words
        let cursor = self.tree.cursor_id();
        if let Some(why) = cursor.as_ref().and_then(|id| self.disabled.get(id).cloned()) {
            lines.push(why);
        }
        // F-SDK-9926 (lane PK1): the id being typed, and how to finish it
        if let Some(typed) = &self.custom {
            lines.push(format!("Model id: {typed}"));
            lines.push("Type the id, then Enter chooses it. Esc goes back.".into());
        }
        // lane PK2: the hardware-fit hint and the Model id line of the focused model, when the config turns them on
        if let Some(n) = cursor.as_ref().and_then(|id| self.notes_by_node.get(id)) {
            if self.cfg.hardware_fit && !n.fit.is_empty() {
                lines.push(n.fit.clone());
            }
            if self.cfg.model_id_line && !n.model_id.is_empty() {
                lines.push(format!("Model id: {}", n.model_id));
            }
        }
        if !self.note.is_empty() {
            lines.push(self.note.clone());
        }
        // lane PK2: the footer says how many models the key cannot use are hidden, and why
        if !self.footer.is_empty() {
            lines.push(self.footer.clone());
        }
        // lane PK2: the login button of the focused agent row sits under the tree
        let login = self.login_for_cursor();
        // AG1 (2026-12-03): the `Use this agent` button shows while the cursor is on an agent row or one of its models; it shares the line of the login
        let use_agent = self.tree.cursor_id().and_then(|id| agent_of_row(&id).map(str::to_string));
        let row_h = if login.is_some() || use_agent.is_some() { m.control_h().max(MIN_TOUCH) + xs } else { 0.0 };
        let strip = (lines.len() as f32 * m.leading(small) + xs + row_h).min((area.h - below) * 0.45);
        let tree_h = (area.h - below - strip).max(0.0);
        self.tree.draw(c, th, m, Rect::new(area.x, area.y + below, area.w, tree_h));
        let mut ly = area.y + below + tree_h + xs;
        let h = m.control_h().max(MIN_TOUCH);
        let mut lx = area.x;
        if let Some(l) = &login {
            let w = widgets::button_width(c, m, &l.label);
            widgets::button(c, th, m, Rect::new(lx, ly, w, h), &l.label, self.base + LOGIN_ACTION, false);
            lx += w + xs;
        }
        if use_agent.is_some() {
            let words = self.cfg.use_agent_words.clone();
            let w = widgets::button_width(c, m, &words);
            widgets::button(c, th, m, Rect::new(lx, ly, w, h), &words, self.base + USE_AGENT_ACTION, true);
        }
        if login.is_some() || use_agent.is_some() {
            ly += h + xs;
        }
        for l in &lines {
            c.text(area.x + sm, ly, small, th.text, l, TextStyle::Regular);
            ly += m.leading(small);
        }
    }

    /// MP-READY: the Manage models dialog inside the chooser's own dialog: two tabs (Agents, Models), a Back button that returns to the list, and for each
    /// tab the state of what is set up and the one action that opens the Settings page that does it (the same code as Settings; nothing is copied here).
    fn draw_manage(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, top: f32, tab: ManageTab) {
        let (xs, sm) = (m.gap(Space::Xs), m.gap(Space::Sm));
        let small = m.size(TypeRole::Small);
        let specs = vec![
            ButtonSpec { variant: Some(if tab == ManageTab::Agents { ButtonVariant::Filled } else { ButtonVariant::Tonal }), ..ButtonSpec::new("Agents", self.base + TAB_AGENTS_ACTION, tab == ManageTab::Agents) },
            ButtonSpec { variant: Some(if tab == ManageTab::Models { ButtonVariant::Filled } else { ButtonVariant::Tonal }), ..ButtonSpec::new("Models", self.base + TAB_MODELS_ACTION, tab == ManageTab::Models) },
            ButtonSpec { variant: Some(ButtonVariant::Tonal), ..ButtonSpec::new("Back to the models", self.base + BACK_ACTION, false) },
        ];
        let end = widgets::button_flow(c, th, m, Rect::new(area.x, area.y + top, area.w, (area.h - top).max(0.0)), &specs);
        let mut y = end.bottom + sm;
        let h = m.control_h().max(MIN_TOUCH);
        let mut lines: Vec<String> = Vec::new();
        if self.has_port() {
            self.mm_reload();
            y = match tab {
                ManageTab::Agents => self.draw_agents_rows(c, th, m, area, y),
                ManageTab::Models => self.draw_models_rows(c, th, m, area, y),
            };
            y = self.draw_note(c, th, m, area, y);
            let hint = fit(c, small, "Back returns to the models; Esc goes back; Left and Right change the tab.", TextStyle::Regular, area.w - 2.0 * sm);
            c.text(area.x + sm, y.min(area.bottom() - m.leading(small)), small, th.muted, &hint, TextStyle::Regular);
            return;
        }
        let link = match tab {
            ManageTab::Agents => {
                if self.setup_needed.is_empty() && self.cfg.agents.is_empty() {
                    lines.push("Every agent that is set up is ready.".into());
                }
                for a in &self.cfg.agents {
                    lines.push(format!("{} \u{b7} {}", a.label, if a.enabled { "Ready".to_string() } else { a.reason.clone() }));
                }
                for (name, gone) in &self.setup_needed {
                    lines.push(format!("{name} \u{b7} {}", if *gone { NOT_INSTALLED } else { "Not signed in" }));
                }
                "Open Settings, Agents"
            }
            ManageTab::Models => {
                lines.push("Add a key from the vault, add a local model, order or remove models in Settings, Models.".into());
                "Open Settings, Models"
            }
        };
        for l in &lines {
            for part in wrap(c, small, TextStyle::Regular, l, area.w - 2.0 * sm) {
                c.text(area.x + sm, y, small, th.text, &part, TextStyle::Regular);
                y += m.leading(small);
            }
            y += xs;
        }
        let w = widgets::button_width(c, m, link);
        let act = if tab == ManageTab::Agents { OPEN_AGENTS_ACTION } else { OPEN_MODELS_ACTION };
        widgets::button(c, th, m, Rect::new(area.x, y + xs, w, h), link, self.base + act, true);
        let hint = "Back returns to the models; Esc goes back; Left and Right change the tab.";
        let hint = fit(c, small, hint, TextStyle::Regular, area.w - 2.0 * sm);
        c.text(area.x + sm, y + xs + h + sm, small, th.muted, &hint, TextStyle::Regular);
    }
}
