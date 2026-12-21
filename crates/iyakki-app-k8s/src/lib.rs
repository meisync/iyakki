//! K8S as an SDK app (migration of the native tile `iyakki-tile-k8s` to the UI SDK, owner decision 2026-11-26): pick a cluster, a namespace and a kind of object, read
//! the table of objects (sort by a column, filter), and open one object to read its Summary, YAML, Events and Logs. As `UiApp` over a [`K8sPort`].
//!
//! * The app runs no `kubectl`, reads no kubeconfig, file or clock: the port knows the person, the clusters they may use and the answers; a slow or unreachable cluster
//!   shows as a sentence (`Feed`), the last good list stays on screen. A secret's values are masked by the port.
//! * Pages instead of the old three columns and side panel: **Browse** (the table under three buttons: Cluster, Namespace, Kind), a **picker** page for each of them, and the
//!   **Object** page with its tabs. One pane at a time works at any width, on a phone too.
//!
//! **Changes** (F-SDK-1500): the "Allow changes" switch of the chosen cluster (key `a`, off at first, administrators only, never on a cluster that looks like production);
//! with it on, the object page offers what fits the kind (restart, scale, delete a pod, cordon, uncordon, delete) and the table page offers Apply YAML. Every change asks
//! first in the Material dialog (the port plans it and the card says what will happen; a delete asks for the name typed, a scale for the number), nothing is sent to the
//! cluster before the yes, and the result or the reason it failed shows on the status line.
//!
//! **Forwards, the shell, Related, Instances, reveal** (F-SDK-1122): the Forwards page lists what runs (`f`), starts one from the words `svc/web 80` after a card and stops one
//! after a question; the object page of a pod opens a shell inside it on the SDK's `TerminalView` (the host's terminal port; the core asks before anything runs); the
//! Related tab lists the objects that belong with this one and a tap opens it; the Instances tab lists the instances of a custom resource definition; a secret's values are
//! shown only after a question and hidden again when the object is left. Not in this app: Launch cloud mode and the cluster switcher's own page (row F-SDK-1122).
//! Every colour is the Look's, every size the skin's; the table, the lists and the text of an object scroll by wheel, trackpad, a finger and keys.

#[cfg(feature = "tile")]
pub mod core_port;
#[cfg(all(target_arch = "wasm32", feature = "tile"))]
mod guest;

/// `tile.wasm`: the wasm32 build of this app (`cargo build --release --lib --target wasm32-unknown-unknown -p iyakki-app-k8s --features tile`, recorded in
/// `tile.wasm.sha256`), the module the browser host serves as the K8S tile (F-SDK-4800). `tests/wasm32_guest.rs` builds it again and checks it behaves.
#[cfg(not(target_arch = "wasm32"))]
pub const TILE_WASM: &[u8] = include_bytes!("../tile.wasm");

/// The capabilities the tile asks for (the same as `tile_caps` in `app.toml`): the browser tile host serves the `k8s` domain (`tilek8s.rs`) and the dock.
pub const TILE_CAPS: [&str; 2] = ["k8s", "dock"];

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::chatview::wrap;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::dialogparts::{Footer, FooterButton, FooterRole};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::k8s::{parse_cloud_routes, parse_forward, Allow, CloudPlan, CloudRun, CloudSpec, Change, ChangeCard, ClusterRow, ClusterState, Detail, Feed, FwdAsk, FwdRow, K8sPort, KindRow, Load, LogAsk, MemK8s, Namespaces, ObjKey, RelRow, ResRow, ResTable, RunState, Tab};
use iyakki_ui_sdk::terminalview::TerminalView;
use iyakki_ui_sdk::listview::{Item, ListView, Select};
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_ui_sdk::modalform::ModalForm;
use iyakki_ui_sdk::scrollarea::ScrollArea;
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::table::{Column, Row, SortDir, Table, Tone as RowTone};
use iyakki_ui_sdk::tabs::TabStrip;
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::widgets::{self, ButtonSpec};

mod chat_tools;
pub use chat_tools::tool_specs;

/// The app id the launcher, the dock and the policy know it by.
pub const ID: &str = "k8s";

/// The colour of the tile: the Look's cyan (the older tile's sky blue), so no colour is written here.
pub fn accent(th: &Theme) -> [u8; 4] {
    th.cyan
}

pub const HINT: &str = "↑↓ choose · Enter open · c cluster · n namespace · k kind · / filter · r refresh · Esc back";

/// Every key and click, one per line (the help popup).
pub const HELP: [&str; 10] = [
    "K8S explores a cluster: choose the cluster, a namespace and a kind of object, then open an object to read it.",
    "Browse · Up / Down choose a row, Enter opens it, a tap on a header sorts by that column (again for the other way), / filters the rows, r asks the cluster again",
    "c cluster · n namespace · k kind · each opens a list: type to search, Enter chooses, Esc goes back",
    "Object · Left / Right or 1 to 4 choose Summary, YAML, Events or Logs (pods only), Up / Down / Page Up / Page Down / Home / End scroll, r reads it again, Esc goes back",
    "Logs · Container chooses a container, Previous shows the last run's logs, Tail chooses 100, 500 or 2000 lines; the newest line is at the end",
    "Secret values are never shown: they are masked here.",
    "Changes · a turns Allow changes on or off for this cluster (administrators only); then e restarts, s scales, d deletes a pod or an object, c and u cordon and uncordon a node, y applies a YAML file. Every change asks first and says what will happen.",
    "A cluster that is not running says so; Start starts the managed one of this computer.",
    "Forwards · f opens the forwards that run; n starts one (type svc/web 80, pod/web-1 18080:8080 or deploy/api 3000 18080), Delete or x stops the chosen one; each asks first. On an object, f forwards to it.",
    "Pod · x opens a shell inside the pod (the container chosen in Logs); the core asks before it starts. Tab 5 lists Related objects (a tap opens one), tab 6 the Instances of a custom resource definition; v shows a secret's values after a question and hides them again.",
];

// ---- action numbers (a hit region's action)
const A_TABS: u32 = 10;
const A_BACK: u32 = 40;
const A_REFRESH: u32 = 41;
const A_CLUSTER: u32 = 42;
/// F-SDK-2100: what the switcher says when no cluster is listed (one sentence; the same words the chat tool answers).
pub const NO_CLUSTER: &str = "No cluster is set up yet: press Start on the main screen to run the dev cluster here.";
const A_NS: u32 = 43;
const A_KIND: u32 = 44;
const A_FILTER: u32 = 45;
const A_START: u32 = 46;
/// The start of the line said after Start (it goes when the cluster answers as running).
const START_NOTE: &str = "Starting the dev cluster.";
const A_ALLOW: u32 = 50;
const A_APPLY: u32 = 51;
/// The change buttons of the object page: this number plus the place in `Change::for_kind`.
const A_CHG: u32 = 60;
const A_CONT: u32 = 47;
const A_PREV: u32 = 48;
const A_TAIL: u32 = 49;
const A_FWD_OPEN: u32 = 52;
const A_FWD_NEW: u32 = 53;
const A_FWD_STOP: u32 = 54;
const A_REVEAL: u32 = 55;
const A_SHELL: u32 = 56;
const A_FWD_HERE: u32 = 57;
const A_SCROLL: u32 = 70;
const A_DISMISS: u32 = 71;
const A_FOLD: u32 = 72;
const A_TABLE: u32 = 100_000;
const A_LIST: u32 = 200_000;
const A_FWD_LIST: u32 = 210_000;
const A_REL_LIST: u32 = 220_000;
/// The terminal view of a pod's shell owns the numbers from here.
const TERM_BASE: u32 = 400_000;
/// The question dialog owns the numbers from here.
const DLG_BASE: u32 = 300_000;
/// The fewest and the most replicas a scale may ask for (the model's own limit).
const MIN_REPLICAS: f64 = 0.0;
const MAX_REPLICAS: f64 = 1000.0;

// ---- named proportions
/// How wide the key of a fact of the Summary is, in text sizes.
const KEY_EM: f32 = 9.0;
/// The tone of a row of the table: how the object says it is doing (a warning event shows as a warning whatever its health).
pub fn tone_of(r: &ResRow) -> RowTone {
    if r.warn {
        return RowTone::Warn;
    }
    match r.health {
        iyakki_ui_sdk::k8s::Health::Good => RowTone::Good,
        iyakki_ui_sdk::k8s::Health::Warn => RowTone::Warn,
        iyakki_ui_sdk::k8s::Health::Bad => RowTone::Bad,
        iyakki_ui_sdk::k8s::Health::Idle => RowTone::Dim,
    }
}

/// The most rows of a sentence the status line takes.
const SAY_ROWS: usize = 2;
/// The host's heartbeat milliseconds between two readings of the table, and of the open object.
const TABLE_MS: u64 = 2000;
const DETAIL_MS: u64 = 500;
/// The id of the "all namespaces" row of the namespace list.
const ALL_NS: &str = "*all*";
const NAME_COL: &str = "Name";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Browse,
    Clusters,
    Namespaces,
    Kinds,
    Object,
    Forwards,
    Shell,
}

const TABS: [(Tab, &str); 6] = [(Tab::Summary, "Summary"), (Tab::Yaml, "YAML"), (Tab::Events, "Events"), (Tab::Logs, "Logs"), (Tab::Related, "Related"), (Tab::Instances, "Instances")];
/// The kind of a custom resource definition (its resource name).
const CRD_KIND: &str = "customresourcedefinitions";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tone {
    Text,
    Dim,
    Warn,
    Err,
}

/// One line of the open object's text.
struct Ln {
    key: Option<String>,
    text: String,
    tone: Tone,
    code: bool,
}

impl Ln {
    fn plain(text: impl Into<String>, tone: Tone) -> Ln {
        Ln { key: None, text: text.into(), tone, code: false }
    }
    fn code(text: impl Into<String>) -> Ln {
        Ln { key: None, text: text.into(), tone: Tone::Text, code: true }
    }
}

/// What the open dialog is about.
enum Ask {
    /// A change to confirm: the object it is for, the change and its card.
    Change(ObjKey, Change, ChangeCard),
    /// The path of a YAML file to apply.
    ApplyPath,
    /// The words of a forward to start.
    ForwardText,
    /// A forward to confirm.
    Forward(FwdAsk),
    /// A forward to stop.
    StopForward(FwdRow),
    /// The values of this secret are to be shown.
    Reveal(ObjKey),
    /// The chosen cluster (its key and phrase) is to be handed to the AI IDE.
    UseInIde(String),
    /// F-SDK-2100: the Launch cloud mode form (tenant, image, vault, registry) to preview.
    CloudForm,
    /// F-SDK-2100: the previewed launch to confirm.
    CloudGo(CloudSpec),
}

/// The key that asks for a change on the object page.
fn change_key(c: &Change) -> char {
    match c {
        Change::Restart => 'e',
        Change::Scale(_) => 's',
        Change::DeletePod | Change::Delete => 'd',
        Change::Cordon => 'c',
        Change::Uncordon => 'u',
        Change::Apply(_) => 'y',
    }
}

pub struct K8sApp {
    port: Box<dyn K8sPort>,
    /// Start was pressed and its line is on the screen until the cluster reads as running.
    start_note: bool,
    allow: Allow,
    dialog: Option<(Dialog, Ask)>,
    /// F-SDK-811b: the answered card, drawn until its exit is over; `now` is the host clock of the last event or frame.
    fading: Option<Dialog>,
    now: u64,
    /// A change was sent and its end is not known yet; what it was, to leave a deleted object.
    running: Option<Change>,
    /// F-SDK-2100: the tenant of the cloud launch that runs now.
    cloud_running: Option<String>,
    page: Page,
    clusters: Vec<ClusterRow>,
    kinds: Vec<KindRow>,
    ns: Namespaces,
    table: ResTable,
    tbl: Table,
    cols: Vec<String>,
    shown: Vec<ResRow>,
    scope: String,
    kind: String,
    filter: String,
    filtering: bool,
    list: ListView,
    obj: Option<ObjKey>,
    tab: Tab,
    tabs: TabStrip,
    ask: LogAsk,
    detail: Detail,
    /// How many levels of an object's YAML are folded (0: none).
    yaml_fold: u8,
    jump_end: bool,
    scroll: ScrollArea,
    status: Option<(String, bool)>,
    last_table: Option<u64>,
    last_detail: Option<u64>,
    fwds: Vec<FwdRow>,
    fwd_list: ListView,
    rel: Vec<RelRow>,
    rel_list: ListView,
    term: Option<TerminalView>,
    /// The page the Forwards page goes back to.
    fwd_from: Page,
    /// How many forwards run (read with the table).
    fwd_count: usize,
    /// The clusters are not read yet (a WASM tile: its door to the core opens with the first beat, not while the module is made).
    lazy: bool,
}

fn tab_labels(kind: &str) -> Vec<&'static str> {
    TABS.iter()
        .filter(|t| match t.0 {
            Tab::Logs => kind == "pods",
            Tab::Instances => kind == CRD_KIND,
            _ => true,
        })
        .map(|t| t.1)
        .collect()
}

impl K8sApp {
    /// The app over a port; the clusters, the kinds and the table are read once now.
    pub fn new(mut port: Box<dyn K8sPort>) -> K8sApp {
        let (scope, kind) = port.view();
        let allow = port.allow();
        let mut a = K8sApp {
            allow,
            dialog: None,
            fading: None,
            now: 0,
            running: None,
            cloud_running: None,
            clusters: port.clusters(),
            kinds: port.kinds(),
            ns: Namespaces::default(),
            table: ResTable::empty("", Feed::Loading),
            tbl: Table::new(A_TABLE, Select::Single, vec![Column::weight(NAME_COL, NAME_COL, 1.0)]),
            cols: Vec::new(),
            shown: Vec::new(),
            port,
            page: Page::Browse,
            scope,
            kind,
            filter: String::new(),
            filtering: false,
            list: ListView::new(A_LIST, Select::Single),
            obj: None,
            tab: Tab::Summary,
            tabs: TabStrip::tabs(A_TABS, &tab_labels("pods")),
            ask: LogAsk { container: String::new(), previous: false, tail: LogAsk::TAILS[0] },
            detail: Detail::idle(),
            yaml_fold: 0,
            jump_end: false,
            scroll: ScrollArea::new(A_SCROLL),
            status: None,
            start_note: false,
            last_table: None,
            last_detail: None,
            fwds: Vec::new(),
            fwd_list: ListView::new(A_FWD_LIST, Select::Single),
            rel: Vec::new(),
            rel_list: ListView::new(A_REL_LIST, Select::Single),
            term: None,
            fwd_from: Page::Browse,
            fwd_count: 0,
            lazy: false,
        };
        a.reload_table();
        a
    }

    /// The app over a port that is not asked yet: the first beat reads the clusters, the kinds and the table. A WASM tile starts like this.
    pub fn deferred(port: Box<dyn K8sPort>) -> K8sApp {
        let mut a = K8sApp::new(Box::new(MemK8s::demo()));
        a.port = port;
        a.clusters.clear();
        a.kinds.clear();
        a.table = ResTable::empty("", Feed::Loading);
        a.lazy = true;
        a
    }

    /// The first beat of a deferred app: ask the port for everything the constructor asks.
    fn first_read(&mut self) {
        self.lazy = false;
        let (scope, kind) = self.port.view();
        self.scope = scope;
        self.kind = kind;
        self.allow = self.port.allow();
        self.clusters = self.port.clusters();
        self.kinds = self.port.kinds();
        self.reload_table();
    }

    /// An app over the demo cluster: what a host shows before it has the core.
    pub fn empty() -> K8sApp {
        K8sApp::new(Box::new(MemK8s::demo()))
    }

    // ---- what a test reads
    pub fn page(&self) -> Page {
        self.page
    }
    pub fn rows(&self) -> &[ResRow] {
        &self.shown
    }
    pub fn feed(&self) -> &Feed {
        &self.table.feed
    }
    pub fn count_line(&self) -> &str {
        &self.table.count_line
    }
    pub fn cluster_rows(&self) -> &[ClusterRow] {
        &self.clusters
    }
    pub fn namespace(&self) -> &str {
        &self.scope
    }
    pub fn kind(&self) -> &str {
        &self.kind
    }
    pub fn filter(&self) -> &str {
        &self.filter
    }
    pub fn object(&self) -> Option<&ObjKey> {
        self.obj.as_ref()
    }
    pub fn tab(&self) -> Tab {
        self.tab
    }
    pub fn detail(&self) -> &Detail {
        &self.detail
    }
    /// F-SDK-2100: the launch of cloud mode that runs now: its tenant.
    pub fn cloud_running(&self) -> Option<&str> {
        self.cloud_running.as_deref()
    }
    pub fn status(&self) -> Option<&(String, bool)> {
        self.status.as_ref()
    }
    pub fn log_ask(&self) -> &LogAsk {
        &self.ask
    }
    pub fn allow_state(&self) -> &Allow {
        &self.allow
    }
    /// The card of the question that is open, if one is.
    pub fn question(&self) -> Option<&ChangeCard> {
        match &self.dialog {
            Some((_, Ask::Change(_, _, c))) => Some(c),
            _ => None,
        }
    }
    pub fn asking_path(&self) -> bool {
        matches!(&self.dialog, Some((_, Ask::ApplyPath)))
    }
    pub fn changing(&self) -> bool {
        self.running.is_some()
    }
    /// The forwards of the Forwards page.
    pub fn forward_rows(&self) -> &[FwdRow] {
        &self.fwds
    }
    /// The shell of a pod, when its page is open.
    pub fn terminal(&self) -> Option<&TerminalView> {
        self.term.as_ref()
    }
    /// The question that is open is about this forward.
    pub fn asking_forward(&self) -> Option<&FwdAsk> {
        match &self.dialog {
            Some((_, Ask::Forward(a))) => Some(a),
            _ => None,
        }
    }
    pub fn asking_reveal(&self) -> bool {
        matches!(&self.dialog, Some((_, Ask::Reveal(_))))
    }
    pub fn cursor(&self) -> Option<&str> {
        self.tbl.cursor_id()
    }
    pub fn sort_state(&self) -> Option<(&str, SortDir)> {
        self.tbl.sort_state()
    }

    fn say(&mut self, text: impl Into<String>, ok: bool) {
        self.status = Some((text.into(), ok));
    }

    fn kind_label(&self) -> String {
        self.kinds.iter().find(|k| k.id == self.kind).map_or_else(|| self.kind.clone(), |k| k.label.clone())
    }

    fn current(&self) -> Option<&ClusterRow> {
        self.clusters.iter().find(|c| c.current)
    }

    /// The clusters' states as they are now (KI-47163, KI-48371): a screen that stays open learns that the dev cluster was stopped
    /// (the Start button appears) or came up (the button and the `Starting the dev cluster` line go) without being closed and opened again.
    fn sync_clusters(&mut self) {
        self.clusters = self.port.clusters();
        if self.start_note && matches!(self.current().map(|c| &c.state), Some(ClusterState::Running)) {
            self.start_note = false;
            if self.status.as_ref().is_some_and(|(t, _)| t.starts_with(START_NOTE)) {
                self.status = None;
            }
        }
    }

    /// Ask the port for the table and show it (the sort and the cursor stay).
    pub fn reload_table(&mut self) {
        self.sync_clusters();
        let t = self.port.table();
        let sig: Vec<String> = t.columns.iter().map(|c| c.title.clone()).collect();
        if sig != self.cols {
            let cols: Vec<Column> = if t.columns.is_empty() {
                vec![Column::weight(NAME_COL, NAME_COL, 1.0)]
            } else {
                t.columns.iter().map(|c| Column::weight(&c.title, &c.title, c.weight).priority(c.prio)).collect()
            };
            self.tbl = Table::new(A_TABLE, Select::Single, cols);
            self.cols = sig;
        }
        self.table = t;
        self.fwd_count = self.port.forwards().len();
        self.apply_filter();
    }

    fn apply_filter(&mut self) {
        let q = self.filter.to_lowercase();
        let words: Vec<&str> = q.split_whitespace().collect();
        self.shown = self.table.rows.iter().filter(|r| words.iter().all(|w| r.cells.iter().any(|c| c.to_lowercase().contains(w)))).cloned().collect();
        let rows: Vec<Row> = self
            .shown
            .iter()
            .map(|r| {
                let cells: Vec<&str> = r.cells.iter().map(String::as_str).collect();
                Row::new(&r.id(), &cells).tone(tone_of(r))
            })
            .collect();
        self.tbl.set_rows(rows);
    }

    pub fn set_filter(&mut self, text: &str) {
        self.filter = text.chars().take(80).collect();
        self.apply_filter();
    }

    // ---- the pickers
    fn open_picker(&mut self, p: Page) {
        self.clusters = self.port.clusters();
        self.kinds = self.port.kinds();
        let mut items = Vec::new();
        let mut chosen = String::new();
        match p {
            Page::Clusters => {
                for c in &self.clusters {
                    items.push(Item::new(&c.key, &c.label).with_detail(c.state.label()).with_active(c.current));
                    if c.current {
                        chosen = c.key.clone();
                    }
                }
            }
            Page::Namespaces => {
                self.ns = self.port.namespaces();
                items.push(Item::new(ALL_NS, "All namespaces").with_active(self.scope.is_empty()));
                for n in &self.ns.rows {
                    let detail = if !self.ns.pods_known {
                        n.phase.clone()
                    } else if n.failing > 0 {
                        format!("{} pods, {} failing", n.pods, n.failing)
                    } else {
                        format!("{} pods", n.pods)
                    };
                    items.push(Item::new(&n.name, &n.name).with_detail(&detail).with_active(n.name == self.scope));
                }
                chosen = if self.scope.is_empty() { ALL_NS.into() } else { self.scope.clone() };
            }
            Page::Kinds => {
                for k in &self.kinds {
                    items.push(Item::new(&k.id, &k.label).with_detail(if k.namespaced { "in a namespace" } else { "whole cluster" }).with_active(k.id == self.kind));
                }
                chosen = self.kind.clone();
            }
            _ => return,
        }
        let empty = items.is_empty();
        self.list = ListView::new(A_LIST, Select::Single);
        self.list.set_items(items);
        self.list.select(&chosen);
        let _ = self.list.take_activated();
        let _ = self.list.take_changed();
        self.page = p;
        self.status = None;
        if p == Page::Clusters && empty {
            self.say(NO_CLUSTER, true);
        }
    }

    fn picked(&mut self, id: &str) {
        match self.page {
            Page::Clusters => match self.port.select_cluster(id) {
                Ok(()) => {
                    self.clusters = self.port.clusters();
                    let (s, k) = self.port.view();
                    self.scope = s;
                    self.kind = k;
                    self.filter.clear();
                    self.cols.clear();
                    self.reload_table();
                    self.allow = self.port.allow();
                    self.page = Page::Browse;
                    let phrase = self.current().map(|c| c.phrase.clone()).unwrap_or_default();
                    self.say(format!("Showing {phrase}."), true);
                }
                Err(e) => self.say(e, false),
            },
            Page::Namespaces => {
                self.scope = if id == ALL_NS { String::new() } else { id.to_string() };
                self.port.set_view(&self.scope, &self.kind);
                self.cols.clear();
                self.reload_table();
                self.page = Page::Browse;
                self.status = None;
            }
            Page::Kinds => {
                self.kind = id.to_string();
                self.port.set_view(&self.scope, &self.kind);
                self.cols.clear();
                self.filter.clear();
                self.reload_table();
                self.page = Page::Browse;
                self.status = None;
            }
            _ => {}
        }
    }

    // ---- the object
    /// Open an object of the table.
    pub fn open(&mut self, key: ObjKey) {
        self.tab = Tab::Summary;
        self.unreveal();
        self.tabs.set_labels(&tab_labels(&key.kind));
        self.tabs.set_selected(0);
        let _ = self.tabs.take_changed();
        self.ask = LogAsk { container: String::new(), previous: false, tail: LogAsk::TAILS[0] };
        self.detail = Detail::idle();
        self.rel.clear();
        self.obj = Some(key);
        self.page = Page::Object;
        self.scroll.to_top();
        self.status = None;
        self.reload_detail();
    }

    fn open_cursor(&mut self) {
        let Some(id) = self.tbl.cursor_id().map(String::from) else { return };
        if let Some(r) = self.shown.iter().find(|r| r.id() == id) {
            let key = ObjKey { kind: self.kind.clone(), ns: r.ns.clone(), name: r.name.clone() };
            self.open(key);
        }
    }

    fn reload_detail(&mut self) {
        let Some(key) = self.obj.clone() else { return };
        self.detail = self.port.detail(&key, self.tab, &self.ask);
        self.sync_related();
    }

    /// The Related list follows what the port answered (its cursor stays while the rows are the same).
    fn sync_related(&mut self) {
        let rows: Vec<RelRow> = self.detail.related.ready().cloned().unwrap_or_default();
        if rows != self.rel {
            let items: Vec<Item> = rows.iter().enumerate().map(|(i, r)| Item::new(&i.to_string(), &format!("{} \u{b7} {}", r.relation, r.name)).with_detail(&self.rel_detail(r))).collect();
            self.rel_list = ListView::new(A_REL_LIST, Select::Single);
            self.rel_list.set_items(items);
            self.rel = rows;
        }
    }

    fn rel_detail(&self, r: &RelRow) -> String {
        let kind = self.kinds.iter().find(|k| k.id == r.kind).map_or(r.kind.clone(), |k| k.label.clone());
        if r.namespace.is_empty() {
            kind
        } else {
            format!("{kind} in {}", r.namespace)
        }
    }

    /// Open the object a Related row names: its kind and namespace are chosen, and its page opens.
    pub fn open_related(&mut self, i: usize) {
        let Some(r) = self.rel.get(i).cloned() else { return };
        self.unreveal();
        if !r.namespace.is_empty() && self.scope != r.namespace {
            self.scope = r.namespace.clone();
        }
        self.kind = r.kind.clone();
        self.port.set_view(&self.scope, &self.kind);
        self.cols.clear();
        self.reload_table();
        self.open(ObjKey { kind: r.kind, ns: r.namespace, name: r.name });
    }

    pub fn choose_tab(&mut self, t: Tab) {
        let kind = self.obj.as_ref().map(|o| o.kind.clone()).unwrap_or_default();
        if t == Tab::Logs && kind != "pods" {
            self.say("Logs are for pods: open a pod.", false);
            return;
        }
        if t == Tab::Instances && kind != CRD_KIND {
            self.say("Instances are for custom resource definitions: open one in Custom resources.", false);
            return;
        }
        self.tab = t;
        let i = tab_labels(&kind).iter().position(|l| TABS.iter().any(|x| x.0 == t && x.1 == *l)).unwrap_or(0);
        self.tabs.set_selected(i);
        let _ = self.tabs.take_changed();
        self.scroll.to_top();
        self.jump_end = t == Tab::Logs;
        self.reload_detail();
    }

    fn cycle_container(&mut self) {
        let cs = self.detail.containers.clone();
        if cs.len() < 2 {
            return;
        }
        let i = cs.iter().position(|c| *c == self.ask.container).unwrap_or(0);
        self.ask.container = cs[(i + 1) % cs.len()].clone();
        self.jump_end = true;
        self.reload_detail();
    }

    fn cycle_tail(&mut self) {
        let i = LogAsk::TAILS.iter().position(|t| *t == self.ask.tail).unwrap_or(0);
        self.ask.tail = LogAsk::TAILS[(i + 1) % LogAsk::TAILS.len()];
        self.jump_end = true;
        self.reload_detail();
    }

    fn toggle_previous(&mut self) {
        self.ask.previous = !self.ask.previous;
        self.jump_end = true;
        self.reload_detail();
    }

    fn leave_object(&mut self) {
        self.unreveal();
        self.obj = None;
        self.detail = Detail::idle();
        self.page = Page::Browse;
    }

    // ---- the secret's values
    fn is_secret(&self) -> bool {
        self.obj.as_ref().is_some_and(|o| o.kind == "secrets")
    }

    /// Show the values of the open secret (after the question) or mask them again.
    /// Fold the blocks deeper than `level` levels of the YAML on the screen (0 shows every line); more than the deepest fold is the deepest.
    pub fn set_fold(&mut self, level: u8) {
        self.yaml_fold = level.min(yamlfold::MAX_FOLD);
    }

    pub fn fold_level(&self) -> u8 {
        self.yaml_fold
    }

    pub fn reveal_toggle(&mut self) {
        let Some(key) = self.obj.clone().filter(|_| self.is_secret()) else {
            self.say("Only a secret has values to show.", false);
            return;
        };
        if self.detail.revealed {
            self.unreveal();
            self.reload_detail();
            self.say("The values are masked again.", true);
            return;
        }
        let text = format!("The values of secret {}/{} will show on this screen in clear text until you hide them or leave the secret. The core records that you asked, with the name and never the values. Anyone who can see the screen can read them.", key.ns, key.name);
        self.dialog = Some((Dialog::ask(DLG_BASE, "Show the values of this secret?", &text, "Show values", true), Ask::Reveal(key)));
        self.status = None;
    }

    // ---- F-SDK-2100: Launch cloud mode

    /// The form of Launch cloud mode. Only an administrator, and not on a cluster that is blocked; the port is asked what the image defaults to.
    pub fn begin_cloud(&mut self) {
        if let Some(why) = self.port.allow().blocked {
            self.say(why, false);
            return;
        }
        let image = self.port.cloud_default_image();
        let f = ModalForm::new(0, "Launch cloud mode")
            .with_note("Makes a tenant of the cloud mode in the chosen cluster. The next card shows exactly what would be applied; nothing is sent before you say yes there.")
            .text("Tenant", "", "acme")
            .required()
            .text("Image", &image, "the image the cluster runs")
            .choice("Vault", &["none", "a remote vault service", "one made in this cluster"], 0, "")
            .text("Vault address", "", "https://vault.example.org (only for a remote vault)")
            .text("Push the image to", "", "host:port/repo:tag (optional)")
            .multiline("Routes", "", 3, "one to a line: host service port, then for https: https certificate-name (and vault if it is a vault entry)");
        let buttons = vec![FooterButton::new("Cancel", "cancel", FooterRole::Secondary).with_key_hint("Esc"), FooterButton::new("Preview", "confirm", FooterRole::Primary)];
        self.dialog = Some((Dialog::with_footer(DLG_BASE, "Launch cloud mode", Footer::Custom(buttons)).modal_strict().form(f), Ask::CloudForm));
        self.status = None;
    }

    /// The preview card of a launch: what would be applied, line by line.
    fn cloud_card(plan: &CloudPlan) -> Dialog {
        Dialog::ask(DLG_BASE, "Launch cloud mode?", &plan.lines.join("\n\n"), "Launch", true)
    }

    /// Read how the cloud launch stands; when it is over say how it went and read the cluster again.
    fn poll_cloud(&mut self) {
        let Some(tenant) = self.cloud_running.clone() else { return };
        match self.port.cloud_state() {
            CloudRun::Done { result, .. } => {
                self.cloud_running = None;
                match result {
                    Ok(()) => self.say(format!("Cloud mode is launched for {tenant}."), true),
                    Err(e) => self.say(format!("Launching cloud mode for {tenant} failed: {e}"), false),
                }
                self.port.refresh();
                self.reload_table();
            }
            CloudRun::Running { lines } => {
                let last = lines.last().cloned().unwrap_or_default();
                self.say(format!("Launching cloud mode for {tenant}\u{2026} {last}"), true);
            }
            CloudRun::Idle => self.cloud_running = None,
        }
    }

    /// The launch the form's words make.
    fn cloud_spec_of(&self, tenant: &str, image: &str, vault: u8, vault_url: &str, push_to: &str) -> CloudSpec {
        CloudSpec { tenant: tenant.trim().to_string(), image: image.trim().to_string(), vault, vault_url: vault_url.trim().to_string(), push_to: push_to.trim().to_string(), routes: Vec::new() }
    }

    /// Start a launch the person said yes to (the port checks again; a refusal is a sentence).
    fn cloud_go(&mut self, spec: &CloudSpec) {
        match self.port.cloud_launch(spec) {
            Ok(()) => {
                self.cloud_running = Some(spec.tenant.clone());
                self.say(format!("Launching cloud mode for {}\u{2026}", spec.tenant), true);
                self.poll_cloud();
            }
            Err(e) => self.say(e, false),
        }
    }

    /// Ask before handing the chosen cluster to the AI IDE (it then works on that cluster).
    pub fn begin_use_in_ide(&mut self) {
        let Some(c) = self.current().cloned() else {
            self.say("Choose a cluster first.", false);
            return;
        };
        let text = format!("The AI IDE will work on {} from now on: what it runs with kubectl goes there, and it asks you first as it always does. The core checks that you may and records it.", c.phrase);
        self.dialog = Some((Dialog::ask(DLG_BASE, "Use this cluster in the AI IDE?", &text, "Use in the AI IDE", false), Ask::UseInIde(c.key)));
        self.status = None;
    }

    /// Mask the secret again at the port (no-op when it is not shown).
    fn unreveal(&mut self) {
        if self.detail.revealed {
            if let Some(k) = self.obj.clone() {
                self.port.hide(&k);
            }
            self.detail.revealed = false;
        }
    }

    // ---- the shell in a pod
    /// Open a shell inside the open pod on the terminal view; the core asks the person before anything runs.
    pub fn open_shell(&mut self) {
        let Some(key) = self.obj.clone().filter(|o| o.kind == "pods") else {
            self.say("A shell opens in a pod: open a pod first.", false);
            return;
        };
        let container = if self.ask.container.is_empty() && self.detail.containers.len() > 1 { self.detail.containers[0].clone() } else { self.ask.container.clone() };
        let session = match self.port.pod_session(&key, &container) {
            Ok(s) => s,
            Err(e) => {
                self.say(e, false);
                return;
            }
        };
        let Some(port) = self.port.terminal() else {
            self.say("This computer has no terminal for the app, so a shell cannot open here.", false);
            return;
        };
        let mut t = TerminalView::new(port, TERM_BASE);
        t.open_pod(&session);
        self.term = Some(t);
        self.page = Page::Shell;
        self.status = None;
    }

    fn leave_shell(&mut self) {
        if let Some(mut t) = self.term.take() {
            t.close();
        }
        self.page = Page::Object;
    }

    // ---- port-forwards
    /// Read the forwards and show the Forwards page.
    pub fn open_forwards(&mut self) {
        if self.page != Page::Forwards {
            self.fwd_from = self.page;
        }
        self.read_forwards();
        self.page = Page::Forwards;
        self.status = None;
    }

    fn read_forwards(&mut self) {
        self.fwds = self.port.forwards();
        let items: Vec<Item> = self.fwds.iter().map(|f| Item::new(&f.id.to_string(), &format!("127.0.0.1:{} \u{2192} {}/{}:{}", f.local, f.namespace, f.target, f.remote)).with_detail(&format!("#{}", f.id))).collect();
        let keep = self.fwd_list.cursor_id().map(String::from);
        self.fwd_list = ListView::new(A_FWD_LIST, Select::Single);
        self.fwd_list.set_items(items);
        if let Some(k) = keep {
            self.fwd_list.select(&k);
        }
        let _ = self.fwd_list.take_activated();
        let _ = self.fwd_list.take_changed();
    }

    /// The words of a forward to this object (a pod, a service or a deployment) are typed ready.
    pub fn forward_here(&mut self) {
        let prefill = match self.obj.as_ref() {
            Some(o) if o.kind == "pods" => format!("pod/{} ", o.name),
            Some(o) if o.kind == "services" => format!("svc/{} ", o.name),
            Some(o) if o.kind == "deployments" => format!("deployment/{} ", o.name),
            _ => String::new(),
        };
        self.begin_forward(&prefill);
    }

    /// The form that takes the words of a forward.
    pub fn begin_forward(&mut self, prefill: &str) {
        let f = ModalForm::new(0, "Start a port-forward").with_note("For example svc/web 80 or pod/web-1 18080:8080.").text("Forward to", prefill, "svc/web 80").required();
        let buttons = vec![FooterButton::new("Cancel", "cancel", FooterRole::Secondary).with_key_hint("Esc"), FooterButton::new("Review", "confirm", FooterRole::Primary)];
        self.dialog = Some((Dialog::with_footer(DLG_BASE, "Start a port-forward", Footer::Custom(buttons)).modal_strict().form(f), Ask::ForwardText));
        self.status = None;
    }

    /// The forward the words and the open object or namespace make, or the sentence that says what is missing.
    pub fn forward_ask(&self, words: &str) -> Result<FwdAsk, String> {
        let (kind, name, remote, local) = parse_forward(words)?;
        let namespace = match self.obj.as_ref() {
            Some(o) if !o.ns.is_empty() && o.name == name => o.ns.clone(),
            _ if !self.scope.is_empty() => self.scope.clone(),
            _ => return Err("Pick one namespace first (n): a forward goes to one namespace.".into()),
        };
        Ok(FwdAsk { namespace, kind, name, remote, local })
    }

    fn forward_card(&self, a: &FwdAsk) -> Dialog {
        let cluster = self.current().map(|c| c.phrase.clone()).unwrap_or_default();
        let listens = match a.local {
            Some(p) => format!("127.0.0.1:{p}"),
            None => "a free port on 127.0.0.1".to_string(),
        };
        let text = format!(
            "On {cluster}\n\n{listens} on this computer goes to {}/{} port {} in namespace {}. Programs on this computer can reach it while it runs; it stops when you stop it or this computer restarts. The core checks that you may before it starts.",
            a.kind, a.name, a.remote, a.namespace
        );
        Dialog::ask(DLG_BASE, "Forward a port?", &text, "Forward", false)
    }

    /// Start a forward the person said yes to; the port asks the core.
    pub fn start_forward(&mut self, a: &FwdAsk) {
        match self.port.start_forward(a) {
            Ok(row) => {
                let m = format!("Forwarding {} (open http://127.0.0.1:{}/ for a web page).", row.line(), row.local);
                self.open_forwards();
                self.say(m, true);
            }
            Err(e) => self.say(e, false),
        }
    }

    /// Stop a forward the person said yes to.
    fn stop_now(&mut self, id: u32) {
        if self.port.stop_forward(id) {
            self.say(format!("Stopped #{id}."), true);
        } else {
            self.say(format!("#{id} was already gone."), true);
        }
        self.read_forwards();
    }

    /// Show a secret's values (the person said yes): the port audits it by name, the YAML tab shows them.
    fn reveal_now(&mut self, key: &ObjKey) {
        match self.port.reveal(key) {
            Ok(_) => {
                self.choose_tab(Tab::Yaml);
                self.say("The values are shown. v hides them again.", true);
            }
            Err(e) => self.say(e, false),
        }
    }

    /// Ask before stopping a forward.
    pub fn begin_stop_forward(&mut self, id: u32) {
        let Some(row) = self.fwds.iter().find(|f| f.id == id).cloned() else {
            self.say("Choose a forward first.", false);
            return;
        };
        let text = format!("Stop forward #{} ({}/{} port {})? Programs that use 127.0.0.1:{} lose the connection.", row.id, row.namespace, row.target, row.remote, row.local);
        self.dialog = Some((Dialog::ask(DLG_BASE, "Stop this forward?", &text, "Stop", true), Ask::StopForward(row)));
        self.status = None;
    }

    fn stop_chosen(&mut self) {
        match self.fwd_list.cursor_id().and_then(|s| s.parse::<u32>().ok()) {
            Some(id) => self.begin_stop_forward(id),
            None => self.say("Choose a forward first.", false),
        }
    }

    // ---- the changes
    fn flip_allow(&mut self) {
        let on = !self.allow.on;
        match self.port.set_allow(on) {
            Ok(()) => {
                self.allow = self.port.allow();
                let phrase = self.current().map(|c| c.phrase.clone()).unwrap_or_default();
                self.say(if on { format!("Changes are allowed on {phrase}. Every change asks first.") } else { format!("Read-only again on {phrase}.") }, true);
            }
            Err(e) => {
                self.allow = self.port.allow();
                self.say(e, false);
            }
        }
    }

    /// Ask the port for the card of a change and put the question up.
    pub fn begin(&mut self, key: ObjKey, change: Change) {
        if !self.allow.on {
            let why = self.allow.blocked.clone().unwrap_or_else(|| "Turn on Allow changes first (key a).".into());
            self.say(why, false);
            return;
        }
        match self.port.plan_change(&key, &change) {
            Ok(card) => {
                let change = match (&change, card.replicas) {
                    (Change::Scale(_), Some(n)) => Change::Scale(n),
                    _ => change,
                };
                self.dialog = Some((Self::question_dialog(&card), Ask::Change(key, change, card)));
                self.status = None;
            }
            Err(e) => self.say(e, false),
        }
    }

    fn question_dialog(card: &ChangeCard) -> Dialog {
        let text = format!("On {}\n\n{}", card.cluster, card.warning);
        if card.type_name.is_none() && card.replicas.is_none() {
            return Dialog::ask(DLG_BASE, &card.title, &text, &card.yes, card.danger);
        }
        let mut f = ModalForm::new(0, &card.title).with_note(&text);
        if let Some(n) = &card.type_name {
            f = f.text("Type the name to confirm", "", n).required();
        }
        if let Some(n) = card.replicas {
            f = f.number("Replicas", &n.to_string(), Some(MIN_REPLICAS), Some(MAX_REPLICAS), "How many pods").required();
        }
        let buttons = vec![FooterButton::new("Cancel", "cancel", FooterRole::Secondary).with_key_hint("Esc"), FooterButton::new(&card.yes, "confirm", FooterRole::Primary)];
        Dialog::with_footer(DLG_BASE, &card.title, Footer::Custom(buttons)).modal_strict().form(f)
    }

    fn begin_apply(&mut self) {
        if !self.allow.on {
            let why = self.allow.blocked.clone().unwrap_or_else(|| "Turn on Allow changes first (key a).".into());
            self.say(why, false);
            return;
        }
        let f = ModalForm::new(0, "Apply a YAML file").with_note("A file in your files. The cluster checks it with a dry run first; the next card lists every object.").path("File", "", "deploy.yaml").required();
        let buttons = vec![FooterButton::new("Cancel", "cancel", FooterRole::Secondary).with_key_hint("Esc"), FooterButton::new("Review", "confirm", FooterRole::Primary)];
        self.dialog = Some((Dialog::with_footer(DLG_BASE, "Apply a YAML file", Footer::Custom(buttons)).modal_strict().form(f), Ask::ApplyPath));
        self.status = None;
    }

    fn dialog_event(&mut self, ev: &UiEvent) {
        let Some((dlg, _)) = self.dialog.as_mut() else { return };
        let r = match ev {
            UiEvent::Action(a) if dlg.owns(*a) => dlg.action(*a),
            UiEvent::Key(k) => dlg.key(*k),
            UiEvent::Text(t) => {
                dlg.text_in(t);
                DialogEvent::None
            }
            UiEvent::Wheel(n) => {
                dlg.wheel(*n);
                DialogEvent::None
            }
            UiEvent::Gesture(g) => {
                dlg.gesture(g);
                DialogEvent::None
            }
            _ => DialogEvent::None,
        };
        match r {
            DialogEvent::None | DialogEvent::Button(_) => {}
            DialogEvent::Answer(a) if a == "confirm" => {
                if let Some(d) = self.confirmed() {
                    self.fade(d);
                }
            }
            DialogEvent::Answer(_) | DialogEvent::Cancel => {
                if let Some((d, _)) = self.dialog.take() {
                    self.fade(d);
                }
            }
        }
    }

    /// F-SDK-811b: the card is answered for good: start its exit and keep it until `view` finds it closed (a host with no running clock drops it at once).
    fn fade(&mut self, d: Dialog) {
        if self.now > 0 {
            d.dismiss(self.now);
            self.fading = Some(d);
        }
    }

    /// The person said yes to the question that is open.
    fn confirmed(&mut self) -> Option<Dialog> {
        let (mut dlg, ask) = self.dialog.take()?;
        let field = dlg.form_ref().map(|f| (f.value(0), f.number_of(0)));
        match ask {
            Ask::ApplyPath => {
                let path = field.map(|f| f.0).unwrap_or_default().trim().to_string();
                let key = ObjKey { kind: String::new(), ns: String::new(), name: String::new() };
                match self.port.plan_change(&key, &Change::Apply(path.clone())) {
                    Ok(card) => {
                        self.dialog = Some((Self::question_dialog(&card), Ask::Change(key, Change::Apply(path), card)));
                        None
                    }
                    Err(e) => {
                        dlg.set_error(Some(&e));
                        self.dialog = Some((dlg, Ask::ApplyPath));
                        None
                    }
                }
            }
            Ask::ForwardText => {
                let words = field.map(|f| f.0).unwrap_or_default();
                match self.forward_ask(&words) {
                    Ok(a) => {
                        self.dialog = Some((self.forward_card(&a), Ask::Forward(a)));
                        None
                    }
                    Err(e) => {
                        dlg.set_error(Some(&e));
                        self.dialog = Some((dlg, Ask::ForwardText));
                        None
                    }
                }
            }
            Ask::Forward(a) => {
                self.start_forward(&a);
                Some(dlg)
            }
            Ask::StopForward(row) => {
                self.stop_now(row.id);
                Some(dlg)
            }
            Ask::Reveal(key) => {
                self.reveal_now(&key);
                Some(dlg)
            }
            Ask::UseInIde(key) => {
                match self.port.use_in_ide(&key) {
                    Ok(t) => self.say(t, true),
                    Err(e) => self.say(e, false),
                }
                Some(dlg)
            }
            Ask::CloudForm => {
                let (tenant, image, vault_url, push, routes) = dlg.form_ref().map(|f| (f.value(0), f.value(1), f.value(3), f.value(4), f.raw(5))).unwrap_or_default();
                let vault = dlg.form_ref().map(|f| f.choice_of(2) as u8).unwrap_or(0);
                let mut spec = self.cloud_spec_of(&tenant, &image, vault, &vault_url, &push);
                match parse_cloud_routes(&routes) {
                    Ok(r) => spec.routes = r,
                    Err(e) => {
                        dlg.set_error(Some(&e));
                        self.dialog = Some((dlg, Ask::CloudForm));
                        return None;
                    }
                }
                match self.port.cloud_preview(&spec) {
                    Ok(plan) if plan.blockers.is_empty() => {
                        self.dialog = Some((Self::cloud_card(&plan), Ask::CloudGo(spec)));
                        None
                    }
                    Ok(plan) => {
                        dlg.set_error(Some(&plan.blockers.join(" ")));
                        self.dialog = Some((dlg, Ask::CloudForm));
                        None
                    }
                    Err(e) => {
                        dlg.set_error(Some(&e));
                        self.dialog = Some((dlg, Ask::CloudForm));
                        None
                    }
                }
            }
            Ask::CloudGo(spec) => {
                self.cloud_go(&spec);
                Some(dlg)
            }
            Ask::Change(key, mut change, card) => {
                let mut typed = String::new();
                let mut problem: Option<&str> = None;
                if let (Some(name), Some((t, _))) = (&card.type_name, &field) {
                    typed = t.trim().to_string();
                    if typed != *name {
                        problem = Some("Type the name exactly as shown to confirm.");
                    }
                }
                if card.replicas.is_some() && problem.is_none() {
                    match field.as_ref().and_then(|f| f.1) {
                        Some(n) if (MIN_REPLICAS..=MAX_REPLICAS).contains(&n) && n.fract().abs() < f64::EPSILON => change = Change::Scale(n as u32),
                        _ => problem = Some("Give a whole number of replicas, 0 to 1000."),
                    }
                }
                if let Some(why) = problem {
                    dlg.set_error(Some(why));
                    self.dialog = Some((dlg, Ask::Change(key, change, card)));
                    return None;
                }
                match self.port.run_change(&key, &change, &typed) {
                    Ok(()) => {
                        self.say(format!("{}: sent. Waiting for the cluster…", card.title), true);
                        self.running = Some(change);
                    }
                    Err(e) => self.say(e, false),
                }
                Some(dlg)
            }
        }
    }

    /// Read how the change stands; when it is over say how it went and read the cluster again.
    fn poll_change(&mut self) {
        let Some(change) = self.running.clone() else { return };
        if let RunState::Done { title, result, .. } = self.port.run_state() {
            self.running = None;
            match result {
                Ok(m) => {
                    self.say(if m.is_empty() { format!("{title} done.") } else { m }, true);
                    if matches!(change, Change::Delete | Change::DeletePod) && self.page == Page::Object {
                        self.leave_object();
                    }
                }
                Err(e) => self.say(format!("{title} failed: {e}"), false),
            }
            self.port.refresh();
            self.reload_table();
            if self.page == Page::Object {
                self.reload_detail();
            }
        }
    }

    fn object_change(&mut self, c: Change) {
        if let Some(key) = self.obj.clone() {
            self.begin(key, c);
        }
    }

    // ---- events
    fn action(&mut self, a: u32) {
        match a {
            A_BACK => match self.page {
                Page::Object => self.leave_object(),
                Page::Shell => self.leave_shell(),
                Page::Forwards => self.page = self.fwd_from,
                Page::Browse => {}
                _ => self.page = Page::Browse,
            },
            A_REFRESH => {
                self.port.refresh();
                self.reload_table();
                if self.page == Page::Object {
                    self.reload_detail();
                }
            }
            A_CLUSTER => self.open_picker(Page::Clusters),
            A_NS => self.open_picker(Page::Namespaces),
            A_KIND => self.open_picker(Page::Kinds),
            A_FILTER => self.filtering = true,
            A_START => match self.port.start_cluster() {
                Ok(()) => {
                    self.start_note = true;
                    self.say(START_NOTE.to_string() + " The first start takes a minute or two.", true);
                }
                Err(e) => self.say(e, false),
            },
            A_ALLOW => self.flip_allow(),
            A_APPLY => self.begin_apply(),
            A_FWD_OPEN => self.open_forwards(),
            A_FWD_NEW => self.begin_forward(""),
            A_FWD_STOP => self.stop_chosen(),
            A_FWD_HERE => self.forward_here(),
            A_REVEAL => self.reveal_toggle(),
            A_FOLD => self.set_fold(yamlfold::next(self.yaml_fold)),
            A_SHELL => self.open_shell(),
            a if self.term.as_ref().is_some_and(|t| t.owns(a)) => {
                if let Some(t) = self.term.as_mut() {
                    t.action(a);
                }
            }
            a if self.fwd_list.owns(a) => {
                self.fwd_list.action(a);
                let _ = self.fwd_list.take_activated();
            }
            a if self.rel_list.owns(a) => {
                self.rel_list.action(a);
                if let Some(i) = self.rel_list.take_activated().and_then(|s| s.parse::<usize>().ok()) {
                    self.open_related(i);
                }
            }
            a if (A_CHG..A_CHG + 8).contains(&a) => {
                let kind = self.obj.as_ref().map(|o| o.kind.clone()).unwrap_or_default();
                if let Some(c) = Change::for_kind(&kind).into_iter().nth((a - A_CHG) as usize) {
                    self.object_change(c);
                }
            }
            A_CONT => self.cycle_container(),
            A_PREV => self.toggle_previous(),
            A_TAIL => self.cycle_tail(),
            A_DISMISS => self.status = None,
            a if self.tabs.owns(a) => {
                self.tabs.action(a);
                self.tab_changed();
            }
            a if self.tbl.owns(a) => {
                self.tbl.action(a);
                if self.tbl.take_activated().is_some() {
                    self.open_cursor();
                }
            }
            a if self.list.owns(a) => {
                self.list.action(a);
                self.list_taken();
            }
            _ => {
                self.scroll.action(a);
            }
        }
    }

    fn tab_changed(&mut self) {
        if let Some(i) = self.tabs.take_changed() {
            let kind = self.obj.as_ref().map(|o| o.kind.clone()).unwrap_or_default();
            let label = tab_labels(&kind).get(i).copied().unwrap_or("Summary");
            if let Some((t, _)) = TABS.iter().find(|t| t.1 == label) {
                self.choose_tab(*t);
            }
        }
    }

    fn list_taken(&mut self) {
        if let Some(id) = self.list.take_activated() {
            self.picked(&id);
        }
    }

    fn key(&mut self, k: UiKey) -> Flow {
        match self.page {
            Page::Browse => self.key_browse(k),
            Page::Object => self.key_object(k),
            Page::Shell => {
                if let Some(t) = self.term.as_mut() {
                    if !t.key(k) && k == UiKey::Esc {
                        self.leave_shell();
                    }
                }
                Flow::Stay
            }
            Page::Forwards => {
                match k {
                    UiKey::Esc => self.page = self.fwd_from,
                    UiKey::Char('n') => self.begin_forward(""),
                    UiKey::Char('x') | UiKey::Delete => self.stop_chosen(),
                    other => {
                        self.fwd_list.key(other);
                        let _ = self.fwd_list.take_activated();
                    }
                }
                Flow::Stay
            }
            _ => {
                if self.list.key(k) {
                    self.list_taken();
                    return Flow::Stay;
                }
                if k == UiKey::Esc {
                    self.page = Page::Browse;
                }
                Flow::Stay
            }
        }
    }

    fn key_browse(&mut self, k: UiKey) -> Flow {
        if self.filtering {
            match k {
                UiKey::Esc => {
                    self.set_filter("");
                    self.filtering = false;
                }
                UiKey::Enter => self.filtering = false,
                UiKey::Backspace => {
                    let mut f = self.filter.clone();
                    f.pop();
                    self.set_filter(&f);
                }
                UiKey::Char(c) => {
                    let f = format!("{}{}", self.filter, c);
                    self.set_filter(&f);
                }
                UiKey::Up | UiKey::Down => {
                    self.tbl.key(k);
                }
                _ => {}
            }
            return Flow::Stay;
        }
        if self.tbl.key(k) {
            if self.tbl.take_activated().is_some() {
                self.open_cursor();
            }
            return Flow::Stay;
        }
        match k {
            UiKey::Esc => {
                if !self.filter.is_empty() {
                    self.set_filter("");
                } else {
                    return Flow::Back;
                }
            }
            UiKey::Char('c') => self.open_picker(Page::Clusters),
            UiKey::Char('i') => self.begin_use_in_ide(),
            UiKey::Char('L') => self.begin_cloud(),
            UiKey::Char('n') => self.open_picker(Page::Namespaces),
            UiKey::Char('k') => self.open_picker(Page::Kinds),
            UiKey::Char('/') => self.filtering = true,
            UiKey::Char('r') => self.action(A_REFRESH),
            UiKey::Char('a') => self.flip_allow(),
            UiKey::Char('y') => self.begin_apply(),
            UiKey::Char('f') => self.open_forwards(),
            _ => {}
        }
        Flow::Stay
    }

    fn key_object(&mut self, k: UiKey) -> Flow {
        if self.tabs.key(k) {
            self.tab_changed();
            return Flow::Stay;
        }
        match k {
            UiKey::Esc => self.leave_object(),
            UiKey::Char('r') => self.action(A_REFRESH),
            UiKey::Char(d @ '1'..='6') => {
                let want = TABS[d as usize - '1' as usize].0;
                self.choose_tab(want);
            }
            UiKey::Char('v') => self.reveal_toggle(),
            UiKey::Char('z') if self.tab == Tab::Yaml => self.set_fold(yamlfold::next(self.yaml_fold)),
            UiKey::Char('x') => self.open_shell(),
            UiKey::Char('f') => self.forward_here(),
            UiKey::Char('a') => self.flip_allow(),
            UiKey::Char(ch @ ('e' | 's' | 'd' | 'c' | 'u')) => {
                let kind = self.obj.as_ref().map(|o| o.kind.clone()).unwrap_or_default();
                if let Some(c) = Change::for_kind(&kind).into_iter().find(|c| change_key(c) == ch) {
                    self.object_change(c);
                }
            }
            UiKey::Char('p') if self.tab == Tab::Logs => self.toggle_previous(),
            UiKey::Char('t') if self.tab == Tab::Logs => self.cycle_tail(),
            UiKey::Char('o') if self.tab == Tab::Logs => self.cycle_container(),
            other if self.tab == Tab::Related && !self.rel.is_empty() => {
                self.rel_list.key(other);
                if let Some(i) = self.rel_list.take_activated().and_then(|s| s.parse::<usize>().ok()) {
                    self.open_related(i);
                }
            }
            other => {
                self.scroll.key(other);
            }
        }
        Flow::Stay
    }

    fn text(&mut self, t: &str) {
        match self.page {
            Page::Browse if self.filtering => {
                let f = format!("{}{}", self.filter, t);
                self.set_filter(&f);
            }
            Page::Clusters | Page::Namespaces | Page::Kinds => self.list.text(t),
            Page::Shell => {
                if let Some(tv) = self.term.as_mut() {
                    tv.text(t);
                }
            }
            _ => {}
        }
    }

    // ---- drawing
    fn lines(&self) -> Vec<Ln> {
        let load_note = |what: &str| vec![Ln::plain(format!("Loading the {what}…"), Tone::Dim)];
        match self.tab {
            Tab::Summary => match &self.detail.summary {
                Load::Ready(f) => f.iter().map(|(k, v)| Ln { key: Some(k.clone()), text: v.clone(), tone: Tone::Text, code: false }).collect(),
                Load::Failed(e) => vec![Ln::plain(e.clone(), Tone::Err)],
                _ => load_note("summary"),
            },
            Tab::Yaml => match &self.detail.yaml {
                Load::Ready(y) if y.is_empty() => vec![Ln::plain("Nothing to show.", Tone::Dim)],
                Load::Ready(y) => {
                    let mut v: Vec<Ln> = Vec::new();
                    if self.detail.revealed {
                        v.push(Ln::plain("The values are shown in clear text. v hides them.", Tone::Warn));
                    }
                    v.extend(yamlfold::fold(y, self.yaml_fold).iter().map(Ln::code));
                    v
                }
                Load::Failed(e) => vec![Ln::plain(e.clone(), Tone::Err)],
                _ => load_note("object"),
            },
            Tab::Related => match &self.detail.related {
                Load::Ready(r) if r.is_empty() => vec![Ln::plain("Nothing is related to this object.", Tone::Dim)],
                Load::Ready(_) => Vec::new(),
                Load::Failed(e) => vec![Ln::plain(e.clone(), Tone::Err)],
                _ => load_note("related objects"),
            },
            Tab::Instances => match &self.detail.instances {
                Load::Ready(i) if i.rows.is_empty() => vec![Ln::plain("This definition has no instances.", Tone::Dim)],
                Load::Ready(i) => {
                    let mut v: Vec<Ln> = i
                        .rows
                        .iter()
                        .map(|r| {
                            let place = if r.namespace.is_empty() { String::new() } else { format!("{} \u{b7} ", r.namespace) };
                            Ln { key: Some(r.name.clone()), text: format!("{place}{} \u{b7} {}", r.status, r.age), tone: if r.status.starts_with("Not ready") { Tone::Warn } else { Tone::Text }, code: false }
                        })
                        .collect();
                    if i.total > i.rows.len() {
                        v.push(Ln::plain(format!("{} of {} instances are listed; the cluster has more.", i.rows.len(), i.total), Tone::Dim));
                    }
                    v
                }
                Load::Failed(e) => vec![Ln::plain(format!("Could not list the instances: {e}"), Tone::Err)],
                _ => load_note("instances"),
            },
            Tab::Events => match &self.detail.events {
                Load::Ready(ev) if ev.is_empty() => vec![Ln::plain("No events for this object.", Tone::Dim)],
                Load::Ready(ev) => ev
                    .iter()
                    .map(|e| {
                        let times = if e.count > 1 { format!(" ×{}", e.count) } else { String::new() };
                        Ln::plain(format!("{}  {}  {}{}  {}", e.age, e.kind, e.reason, times, e.message), if e.kind == "Warning" { Tone::Warn } else { Tone::Text })
                    })
                    .collect(),
                Load::Failed(e) => vec![Ln::plain(e.clone(), Tone::Err)],
                _ => load_note("events"),
            },
            Tab::Logs => match &self.detail.logs {
                Load::Ready(l) if l.is_empty() => vec![Ln::plain("No log lines.", Tone::Dim)],
                Load::Ready(l) => l.iter().map(Ln::code).collect(),
                Load::Failed(e) => vec![Ln::plain(e.clone(), Tone::Err)],
                _ => load_note("logs"),
            },
        }
    }

    fn tone(th: &Theme, t: Tone) -> [u8; 4] {
        match t {
            Tone::Text => th.text,
            Tone::Dim => th.dim,
            Tone::Warn => th.amber,
            Tone::Err => th.err,
        }
    }

    fn draw_say(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, mut y: f32, width: f32) -> f32 {
        let small = m.size(TypeRole::Small);
        if let Some((text, good)) = self.status.clone() {
            let rows = wrap(c, small, TextStyle::Regular, &text, width);
            let top = y;
            for row in rows.iter().take(SAY_ROWS) {
                c.text(x, y, small, if good { th.ok } else { th.err }, row, TextStyle::Regular);
                y += m.leading(small);
            }
            c.hit(Rect::new(x, top, width, (y - top).max(m.min_target())), Hit::new(A_DISMISS, "Dismiss message", Role::Button).with_value(text));
            y += m.gap(Space::Sm);
        }
        y
    }

    fn view_browse(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, mut y: f32, width: f32, h: f32) {
        let gap = m.gap(Space::Md);
        let g = m.gutter();
        let cluster = self.current().map(|c| c.label.clone()).unwrap_or_else(|| "none".into());
        let ns = if self.scope.is_empty() { "all".to_string() } else { self.scope.clone() };
        let kind = self.kind_label();
        let filter = if self.filter.is_empty() { "Filter".to_string() } else { format!("Filter: {}", self.filter) };
        let (l_cluster, l_ns, l_kind) = (format!("Cluster: {cluster}"), format!("Namespace: {ns}"), format!("Kind: {kind}"));
        let l_allow = format!("Allow changes: {}", if self.allow.on { "on" } else { "off" });
        let stopped = self.current().is_some_and(|c| matches!(c.state, ClusterState::Stopped | ClusterState::NotSet));
        let mut specs = vec![
            ButtonSpec { key_hint: Some("c"), ..ButtonSpec::new(&l_cluster, A_CLUSTER, false) },
            ButtonSpec { key_hint: Some("n"), ..ButtonSpec::new(&l_ns, A_NS, false) },
            ButtonSpec { key_hint: Some("k"), ..ButtonSpec::new(&l_kind, A_KIND, false) },
            ButtonSpec { key_hint: Some("/"), ..ButtonSpec::new(&filter, A_FILTER, self.filtering) },
            ButtonSpec { key_hint: Some("r"), ..ButtonSpec::new("Refresh", A_REFRESH, false) },
        ];
        // the page of forwards is offered while one runs or changes are allowed (a small pane at the biggest text has no room for one more row); key `f` and an object's Forward button always open it
        if self.fwd_count > 0 || self.allow.on {
            specs.push(ButtonSpec { key_hint: Some("f"), ..ButtonSpec::new("Forwards", A_FWD_OPEN, false) });
        }
        // the switch is on the table page only while it is on (to turn it off and to show that changes are allowed); turning it on is key `a` or the object page's button
        if self.allow.on {
            specs.push(ButtonSpec { key_hint: Some("a"), ..ButtonSpec::new(&l_allow, A_ALLOW, true) });
            specs.push(ButtonSpec { key_hint: Some("y"), ..ButtonSpec::new("Apply YAML", A_APPLY, false) });
        }
        if stopped {
            specs.push(ButtonSpec::new("Start", A_START, true));
        }
        let end = widgets::button_flow(c, th, m, Rect::new(x, y, width, h), &specs);
        y = end.bottom + gap;
        y = self.draw_say(c, th, m, x, y, width);
        let small = m.size(TypeRole::Small);
        let area = Rect::new(x, y, width, (h - y - g).max(0.0));
        let note = match &self.table.feed {
            Feed::Failed(s) => Some((s.clone(), th.err)),
            Feed::Stale(s) => Some((s.clone(), th.amber)),
            Feed::Loading => Some(("Loading…".to_string(), th.dim)),
            Feed::Ready => None,
        };
        let mut top = area.y;
        if let Some((text, col)) = &note {
            let rows = wrap(c, small, TextStyle::Regular, text, width);
            for row in rows.iter().take(SAY_ROWS) {
                c.text(x, top, small, *col, row, TextStyle::Regular);
                top += m.leading(small);
            }
            top += m.gap(Space::Xs);
        }
        if matches!(self.table.feed, Feed::Failed(_)) {
            return;
        }
        if !self.table.count_line.is_empty() {
            let cl = if self.shown.len() != self.table.rows.len() { format!("{} · {} shown", self.table.count_line, self.shown.len()) } else { self.table.count_line.clone() };
            let cl = fit(c, small, &cl, TextStyle::Regular, width);
            c.text(x, top, small, th.muted, &cl, TextStyle::Regular);
            top += m.leading(small) + m.gap(Space::Xs);
        }
        let rest = Rect::new(x, top, width, (area.bottom() - top).max(0.0));
        if self.shown.is_empty() {
            if matches!(self.table.feed, Feed::Ready) {
                let msg = if self.filter.is_empty() { "Nothing of this kind here." } else { "No row matches the filter." };
                c.text(rest.x, rest.y, m.size(TypeRole::Body), th.dim, msg, TextStyle::Regular);
            }
            return;
        }
        self.tbl.draw(c, th, m, rest);
    }

    fn view_picker(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, mut y: f32, width: f32, h: f32) {
        let gap = m.gap(Space::Md);
        let title = match self.page {
            Page::Clusters => "Choose a cluster",
            Page::Namespaces => "Choose a namespace",
            _ => "Choose a kind of object",
        };
        let end = widgets::button_flow(c, th, m, Rect::new(x, y, width, h), &[ButtonSpec { key_hint: Some("Esc"), ..ButtonSpec::new("Back", A_BACK, false) }]);
        let size = m.size(TypeRole::Body);
        c.text(end.right + m.gap(Space::Md), end.row_y + (m.control_h() - size) / 2.0, size, th.text, title, TextStyle::Bold);
        y = end.bottom + gap;
        y = self.draw_say(c, th, m, x, y, width);
        self.list.draw(c, th, m, Rect::new(x, y, width, (h - y - m.gutter()).max(0.0)));
    }

    fn view_object(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, mut y: f32, width: f32, h: f32) {
        let gap = m.gap(Space::Md);
        let Some(key) = self.obj.clone() else { return };
        let mut specs = vec![ButtonSpec { key_hint: Some("Esc"), ..ButtonSpec::new("Back", A_BACK, false) }, ButtonSpec { key_hint: Some("r"), ..ButtonSpec::new("Refresh", A_REFRESH, false) }];
        let cont = if self.ask.container.is_empty() { self.detail.containers.first().cloned().unwrap_or_default() } else { self.ask.container.clone() };
        let (l_cont, l_prev, l_tail) = (format!("Container: {cont}"), format!("Previous: {}", if self.ask.previous { "on" } else { "off" }), format!("Tail: {}", self.ask.tail));
        if self.tab == Tab::Logs {
            if self.detail.containers.len() > 1 {
                specs.push(ButtonSpec { key_hint: Some("o"), ..ButtonSpec::new(&l_cont, A_CONT, false) });
            }
            specs.push(ButtonSpec { key_hint: Some("p"), ..ButtonSpec::new(&l_prev, A_PREV, self.ask.previous) });
            specs.push(ButtonSpec { key_hint: Some("t"), ..ButtonSpec::new(&l_tail, A_TAIL, false) });
        }
        let l_allow = format!("Allow changes: {}", if self.allow.on { "on" } else { "off" });
        specs.push(ButtonSpec { key_hint: Some("a"), ..ButtonSpec::new(&l_allow, A_ALLOW, self.allow.on) });
        let l_fold = yamlfold::label(self.yaml_fold);
        if self.tab == Tab::Yaml {
            specs.push(ButtonSpec { key_hint: Some("z"), ..ButtonSpec::new(&l_fold, A_FOLD, self.yaml_fold > 0) });
        }
        if self.is_secret() && matches!(self.tab, Tab::Summary | Tab::Yaml) {
            let l = if self.detail.revealed { "Hide values" } else { "Show values" };
            specs.push(ButtonSpec { key_hint: Some("v"), ..ButtonSpec::new(l, A_REVEAL, self.detail.revealed) });
        }
        // the pod's shell and the forward sit on the Summary tab: the other tabs keep their own controls and the pane stays within its height at the biggest text
        if key.kind == "pods" && self.tab == Tab::Summary {
            specs.push(ButtonSpec { key_hint: Some("x"), ..ButtonSpec::new("Shell", A_SHELL, false) });
        }
        if matches!(key.kind.as_str(), "pods" | "services" | "deployments") && self.tab == Tab::Summary {
            specs.push(ButtonSpec { key_hint: Some("f"), ..ButtonSpec::new("Forward", A_FWD_HERE, false) });
        }
        let offered = if self.allow.on { Change::for_kind(&key.kind) } else { Vec::new() };
        let hints: Vec<String> = offered.iter().map(|c| change_key(c).to_string()).collect();
        for (i, ch) in offered.iter().enumerate() {
            specs.push(ButtonSpec { key_hint: Some(hints[i].as_str()), ..ButtonSpec::new(ch.label(), A_CHG + i as u32, false) });
        }
        let end = widgets::button_flow(c, th, m, Rect::new(x, y, width, h), &specs);
        y = end.bottom + gap;
        let body = m.size(TypeRole::Body);
        let name = if key.ns.is_empty() { key.name.clone() } else { format!("{}/{}", key.ns, key.name) };
        let label = self.kinds.iter().find(|k| k.id == key.kind).map_or(key.kind.clone(), |k| k.label.clone());
        let title = fit(c, body, &format!("{label} · {name}"), TextStyle::Bold, width);
        c.text(x, y, body, th.text, &title, TextStyle::Bold);
        y += m.leading(body) + m.gap(Space::Xs);
        y = self.draw_say(c, th, m, x, y, width);
        y += self.tabs.draw(c, th, m, Rect::new(x, y, width, h)) + gap;
        let area = Rect::new(x, y, width, (h - y - m.gutter()).max(0.0));
        let lines = self.lines();
        if self.tab == Tab::Related && !self.rel.is_empty() {
            self.rel_list.draw(c, th, m, area);
            return;
        }
        let (small, cap) = (m.size(TypeRole::Small), m.size(TypeRole::Caption));
        let key_w = m.em(KEY_EM);
        let mut scroll = std::mem::replace(&mut self.scroll, ScrollArea::new(A_SCROLL));
        scroll.draw(c, th, m, area, &mut |cc, view| {
            let mut y = 0.0;
            for l in &lines {
                let col = Self::tone(th, l.tone);
                if l.code {
                    // a long line goes on in the next row at the width of the pane (never cut with an ellipsis)
                    let cw = cc.measure(cap, "0", TextStyle::Mono).max(f32::EPSILON);
                    let cols = ((view.w / cw).floor() as usize).max(1);
                    let chars: Vec<char> = l.text.chars().collect();
                    let rows = chars.len().div_ceil(cols).max(1);
                    let hgt = rows as f32 * m.leading(cap);
                    if y + hgt >= view.top && y <= view.top + view.h {
                        for (i, part) in chars.chunks(cols).enumerate() {
                            let t: String = part.iter().collect();
                            cc.text(0.0, y + i as f32 * m.leading(cap), cap, col, &t, TextStyle::Mono);
                        }
                    }
                    y += hgt;
                    continue;
                }
                let (indent, style) = if l.key.is_some() { (key_w, TextStyle::Regular) } else { (0.0, TextStyle::Regular) };
                let rows = wrap(cc, small, style, &l.text, (view.w - indent).max(0.0));
                let rows = if rows.is_empty() { vec![String::new()] } else { rows };
                let hgt = rows.len() as f32 * m.leading(small);
                if y + hgt >= view.top && y <= view.top + view.h {
                    if let Some(k) = &l.key {
                        let kt = fit(cc, small, k, TextStyle::Bold, key_w - m.gap(Space::Sm));
                        cc.text(0.0, y, small, th.dim, &kt, TextStyle::Bold);
                    }
                    for (i, r) in rows.iter().enumerate() {
                        cc.text(indent, y + i as f32 * m.leading(small), small, col, r, style);
                    }
                }
                y += hgt + m.gap(Space::Xxs);
            }
            y
        });
        self.scroll = scroll;
        if self.jump_end && self.tab == Tab::Logs && matches!(self.detail.logs, Load::Ready(_)) {
            self.scroll.to_end();
            self.jump_end = false;
        }
    }
}

impl K8sApp {
    fn view_forwards(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, mut y: f32, width: f32, h: f32) {
        let gap = m.gap(Space::Md);
        let l_stop = if self.fwd_list.cursor_id().is_some() { "Stop" } else { "Stop (choose one)" };
        let specs = [
            ButtonSpec { key_hint: Some("Esc"), ..ButtonSpec::new("Back", A_BACK, false) },
            ButtonSpec { key_hint: Some("n"), ..ButtonSpec::new("Start a forward", A_FWD_NEW, false) },
            ButtonSpec { key_hint: Some("x"), ..ButtonSpec::new(l_stop, A_FWD_STOP, false) },
        ];
        let end = widgets::button_flow(c, th, m, Rect::new(x, y, width, h), &specs);
        y = end.bottom + gap;
        y = self.draw_say(c, th, m, x, y, width);
        let small = m.size(TypeRole::Small);
        let cluster = self.current().map(|c| c.label.clone()).unwrap_or_default();
        let head = fit(c, small, &format!("Forwards of {}: {} running. Each one listens on 127.0.0.1 of this computer.", cluster, self.fwds.len()), TextStyle::Regular, width);
        c.text(x, y, small, th.muted, &head, TextStyle::Regular);
        y += m.leading(small) + m.gap(Space::Xs);
        if self.fwds.is_empty() {
            c.text(x, y, m.size(TypeRole::Body), th.dim, "No forward runs. Start a forward to reach a service from this computer.", TextStyle::Regular);
            return;
        }
        self.fwd_list.draw(c, th, m, Rect::new(x, y, width, (h - y - m.gutter()).max(0.0)));
    }

    fn view_shell(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, mut y: f32, width: f32, h: f32) {
        let gap = m.gap(Space::Md);
        let end = widgets::button_flow(c, th, m, Rect::new(x, y, width, h), &[ButtonSpec { key_hint: Some("Esc"), ..ButtonSpec::new("Back", A_BACK, false) }]);
        let name = self.obj.as_ref().map(|o| format!("{}/{}", o.ns, o.name)).unwrap_or_default();
        let size = m.size(TypeRole::Body);
        let title = fit(c, size, &format!("Shell in {name}"), TextStyle::Bold, (width - end.right + x - m.gap(Space::Md)).max(0.0));
        c.text(end.right + m.gap(Space::Md), end.row_y + (m.control_h() - size) / 2.0, size, th.text, &title, TextStyle::Bold);
        y = end.bottom + gap;
        y = self.draw_say(c, th, m, x, y, width);
        if let Some(t) = self.term.as_mut() {
            t.draw(c, th, m, Rect::new(x, y, width, (h - y - m.gutter()).max(0.0)));
        }
    }
}

impl UiApp for K8sApp {
    /// F-SDK-740 (lane LD): a finger drags the lists of this app (the shell gives it the finger's drags instead of wheel steps).
    fn wants_touch(&self) -> bool {
        true
    }
    fn tool_specs(&self) -> Vec<iyakki_ui_sdk::assistant::ToolSpec> {
        chat_tools::tool_specs()
    }
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        K8sApp::run_tool(self, tool, args_json)
    }
    fn id(&self) -> &'static str {
        ID
    }

    fn title(&self) -> String {
        "K8S".into()
    }

    fn hint(&self) -> String {
        match self.page {
            Page::Browse if self.filtering => "Type to filter · Enter keep · Esc clear".into(),
            Page::Browse => HINT.into(),
            Page::Object => "Left / Right or 1-6 tabs · ↑↓ scroll · r read again · a allow changes · x shell · f forward · Esc back".into(),
            Page::Forwards => "n start a forward · x stop · ↑↓ choose · Esc back".into(),
            Page::Shell => "Type in the shell · Esc leaves it".into(),
            _ => "Type to search · ↑↓ choose · Enter pick · Esc back".into(),
        }
    }

    fn help(&self) -> Vec<String> {
        HELP.iter().map(|s| s.to_string()).collect()
    }

    fn wants_keyboard(&self) -> bool {
        self.filtering || self.dialog.is_some() || matches!(self.page, Page::Clusters | Page::Namespaces | Page::Kinds | Page::Forwards) || self.term.as_ref().is_some_and(|t| self.page == Page::Shell && t.wants_keyboard())
    }

    fn wants_all_keys(&self) -> bool {
        true
    }

    /// The keyboard walk (F-SDK-284, F-SDK-7495): Tab and Shift+Tab move a focus ring over the buttons and tabs of K8S, Enter or Space press the focused one.
    /// The screen uses no Tab key of its own, and the host does not offer the walk while a text field is in focus ([`UiApp::wants_keyboard`]), so its letter and
    /// Enter keys still work as before. Remove this method (and the test `the_keyboard_walk_reaches_every_button_and_tab`) to turn the walk off.
    fn wants_walk(&self) -> bool {
        true
    }

    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        self.now = cx.now_ms;
        if let Some((d, _)) = &self.dialog {
            if matches!(ev, UiEvent::Tick) {
                d.tick(cx.now_ms);
            } else {
                self.dialog_event(ev);
                return Flow::Stay;
            }
        }
        match ev {
            UiEvent::Tick => {
                if self.lazy {
                    self.first_read();
                }
                self.poll_change();
                self.poll_cloud();
                if let Some(t) = self.term.as_mut() {
                    t.tick();
                }
                match self.page {
                    Page::Forwards if self.last_table.is_none_or(|t| cx.now_ms.saturating_sub(t) >= TABLE_MS) => {
                        self.last_table = Some(cx.now_ms);
                        self.read_forwards();
                    }
                    Page::Browse if self.last_table.is_none_or(|t| cx.now_ms.saturating_sub(t) >= TABLE_MS) => {
                        self.last_table = Some(cx.now_ms);
                        self.reload_table();
                    }
                    Page::Object if self.last_detail.is_none_or(|t| cx.now_ms.saturating_sub(t) >= DETAIL_MS) => {
                        self.last_detail = Some(cx.now_ms);
                        self.reload_detail();
                    }
                    _ => {}
                }
                Flow::Stay
            }
            UiEvent::Key(UiKey::Esc) if self.page == Page::Browse && !self.filtering && self.filter.is_empty() => Flow::Back,
            UiEvent::Key(k) => self.key(*k),
            UiEvent::Action(a) => {
                self.action(*a);
                Flow::Stay
            }
            UiEvent::Text(t) => {
                self.text(t);
                Flow::Stay
            }
            UiEvent::Wheel(n) => {
                match self.page {
                    Page::Browse => self.tbl.wheel(*n),
                    Page::Object if self.tab == Tab::Related && !self.rel.is_empty() => self.rel_list.wheel(*n),
                    Page::Object => {
                        self.scroll.wheel(*n);
                    }
                    Page::Forwards => self.fwd_list.wheel(*n),
                    Page::Shell => {
                        if let Some(t) = self.term.as_mut() {
                            t.wheel(*n);
                        }
                    }
                    _ => self.list.wheel(*n),
                }
                Flow::Stay
            }
            UiEvent::Gesture(g) => {
                match self.page {
                    Page::Browse => {
                        self.tbl.gesture(g);
                    }
                    Page::Object if self.tab == Tab::Related && !self.rel.is_empty() => {
                        self.rel_list.gesture(g);
                    }
                    Page::Object => {
                        self.scroll.gesture(g);
                    }
                    Page::Forwards => {
                        self.fwd_list.gesture(g);
                    }
                    Page::Shell => {
                        if let Some(t) = self.term.as_mut() {
                            t.gesture(g);
                        }
                    }
                    _ => {
                        self.list.gesture(g);
                    }
                }
                Flow::Stay
            }
            other => {
                if self.page == Page::Object {
                    self.scroll.event(other);
                }
                Flow::Stay
            }
        }
    }

    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let th = cx.colors_with_accent(accent(cx.colors()));
        let m = cx.metrics();
        c.gradient(Rect::new(0.0, 0.0, w, h), th.bg_top, th.bg_bottom);
        let g = m.gutter();
        let (x, width) = (g, (w - 2.0 * g).max(0.0));
        let y = m.gap(Space::Md);
        match self.page {
            Page::Browse => self.view_browse(c, &th, &m, x, y, width, h),
            Page::Object => self.view_object(c, &th, &m, x, y, width, h),
            Page::Forwards => self.view_forwards(c, &th, &m, x, y, width, h),
            Page::Shell => self.view_shell(c, &th, &m, x, y, width, h),
            _ => self.view_picker(c, &th, &m, x, y, width, h),
        }
        if let Some((d, _)) = &self.dialog {
            d.run(cx.now_ms);
            d.draw(c, &th, &m, Rect::new(0.0, 0.0, w, h));
        }
        self.now = cx.now_ms;
        if let Some(d) = &self.fading {
            d.run(cx.now_ms);
            if d.is_closed(&m) {
                self.fading = None;
            } else {
                d.draw_closing(c, &th, &m, Rect::new(0.0, 0.0, w, h));
            }
        }
    }
}

mod yamlfold;
#[cfg(test)]
mod changes_tests;
#[cfg(test)]
mod cloud_tests;
#[cfg(test)]
mod tone_tests;
#[cfg(test)]
mod fold_tests;
#[cfg(test)]
mod more_tests;
#[cfg(test)]
mod chat_tests;
#[cfg(test)]
mod tests;
